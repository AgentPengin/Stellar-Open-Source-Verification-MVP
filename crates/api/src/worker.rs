use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use async_trait::async_trait;
use base64::Engine;
use chrono::Utc;
use reqwest::Client;
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::{process::Command, time::sleep};
use tracing::{error, info, warn};

use stellar_rfs_domain::{
    AttestationStatus, ImageTrustLevel, Sep58Metadata, SourceMode, VerificationRequest,
    VerificationStatus, VerifierResultSubmission,
};

use crate::{
    config::Config,
    sep58::{merge_wasm_and_submission_metadata, parse_wasm_sep58_metadata},
    source_artifacts::{is_rfs_source_uri, read_rfs_source_artifact, unpack_tarball},
    store::{AttestationResultInput, BuildRunInput, VerificationStore},
};

struct BuildExecution {
    output: Vec<u8>,
    image_digest: Option<String>,
}

#[async_trait]
trait BuildRunner: Send + Sync {
    async fn run(
        &self,
        config: &Config,
        repository_root: &Path,
        build_root: &Path,
        image: &str,
        build_command: &str,
    ) -> Result<BuildExecution>;
}

struct DockerBuildRunner;

#[async_trait]
impl BuildRunner for DockerBuildRunner {
    async fn run(
        &self,
        config: &Config,
        repository_root: &Path,
        build_root: &Path,
        image: &str,
        build_command: &str,
    ) -> Result<BuildExecution> {
        run_docker_build(config, repository_root, build_root, image, build_command).await
    }
}

pub fn spawn_background_worker(
    config: Config,
    store: Arc<VerificationStore>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(error) = run_worker(config, store).await {
            error!(%error, "verification worker terminated");
        }
    })
}

async fn run_worker(config: Config, store: Arc<VerificationStore>) -> Result<()> {
    let client = Client::builder()
        .user_agent("stellar-rfs/0.1")
        .build()
        .context("failed to create HTTP client")?;

    loop {
        let queued = store.list_queued_requests(25).await?;

        if queued.is_empty() {
            sleep(Duration::from_secs(5)).await;
            continue;
        }

        for request in queued {
            if let Err(error) = process_request_safely(&config, &store, &client, request).await {
                warn!(%error, "failed to process verification request");
            }
        }
    }
}

async fn process_request_safely(
    config: &Config,
    store: &VerificationStore,
    client: &Client,
    request: VerificationRequest,
) -> Result<()> {
    let runner = DockerBuildRunner;
    process_request_safely_with_runner(config, store, client, request, &runner).await
}

async fn process_request_safely_with_runner(
    config: &Config,
    store: &VerificationStore,
    client: &Client,
    request: VerificationRequest,
    runner: &dyn BuildRunner,
) -> Result<()> {
    let request_id = request.id;
    let request_network = request.network;
    let request_contract_id = request.contract_id.clone();
    let request_wasm_hash = request.wasm_hash.clone();
    let request_bldimg = request.sep58_metadata.bldimg.clone();
    let request_bldopt = request.sep58_metadata.bldopt.clone();

    match process_request(config, store, client, request, runner).await {
        Ok(()) => Ok(()),
        Err(error) => {
            let message = summarize_error(&error);
            store
                .set_final_status(
                    request_id,
                    VerificationStatus::Failed,
                    Some(message.clone()),
                )
                .await?;
            store
                .record_build_run(BuildRunInput {
                    verification_request_id: request_id,
                    build_image: request_bldimg.clone(),
                    build_image_digest: None,
                    build_options: request_bldopt,
                    output_wasm_hash: None,
                    status: VerificationStatus::Failed,
                    log_summary: Some("worker error".to_owned()),
                    error_summary: Some(message.clone()),
                })
                .await?;

            if let Some(wasm_hash) = request_wasm_hash {
                let image_trust_level = match request_bldimg.as_deref() {
                    Some(image) => store
                        .image_trust_level(image, extract_image_digest(image).as_deref())
                        .await
                        .unwrap_or(ImageTrustLevel::Unknown),
                    None => ImageTrustLevel::Unknown,
                };
                let _ = store
                    .upsert_verifier_result(VerifierResultSubmission {
                        verifier_id: config.local_verifier_id.clone(),
                        network: request_network,
                        wasm_hash,
                        contract_id: request_contract_id,
                        status: VerificationStatus::Failed,
                        image_trust_level,
                        result_payload: json!({
                            "reason": "worker_error",
                        }),
                        signature: None,
                        error_summary: Some(message.clone()),
                    })
                    .await;
            }

            Err(error)
        }
    }
}

fn summarize_error(error: &anyhow::Error) -> String {
    let summary = error
        .chain()
        .take(4)
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ");
    truncate_text(&summary, 4_000)
}

