use std::{collections::HashMap, sync::Arc};

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::row::Row;
use sqlx_postgres::{PgPool, PgRow, Postgres};
use tokio::sync::RwLock;
use uuid::Uuid;

use stellar_rfs_domain::{
    AttestationResult, AttestationStatus, ImageTrustLevel, Network, Sep58Metadata,
    VerificationRequest, VerificationStatus, VerifierDescriptor, VerifierResult,
    VerifierResultSubmission,
};

#[derive(Debug, Clone)]
struct ImageTrustRecord {
    image_digest: Option<String>,
    trust_level: ImageTrustLevel,
    allowlisted: bool,
    revoked: bool,
}

#[derive(Debug, Clone)]
pub struct BuildRunRecord {
    pub verification_request_id: Uuid,
    pub build_image: Option<String>,
    pub build_image_digest: Option<String>,
    pub build_options: Option<String>,
    pub output_wasm_hash: Option<String>,
    pub status: VerificationStatus,
    pub log_summary: Option<String>,
    pub error_summary: Option<String>,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct BuildRunInput {
    pub verification_request_id: Uuid,
    pub build_image: Option<String>,
    pub build_image_digest: Option<String>,
    pub build_options: Option<String>,
    pub output_wasm_hash: Option<String>,
    pub status: VerificationStatus,
    pub log_summary: Option<String>,
    pub error_summary: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AttestationResultInput {
    pub network: Network,
    pub wasm_hash: String,
    pub source_repo: Option<String>,
    pub source_rev: Option<String>,
    pub builder_id: Option<String>,
    pub subject_digest: Option<String>,
    pub status: AttestationStatus,
    pub error_summary: Option<String>,
}

#[derive(Debug)]
pub(crate) struct InMemoryStore {
    requests: Arc<RwLock<HashMap<Uuid, VerificationRequest>>>,
    verifiers: Arc<RwLock<HashMap<String, VerifierDescriptor>>>,
    verifier_results: Arc<RwLock<Vec<VerifierResultSubmission>>>,
    attestation_results: Arc<RwLock<Vec<(Network, String, AttestationResult)>>>,
    image_trust_records: Arc<RwLock<HashMap<String, ImageTrustRecord>>>,
    build_runs: Arc<RwLock<Vec<BuildRunRecord>>>,
}

impl Default for InMemoryStore {
    fn default() -> Self {
        Self {
            requests: Arc::new(RwLock::new(HashMap::new())),
            verifiers: Arc::new(RwLock::new(HashMap::new())),
            verifier_results: Arc::new(RwLock::new(Vec::new())),
            attestation_results: Arc::new(RwLock::new(Vec::new())),
            image_trust_records: Arc::new(RwLock::new(HashMap::new())),
            build_runs: Arc::new(RwLock::new(Vec::new())),
        }
    }
}

#[derive(Debug, Clone)]
pub enum VerificationStore {
    InMemory(Arc<InMemoryStore>),
    Postgres(PgPool),
}

impl VerificationStore {
    pub fn in_memory() -> Self {
        Self::InMemory(Arc::new(InMemoryStore::default()))
    }

    pub fn postgres(pool: PgPool) -> Self {
        Self::Postgres(pool)
    }

    pub async fn create_request(&self, request: VerificationRequest) -> Result<()> {
        match self {
            VerificationStore::InMemory(store) => {
                store.requests.write().await.insert(request.id, request);
                Ok(())
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO verification_requests (
                        id,
                        network,
                        contract_id,
                        wasm_hash,
                        status,
                        sep58_metadata,
                        created_at,
                        updated_at
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
                    "#,
                )
                .bind(request.id)
                .bind(network_to_db(request.network))
                .bind(request.contract_id)
                .bind(request.wasm_hash)
                .bind(status_to_db(request.status))
                .bind(serde_json::to_value(request.sep58_metadata)?)
                .bind(request.created_at)
                .execute(pool)
                .await?;

                Ok(())
            }
        }
    }

    pub async fn update_request_status(
        &self,
        id: Uuid,
        status: VerificationStatus,
        error_summary: Option<String>,
    ) -> Result<()> {
        match self {
            VerificationStore::InMemory(store) => {
                let mut requests = store.requests.write().await;
                if let Some(request) = requests.get_mut(&id) {
                    request.status = status;
                    request.error_summary = error_summary;
                }
                Ok(())
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    UPDATE verification_requests
                    SET status = $2, error_summary = $3, updated_at = now()
                    WHERE id = $1
                    "#,
                )
                .bind(id)
                .bind(status_to_db(status))
                .bind(error_summary)
                .execute(pool)
                .await?;

                Ok(())
            }
        }
    }

    pub async fn list_queued_requests(&self, limit: i64) -> Result<Vec<VerificationRequest>> {
        match self {
            VerificationStore::InMemory(store) => {
                let requests = store.requests.read().await;
                Ok(requests
                    .values()
                    .filter(|request| request.status == VerificationStatus::Queued)
                    .take(limit as usize)
                    .cloned()
                    .collect())
            }
            VerificationStore::Postgres(pool) => {
                let rows = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT
                        id,
                        network,
                        contract_id,
                        wasm_hash,
                        status,
                        sep58_metadata,
                        error_summary,
                        created_at
                    FROM verification_requests
                    WHERE status = 'queued'
                    ORDER BY created_at ASC
                    LIMIT $1
                    "#,
                )
                .bind(limit)
                .fetch_all(pool)
                .await?;

                rows.into_iter()
                    .map(row_to_verification_request)
                    .collect::<Result<Vec<_>>>()
            }
        }
    }

