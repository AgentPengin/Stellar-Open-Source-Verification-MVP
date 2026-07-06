use std::{env, net::SocketAddr};

use anyhow::{Context, Result};

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: Option<String>,
    pub redis_url: Option<String>,
    pub object_store_bucket: Option<String>,
    pub public_base_url: Option<String>,
    pub local_verifier_id: String,
    pub require_trusted_build_image: bool,
    pub require_digest_pinned_build_image: bool,
    pub trusted_build_images: Vec<String>,
    pub default_build_image: String,
    pub default_build_command: String,
    pub build_timeout_secs: u64,
    pub build_cpus: String,
    pub build_memory: String,
    pub build_disable_network: bool,
    pub soroban_rpc_url_testnet: String,
    pub soroban_rpc_url_mainnet: Option<String>,
    pub private_source_dir: Option<String>,
    pub source_artifact_dir: String,
    pub max_source_upload_bytes: usize,
    pub max_tarball_entries: usize,
    pub max_tarball_unpacked_bytes: u64,
    pub ipfs_gateway_url: String,
    pub allow_unsigned_verifier_results: bool,
    pub write_api_key: Option<String>,
    pub write_rate_limit_per_minute: u32,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let bind_addr = env::var("STELLAR_RFS_BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:8080".to_owned())
            .parse()
            .context("STELLAR_RFS_BIND_ADDR must be a socket address")?;

        Ok(Self {
            bind_addr,
            database_url: env::var("STELLAR_RFS_DATABASE_URL").ok(),
            redis_url: env::var("STELLAR_RFS_REDIS_URL").ok(),
            object_store_bucket: env::var("STELLAR_RFS_OBJECT_STORE_BUCKET").ok(),
            public_base_url: env::var("STELLAR_RFS_PUBLIC_BASE_URL").ok(),
            local_verifier_id: env::var("STELLAR_RFS_LOCAL_VERIFIER_ID")
                .unwrap_or_else(|_| "stellar-rfs-service".to_owned()),
            require_trusted_build_image: parse_bool_env("STELLAR_RFS_REQUIRE_TRUSTED_BUILD_IMAGE"),
            require_digest_pinned_build_image: parse_bool_env_default(
                "STELLAR_RFS_REQUIRE_DIGEST_PINNED_BUILD_IMAGE",
                true,
            ),
            trusted_build_images: parse_csv_env("STELLAR_RFS_TRUSTED_BUILD_IMAGES"),
            default_build_image: env::var("STELLAR_RFS_DEFAULT_BUILD_IMAGE")
                .unwrap_or_else(|_| {
                    "docker.io/stellar/stellar-cli:26.1.0@sha256:84e888c26f6370e1b72d48ab0859fe76e3a6e6e1260d7c7d0205e8bc48dad64f".to_owned()
                }),
            default_build_command: env::var("STELLAR_RFS_DEFAULT_BUILD_COMMAND")
                .unwrap_or_else(|_| "stellar contract build --locked".to_owned()),
            build_timeout_secs: env::var("STELLAR_RFS_BUILD_TIMEOUT_SECS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(900),
            build_cpus: env::var("STELLAR_RFS_BUILD_CPUS").unwrap_or_else(|_| "2".to_owned()),
            build_memory: env::var("STELLAR_RFS_BUILD_MEMORY").unwrap_or_else(|_| "2g".to_owned()),
            build_disable_network: parse_bool_env_default(
                "STELLAR_RFS_BUILD_DISABLE_NETWORK",
                false,
            ),
            soroban_rpc_url_testnet: env::var("STELLAR_RFS_SOROBAN_RPC_URL_TESTNET")
                .unwrap_or_else(|_| "https://soroban-testnet.stellar.org".to_owned()),
            soroban_rpc_url_mainnet: env::var("STELLAR_RFS_SOROBAN_RPC_URL_MAINNET").ok(),
            private_source_dir: env::var("STELLAR_RFS_PRIVATE_SOURCE_DIR").ok(),
            source_artifact_dir: env::var("STELLAR_RFS_SOURCE_ARTIFACT_DIR")
                .unwrap_or_else(|_| ".local-test/source-artifacts".to_owned()),
            max_source_upload_bytes: parse_usize_env_default(
                "STELLAR_RFS_MAX_SOURCE_UPLOAD_BYTES",
                50 * 1024 * 1024,
            ),
            max_tarball_entries: parse_usize_env_default("STELLAR_RFS_MAX_TARBALL_ENTRIES", 20_000),
            max_tarball_unpacked_bytes: parse_u64_env_default(
                "STELLAR_RFS_MAX_TARBALL_UNPACKED_BYTES",
                250 * 1024 * 1024,
            ),
            ipfs_gateway_url: env::var("STELLAR_RFS_IPFS_GATEWAY_URL")
                .unwrap_or_else(|_| "https://ipfs.io/ipfs/".to_owned()),
            allow_unsigned_verifier_results: parse_bool_env_default(
                "STELLAR_RFS_ALLOW_UNSIGNED_VERIFIER_RESULTS",
                true,
            ),
            write_api_key: env::var("STELLAR_RFS_WRITE_API_KEY")
                .ok()
                .filter(|value| !value.trim().is_empty()),
            write_rate_limit_per_minute: env::var("STELLAR_RFS_WRITE_RATE_LIMIT_PER_MINUTE")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(120),
        })
    }
}

fn parse_bool_env(key: &str) -> bool {
    matches!(
        env::var(key).ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}

fn parse_bool_env_default(key: &str, default: bool) -> bool {
    match env::var(key).ok().as_deref() {
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES") => true,
        Some("0") | Some("false") | Some("FALSE") | Some("no") | Some("NO") => false,
        _ => default,
    }
}

fn parse_csv_env(key: &str) -> Vec<String> {
    env::var(key)
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_usize_env_default(key: &str, default: usize) -> usize {
    env::var(key)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

fn parse_u64_env_default(key: &str, default: u64) -> u64 {
    env::var(key)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}