async fn process_request(
    _config: &Config,
    store: &VerificationStore,
    client: &Client,
    request: VerificationRequest,
    runner: &dyn BuildRunner,
) -> Result<()> {
    store.set_running(request.id).await?;

    let resolved_wasm_hash = resolve_target_wasm_hash(_config, store, client, &request).await?;
    let wasm_hash = match resolved_wasm_hash {
        Some(hash) => hash,
        None => {
            let message = "unable to resolve target wasm hash".to_owned();
            store
                .set_final_status(
                    request.id,
                    VerificationStatus::Failed,
                    Some(message.clone()),
                )
                .await?;
            store
                .record_build_run(BuildRunInput {
                    verification_request_id: request.id,
                    build_image: request.sep58_metadata.bldimg.clone(),
                    build_image_digest: None,
                    build_options: request.sep58_metadata.bldopt.clone(),
                    output_wasm_hash: None,
                    status: VerificationStatus::Failed,
                    log_summary: Some("resolve target wasm hash failed".to_owned()),
                    error_summary: Some(message),
                })
                .await?;
            return Ok(());
        }
    };
    store.set_request_wasm_hash(request.id, &wasm_hash).await?;

    let Some(bldimg) = request.sep58_metadata.bldimg.clone() else {
        let message = "bldimg is required for rebuild verification".to_owned();
        store
            .set_final_status(
                request.id,
                VerificationStatus::UnsupportedSource,
                Some(message.clone()),
            )
            .await?;
        store
            .record_build_run(BuildRunInput {
                verification_request_id: request.id,
                build_image: None,
                build_image_digest: None,
                build_options: request.sep58_metadata.bldopt.clone(),
                output_wasm_hash: None,
                status: VerificationStatus::UnsupportedSource,
                log_summary: Some("missing build image".to_owned()),
                error_summary: Some(message),
            })
            .await?;
        return Ok(());
    };

    let image_digest = extract_image_digest(&bldimg);
    if _config.require_digest_pinned_build_image && image_digest.is_none() {
        let message =
            format!("build image {bldimg} must be pinned by single-architecture sha256 digest");
        store
            .set_final_status(
                request.id,
                VerificationStatus::UnsupportedSource,
                Some(message.clone()),
            )
            .await?;
        store
            .record_build_run(BuildRunInput {
                verification_request_id: request.id,
                build_image: Some(bldimg),
                build_image_digest: None,
                build_options: request.sep58_metadata.bldopt.clone(),
                output_wasm_hash: None,
                status: VerificationStatus::UnsupportedSource,
                log_summary: Some("build image digest pinning failed".to_owned()),
                error_summary: Some(message),
            })
            .await?;
        return Ok(());
    }

    let image_trust_level =
        image_trust_level_for_request(_config, store, &bldimg, image_digest.as_deref()).await?;
    if image_trust_level == ImageTrustLevel::Revoked
        || (_config.require_trusted_build_image && image_trust_level != ImageTrustLevel::SdfTrusted)
    {
        let message = format!("build image {bldimg} is not allowed by current image trust policy");
        store
            .set_final_status(
                request.id,
                VerificationStatus::UnsupportedSource,
                Some(message.clone()),
            )
            .await?;
        store
            .upsert_verifier_result(VerifierResultSubmission {
                verifier_id: _config.local_verifier_id.clone(),
                network: request.network,
                wasm_hash,
                contract_id: request.contract_id.clone(),
                status: VerificationStatus::UnsupportedSource,
                image_trust_level,
                result_payload: json!({
                    "reason": "image_trust_policy",
                    "bldimg": bldimg,
                    "image_digest": image_digest,
                }),
                signature: None,
                error_summary: Some(message),
            })
            .await?;
        return Ok(());
    }

    let workspace = prepare_workspace(_config, client, &request).await?;
    let build_command = effective_build_command(_config, &request.sep58_metadata);

    let build_root = resolve_source_path(
        &workspace.root,
        request.sep58_metadata.source_path.as_deref(),
    )?;
    let build_execution = runner
        .run(
            _config,
            &workspace.root,
            &build_root,
            &bldimg,
            &build_command,
        )
        .await?;
    let built_wasm = find_built_wasm(
        &workspace.root,
        request.sep58_metadata.wasm_output.as_deref(),
        &wasm_hash,
    )
    .await
    .context("failed to locate built wasm artifact")?;
    let built_wasm_bytes = fs::read(&built_wasm)
        .with_context(|| format!("failed to read wasm artifact {}", built_wasm.display()))?;
    let built_wasm_metadata = parse_wasm_sep58_metadata(&built_wasm_bytes)?;
    let merged_metadata =
        merge_wasm_and_submission_metadata(built_wasm_metadata, request.sep58_metadata.clone())?
            .metadata;
    store
        .update_request_metadata(request.id, merged_metadata.clone())
        .await?;

    let built_wasm_hash = sha256_hex(&built_wasm_bytes)?;
    let status = if built_wasm_hash == wasm_hash {
        VerificationStatus::Verified
    } else {
        VerificationStatus::Mismatch
    };

    let log_summary = summarize_docker_output(&build_execution.output);

    store
        .record_build_run(BuildRunInput {
            verification_request_id: request.id,
            build_image: Some(bldimg.clone()),
            build_image_digest: build_execution.image_digest.or(image_digest.clone()),
            build_options: Some(build_command.clone()),
            output_wasm_hash: Some(built_wasm_hash.clone()),
            status,
            log_summary: Some(log_summary.clone()),
            error_summary: None,
        })
        .await?;

    if let Some(contract_id) = request.contract_id.as_deref() {
        store
            .upsert_contract_wasm_hash(request.network, contract_id, &wasm_hash)
            .await?;
    }

    let attestation = if matches!(request.source_mode, SourceMode::PublicGit) {
        match verify_github_attestation(client, &request, &wasm_hash).await {
            Ok(result) => result,
            Err(error) => stellar_rfs_domain::AttestationResult {
                status: AttestationStatus::Unavailable,
                source_repo: request.sep58_metadata.source_repo.clone(),
                source_rev: request.sep58_metadata.source_rev.clone(),
                builder_id: None,
                checked_at: Some(Utc::now()),
                error_summary: Some(format!(
                    "GitHub attestation check failed without affecting rebuild verification: {}",
                    summarize_error(&error)
                )),
            },
        }
    } else {
        stellar_rfs_domain::AttestationResult {
            status: AttestationStatus::NotChecked,
            source_repo: request.sep58_metadata.source_repo.clone(),
            source_rev: request.sep58_metadata.source_rev.clone(),
            builder_id: None,
            checked_at: Some(Utc::now()),
            error_summary: Some("attestation is only evaluated for public git source".to_owned()),
        }
    };

    let attestation = store
        .upsert_attestation_result(AttestationResultInput {
            network: request.network,
            wasm_hash: wasm_hash.clone(),
            source_repo: attestation.source_repo.clone(),
            source_rev: attestation.source_rev.clone(),
            builder_id: attestation.builder_id.clone(),
            subject_digest: Some(wasm_hash.clone()),
            status: attestation.status,
            error_summary: attestation.error_summary.clone(),
        })
        .await?;

    let final_status = if status == VerificationStatus::Verified {
        VerificationStatus::Verified
    } else {
        VerificationStatus::Mismatch
    };
    let final_error = if final_status == VerificationStatus::Mismatch {
        Some("rebuilt wasm hash did not match deployed wasm hash".to_owned())
    } else {
        None
    };

    store
        .set_final_status(request.id, final_status, final_error.clone())
        .await?;

    store
        .upsert_verifier_result(VerifierResultSubmission {
            verifier_id: _config.local_verifier_id.clone(),
            network: request.network,
            wasm_hash: wasm_hash.clone(),
            contract_id: request.contract_id.clone(),
            status: final_status,
            image_trust_level,
            result_payload: json!({
                "built_wasm_hash": built_wasm_hash.clone(),
                "attestation_status": attestation.status,
                "sep58_metadata_source": "merged",
            }),
            signature: None,
            error_summary: final_error,
        })
        .await?;

    info!(
        request_id = %request.id,
        target_wasm_hash = %wasm_hash,
        built_wasm_hash = %built_wasm_hash,
        attestation_status = ?attestation.status,
        "verification processed"
    );

    Ok(())
}