    pub async fn set_running(&self, id: Uuid) -> Result<()> {
        self.update_request_status(id, VerificationStatus::Running, None)
            .await
    }

    pub async fn set_final_status(
        &self,
        id: Uuid,
        status: VerificationStatus,
        error_summary: Option<String>,
    ) -> Result<()> {
        self.update_request_status(id, status, error_summary).await
    }

    pub async fn set_request_wasm_hash(&self, id: Uuid, wasm_hash: &str) -> Result<()> {
        match self {
            VerificationStore::InMemory(store) => {
                if let Some(request) = store.requests.write().await.get_mut(&id) {
                    request.wasm_hash = Some(wasm_hash.to_owned());
                }
                Ok(())
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    UPDATE verification_requests
                    SET wasm_hash = $2, updated_at = now()
                    WHERE id = $1
                    "#,
                )
                .bind(id)
                .bind(wasm_hash)
                .execute(pool)
                .await?;
                Ok(())
            }
        }
    }

    pub async fn update_request_metadata(&self, id: Uuid, metadata: Sep58Metadata) -> Result<()> {
        match self {
            VerificationStore::InMemory(store) => {
                if let Some(request) = store.requests.write().await.get_mut(&id) {
                    request.sep58_metadata = metadata;
                }
                Ok(())
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    UPDATE verification_requests
                    SET sep58_metadata = $2, updated_at = now()
                    WHERE id = $1
                    "#,
                )
                .bind(id)
                .bind(serde_json::to_value(metadata)?)
                .execute(pool)
                .await?;
                Ok(())
            }
        }
    }

    pub async fn resolve_contract_wasm_hash(
        &self,
        network: Network,
        contract_id: &str,
    ) -> Result<Option<String>> {
        match self {
            VerificationStore::InMemory(store) => {
                let requests = store.requests.read().await;
                let wasm_hash = requests
                    .values()
                    .filter(|request| {
                        request.network == network
                            && request.contract_id.as_deref() == Some(contract_id)
                    })
                    .max_by_key(|request| request.created_at)
                    .and_then(|request| request.wasm_hash.clone());

                Ok(wasm_hash)
            }
            VerificationStore::Postgres(pool) => {
                let row = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT current_wasm_hash
                    FROM contracts
                    WHERE network = $1 AND contract_id = $2
                    "#,
                )
                .bind(network_to_db(network))
                .bind(contract_id)
                .fetch_optional(pool)
                .await?;

                Ok(row
                    .and_then(|row| row.try_get::<Option<String>, _>("current_wasm_hash").ok())
                    .flatten())
            }
        }
    }

    pub async fn upsert_contract_wasm_hash(
        &self,
        network: Network,
        contract_id: &str,
        wasm_hash: &str,
    ) -> Result<()> {
        match self {
            VerificationStore::InMemory(store) => {
                let mut requests = store.requests.write().await;
                if let Some(request) = requests
                    .values_mut()
                    .filter(|request| {
                        request.network == network
                            && request.contract_id.as_deref() == Some(contract_id)
                    })
                    .max_by_key(|request| request.created_at)
                {
                    request.wasm_hash = Some(wasm_hash.to_owned());
                }

                Ok(())
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO contracts (network, contract_id, current_wasm_hash, updated_at)
                    VALUES ($1, $2, $3, now())
                    ON CONFLICT (network, contract_id)
                    DO UPDATE SET current_wasm_hash = EXCLUDED.current_wasm_hash, updated_at = now()
                    "#,
                )
                .bind(network_to_db(network))
                .bind(contract_id)
                .bind(wasm_hash)
                .execute(pool)
                .await?;

                Ok(())
            }
        }
    }

    pub async fn get_request(&self, id: Uuid) -> Result<Option<VerificationRequest>> {
        match self {
            VerificationStore::InMemory(store) => Ok(store.requests.read().await.get(&id).cloned()),
            VerificationStore::Postgres(pool) => {
                let row = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT
                        id,
                        network,
                        contract_id,
                        wasm_hash,
                        status,
                        sep58_metadata,
                        error_summary,
                        created_at
                    FROM verification_requests
                    WHERE id = $1
                    "#,
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;

                row.map(row_to_verification_request).transpose()
            }
        }
    }

    pub async fn contract_summary(
        &self,
        network: Network,
        contract_id: &str,
    ) -> Result<Option<Value>> {
        match self {
            VerificationStore::InMemory(store) => {
                let latest = store
                    .requests
                    .read()
                    .await
                    .values()
                    .filter(|request| {
                        request.network == network
                            && request.contract_id.as_deref() == Some(contract_id)
                    })
                    .max_by_key(|request| request.created_at)
                    .cloned();

                let Some(request) = latest else {
                    return Ok(None);
                };
                let latest_attestation = match request.wasm_hash.as_deref() {
                    Some(wasm_hash) => self.latest_attestation_result(network, wasm_hash).await?,
                    None => None,
                };
                let latest_build_run = self.latest_build_run(request.id).await?;
                let current_wasm_hash = request.wasm_hash.clone();

                Ok(Some(json!({
                    "network": network_to_db(network),
                    "contract_id": contract_id,
                    "current_wasm_hash": current_wasm_hash,
                    "latest_verification": request,
                    "latest_build_run": latest_build_run,
                    "latest_attestation": latest_attestation,
                })))
            }
            VerificationStore::Postgres(pool) => {
                let contract = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT current_wasm_hash
                    FROM contracts
                    WHERE network = $1 AND contract_id = $2
                    "#,
                )
                .bind(network_to_db(network))
                .bind(contract_id)
                .fetch_optional(pool)
                .await?;

                let latest = latest_verification_for_contract(pool, network, contract_id).await?;

                if contract.is_none() && latest.is_none() {
                    return Ok(None);
                }

                let current_wasm_hash = contract
                    .as_ref()
                    .and_then(|row| row.try_get::<Option<String>, _>("current_wasm_hash").ok())
                    .flatten()
                    .or_else(|| {
                        latest
                            .as_ref()
                            .and_then(|request| request.wasm_hash.clone())
                    });
                let latest_attestation = match current_wasm_hash.as_deref() {
                    Some(wasm_hash) => self.latest_attestation_result(network, wasm_hash).await?,
                    None => None,
                };
                let latest_build_run = match latest.as_ref() {
                    Some(request) => self.latest_build_run(request.id).await?,
                    None => None,
                };

                Ok(Some(json!({
                    "network": network_to_db(network),
                    "contract_id": contract_id,
                    "current_wasm_hash": current_wasm_hash,
                    "latest_verification": latest,
                    "latest_build_run": latest_build_run,
                    "latest_attestation": latest_attestation
                })))
            }
        }
    }

    pub async fn wasm_summary(&self, network: Network, wasm_hash: &str) -> Result<Option<Value>> {
        match self {
            VerificationStore::InMemory(store) => {
                let latest = store
                    .requests
                    .read()
                    .await
                    .values()
                    .filter(|request| {
                        request.network == network
                            && request.wasm_hash.as_deref() == Some(wasm_hash)
                    })
                    .max_by_key(|request| request.created_at)
                    .cloned();

                let Some(request) = latest else {
                    return Ok(None);
                };
                let latest_attestation = self.latest_attestation_result(network, wasm_hash).await?;
                let contract_id = request.contract_id.clone();
                let latest_build_run = self.latest_build_run(request.id).await?;

                Ok(Some(json!({
                    "network": network_to_db(network),
                    "wasm_hash": wasm_hash,
                    "contract_id": contract_id,
                    "latest_verification": request,
                    "latest_attestation": latest_attestation,
                    "latest_build_run": latest_build_run,
                })))
            }
            VerificationStore::Postgres(pool) => {
                let wasm = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT contract_id
                    FROM wasm_artifacts
                    WHERE network = $1 AND wasm_hash = $2
                    "#,
                )
                .bind(network_to_db(network))
                .bind(wasm_hash)
                .fetch_optional(pool)
                .await?;

                let latest = latest_verification_for_wasm(pool, network, wasm_hash).await?;

                if wasm.is_none() && latest.is_none() {
                    return Ok(None);
                }

                let contract_id = wasm
                    .as_ref()
                    .and_then(|row| row.try_get::<Option<String>, _>("contract_id").ok())
                    .flatten()
                    .or_else(|| {
                        latest
                            .as_ref()
                            .and_then(|request| request.contract_id.clone())
                    });
                let latest_attestation = self.latest_attestation_result(network, wasm_hash).await?;
                let latest_build_run = match latest.as_ref() {
                    Some(request) => self.latest_build_run(request.id).await?,
                    None => None,
                };

                Ok(Some(json!({
                    "network": network_to_db(network),
                    "wasm_hash": wasm_hash,
                    "contract_id": contract_id,
                    "latest_verification": latest,
                    "latest_attestation": latest_attestation,
                    "latest_build_run": latest_build_run
                })))
            }
        }
    }

    pub async fn list_verifiers(&self) -> Result<Vec<VerifierDescriptor>> {
        match self {
            VerificationStore::InMemory(store) => {
                Ok(store.verifiers.read().await.values().cloned().collect())
            }
            VerificationStore::Postgres(pool) => {
                let rows = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT id, display_name, public_key, homepage_url, last_seen_at
                    FROM verifiers
                    ORDER BY id ASC
                    "#,
                )
                .fetch_all(pool)
                .await?;

                rows.into_iter()
                    .map(|row| {
                        Ok(VerifierDescriptor {
                            id: row.try_get("id")?,
                            display_name: row.try_get("display_name")?,
                            public_key: row.try_get("public_key")?,
                            homepage_url: row.try_get("homepage_url")?,
                            last_seen_at: row.try_get("last_seen_at")?,
                        })
                    })
                    .collect()
            }
        }
    }

    pub async fn upsert_verifier(
        &self,
        descriptor: VerifierDescriptor,
    ) -> Result<VerifierDescriptor> {
        match self {
            VerificationStore::InMemory(store) => {
                store
                    .verifiers
                    .write()
                    .await
                    .insert(descriptor.id.clone(), descriptor.clone());
                Ok(descriptor)
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO verifiers (id, display_name, public_key, homepage_url, last_seen_at)
                    VALUES ($1, $2, $3, $4, $5)
                    ON CONFLICT (id)
                    DO UPDATE SET
                        display_name = EXCLUDED.display_name,
                        public_key = EXCLUDED.public_key,
                        homepage_url = EXCLUDED.homepage_url,
                        last_seen_at = EXCLUDED.last_seen_at
                    "#,
                )
                .bind(&descriptor.id)
                .bind(&descriptor.display_name)
                .bind(&descriptor.public_key)
                .bind(&descriptor.homepage_url)
                .bind(descriptor.last_seen_at)
                .execute(pool)
                .await?;

                Ok(descriptor)
            }
        }
    }

    pub async fn image_trust_level(
        &self,
        image_reference: &str,
        image_digest: Option<&str>,
    ) -> Result<ImageTrustLevel> {
        match self {
            VerificationStore::InMemory(store) => {
                let records = store.image_trust_records.read().await;
                let record = records.get(image_reference).or_else(|| {
                    image_digest.and_then(|digest| {
                        records
                            .values()
                            .find(|record| record.image_digest.as_deref() == Some(digest))
                    })
                });

                Ok(record
                    .map(effective_image_trust_level)
                    .unwrap_or(ImageTrustLevel::Unknown))
            }
            VerificationStore::Postgres(pool) => {
                let row = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT trust_level, allowlisted, revoked
                    FROM image_trust_records
                    WHERE image_reference = $1
                       OR ($2::text IS NOT NULL AND image_digest = $2)
                    ORDER BY updated_at DESC
                    LIMIT 1
                    "#,
                )
                .bind(image_reference)
                .bind(image_digest)
                .fetch_optional(pool)
                .await?;

                let Some(row) = row else {
                    return Ok(ImageTrustLevel::Unknown);
                };

                let revoked: bool = row.try_get("revoked")?;
                if revoked {
                    return Ok(ImageTrustLevel::Revoked);
                }
                let allowlisted: bool = row.try_get("allowlisted")?;
                if !allowlisted {
                    return Ok(ImageTrustLevel::Unknown);
                }

                db_to_image_trust_level(row.try_get::<String, _>("trust_level")?.as_str())
            }
        }
    }

    pub async fn upsert_image_trust_record(
        &self,
        image_reference: &str,
        image_digest: Option<String>,
        trust_level: ImageTrustLevel,
        allowlisted: bool,
        revoked: bool,
        provenance_url: Option<String>,
    ) -> Result<ImageTrustLevel> {
        match self {
            VerificationStore::InMemory(store) => {
                let record = ImageTrustRecord {
                    image_digest,
                    trust_level,
                    allowlisted,
                    revoked,
                };
                let effective_trust_level = effective_image_trust_level(&record);
                store
                    .image_trust_records
                    .write()
                    .await
                    .insert(image_reference.to_owned(), record);
                Ok(effective_trust_level)
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO image_trust_records (
                        image_reference,
                        image_digest,
                        trust_level,
                        allowlisted,
                        revoked,
                        provenance_url,
                        updated_at
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, now())
                    ON CONFLICT (image_reference, image_digest)
                    DO UPDATE SET
                        trust_level = EXCLUDED.trust_level,
                        allowlisted = EXCLUDED.allowlisted,
                        revoked = EXCLUDED.revoked,
                        provenance_url = EXCLUDED.provenance_url,
                        updated_at = now()
                    "#,
                )
                .bind(image_reference)
                .bind(image_digest)
                .bind(image_trust_level_to_db(trust_level))
                .bind(allowlisted)
                .bind(revoked)
                .bind(provenance_url)
                .execute(pool)
                .await?;

                if revoked {
                    Ok(ImageTrustLevel::Revoked)
                } else if allowlisted {
                    Ok(trust_level)
                } else {
                    Ok(ImageTrustLevel::Unknown)
                }
            }
        }
    }

    pub async fn upsert_verifier_result(
        &self,
        submission: VerifierResultSubmission,
    ) -> Result<VerifierResult> {
        match self {
            VerificationStore::InMemory(store) => {
                store
                    .verifier_results
                    .write()
                    .await
                    .push(submission.clone());
                store
                    .verifiers
                    .write()
                    .await
                    .entry(submission.verifier_id.clone())
                    .or_insert(VerifierDescriptor {
                        id: submission.verifier_id.clone(),
                        display_name: submission.verifier_id.clone(),
                        public_key: None,
                        homepage_url: None,
                        last_seen_at: Some(Utc::now()),
                    });

                Ok(VerifierResult {
                    verifier_id: submission.verifier_id,
                    status: submission.status,
                    image_trust_level: submission.image_trust_level,
                    checked_at: Utc::now(),
                    error_summary: submission.error_summary,
                })
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO verifiers (id, display_name, last_seen_at)
                    VALUES ($1, $2, now())
                    ON CONFLICT (id)
                    DO UPDATE SET last_seen_at = now()
                    "#,
                )
                .bind(&submission.verifier_id)
                .bind(&submission.verifier_id)
                .execute(pool)
                .await?;

                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO verifier_results (
                        verifier_id,
                        network,
                        wasm_hash,
                        contract_id,
                        status,
                        image_trust_level,
                        result_payload,
                        signature,
                        error_summary,
                        checked_at
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, now())
                    ON CONFLICT (verifier_id, network, wasm_hash)
                    DO UPDATE SET
                        contract_id = EXCLUDED.contract_id,
                        status = EXCLUDED.status,
                        image_trust_level = EXCLUDED.image_trust_level,
                        result_payload = EXCLUDED.result_payload,
                        signature = EXCLUDED.signature,
                        error_summary = EXCLUDED.error_summary,
                        checked_at = now()
                    "#,
                )
                .bind(&submission.verifier_id)
                .bind(network_to_db(submission.network))
                .bind(&submission.wasm_hash)
                .bind(&submission.contract_id)
                .bind(status_to_db(submission.status))
                .bind(image_trust_level_to_db(submission.image_trust_level))
                .bind(submission.result_payload)
                .bind(&submission.signature)
                .bind(&submission.error_summary)
                .execute(pool)
                .await?;

                Ok(VerifierResult {
                    verifier_id: submission.verifier_id,
                    status: submission.status,
                    image_trust_level: submission.image_trust_level,
                    checked_at: Utc::now(),
                    error_summary: submission.error_summary,
                })
            }
        }
    }

    pub async fn verifier_results_for_wasm(
        &self,
        network: Network,
        wasm_hash: &str,
    ) -> Result<Vec<VerifierResult>> {
        match self {
            VerificationStore::InMemory(store) => {
                let checked_at = Utc::now();
                Ok(store
                    .verifier_results
                    .read()
                    .await
                    .iter()
                    .filter(|result| result.network == network && result.wasm_hash == wasm_hash)
                    .map(|result| VerifierResult {
                        verifier_id: result.verifier_id.clone(),
                        status: result.status,
                        image_trust_level: result.image_trust_level,
                        checked_at,
                        error_summary: result.error_summary.clone(),
                    })
                    .collect())
            }
            VerificationStore::Postgres(pool) => {
                let rows = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT verifier_id, status, image_trust_level, checked_at, error_summary
                    FROM verifier_results
                    WHERE network = $1 AND wasm_hash = $2
                    ORDER BY checked_at DESC
                    "#,
                )
                .bind(network_to_db(network))
                .bind(wasm_hash)
                .fetch_all(pool)
                .await?;

                rows.into_iter()
                    .map(|row| {
                        Ok(VerifierResult {
                            verifier_id: row.try_get("verifier_id")?,
                            status: db_to_status(row.try_get::<String, _>("status")?.as_str())?,
                            image_trust_level: db_to_image_trust_level(
                                row.try_get::<String, _>("image_trust_level")?.as_str(),
                            )?,
                            checked_at: row.try_get("checked_at")?,
                            error_summary: row.try_get("error_summary")?,
                        })
                    })
                    .collect()
            }
        }
    }

    pub async fn record_build_run(&self, input: BuildRunInput) -> Result<()> {
        match self {
            VerificationStore::InMemory(store) => {
                store.build_runs.write().await.push(BuildRunRecord {
                    verification_request_id: input.verification_request_id,
                    build_image: input.build_image,
                    build_image_digest: input.build_image_digest,
                    build_options: input.build_options,
                    output_wasm_hash: input.output_wasm_hash,
                    status: input.status,
                    log_summary: input.log_summary,
                    error_summary: input.error_summary,
                    recorded_at: Utc::now(),
                });
                Ok(())
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO build_runs (
                        verification_request_id,
                        build_image,
                        build_image_digest,
                        build_options,
                        output_wasm_hash,
                        status,
                        log_summary,
                        error_summary,
                        started_at,
                        completed_at
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now(), now())
                    "#,
                )
                .bind(input.verification_request_id)
                .bind(input.build_image)
                .bind(input.build_image_digest)
                .bind(input.build_options)
                .bind(input.output_wasm_hash)
                .bind(status_to_db(input.status))
                .bind(input.log_summary)
                .bind(input.error_summary)
                .execute(pool)
                .await?;

                Ok(())
            }
        }
    }

    /// Returns the most recent build run for a verification request as JSON.
    /// This is what lets API consumers see the rebuilt wasm hash and build log
    /// summary, which is essential for understanding a `mismatch` or `failed`.
    pub async fn latest_build_run(&self, verification_request_id: Uuid) -> Result<Option<Value>> {
        match self {
            VerificationStore::InMemory(store) => {
                let run = store
                    .build_runs
                    .read()
                    .await
                    .iter()
                    .filter(|run| run.verification_request_id == verification_request_id)
                    .max_by_key(|run| run.recorded_at)
                    .map(|run| {
                        json!({
                            "build_image": run.build_image,
                            "build_image_digest": run.build_image_digest,
                            "build_options": run.build_options,
                            "output_wasm_hash": run.output_wasm_hash,
                            "status": run.status,
                            "log_summary": run.log_summary,
                            "error_summary": run.error_summary,
                            "recorded_at": run.recorded_at,
                        })
                    });

                Ok(run)
            }
            VerificationStore::Postgres(pool) => {
                let row = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT
                        build_image,
                        build_image_digest,
                        build_options,
                        output_wasm_hash,
                        status,
                        log_summary,
                        error_summary,
                        completed_at
                    FROM build_runs
                    WHERE verification_request_id = $1
                    ORDER BY completed_at DESC NULLS LAST, id DESC
                    LIMIT 1
                    "#,
                )
                .bind(verification_request_id)
                .fetch_optional(pool)
                .await?;

                let Some(row) = row else {
                    return Ok(None);
                };

                let status = db_to_status(row.try_get::<String, _>("status")?.as_str())?;

                Ok(Some(json!({
                    "build_image": row.try_get::<Option<String>, _>("build_image")?,
                    "build_image_digest": row.try_get::<Option<String>, _>("build_image_digest")?,
                    "build_options": row.try_get::<Option<String>, _>("build_options")?,
                    "output_wasm_hash": row.try_get::<Option<String>, _>("output_wasm_hash")?,
                    "status": status,
                    "log_summary": row.try_get::<Option<String>, _>("log_summary")?,
                    "error_summary": row.try_get::<Option<String>, _>("error_summary")?,
                    "recorded_at": row.try_get::<Option<DateTime<Utc>>, _>("completed_at")?,
                })))
            }
        }
    }

    pub async fn upsert_attestation_result(
        &self,
        input: AttestationResultInput,
    ) -> Result<AttestationResult> {
        match self {
            VerificationStore::InMemory(store) => {
                let result = AttestationResult {
                    status: input.status,
                    source_repo: input.source_repo,
                    source_rev: input.source_rev,
                    builder_id: input.builder_id,
                    checked_at: Some(Utc::now()),
                    error_summary: input.error_summary,
                };
                store.attestation_results.write().await.push((
                    input.network,
                    input.wasm_hash,
                    result.clone(),
                ));
                Ok(result)
            }
            VerificationStore::Postgres(pool) => {
                sqlx::query::query::<Postgres>(
                    r#"
                    INSERT INTO attestation_results (
                        network,
                        wasm_hash,
                        source_repo,
                        source_rev,
                        builder_id,
                        subject_digest,
                        status,
                        error_summary,
                        checked_at
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now())
                    ON CONFLICT (network, wasm_hash, source_repo)
                    DO UPDATE SET
                        source_rev = EXCLUDED.source_rev,
                        builder_id = EXCLUDED.builder_id,
                        subject_digest = EXCLUDED.subject_digest,
                        status = EXCLUDED.status,
                        error_summary = EXCLUDED.error_summary,
                        checked_at = now()
                    "#,
                )
                .bind(network_to_db(input.network))
                .bind(&input.wasm_hash)
                .bind(&input.source_repo)
                .bind(&input.source_rev)
                .bind(&input.builder_id)
                .bind(&input.subject_digest)
                .bind(attestation_status_to_db(input.status))
                .bind(&input.error_summary)
                .execute(pool)
                .await?;

                Ok(AttestationResult {
                    status: input.status,
                    source_repo: input.source_repo,
                    source_rev: input.source_rev,
                    builder_id: input.builder_id,
                    checked_at: Some(Utc::now()),
                    error_summary: input.error_summary,
                })
            }
        }
    }

    pub async fn latest_attestation_result(
        &self,
        network: Network,
        wasm_hash: &str,
    ) -> Result<Option<AttestationResult>> {
        match self {
            VerificationStore::InMemory(store) => {
                let latest = store
                    .attestation_results
                    .read()
                    .await
                    .iter()
                    .filter(|(stored_network, stored_wasm_hash, _)| {
                        *stored_network == network && stored_wasm_hash == wasm_hash
                    })
                    .map(|(_, _, result)| result.clone())
                    .next_back();

                Ok(latest)
            }
            VerificationStore::Postgres(pool) => {
                let row = sqlx::query::query::<Postgres>(
                    r#"
                    SELECT source_repo, source_rev, builder_id, status, error_summary, checked_at
                    FROM attestation_results
                    WHERE network = $1 AND wasm_hash = $2
                    ORDER BY checked_at DESC
                    LIMIT 1
                    "#,
                )
                .bind(network_to_db(network))
                .bind(wasm_hash)
                .fetch_optional(pool)
                .await?;

                match row {
                    Some(row) => {
                        let status =
                            db_to_attestation_status(row.try_get::<String, _>("status")?.as_str())?;

                        Ok(Some(AttestationResult {
                            status,
                            source_repo: row.try_get("source_repo")?,
                            source_rev: row.try_get("source_rev")?,
                            builder_id: row.try_get("builder_id")?,
                            checked_at: row.try_get("checked_at")?,
                            error_summary: row.try_get("error_summary")?,
                        }))
                    }
                    None => Ok(None),
                }
            }
        }
    }
}

