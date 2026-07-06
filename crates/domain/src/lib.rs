use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    Mainnet,
    Testnet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    PublicGit,
    HostedTarball,
    Ipfs,
    ContentAddressedPrivate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Queued,
    Running,
    Verified,
    Mismatch,
    Failed,
    UnsupportedSource,
    PrivateSourcePendingAuditor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageTrustLevel {
    Unknown,
    PublicAuditable,
    SdfTrusted,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttestationStatus {
    NotChecked,
    Valid,
    Invalid,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Sep58Metadata {
    pub bldimg: Option<String>,
    #[serde(default)]
    pub bldopts: Vec<String>,
    /// Compatibility field used by the current MVP API. In SEP-58 v0.5,
    /// build options are represented as repeated `bldopt` entries, not a full
    /// shell command.
    pub bldopt: Option<String>,
    /// Service extension: repository-relative path to the Wasm artifact.
    /// SEP-58 does not define an output path, but a verifier must identify the
    /// exact artifact when a repository builds more than one contract.
    pub wasm_output: Option<String>,
    pub source_repo: Option<String>,
    pub source_rev: Option<String>,
    /// Service extension: repository-relative working directory containing Cargo.toml.
    pub source_path: Option<String>,
    /// SEP-58 v0.5 source archive URI.
    pub source_uri: Option<String>,
    /// SEP-58 v0.5 source archive SHA-256.
    pub source_sha256: Option<String>,
    /// Compatibility alias for older MVP requests.
    pub tarball_url: Option<String>,
    /// Compatibility alias for older MVP requests.
    pub tarball_sha256: Option<String>,
}

impl Sep58Metadata {
    pub fn has_values(&self) -> bool {
        self.bldimg.is_some()
            || !self.bldopts.is_empty()
            || self.bldopt.is_some()
            || self.wasm_output.is_some()
            || self.source_repo.is_some()
            || self.source_rev.is_some()
            || self.source_path.is_some()
            || self.source_uri.is_some()
            || self.source_sha256.is_some()
            || self.tarball_url.is_some()
            || self.tarball_sha256.is_some()
    }

    pub fn infer_source_mode(&self) -> SourceMode {
        if self.source_repo.is_some() {
            SourceMode::PublicGit
        } else if self
            .source_uri
            .as_deref()
            .or(self.tarball_url.as_deref())
            .is_some_and(|value| value.starts_with("ipfs://"))
        {
            SourceMode::Ipfs
        } else if self.source_uri.is_some() || self.tarball_url.is_some() {
            SourceMode::HostedTarball
        } else {
            SourceMode::ContentAddressedPrivate
        }
    }

    pub fn validate_for_source_mode(&self, source_mode: SourceMode) -> Result<(), String> {
        match source_mode {
            SourceMode::PublicGit => {
                require_field(self.source_repo.as_deref(), "source_repo")?;
                require_field(self.source_rev.as_deref(), "source_rev")?;
            }
            SourceMode::HostedTarball => {
                if self.source_uri.is_some() || self.source_sha256.is_some() {
                    require_field(self.source_uri.as_deref(), "source_uri")?;
                    require_field(self.source_sha256.as_deref(), "source_sha256")?;
                } else {
                    require_field(self.tarball_url.as_deref(), "tarball_url")?;
                    require_field(self.tarball_sha256.as_deref(), "tarball_sha256")?;
                }
            }
            SourceMode::Ipfs => {
                if self.source_uri.is_some() || self.source_sha256.is_some() {
                    require_field(self.source_uri.as_deref(), "source_uri")?;
                    require_field(self.source_sha256.as_deref(), "source_sha256")?;
                } else {
                    require_field(self.tarball_url.as_deref(), "tarball_url")?;
                    require_field(self.tarball_sha256.as_deref(), "tarball_sha256")?;
                }
            }
            SourceMode::ContentAddressedPrivate => {
                if self.source_sha256.is_some() {
                    require_field(self.source_sha256.as_deref(), "source_sha256")?;
                } else {
                    require_field(self.tarball_sha256.as_deref(), "tarball_sha256")?;
                }
            }
        }

        Ok(())
    }

    pub fn source_archive_uri(&self) -> Option<&str> {
        self.source_uri.as_deref().or(self.tarball_url.as_deref())
    }

    pub fn source_archive_sha256(&self) -> Option<&str> {
        self.source_sha256
            .as_deref()
            .or(self.tarball_sha256.as_deref())
    }
}

fn require_field(value: Option<&str>, field: &str) -> Result<(), String> {
    match value {
        Some(value) if !value.trim().is_empty() => Ok(()),
        _ => Err(format!("{field} is required for this source_mode")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildMetadata {
    pub image: Option<String>,
    pub image_digest: Option<String>,
    pub output_wasm_hash: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub log_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationRequest {
    pub id: Uuid,
    pub network: Network,
    pub contract_id: Option<String>,
    pub wasm_hash: Option<String>,
    pub source_mode: SourceMode,
    pub sep58_metadata: Sep58Metadata,
    pub status: VerificationStatus,
    #[serde(default)]
    pub error_summary: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifierResult {
    pub verifier_id: String,
    pub status: VerificationStatus,
    pub image_trust_level: ImageTrustLevel,
    pub checked_at: DateTime<Utc>,
    pub error_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifierDescriptor {
    pub id: String,
    pub display_name: String,
    pub public_key: Option<String>,
    pub homepage_url: Option<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifierResultSubmission {
    pub verifier_id: String,
    pub network: Network,
    pub wasm_hash: String,
    pub contract_id: Option<String>,
    pub status: VerificationStatus,
    pub image_trust_level: ImageTrustLevel,
    pub result_payload: serde_json::Value,
    pub signature: Option<String>,
    pub error_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttestationResult {
    pub status: AttestationStatus,
    pub source_repo: Option<String>,
    pub source_rev: Option<String>,
    pub builder_id: Option<String>,
    pub checked_at: Option<DateTime<Utc>>,
    pub error_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationSummary {
    pub network: Network,
    pub contract_id: Option<String>,
    pub wasm_hash: String,
    pub sep58_metadata: Sep58Metadata,
    pub build_metadata: Option<BuildMetadata>,
    pub attestation: Option<AttestationResult>,
    pub verifier_results: Vec<VerifierResult>,
    pub updated_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sep58_metadata_defaults_to_empty_optional_fields() {
        let metadata = Sep58Metadata::default();

        assert!(metadata.bldimg.is_none());
        assert!(metadata.bldopts.is_empty());
        assert!(metadata.wasm_output.is_none());
        assert!(metadata.source_repo.is_none());
        assert!(metadata.source_uri.is_none());
        assert!(metadata.source_sha256.is_none());
        assert!(metadata.source_path.is_none());
        assert!(metadata.tarball_sha256.is_none());
    }

    #[test]
    fn public_git_requires_repo_and_revision() {
        let metadata = Sep58Metadata {
            source_repo: Some("https://github.com/example/contract".to_owned()),
            ..Sep58Metadata::default()
        };

        let error = metadata
            .validate_for_source_mode(SourceMode::PublicGit)
            .expect_err("source_rev should be required");

        assert_eq!(error, "source_rev is required for this source_mode");
    }

    #[test]
    fn private_source_requires_tarball_hash_commitment() {
        let metadata = Sep58Metadata::default();

        let error = metadata
            .validate_for_source_mode(SourceMode::ContentAddressedPrivate)
            .expect_err("tarball_sha256 should be required");

        assert_eq!(error, "tarball_sha256 is required for this source_mode");
    }

    #[test]
    fn hosted_tarball_accepts_sep58_v05_source_fields() {
        let metadata = Sep58Metadata {
            source_uri: Some("https://example.com/source.tar.gz".to_owned()),
            source_sha256: Some("0".repeat(64)),
            ..Sep58Metadata::default()
        };

        metadata
            .validate_for_source_mode(SourceMode::HostedTarball)
            .expect("source_uri + source_sha256 should be accepted");
    }

    #[test]
    fn infers_source_mode_from_sep58_source_fields() {
        let public_git = Sep58Metadata {
            source_repo: Some("https://gitlab.com/example/contract.git".to_owned()),
            source_rev: Some("a".repeat(40)),
            ..Sep58Metadata::default()
        };
        let hosted_tarball = Sep58Metadata {
            source_uri: Some("https://example.com/source.tar.gz".to_owned()),
            source_sha256: Some("0".repeat(64)),
            ..Sep58Metadata::default()
        };
        let ipfs = Sep58Metadata {
            source_uri: Some("ipfs://bafy-source".to_owned()),
            source_sha256: Some("1".repeat(64)),
            ..Sep58Metadata::default()
        };
        let private = Sep58Metadata {
            source_sha256: Some("2".repeat(64)),
            ..Sep58Metadata::default()
        };

        assert_eq!(public_git.infer_source_mode(), SourceMode::PublicGit);
        assert_eq!(
            hosted_tarball.infer_source_mode(),
            SourceMode::HostedTarball
        );
        assert_eq!(ipfs.infer_source_mode(), SourceMode::Ipfs);
        assert_eq!(
            private.infer_source_mode(),
            SourceMode::ContentAddressedPrivate
        );
    }
}