async fn resolve_target_wasm_hash(
    config: &Config,
    store: &VerificationStore,
    client: &Client,
    request: &VerificationRequest,
) -> Result<Option<String>> {
    // 1. An explicit wasm_hash in the request always wins.
    if let Some(hash) = request.wasm_hash.clone() {
        return Ok(Some(hash));
    }

    let Some(contract_id) = request.contract_id.as_deref() else {
        return Ok(None);
    };

    // 2. Ask the live Stellar network (Soroban RPC) for the contract's current
    //    wasm hash. This is the authoritative "wasm hash A" we verify against.
    match crate::soroban_rpc::resolve_wasm_hash(config, client, request.network, contract_id).await
    {
        Ok(Some(hash)) => {
            // Cache it locally so summaries and future lookups have it.
            store
                .upsert_contract_wasm_hash(request.network, contract_id, &hash)
                .await?;
            return Ok(Some(hash));
        }
        Ok(None) => {
            // No RPC configured for this network; fall through to the local DB.
        }
        Err(error) => {
            // RPC was configured but failed. Log and fall back to the local DB
            // so a transient RPC outage does not block a request that already
            // has a known hash on record.
            warn!(%error, %contract_id, "soroban rpc wasm hash resolution failed; falling back to local store");
        }
    }

    // 3. Fall back to whatever we previously recorded locally.
    store
        .resolve_contract_wasm_hash(request.network, contract_id)
        .await
}

async fn prepare_workspace(
    config: &Config,
    client: &Client,
    request: &VerificationRequest,
) -> Result<Workspace> {
    let tempdir = tempfile::tempdir().context("failed to create tempdir")?;
    let root = tempdir.path().to_path_buf();

    match request.source_mode {
        SourceMode::PublicGit => {
            let repo = request
                .sep58_metadata
                .source_repo
                .as_deref()
                .context("source_repo is required for public git source")?;
            let rev = request
                .sep58_metadata
                .source_rev
                .as_deref()
                .context("source_rev is required for public git source")?;

            let repo_url = normalize_git_repo_url(repo)?;
            run_git_clone(&repo_url, &root).await?;
            run_git_checkout(&root, rev).await?;
        }
        SourceMode::HostedTarball | SourceMode::Ipfs | SourceMode::ContentAddressedPrivate => {
            let tarball = download_tarball(config, client, request).await?;
            unpack_tarball(config, &tarball, &root)?;
        }
    }

    Ok(Workspace {
        _tempdir: tempdir,
        root,
    })
}

async fn download_tarball(
    config: &Config,
    client: &Client,
    request: &VerificationRequest,
) -> Result<Vec<u8>> {
    if let Some(url) = request.sep58_metadata.source_archive_uri() {
        if is_rfs_source_uri(url) {
            let expected = request
                .sep58_metadata
                .source_archive_sha256()
                .context("source_sha256 is required for rfs source artifacts")?;
            return read_rfs_source_artifact(config, url, expected);
        }

        let fetch_url = if url.starts_with("ipfs://") {
            format!(
                "{}/{}",
                config.ipfs_gateway_url.trim_end_matches('/'),
                url.trim_start_matches("ipfs://")
            )
        } else {
            url.to_owned()
        };

        let response = client.get(fetch_url).send().await?.error_for_status()?;
        let bytes = response.bytes().await?;

        let expected = request
            .sep58_metadata
            .source_archive_sha256()
            .context("source_sha256 is required for this source mode")?;
        let actual = sha256_hex(bytes.as_ref())?;
        if actual != expected {
            return Err(anyhow::anyhow!(
                "tarball sha256 mismatch: expected {expected}, got {actual}"
            ));
        }

        return Ok(bytes.to_vec());
    }

    let expected = request
        .sep58_metadata
        .source_archive_sha256()
        .context("source_sha256 is required for this source mode")?;

    if matches!(request.source_mode, SourceMode::ContentAddressedPrivate) {
        let staging_dir = config
            .private_source_dir
            .as_deref()
            .context("STELLAR_RFS_PRIVATE_SOURCE_DIR is required for private source rebuilds")?;
        let staging_dir = PathBuf::from(staging_dir);
        let candidates = [
            staging_dir.join(format!("{expected}.tar.gz")),
            staging_dir.join(format!("{expected}.tar")),
            staging_dir.join(expected),
        ];

        for candidate in candidates {
            if candidate.exists() {
                let bytes = fs::read(&candidate).with_context(|| {
                    format!(
                        "failed to read private source artifact at {}",
                        candidate.display()
                    )
                })?;
                let actual = sha256_hex(&bytes)?;
                if actual != expected {
                    return Err(anyhow::anyhow!(
                        "private source sha256 mismatch: expected {expected}, got {actual}"
                    ));
                }

                return Ok(bytes);
            }
        }

        return Err(anyhow::anyhow!(
            "private source artifact for {expected} not found in staging dir"
        ));
    }

    Err(anyhow::anyhow!(
        "tarball_url is required for hosted tarball and ipfs source modes"
    ))
}

