use axum::{
    extract::{Multipart, Path, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;
use url::Url;
use uuid::Uuid;

use stellar_rfs_domain::{
    ImageTrustLevel, Network, Sep58Metadata, SourceMode, VerificationRequest, VerificationStatus,
    VerifierDescriptor, VerifierResultSubmission,
};

use crate::{
    error::ApiError,
    sep58::{merge_wasm_and_submission_metadata, parse_wasm_sep58_metadata},
    soroban_rpc,
    source_artifacts::store_source_artifact,
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/verifications", post(create_verification))
        .route("/verifications/auto", post(create_auto_verification))
        .route("/verifications/github", post(create_github_verification))
        .route("/verifications/{id}", get(get_verification))
        .route("/source-artifacts", post(upload_source_artifact))
        .route(
            "/contracts/{network}/{contract_id}",
            get(get_contract_summary),
        )
        .route("/wasm/{network}/{wasm_hash}", get(get_wasm_summary))
        .route("/verifiers", get(list_verifiers).post(register_verifier))
        .route("/verifier-results", post(submit_verifier_result))
        .route("/image-trust-records", post(upsert_image_trust_record))
}

#[derive(Debug, Deserialize)]
pub struct CreateVerificationRequest {
    pub network: Network,
    pub contract_id: Option<String>,
    pub wasm_hash: Option<String>,
    pub source_mode: SourceMode,
    #[serde(default)]
    pub sep58_metadata: Sep58Metadata,
}

#[derive(Debug, Serialize)]
pub struct CreateVerificationResponse {
    pub verification_id: Uuid,
    pub status: VerificationStatus,
    pub polling_url: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateAutoVerificationRequest {
    pub network: Network,
    pub contract_id: String,
    #[serde(default)]
    pub sep58_metadata: Sep58Metadata,
}

#[derive(Debug, Serialize)]
pub struct CreateAutoVerificationResponse {
    pub verification_id: Uuid,
    pub status: VerificationStatus,
    pub polling_url: String,
    pub network: Network,
    pub contract_id: String,
    pub wasm_hash: String,
    pub source_mode: SourceMode,
    pub sep58_metadata: Sep58Metadata,
}

#[derive(Debug, Serialize)]
pub struct SourceArtifactUploadResponse {
    pub source_sha256: String,
    pub source_uri: String,
    pub size_bytes: u64,
}

async fn create_verification(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<CreateVerificationRequest>,
) -> Result<Json<CreateVerificationResponse>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    if input.contract_id.is_none() && input.wasm_hash.is_none() {
        return Err(ApiError::InvalidRequest(
            "contract_id or wasm_hash is required".to_owned(),
        ));
    }

    if let Some(wasm_hash) = input.wasm_hash.as_deref() {
        input.wasm_hash = Some(normalize_sha256_hex(wasm_hash)?);
    }
    normalize_optional_sha256(&mut input.sep58_metadata.source_sha256, "source_sha256")?;
    normalize_optional_sha256(&mut input.sep58_metadata.tarball_sha256, "tarball_sha256")?;
    apply_default_build_metadata(&state, &mut input.sep58_metadata);

    input
        .sep58_metadata
        .validate_for_source_mode(input.source_mode)
        .map_err(ApiError::InvalidRequest)?;

    let initial_status = if input.source_mode == SourceMode::ContentAddressedPrivate
        && input.sep58_metadata.source_archive_uri().is_none()
    {
        VerificationStatus::PrivateSourcePendingAuditor
    } else {
        VerificationStatus::Queued
    };
    enqueue_verification_with_status(&state, input, initial_status).await
}

async fn enqueue_verification(
    state: &AppState,
    input: CreateVerificationRequest,
) -> Result<Json<CreateVerificationResponse>, ApiError> {
    enqueue_verification_with_status(state, input, VerificationStatus::Queued).await
}

async fn enqueue_verification_with_status(
    state: &AppState,
    input: CreateVerificationRequest,
    initial_status: VerificationStatus,
) -> Result<Json<CreateVerificationResponse>, ApiError> {
    let id = Uuid::new_v4();
    let request = VerificationRequest {
        id,
        network: input.network,
        contract_id: input.contract_id,
        wasm_hash: input.wasm_hash,
        source_mode: input.source_mode,
        sep58_metadata: input.sep58_metadata,
        status: initial_status,
        error_summary: None,
        created_at: Utc::now(),
    };

    state
        .store
        .create_request(request)
        .await
        .map_err(|_| ApiError::Internal)?;

    Ok(Json(CreateVerificationResponse {
        verification_id: id,
        status: initial_status,
        polling_url: format!("/v1/verifications/{id}"),
    }))
}

async fn create_auto_verification(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<CreateAutoVerificationRequest>,
) -> Result<Json<CreateAutoVerificationResponse>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    let contract_id = normalize_contract_id(&input.contract_id)?;
    normalize_optional_sha256(&mut input.sep58_metadata.source_sha256, "source_sha256")?;
    normalize_optional_sha256(&mut input.sep58_metadata.tarball_sha256, "tarball_sha256")?;

    let client = Client::builder()
        .user_agent("stellar-rfs/0.1")
        .build()
        .map_err(|_| ApiError::Internal)?;
    let resolved =
        soroban_rpc::resolve_contract_wasm(&state.config, &client, input.network, &contract_id)
            .await
            .map_err(|error| {
                ApiError::InvalidRequest(format!("could not read on-chain Wasm: {error}"))
            })?
            .ok_or_else(|| {
                ApiError::InvalidRequest(
                    "Soroban RPC is not configured for this network; submit source manually"
                        .to_owned(),
                )
            })?;

    let wasm_metadata = parse_wasm_sep58_metadata(&resolved.wasm_bytes).map_err(|error| {
        ApiError::InvalidRequest(format!(
            "could not parse SEP-58 metadata from on-chain Wasm: {error}"
        ))
    })?;
    if !wasm_metadata.has_values() {
        return Err(ApiError::InvalidRequest(
            "SEP-58 metadata missing; submit source manually".to_owned(),
        ));
    }

    let merged = merge_wasm_and_submission_metadata(wasm_metadata, input.sep58_metadata)
        .map_err(|error| ApiError::InvalidRequest(format!("SEP-58 metadata conflict: {error}")))?
        .metadata;
    let source_mode = merged.infer_source_mode();
    let initial_status = if source_mode == SourceMode::ContentAddressedPrivate {
        if merged.source_archive_sha256().is_none() {
            return Err(ApiError::InvalidRequest(
                "SEP-58 metadata incomplete: source_sha256 is required when source URI is private or omitted"
                    .to_owned(),
            ));
        }
        VerificationStatus::PrivateSourcePendingAuditor
    } else {
        VerificationStatus::Queued
    };
    if initial_status != VerificationStatus::PrivateSourcePendingAuditor {
        merged
            .validate_for_source_mode(source_mode)
            .map_err(|error| {
                ApiError::InvalidRequest(format!("SEP-58 metadata incomplete: {error}"))
            })?;
    }

    let queued = enqueue_verification_with_status(
        &state,
        CreateVerificationRequest {
            network: input.network,
            contract_id: Some(contract_id.clone()),
            wasm_hash: Some(resolved.wasm_hash.clone()),
            source_mode,
            sep58_metadata: merged.clone(),
        },
        initial_status,
    )
    .await?
    .0;

    Ok(Json(CreateAutoVerificationResponse {
        verification_id: queued.verification_id,
        status: queued.status,
        polling_url: queued.polling_url,
        network: input.network,
        contract_id,
        wasm_hash: resolved.wasm_hash,
        source_mode,
        sep58_metadata: merged,
    }))
}

async fn upload_source_artifact(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<SourceArtifactUploadResponse>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| ApiError::InvalidRequest(format!("invalid multipart body: {error}")))?
    {
        if field.name() != Some("file") {
            continue;
        }

        let bytes = field.bytes().await.map_err(|error| {
            ApiError::InvalidRequest(format!("failed to read uploaded tarball: {error}"))
        })?;
        if bytes.is_empty() {
            return Err(ApiError::InvalidRequest(
                "uploaded tarball must not be empty".to_owned(),
            ));
        }
        if bytes.len() > state.config.max_source_upload_bytes {
            return Err(ApiError::InvalidRequest(format!(
                "uploaded tarball exceeds {} bytes",
                state.config.max_source_upload_bytes
            )));
        }

        let (source_sha256, source_uri, size_bytes) =
            store_source_artifact(&state.config, bytes.as_ref())
                .map_err(|error| ApiError::InvalidRequest(error.to_string()))?;

        return Ok(Json(SourceArtifactUploadResponse {
            source_sha256,
            source_uri,
            size_bytes,
        }));
    }

    Err(ApiError::InvalidRequest(
        "multipart field 'file' is required".to_owned(),
    ))
}