async fn latest_verification_for_contract(
    pool: &PgPool,
    network: Network,
    contract_id: &str,
) -> Result<Option<VerificationRequest>> {
    let row = sqlx::query::query::<Postgres>(
        r#"
        SELECT
            id,
            network,
            contract_id,
            wasm_hash,
            status,
            sep58_metadata,
            error_summary,
            created_at
        FROM verification_requests
        WHERE network = $1 AND contract_id = $2
        ORDER BY created_at DESC
        LIMIT 1
        "#,
    )
    .bind(network_to_db(network))
    .bind(contract_id)
    .fetch_optional(pool)
    .await?;

    row.map(row_to_verification_request).transpose()
}

async fn latest_verification_for_wasm(
    pool: &PgPool,
    network: Network,
    wasm_hash: &str,
) -> Result<Option<VerificationRequest>> {
    let row = sqlx::query::query::<Postgres>(
        r#"
        SELECT
            id,
            network,
            contract_id,
            wasm_hash,
            status,
            sep58_metadata,
            error_summary,
            created_at
        FROM verification_requests
        WHERE network = $1 AND wasm_hash = $2
        ORDER BY created_at DESC
        LIMIT 1
        "#,
    )
    .bind(network_to_db(network))
    .bind(wasm_hash)
    .fetch_optional(pool)
    .await?;

    row.map(row_to_verification_request).transpose()
}