async fn run_git_clone(repo_url: &str, root: &Path) -> Result<()> {
    let output = Command::new("git")
        .arg("clone")
        .arg("--recursive")
        .arg(repo_url)
        .arg(root)
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .await
        .context("failed to run git clone")?;

    ensure_success(
        "git clone",
        output.status.success(),
        output.stdout,
        output.stderr,
    )?;
    Ok(())
}

async fn run_git_checkout(root: &Path, rev: &str) -> Result<()> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("checkout")
        .arg(rev)
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .await
        .context("failed to run git checkout")?;

    ensure_success(
        "git checkout",
        output.status.success(),
        output.stdout,
        output.stderr,
    )?;
    Ok(())
}

async fn run_docker_build(
    config: &Config,
    repository_root: &Path,
    build_root: &Path,
    image: &str,
    build_command: &str,
) -> Result<BuildExecution> {
    let relative_build_root = build_root
        .strip_prefix(repository_root)
        .context("build root is outside repository root")?;
    let container_workdir = if relative_build_root.as_os_str().is_empty() {
        "/workspace".to_owned()
    } else {
        format!(
            "/workspace/{}",
            relative_build_root.to_string_lossy().replace('\\', "/")
        )
    };

    let mut command = Command::new("docker");
    command
        .arg("run")
        .arg("--rm")
        // Basic sandbox hardening: drop privileges and cap resources so an
        // untrusted build context cannot exhaust the host or escalate.
        .arg("--cpus")
        .arg(&config.build_cpus)
        .arg("--memory")
        .arg(&config.build_memory)
        .arg("--pids-limit")
        .arg("512")
        .arg("--cap-drop")
        .arg("ALL")
        .arg("--security-opt")
        .arg("no-new-privileges");

    // Most Soroban builds need network access to fetch crates. Disabling the
    // network is opt-in for fully vendored/offline builds.
    if config.build_disable_network {
        command.arg("--network").arg("none");
    }

    command
        .arg("-v")
        .arg(format!("{}:/workspace", repository_root.display()))
        .arg("-w")
        .arg(container_workdir)
        // Always bypass an image ENTRYPOINT. The official stellar-cli image
        // uses ENTRYPOINT ["stellar"], while bldopt is a complete shell
        // command such as `stellar contract build --locked`.
        .arg("--entrypoint")
        .arg("sh")
        .arg(image)
        // A login shell can replace the image PATH and hide tools installed by
        // the image (the official Rust image then reports `cargo: not found`).
        .arg("-c")
        .arg(build_command)
        .stderr(Stdio::piped())
        .stdout(Stdio::piped());

    let timeout = Duration::from_secs(config.build_timeout_secs);
    let output = match tokio::time::timeout(timeout, command.output()).await {
        Ok(result) => result.context("failed to run docker build")?,
        Err(_) => {
            return Err(anyhow::anyhow!(
                "docker build timed out after {} seconds",
                config.build_timeout_secs
            ));
        }
    };

    ensure_success(
        "docker build",
        output.status.success(),
        output.stdout.clone(),
        output.stderr.clone(),
    )?;
    let mut combined = output.stdout;
    combined.extend_from_slice(&output.stderr);
    Ok(BuildExecution {
        output: combined,
        image_digest: extract_image_digest(image),
    })
}

fn effective_build_command(config: &Config, metadata: &Sep58Metadata) -> String {
    if let Some(command) = metadata
        .bldopt
        .as_ref()
        .filter(|value| !value.trim().is_empty())
    {
        return command.clone();
    }

    if !metadata.bldopts.is_empty() {
        return format!("stellar contract build {}", metadata.bldopts.join(" "));
    }

    config.default_build_command.clone()
}

fn extract_image_digest(image: &str) -> Option<String> {
    let digest = image.rsplit_once("@sha256:")?.1;
    if digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("sha256:{}", digest.to_ascii_lowercase()))
    } else {
        None
    }
}

async fn image_trust_level_for_request(
    config: &Config,
    store: &VerificationStore,
    image: &str,
    image_digest: Option<&str>,
) -> Result<ImageTrustLevel> {
    let stored = store.image_trust_level(image, image_digest).await?;
    if stored != ImageTrustLevel::Unknown {
        return Ok(stored);
    }

    if config.trusted_build_images.iter().any(|trusted| {
        trusted == image
            || image_digest.is_some_and(|digest| trusted == digest || trusted.ends_with(digest))
    }) {
        Ok(ImageTrustLevel::SdfTrusted)
    } else {
        Ok(ImageTrustLevel::Unknown)
    }
}