async fn enforce_write_protection(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    if let Some(expected_key) = state.config.write_api_key.as_deref() {
        let provided_key = headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok());
        if provided_key != Some(expected_key) {
            return Err(ApiError::Unauthorized(
                "missing or invalid x-api-key for write endpoint".to_owned(),
            ));
        }
    }

    let mut limiter = state.write_rate_limiter.lock().await;
    if !limiter.try_acquire(state.config.write_rate_limit_per_minute) {
        return Err(ApiError::TooManyRequests(format!(
            "write endpoint rate limit exceeded: {} requests per minute",
            state.config.write_rate_limit_per_minute
        )));
    }

    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct CreateGithubVerificationRequest {
    pub contract_id: String,
    pub source_repo: String,
    pub network: Option<Network>,
    /// Optional advanced field. When omitted, GitHub's current default-branch
    /// HEAD is resolved and locked to its full commit SHA before queueing.
    pub source_rev: Option<String>,
    /// Optional advanced field for monorepos.
    pub source_path: Option<String>,
    /// Optional advanced field for repositories that build multiple contracts.
    pub wasm_output: Option<String>,
    /// Optional advanced overrides. The demo UI can leave these unset.
    pub build_image: Option<String>,
    pub build_command: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CreateGithubVerificationResponse {
    pub verification_id: Uuid,
    pub status: VerificationStatus,
    pub polling_url: String,
    pub network: Network,
    pub contract_id: String,
    pub source_repo: String,
    pub resolved_source_rev: String,
    pub build_image: String,
    pub build_command: String,
}

/// Simple MVP endpoint for the web UI. The normal path only needs a Testnet
/// contract ID and a public GitHub repository URL.
async fn create_github_verification(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateGithubVerificationRequest>,
) -> Result<Json<CreateGithubVerificationResponse>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    let contract_id = normalize_contract_id(&input.contract_id)?;
    let source_repo = normalize_github_repo_url(&input.source_repo)?;
    let source_rev = match input.source_rev.as_deref() {
        Some(value) => normalize_commit_sha(value)?,
        None => resolve_remote_head(&source_repo).await?,
    };
    let network = input.network.unwrap_or(Network::Testnet);
    let build_image = input
        .build_image
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| state.config.default_build_image.clone());
    let build_command = input
        .build_command
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| state.config.default_build_command.clone());

    let queued = enqueue_verification(
        &state,
        CreateVerificationRequest {
            network,
            contract_id: Some(contract_id.clone()),
            wasm_hash: None,
            source_mode: SourceMode::PublicGit,
            sep58_metadata: Sep58Metadata {
                bldimg: Some(build_image.clone()),
                bldopt: Some(build_command.clone()),
                wasm_output: input.wasm_output,
                source_repo: Some(source_repo.clone()),
                source_rev: Some(source_rev.clone()),
                source_path: input.source_path,
                ..Sep58Metadata::default()
            },
        },
    )
    .await?
    .0;

    Ok(Json(CreateGithubVerificationResponse {
        verification_id: queued.verification_id,
        status: queued.status,
        polling_url: queued.polling_url,
        network,
        contract_id,
        source_repo,
        resolved_source_rev: source_rev,
        build_image,
        build_command,
    }))
}