fn row_to_verification_request(row: PgRow) -> Result<VerificationRequest> {
    let metadata_value: Value = row.try_get("sep58_metadata")?;
    let sep58_metadata = serde_json::from_value::<Sep58Metadata>(metadata_value)?;

    Ok(VerificationRequest {
        id: row.try_get("id")?,
        network: db_to_network(row.try_get::<String, _>("network")?.as_str())?,
        contract_id: row.try_get("contract_id")?,
        wasm_hash: row.try_get("wasm_hash")?,
        source_mode: sep58_metadata.infer_source_mode(),
        sep58_metadata,
        status: db_to_status(row.try_get::<String, _>("status")?.as_str())?,
        error_summary: row.try_get("error_summary")?,
        created_at: row.try_get::<DateTime<Utc>, _>("created_at")?,
    })
}

fn effective_image_trust_level(record: &ImageTrustRecord) -> ImageTrustLevel {
    if record.revoked {
        ImageTrustLevel::Revoked
    } else if record.allowlisted {
        record.trust_level
    } else {
        ImageTrustLevel::Unknown
    }
}

fn network_to_db(network: Network) -> &'static str {
    match network {
        Network::Mainnet => "mainnet",
        Network::Testnet => "testnet",
    }
}

fn db_to_network(value: &str) -> Result<Network> {
    match value {
        "mainnet" => Ok(Network::Mainnet),
        "testnet" => Ok(Network::Testnet),
        _ => anyhow::bail!("unknown network: {value}"),
    }
}