fn resolve_source_path(root: &Path, source_path: Option<&str>) -> Result<PathBuf> {
    let Some(source_path) = source_path else {
        return Ok(root.to_path_buf());
    };
    let relative = validate_safe_relative_path(source_path, "source_path")?;
    let candidate = root.join(relative);
    if !candidate.is_dir() {
        return Err(anyhow::anyhow!(
            "source_path directory does not exist: {source_path}"
        ));
    }
    if !candidate.join("Cargo.toml").is_file() {
        return Err(anyhow::anyhow!(
            "source_path does not contain Cargo.toml: {source_path}"
        ));
    }
    Ok(candidate)
}

async fn find_built_wasm(
    root: &Path,
    expected_relative_path: Option<&str>,
    target_wasm_hash: &str,
) -> Result<PathBuf> {
    if let Some(expected_relative_path) = expected_relative_path {
        return resolve_expected_wasm(root, expected_relative_path);
    }

    let mut candidates = Vec::new();
    recursive_find_wasm(root, &mut candidates)?;
    candidates.sort();

    match candidates.as_slice() {
        [] => Err(anyhow::anyhow!("no wasm artifact found")),
        [candidate] => Ok(candidate.clone()),
        _ => {
            for candidate in &candidates {
                if sha256_file_hex(candidate)? == target_wasm_hash {
                    return Ok(candidate.clone());
                }
            }

            let paths = candidates
                .iter()
                .take(10)
                .map(|path| {
                    path.strip_prefix(root)
                        .unwrap_or(path)
                        .display()
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(", ");
            Err(anyhow::anyhow!(
                "multiple wasm artifacts found but none matched the on-chain hash ({paths}); set sep58_metadata.wasm_output to inspect one specific artifact"
            ))
        }
    }
}

fn resolve_expected_wasm(root: &Path, expected_relative_path: &str) -> Result<PathBuf> {
    let relative = validate_safe_relative_path(expected_relative_path, "wasm_output")?;

    if relative
        .extension()
        .and_then(|extension| extension.to_str())
        != Some("wasm")
    {
        return Err(anyhow::anyhow!("wasm_output must point to a .wasm file"));
    }

    let candidate = root.join(relative);
    if !candidate.is_file() {
        return Err(anyhow::anyhow!(
            "expected wasm artifact was not created at {}",
            relative.display()
        ));
    }

    Ok(candidate)
}

fn validate_safe_relative_path<'a>(value: &'a str, field: &str) -> Result<&'a Path> {
    let relative = Path::new(value);
    if value.trim().is_empty()
        || relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(anyhow::anyhow!(
            "{field} must be a safe path relative to the source root"
        ));
    }
    Ok(relative)
}

fn recursive_find_wasm(root: &Path, candidates: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root).context("failed to read build output directory")? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let directory_name = entry.file_name();
            if !matches!(
                directory_name.to_str(),
                Some(".git" | "deps" | "incremental" | "build")
            ) {
                recursive_find_wasm(&path, candidates)?;
            }
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("wasm") {
            candidates.push(path);
        }
    }

    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

fn sha256_file_hex(path: &Path) -> Result<String> {
    let bytes = fs::read(path)
        .with_context(|| format!("failed to read wasm artifact {}", path.display()))?;
    sha256_hex(&bytes)
}

fn summarize_docker_output(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output);
    truncate_text(&text.lines().take(40).collect::<Vec<_>>().join("\n"), 4_000)
}

fn truncate_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }

    let mut truncated = value.chars().take(max_chars).collect::<String>();
    truncated.push_str("\n... output truncated");
    truncated
}

fn ensure_success(command: &str, success: bool, stdout: Vec<u8>, stderr: Vec<u8>) -> Result<()> {
    if success {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    Err(anyhow::anyhow!(
        "{command} failed; stdout={stdout:?}; stderr={stderr:?}"
    ))
}

fn normalize_git_repo_url(input: &str) -> Result<String> {
    if input.starts_with("http://") || input.starts_with("https://") || input.starts_with("git@") {
        return Ok(input.to_owned());
    }

    if let Some(rest) = input.strip_prefix("github:") {
        return Ok(format!("https://github.com/{rest}"));
    }

    if let Some(rest) = input.strip_prefix("github.com:") {
        return Ok(format!("https://github.com/{rest}"));
    }

    Ok(input.to_owned())
}

async fn verify_github_attestation(
    client: &Client,
    request: &VerificationRequest,
    wasm_hash: &str,
) -> Result<stellar_rfs_domain::AttestationResult> {
    let Some(source_repo) = request.sep58_metadata.source_repo.as_deref() else {
        return Ok(stellar_rfs_domain::AttestationResult {
            status: AttestationStatus::Unavailable,
            source_repo: None,
            source_rev: None,
            builder_id: None,
            checked_at: Some(Utc::now()),
            error_summary: Some("missing source_repo".to_owned()),
        });
    };

    let Some(repo) = github_repository_name(source_repo) else {
        return Ok(stellar_rfs_domain::AttestationResult {
            status: AttestationStatus::NotChecked,
            source_repo: Some(source_repo.to_owned()),
            source_rev: request.sep58_metadata.source_rev.clone(),
            builder_id: None,
            checked_at: Some(Utc::now()),
            error_summary: Some(
                "GitHub attestation was not checked because source_repo is not a GitHub repository"
                    .to_owned(),
            ),
        });
    };

    let attestation_url =
        format!("https://api.github.com/repos/{repo}/attestations/sha256:{wasm_hash}");

    let response = client.get(attestation_url).send().await?;
    if !response.status().is_success() {
        return Ok(stellar_rfs_domain::AttestationResult {
            status: AttestationStatus::Unavailable,
            source_repo: Some(source_repo.to_owned()),
            source_rev: request.sep58_metadata.source_rev.clone(),
            builder_id: None,
            checked_at: Some(Utc::now()),
            error_summary: Some(format!(
                "github attestations request failed with status {}",
                response.status()
            )),
        });
    }

    let payload: serde_json::Value = response.json().await?;
    let encoded_payload = payload
        .pointer("/attestations/0/bundle/dsseEnvelope/payload")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("attestation payload not found"))?;

    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded_payload)
        .context("failed to decode attestation payload")?;
    let statement: serde_json::Value =
        serde_json::from_slice(&decoded).context("failed to parse attestation statement")?;

    let subject_hash = statement
        .pointer("/subject/0/digest/sha256")
        .and_then(|value| value.as_str())
        .map(ToOwned::to_owned);
    let builder_id = statement
        .pointer("/predicate/runDetails/builder/id")
        .and_then(|value| value.as_str())
        .map(ToOwned::to_owned);

    let status = match subject_hash.as_deref() {
        Some(hash) if hash == wasm_hash => AttestationStatus::Valid,
        Some(_) => AttestationStatus::Invalid,
        None => AttestationStatus::Invalid,
    };

    Ok(stellar_rfs_domain::AttestationResult {
        status,
        source_repo: Some(source_repo.to_owned()),
        source_rev: request.sep58_metadata.source_rev.clone(),
        builder_id,
        checked_at: Some(Utc::now()),
        error_summary: None,
    })
}