fn normalize_contract_id(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    stellar_strkey::Contract::from_string(value).map_err(|_| {
        ApiError::InvalidRequest(
            "contract_id must be a valid Stellar contract ID beginning with C".to_owned(),
        )
    })?;
    Ok(value.to_owned())
}

fn normalize_github_repo_url(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    let expanded = value
        .strip_prefix("github:")
        .or_else(|| value.strip_prefix("github.com:"))
        .map(|repo| format!("https://github.com/{repo}"))
        .unwrap_or_else(|| value.to_owned());

    let parsed = Url::parse(&expanded).map_err(|_| {
        ApiError::InvalidRequest("source_repo must be a public GitHub repository URL".to_owned())
    })?;
    if parsed.scheme() != "https" || parsed.host_str() != Some("github.com") {
        return Err(ApiError::InvalidRequest(
            "source_repo must use https://github.com/<owner>/<repo>".to_owned(),
        ));
    }

    let parts = parsed
        .path_segments()
        .map(|segments| {
            segments
                .filter(|segment| !segment.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if parts.len() != 2 {
        return Err(ApiError::InvalidRequest(
            "source_repo must point to the repository root, not a branch or subdirectory URL"
                .to_owned(),
        ));
    }

    let owner = parts[0];
    let repo = parts[1].trim_end_matches(".git");
    if owner.is_empty() || repo.is_empty() {
        return Err(ApiError::InvalidRequest(
            "source_repo must include both GitHub owner and repository name".to_owned(),
        ));
    }

    Ok(format!("https://github.com/{owner}/{repo}.git"))
}

fn normalize_commit_sha(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.len() != 40 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ApiError::InvalidRequest(
            "source_rev must be a full 40-character Git commit SHA".to_owned(),
        ));
    }
    Ok(value.to_ascii_lowercase())
}

async fn resolve_remote_head(source_repo: &str) -> Result<String, ApiError> {
    let output = Command::new("git")
        .arg("ls-remote")
        .arg("--exit-code")
        .arg(source_repo)
        .arg("HEAD")
        .output()
        .await
        .map_err(|_| ApiError::Internal)?;

    if !output.status.success() {
        return Err(ApiError::InvalidRequest(
            "could not read the GitHub repository; verify that it exists and is public".to_owned(),
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let sha = stdout
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            let sha = fields.next()?;
            let reference = fields.next()?;
            (reference == "HEAD").then_some(sha)
        })
        .ok_or_else(|| {
            ApiError::InvalidRequest("GitHub repository did not return a HEAD commit".to_owned())
        })?;

    normalize_commit_sha(sha)
}

async fn get_verification(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let request = state
        .store
        .get_request(id)
        .await
        .map_err(|_| ApiError::Internal)?
        .ok_or(ApiError::NotFound)?;

    let latest_build_run = state
        .store
        .latest_build_run(id)
        .await
        .map_err(|_| ApiError::Internal)?;
    let latest_attestation = match request.wasm_hash.as_deref() {
        Some(wasm_hash) => state
            .store
            .latest_attestation_result(request.network, wasm_hash)
            .await
            .map_err(|_| ApiError::Internal)?,
        None => None,
    };
    let verifier_results = match request.wasm_hash.as_deref() {
        Some(wasm_hash) => state
            .store
            .verifier_results_for_wasm(request.network, wasm_hash)
            .await
            .map_err(|_| ApiError::Internal)?,
        None => Vec::new(),
    };
    let image_trust_level = image_trust_level_from_build_run(&state, latest_build_run.as_ref())
        .await
        .map_err(|_| ApiError::Internal)?;
    let source_artifact = source_artifact_from_metadata(&request.sep58_metadata);

    let mut response = serde_json::to_value(&request).map_err(|_| ApiError::Internal)?;
    let response_object = response.as_object_mut().ok_or(ApiError::Internal)?;
    response_object.insert("wasm_hash".to_owned(), json!(request.wasm_hash));
    response_object.insert("source_mode".to_owned(), json!(request.source_mode));
    response_object.insert("source_artifact".to_owned(), source_artifact);
    response_object.insert("build_metadata".to_owned(), json!(latest_build_run));
    response_object.insert("latest_build_run".to_owned(), json!(latest_build_run));
    response_object.insert("image_trust_level".to_owned(), json!(image_trust_level));
    response_object.insert("attestation".to_owned(), json!(latest_attestation));
    response_object.insert("verifier_results".to_owned(), json!(verifier_results));
    response_object.insert("updated_at".to_owned(), json!(request.created_at));

    Ok(Json(response))
}

async fn image_trust_level_from_build_run(
    state: &AppState,
    build_run: Option<&Value>,
) -> anyhow::Result<ImageTrustLevel> {
    let Some(build_run) = build_run else {
        return Ok(ImageTrustLevel::Unknown);
    };
    let Some(image) = build_run.get("build_image").and_then(Value::as_str) else {
        return Ok(ImageTrustLevel::Unknown);
    };
    let digest = build_run.get("build_image_digest").and_then(Value::as_str);
    state.store.image_trust_level(image, digest).await
}

fn source_artifact_from_metadata(metadata: &Sep58Metadata) -> Value {
    if let Some(source_repo) = metadata.source_repo.as_deref() {
        return json!({
            "uri": source_repo,
            "sha256": null,
            "rev": metadata.source_rev.as_deref(),
        });
    }

    json!({
        "uri": metadata.source_archive_uri(),
        "sha256": metadata.source_archive_sha256(),
    })
}

fn apply_default_build_metadata(state: &AppState, metadata: &mut Sep58Metadata) {
    if option_is_blank(metadata.bldimg.as_deref()) {
        metadata.bldimg = Some(state.config.default_build_image.clone());
    }
    if option_is_blank(metadata.bldopt.as_deref()) && metadata.bldopts.is_empty() {
        metadata.bldopt = Some(state.config.default_build_command.clone());
    }
}

fn option_is_blank(value: Option<&str>) -> bool {
    match value {
        Some(value) => value.trim().is_empty(),
        None => true,
    }
}

fn normalize_sha256_hex(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ApiError::InvalidRequest(
            "wasm_hash must be exactly 64 hexadecimal characters".to_owned(),
        ));
    }

    Ok(value.to_ascii_lowercase())
}