fn status_to_db(status: VerificationStatus) -> &'static str {
    match status {
        VerificationStatus::Queued => "queued",
        VerificationStatus::Running => "running",
        VerificationStatus::Verified => "verified",
        VerificationStatus::Mismatch => "mismatch",
        VerificationStatus::Failed => "failed",
        VerificationStatus::UnsupportedSource => "unsupported_source",
        VerificationStatus::PrivateSourcePendingAuditor => "private_source_pending_auditor",
    }
}

fn db_to_status(value: &str) -> Result<VerificationStatus> {
    match value {
        "queued" => Ok(VerificationStatus::Queued),
        "running" => Ok(VerificationStatus::Running),
        "verified" => Ok(VerificationStatus::Verified),
        "mismatch" => Ok(VerificationStatus::Mismatch),
        "failed" => Ok(VerificationStatus::Failed),
        "unsupported_source" => Ok(VerificationStatus::UnsupportedSource),
        "private_source_pending_auditor" => Ok(VerificationStatus::PrivateSourcePendingAuditor),
        _ => anyhow::bail!("unknown verification status: {value}"),
    }
}

fn image_trust_level_to_db(level: ImageTrustLevel) -> &'static str {
    match level {
        ImageTrustLevel::Unknown => "unknown",
        ImageTrustLevel::PublicAuditable => "public_auditable",
        ImageTrustLevel::SdfTrusted => "sdf_trusted",
        ImageTrustLevel::Revoked => "revoked",
    }
}