fn github_repository_name(source_repo: &str) -> Option<String> {
    let repo = source_repo
        .strip_prefix("github:")
        .or_else(|| source_repo.strip_prefix("github.com:"))
        .or_else(|| source_repo.strip_prefix("https://github.com/"))
        .or_else(|| source_repo.strip_prefix("http://github.com/"))
        .or_else(|| source_repo.strip_prefix("git@github.com:"))?
        .trim_matches('/')
        .trim_end_matches(".git");

    let mut parts = repo.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if owner.is_empty() || name.is_empty() || parts.next().is_some() {
        return None;
    }

    Some(format!("{owner}/{name}"))
}

struct Workspace {
    _tempdir: TempDir,
    root: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    const TEST_IMAGE: &str = "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    struct FakeBuildRunner {
        output_wasm: Result<Vec<u8>, &'static str>,
    }

    #[async_trait]
    impl BuildRunner for FakeBuildRunner {
        async fn run(
            &self,
            _config: &Config,
            repository_root: &Path,
            _build_root: &Path,
            image: &str,
            _build_command: &str,
        ) -> Result<BuildExecution> {
            let output = self
                .output_wasm
                .as_ref()
                .map_err(|message| anyhow::anyhow!(*message))?;
            let artifact = repository_root.join("target/wasm32v1-none/release/contract.wasm");
            fs::create_dir_all(artifact.parent().expect("parent")).expect("create artifact dir");
            fs::write(artifact, output).expect("write fake wasm");
            Ok(BuildExecution {
                output: b"fake build ok".to_vec(),
                image_digest: extract_image_digest(image),
            })
        }
    }

    #[tokio::test]
    async fn integration_marks_verified_when_rebuilt_hash_matches() {
        let wasm = minimal_wasm();
        let request = test_request(&sha256_hex(&wasm).expect("hash"));
        let store = VerificationStore::in_memory();
        store
            .create_request(request.clone())
            .await
            .expect("create request");

        process_request_safely_with_runner(
            &test_config(),
            &store,
            &Client::new(),
            request.clone(),
            &FakeBuildRunner {
                output_wasm: Ok(wasm),
            },
        )
        .await
        .expect("verified request should process");

        let stored = store
            .get_request(request.id)
            .await
            .expect("read request")
            .expect("stored request");
        let build = store
            .latest_build_run(request.id)
            .await
            .expect("read build")
            .expect("build run");

        assert_eq!(stored.status, VerificationStatus::Verified);
        assert_eq!(build["status"], serde_json::json!("verified"));
        assert_eq!(
            build["build_image_digest"],
            serde_json::json!(
                "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            )
        );
    }

    #[tokio::test]
    async fn integration_marks_mismatch_when_rebuilt_hash_differs() {
        let target_wasm = minimal_wasm();
        let rebuilt_wasm = wasm_with_extra_custom_section(b"not-the-target");
        let request = test_request(&sha256_hex(&target_wasm).expect("hash"));
        let store = VerificationStore::in_memory();
        store
            .create_request(request.clone())
            .await
            .expect("create request");

        process_request_safely_with_runner(
            &test_config(),
            &store,
            &Client::new(),
            request.clone(),
            &FakeBuildRunner {
                output_wasm: Ok(rebuilt_wasm),
            },
        )
        .await
        .expect("mismatch request should process");

        let stored = store
            .get_request(request.id)
            .await
            .expect("read request")
            .expect("stored request");

        assert_eq!(stored.status, VerificationStatus::Mismatch);
        assert_eq!(
            stored.error_summary.as_deref(),
            Some("rebuilt wasm hash did not match deployed wasm hash")
        );
    }

    #[tokio::test]
    async fn integration_marks_failed_when_build_runner_fails() {
        let request = test_request(&sha256_hex(&minimal_wasm()).expect("hash"));
        let store = VerificationStore::in_memory();
        store
            .create_request(request.clone())
            .await
            .expect("create request");

        let result = process_request_safely_with_runner(
            &test_config(),
            &store,
            &Client::new(),
            request.clone(),
            &FakeBuildRunner {
                output_wasm: Err("fake build failed"),
            },
        )
        .await;

        assert!(result.is_err());
        let stored = store
            .get_request(request.id)
            .await
            .expect("read request")
            .expect("stored request");

        assert_eq!(stored.status, VerificationStatus::Failed);
        assert!(stored
            .error_summary
            .as_deref()
            .is_some_and(|summary| summary.contains("fake build failed")));
    }

    #[tokio::test]
    async fn downloads_hosted_tarball_and_validates_source_sha256() {
        let tarball = source_tarball();
        let source_sha256 = sha256_hex(&tarball).expect("hash");
        let server = TestHttpServer::start("/source.tar.gz", tarball.clone()).await;
        let request = VerificationRequest {
            source_mode: SourceMode::HostedTarball,
            sep58_metadata: Sep58Metadata {
                source_uri: Some(server.url("/source.tar.gz")),
                source_sha256: Some(source_sha256),
                ..base_metadata()
            },
            ..test_request(&sha256_hex(&minimal_wasm()).expect("hash"))
        };

        let bytes = download_tarball(&test_config(), &Client::new(), &request)
            .await
            .expect("download tarball");

        assert_eq!(bytes, tarball);
    }

    #[tokio::test]
    async fn downloads_ipfs_tarball_through_configured_gateway() {
        let tarball = source_tarball();
        let source_sha256 = sha256_hex(&tarball).expect("hash");
        let server = TestHttpServer::start("/ipfs/bafyfixture", tarball.clone()).await;
        let mut config = test_config();
        config.ipfs_gateway_url = server.url("/ipfs/");
        let request = VerificationRequest {
            source_mode: SourceMode::Ipfs,
            sep58_metadata: Sep58Metadata {
                source_uri: Some("ipfs://bafyfixture".to_owned()),
                source_sha256: Some(source_sha256),
                ..base_metadata()
            },
            ..test_request(&sha256_hex(&minimal_wasm()).expect("hash"))
        };

        let bytes = download_tarball(&config, &Client::new(), &request)
            .await
            .expect("download ipfs tarball");

        assert_eq!(bytes, tarball);
    }

    #[tokio::test]
    async fn rejects_tarball_with_wrong_sha256() {
        let tarball = source_tarball();
        let server = TestHttpServer::start("/source.tar.gz", tarball).await;
        let request = VerificationRequest {
            source_mode: SourceMode::HostedTarball,
            sep58_metadata: Sep58Metadata {
                source_uri: Some(server.url("/source.tar.gz")),
                source_sha256: Some("0".repeat(64)),
                ..base_metadata()
            },
            ..test_request(&sha256_hex(&minimal_wasm()).expect("hash"))
        };

        let error = download_tarball(&test_config(), &Client::new(), &request)
            .await
            .expect_err("hash mismatch should fail");

        assert!(error.to_string().contains("sha256 mismatch"));
    }

    #[tokio::test]
    async fn trusted_image_allowlist_can_require_sdf_trusted_image() {
        let mut config = test_config();
        config.require_trusted_build_image = true;
        config.trusted_build_images = vec![TEST_IMAGE.to_owned()];
        let trust = image_trust_level_for_request(
            &config,
            &VerificationStore::in_memory(),
            TEST_IMAGE,
            extract_image_digest(TEST_IMAGE).as_deref(),
        )
        .await
        .expect("trust lookup");

        assert_eq!(trust, ImageTrustLevel::SdfTrusted);
    }

    #[tokio::test]
    async fn resolves_explicit_wasm_output() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let output = tempdir.path().join("target/release/contract.wasm");
        fs::create_dir_all(output.parent().expect("parent")).expect("create output dir");
        fs::write(&output, b"wasm").expect("write wasm");

        let resolved = find_built_wasm(
            tempdir.path(),
            Some("target/release/contract.wasm"),
            "unused",
        )
        .await
        .expect("resolve artifact");

        assert_eq!(resolved, output);
    }

    #[tokio::test]
    async fn rejects_ambiguous_wasm_outputs() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        fs::write(tempdir.path().join("a.wasm"), b"a").expect("write first wasm");
        fs::write(tempdir.path().join("b.wasm"), b"b").expect("write second wasm");

        let error = find_built_wasm(tempdir.path(), None, &sha256_hex(b"missing").expect("hash"))
            .await
            .expect_err("multiple artifacts must be rejected");

        assert!(error.to_string().contains("multiple wasm artifacts"));
    }

    #[tokio::test]
    async fn ignores_cargo_intermediate_wasm_outputs() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let release_dir = tempdir.path().join("target/wasm32v1-none/release");
        let deps_dir = release_dir.join("deps");
        fs::create_dir_all(&deps_dir).expect("create output dirs");
        let expected = release_dir.join("contract.wasm");
        fs::write(&expected, b"optimized").expect("write final wasm");
        fs::write(deps_dir.join("contract.wasm"), b"intermediate")
            .expect("write intermediate wasm");

        let resolved = find_built_wasm(
            tempdir.path(),
            None,
            &sha256_hex(b"optimized").expect("hash"),
        )
        .await
        .expect("resolve final artifact");

        assert_eq!(resolved, expected);
    }

    #[tokio::test]
    async fn rejects_wasm_output_path_traversal() {
        let tempdir = tempfile::tempdir().expect("tempdir");

        let error = find_built_wasm(tempdir.path(), Some("../outside.wasm"), "unused")
            .await
            .expect_err("path traversal must be rejected");

        assert!(error.to_string().contains("safe path"));
    }

    #[tokio::test]
    async fn selects_matching_wasm_from_multi_contract_build() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let first = tempdir.path().join("first.wasm");
        let expected = tempdir.path().join("expected.wasm");
        fs::write(&first, b"first").expect("write first wasm");
        fs::write(&expected, b"deployed").expect("write expected wasm");

        let target_hash = sha256_hex(b"deployed").expect("hash");
        let resolved = find_built_wasm(tempdir.path(), None, &target_hash)
            .await
            .expect("select matching artifact");

        assert_eq!(resolved, expected);
    }

    #[test]
    fn resolves_valid_source_subdirectory() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let contract_dir = tempdir.path().join("contracts/hello");
        fs::create_dir_all(&contract_dir).expect("create contract dir");
        fs::write(contract_dir.join("Cargo.toml"), "[package]\nname='hello'\n")
            .expect("write manifest");

        let resolved = resolve_source_path(tempdir.path(), Some("contracts/hello"))
            .expect("resolve source path");

        assert_eq!(resolved, contract_dir);
    }

    #[test]
    fn rejects_source_path_traversal() {
        let tempdir = tempfile::tempdir().expect("tempdir");

        let error = resolve_source_path(tempdir.path(), Some("../outside"))
            .expect_err("path traversal must be rejected");

        assert!(error.to_string().contains("safe path"));
    }

    #[test]
    fn recognizes_only_github_repository_urls() {
        assert_eq!(
            github_repository_name("https://github.com/stellar/rs-soroban-sdk.git"),
            Some("stellar/rs-soroban-sdk".to_owned())
        );
        assert_eq!(
            github_repository_name("git@github.com:stellar/stellar-cli.git"),
            Some("stellar/stellar-cli".to_owned())
        );
        assert_eq!(github_repository_name(r"D:\local\repo"), None);
    }

    struct TestHttpServer {
        base_url: String,
    }

    impl TestHttpServer {
        async fn start(path: &'static str, body: Vec<u8>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind server");
            let addr = listener.local_addr().expect("server addr");
            let response_body = axum::body::Bytes::from(body);
            let app = axum::Router::new().route(
                path,
                axum::routing::get(move || {
                    let response_body = response_body.clone();
                    async move { response_body }
                }),
            );
            tokio::spawn(async move {
                axum::serve(listener, app).await.expect("serve test server");
            });

            Self {
                base_url: format!("http://{addr}"),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("{}{}", self.base_url, path)
        }
    }

    fn test_request(wasm_hash: &str) -> VerificationRequest {
        VerificationRequest {
            id: Uuid::new_v4(),
            network: stellar_rfs_domain::Network::Testnet,
            contract_id: None,
            wasm_hash: Some(wasm_hash.to_owned()),
            source_mode: SourceMode::ContentAddressedPrivate,
            sep58_metadata: base_metadata(),
            status: VerificationStatus::Queued,
            error_summary: None,
            created_at: Utc::now(),
        }
    }

    fn base_metadata() -> Sep58Metadata {
        let tarball = source_tarball();
        let source_sha256 = sha256_hex(&tarball).expect("hash");
        Sep58Metadata {
            bldimg: Some(TEST_IMAGE.to_owned()),
            bldopt: Some("stellar contract build --locked".to_owned()),
            source_sha256: Some(source_sha256.clone()),
            tarball_sha256: Some(source_sha256),
            ..Sep58Metadata::default()
        }
    }

    fn test_config() -> Config {
        let private_source = tempfile::tempdir().expect("private source dir");
        let tarball = source_tarball();
        let source_sha256 = sha256_hex(&tarball).expect("hash");
        fs::write(
            private_source
                .path()
                .join(format!("{source_sha256}.tar.gz")),
            tarball,
        )
        .expect("write private source");
        let private_source_dir = private_source.keep().display().to_string();

        Config {
            bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
            database_url: None,
            redis_url: None,
            object_store_bucket: None,
            public_base_url: None,
            local_verifier_id: "test-verifier".to_owned(),
            require_trusted_build_image: false,
            require_digest_pinned_build_image: true,
            trusted_build_images: Vec::new(),
            default_build_image: TEST_IMAGE.to_owned(),
            default_build_command: "stellar contract build --locked".to_owned(),
            build_timeout_secs: 30,
            build_cpus: "1".to_owned(),
            build_memory: "512m".to_owned(),
            build_disable_network: true,
            soroban_rpc_url_testnet: "http://127.0.0.1:0".to_owned(),
            soroban_rpc_url_mainnet: None,
            private_source_dir: Some(private_source_dir),
            source_artifact_dir: ".local-test/source-artifacts".to_owned(),
            max_source_upload_bytes: 50 * 1024 * 1024,
            max_tarball_entries: 20_000,
            max_tarball_unpacked_bytes: 250 * 1024 * 1024,
            ipfs_gateway_url: "https://ipfs.io/ipfs/".to_owned(),
            allow_unsigned_verifier_results: true,
            write_api_key: None,
            write_rate_limit_per_minute: 120,
        }
    }

    fn source_tarball() -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut builder = tar::Builder::new(&mut gz);
            let mut header = tar::Header::new_gnu();
            let contents = b"[package]\nname='fixture'\nversion='0.1.0'\n";
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "source/Cargo.toml", &contents[..])
                .expect("append manifest");
            builder.finish().expect("finish tar");
        }
        gz.finish().expect("finish gzip")
    }

    fn minimal_wasm() -> Vec<u8> {
        b"\0asm\x01\0\0\0".to_vec()
    }

    fn wasm_with_extra_custom_section(payload: &[u8]) -> Vec<u8> {
        let mut wasm = minimal_wasm();
        wasm.push(0);
        let mut section = Vec::new();
        encode_u32("fixture".len() as u32, &mut section);
        section.extend_from_slice(b"fixture");
        section.extend_from_slice(payload);
        encode_u32(section.len() as u32, &mut wasm);
        wasm.extend_from_slice(&section);
        wasm
    }

    fn encode_u32(mut value: u32, output: &mut Vec<u8>) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            output.push(byte);
            if value == 0 {
                break;
            }
        }
    }
}