fn normalize_optional_sha256(value: &mut Option<String>, field: &str) -> Result<(), ApiError> {
    if let Some(hash) = value.as_deref() {
        *value = Some(normalize_named_sha256_hex(hash, field)?);
    }
    Ok(())
}

fn normalize_named_sha256_hex(value: &str, field: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ApiError::InvalidRequest(format!(
            "{field} must be exactly 64 hexadecimal characters"
        )));
    }

    Ok(value.to_ascii_lowercase())
}

async fn get_contract_summary(
    State(state): State<AppState>,
    Path((network, contract_id)): Path<(Network, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let summary = state
        .store
        .contract_summary(network, &contract_id)
        .await
        .map_err(|_| ApiError::Internal)?
        .ok_or(ApiError::NotFound)?;
    let summary = decorate_public_summary(&state, summary).await?;

    Ok(Json(summary))
}

async fn get_wasm_summary(
    State(state): State<AppState>,
    Path((network, wasm_hash)): Path<(Network, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let summary = state
        .store
        .wasm_summary(network, &wasm_hash)
        .await
        .map_err(|_| ApiError::Internal)?
        .ok_or(ApiError::NotFound)?;
    let summary = decorate_public_summary(&state, summary).await?;

    Ok(Json(summary))
}

async fn decorate_public_summary(state: &AppState, mut summary: Value) -> Result<Value, ApiError> {
    let Some(latest) = summary.get("latest_verification").cloned() else {
        return Ok(summary);
    };
    if latest.is_null() {
        return Ok(summary);
    }

    let request: VerificationRequest =
        serde_json::from_value(latest).map_err(|_| ApiError::Internal)?;
    let latest_build_run = summary
        .get("latest_build_run")
        .cloned()
        .unwrap_or(Value::Null);
    let wasm_hash = request
        .wasm_hash
        .clone()
        .or_else(|| {
            summary
                .get("current_wasm_hash")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| {
            summary
                .get("wasm_hash")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let verifier_results = match wasm_hash.as_deref() {
        Some(wasm_hash) => state
            .store
            .verifier_results_for_wasm(request.network, wasm_hash)
            .await
            .map_err(|_| ApiError::Internal)?,
        None => Vec::new(),
    };
    let image_trust_level = image_trust_level_from_build_run(state, Some(&latest_build_run))
        .await
        .map_err(|_| ApiError::Internal)?;
    let latest_attestation = summary
        .get("latest_attestation")
        .cloned()
        .unwrap_or(Value::Null);

    if let Some(object) = summary.as_object_mut() {
        object.insert("wasm_hash".to_owned(), json!(wasm_hash));
        object.insert("status".to_owned(), json!(request.status));
        object.insert("source_mode".to_owned(), json!(request.source_mode));
        object.insert("sep58_metadata".to_owned(), json!(request.sep58_metadata));
        object.insert(
            "source_artifact".to_owned(),
            source_artifact_from_metadata(&request.sep58_metadata),
        );
        object.insert("build_metadata".to_owned(), latest_build_run);
        object.insert("image_trust_level".to_owned(), json!(image_trust_level));
        object.insert("attestation".to_owned(), latest_attestation);
        object.insert("verifier_results".to_owned(), json!(verifier_results));
        object.insert("updated_at".to_owned(), json!(request.created_at));
    }

    Ok(summary)
}

#[derive(Debug, Serialize)]
struct VerifierListResponse {
    verifiers: Vec<VerifierDescriptor>,
}

async fn list_verifiers(
    State(state): State<AppState>,
) -> Result<Json<VerifierListResponse>, ApiError> {
    let verifiers = state
        .store
        .list_verifiers()
        .await
        .map_err(|_| ApiError::Internal)?;

    Ok(Json(VerifierListResponse { verifiers }))
}

#[derive(Debug, Deserialize)]
struct RegisterVerifierRequest {
    pub id: String,
    pub display_name: Option<String>,
    pub public_key: Option<String>,
    pub homepage_url: Option<String>,
}

async fn register_verifier(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<RegisterVerifierRequest>,
) -> Result<Json<VerifierDescriptor>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    let id = input.id.trim();
    if id.is_empty() {
        return Err(ApiError::InvalidRequest(
            "verifier id is required".to_owned(),
        ));
    }

    let descriptor = VerifierDescriptor {
        id: id.to_owned(),
        display_name: input
            .display_name
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| id.to_owned()),
        public_key: input.public_key.filter(|value| !value.trim().is_empty()),
        homepage_url: input.homepage_url.filter(|value| !value.trim().is_empty()),
        last_seen_at: Some(Utc::now()),
    };

    let descriptor = state
        .store
        .upsert_verifier(descriptor)
        .await
        .map_err(|_| ApiError::Internal)?;

    Ok(Json(descriptor))
}

#[derive(Debug, Deserialize)]
struct SubmitVerifierResultRequest {
    pub verifier_id: String,
    pub network: Network,
    pub wasm_hash: String,
    pub contract_id: Option<String>,
    pub status: VerificationStatus,
    pub image_trust_level: ImageTrustLevel,
    #[serde(default)]
    pub result_payload: serde_json::Value,
    pub signature: Option<String>,
    pub error_summary: Option<String>,
}

async fn submit_verifier_result(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<SubmitVerifierResultRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    input.wasm_hash = normalize_sha256_hex(&input.wasm_hash)?;
    let verifier_id = input.verifier_id.trim().to_owned();
    if verifier_id.is_empty() {
        return Err(ApiError::InvalidRequest(
            "verifier_id is required".to_owned(),
        ));
    }
    let registered = state
        .store
        .list_verifiers()
        .await
        .map_err(|_| ApiError::Internal)?
        .into_iter()
        .any(|verifier| verifier.id == verifier_id);
    if !registered {
        return Err(ApiError::InvalidRequest(
            "verifier_id must be registered with POST /v1/verifiers before submitting results"
                .to_owned(),
        ));
    }
    if !state.config.allow_unsigned_verifier_results && input.signature.is_none() {
        return Err(ApiError::InvalidRequest(
            "signature is required when unsigned verifier results are disabled".to_owned(),
        ));
    }

    let result = state
        .store
        .upsert_verifier_result(VerifierResultSubmission {
            verifier_id,
            network: input.network,
            wasm_hash: input.wasm_hash,
            contract_id: input.contract_id,
            status: input.status,
            image_trust_level: input.image_trust_level,
            result_payload: input.result_payload,
            signature: input.signature,
            error_summary: input.error_summary,
        })
        .await
        .map_err(|_| ApiError::Internal)?;

    Ok(Json(serde_json::json!({
        "verifier_id": result.verifier_id,
        "status": result.status,
        "image_trust_level": result.image_trust_level,
        "checked_at": result.checked_at,
        "error_summary": result.error_summary,
    })))
}

#[derive(Debug, Deserialize)]
struct UpsertImageTrustRecordRequest {
    pub image_reference: String,
    pub image_digest: Option<String>,
    pub trust_level: ImageTrustLevel,
    #[serde(default)]
    pub allowlisted: bool,
    #[serde(default)]
    pub revoked: bool,
    pub provenance_url: Option<String>,
}

async fn upsert_image_trust_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<UpsertImageTrustRecordRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    enforce_write_protection(&state, &headers).await?;
    if input.image_reference.trim().is_empty() {
        return Err(ApiError::InvalidRequest(
            "image_reference is required".to_owned(),
        ));
    }

    let trust_level = state
        .store
        .upsert_image_trust_record(
            &input.image_reference,
            input.image_digest,
            input.trust_level,
            input.allowlisted,
            input.revoked,
            input.provenance_url,
        )
        .await
        .map_err(|_| ApiError::Internal)?;

    Ok(Json(serde_json::json!({
        "image_reference": input.image_reference,
        "trust_level": trust_level,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        state::AppState,
        store::{BuildRunInput, VerificationStore},
    };

    #[test]
    fn normalizes_uppercase_wasm_hash() {
        let input = "ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789";

        let normalized = normalize_sha256_hex(input).expect("valid hash");

        assert_eq!(
            normalized,
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
        );
    }

    #[test]
    fn rejects_invalid_wasm_hash() {
        let error = normalize_sha256_hex("not-a-sha256").expect_err("invalid hash");

        assert!(error
            .to_string()
            .contains("exactly 64 hexadecimal characters"));
    }

    #[test]
    fn normalizes_github_repository_url() {
        assert_eq!(
            normalize_github_repo_url("https://github.com/stellar/rs-soroban-sdk")
                .expect("valid repository"),
            "https://github.com/stellar/rs-soroban-sdk.git"
        );
    }

    #[test]
    fn rejects_github_subdirectory_url() {
        let error = normalize_github_repo_url(
            "https://github.com/stellar/soroban-examples/tree/main/hello_world",
        )
        .expect_err("subdirectory URL must be rejected");

        assert!(error.to_string().contains("repository root"));
    }

    #[test]
    fn validates_full_commit_sha() {
        assert!(normalize_commit_sha("caddc8c367e8fd66a2a5962bcb0ca4850c23bf4a").is_ok());
        assert!(normalize_commit_sha("main").is_err());
    }

    #[tokio::test]
    async fn public_wasm_summary_contains_rfs_contract_fields() {
        let wasm_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let request = VerificationRequest {
            id: Uuid::new_v4(),
            network: Network::Testnet,
            contract_id: Some(
                "CDHOEMY3JVFYWMJIWKSQMJNRNIJMBCG3BH6O7ZI2TWBDYZC7MNOHNY4D".to_owned(),
            ),
            wasm_hash: Some(wasm_hash.to_owned()),
            source_mode: SourceMode::PublicGit,
            sep58_metadata: Sep58Metadata {
                source_repo: Some("https://github.com/example/contract.git".to_owned()),
                source_rev: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
                bldimg: Some(test_config().default_build_image),
                bldopt: Some("stellar contract build --locked".to_owned()),
                ..Sep58Metadata::default()
            },
            status: VerificationStatus::Verified,
            error_summary: None,
            created_at: Utc::now(),
        };
        let request_id = request.id;
        let state = AppState::new(VerificationStore::in_memory(), test_config());
        state
            .store
            .create_request(request)
            .await
            .expect("create request");
        state
            .store
            .record_build_run(BuildRunInput {
                verification_request_id: request_id,
                build_image: Some(test_config().default_build_image),
                build_image_digest: Some(
                    "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                        .to_owned(),
                ),
                build_options: Some("stellar contract build --locked".to_owned()),
                output_wasm_hash: Some(wasm_hash.to_owned()),
                status: VerificationStatus::Verified,
                log_summary: Some("build ok".to_owned()),
                error_summary: None,
            })
            .await
            .expect("record build");
        state
            .store
            .upsert_verifier_result(VerifierResultSubmission {
                verifier_id: "external-verifier".to_owned(),
                network: Network::Testnet,
                wasm_hash: wasm_hash.to_owned(),
                contract_id: Some(
                    "CDHOEMY3JVFYWMJIWKSQMJNRNIJMBCG3BH6O7ZI2TWBDYZC7MNOHNY4D".to_owned(),
                ),
                status: VerificationStatus::Verified,
                image_trust_level: ImageTrustLevel::SdfTrusted,
                result_payload: json!({}),
                signature: None,
                error_summary: None,
            })
            .await
            .expect("verifier result");

        let summary = state
            .store
            .wasm_summary(Network::Testnet, wasm_hash)
            .await
            .expect("wasm summary")
            .expect("summary exists");
        let decorated = decorate_public_summary(&state, summary)
            .await
            .expect("decorated summary");

        assert_eq!(decorated["network"], json!("testnet"));
        assert_eq!(decorated["wasm_hash"], json!(wasm_hash));
        assert_eq!(decorated["status"], json!("verified"));
        assert_eq!(decorated["source_mode"], json!("public_git"));
        assert!(decorated.get("sep58_metadata").is_some());
        assert_eq!(
            decorated["source_artifact"]["uri"],
            json!("https://github.com/example/contract.git")
        );
        assert_eq!(
            decorated["build_metadata"]["output_wasm_hash"],
            json!(wasm_hash)
        );
        assert_eq!(decorated["image_trust_level"], json!("unknown"));
        assert!(decorated.get("attestation").is_some());
        assert_eq!(decorated["verifier_results"].as_array().unwrap().len(), 1);
        assert!(decorated.get("updated_at").is_some());
    }

    fn test_config() -> Config {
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
            default_build_image: "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            default_build_command: "stellar contract build --locked".to_owned(),
            build_timeout_secs: 30,
            build_cpus: "1".to_owned(),
            build_memory: "512m".to_owned(),
            build_disable_network: true,
            soroban_rpc_url_testnet: "http://127.0.0.1:0".to_owned(),
            soroban_rpc_url_mainnet: None,
            private_source_dir: None,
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
}