fn db_to_image_trust_level(value: &str) -> Result<ImageTrustLevel> {
    match value {
        "unknown" => Ok(ImageTrustLevel::Unknown),
        "public_auditable" => Ok(ImageTrustLevel::PublicAuditable),
        "sdf_trusted" => Ok(ImageTrustLevel::SdfTrusted),
        "revoked" => Ok(ImageTrustLevel::Revoked),
        _ => anyhow::bail!("unknown image trust level: {value}"),
    }
}

fn attestation_status_to_db(status: AttestationStatus) -> &'static str {
    match status {
        AttestationStatus::NotChecked => "not_checked",
        AttestationStatus::Valid => "valid",
        AttestationStatus::Invalid => "invalid",
        AttestationStatus::Unavailable => "unavailable",
    }
}

fn db_to_attestation_status(value: &str) -> Result<AttestationStatus> {
    match value {
        "not_checked" => Ok(AttestationStatus::NotChecked),
        "valid" => Ok(AttestationStatus::Valid),
        "invalid" => Ok(AttestationStatus::Invalid),
        "unavailable" => Ok(AttestationStatus::Unavailable),
        _ => anyhow::bail!("unknown attestation status: {value}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn returns_multi_verifier_disagreement_for_same_wasm() {
        let store = VerificationStore::in_memory();
        let wasm_hash = "a".repeat(64);

        for (verifier_id, status) in [
            ("local-verifier", VerificationStatus::Verified),
            ("external-verifier", VerificationStatus::Mismatch),
        ] {
            store
                .upsert_verifier_result(VerifierResultSubmission {
                    verifier_id: verifier_id.to_owned(),
                    network: Network::Testnet,
                    wasm_hash: wasm_hash.clone(),
                    contract_id: Some("C".repeat(56)),
                    status,
                    image_trust_level: ImageTrustLevel::SdfTrusted,
                    result_payload: json!({}),
                    signature: None,
                    error_summary: None,
                })
                .await
                .expect("upsert verifier result");
        }

        let results = store
            .verifier_results_for_wasm(Network::Testnet, &wasm_hash)
            .await
            .expect("verifier results");

        assert_eq!(results.len(), 2);
        assert!(results
            .iter()
            .any(|result| result.status == VerificationStatus::Verified));
        assert!(results
            .iter()
            .any(|result| result.status == VerificationStatus::Mismatch));
    }
}
