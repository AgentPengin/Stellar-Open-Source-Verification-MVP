CREATE TABLE contracts (
    id BIGSERIAL PRIMARY KEY,
    network TEXT NOT NULL CHECK (network IN ('mainnet', 'testnet')),
    contract_id TEXT NOT NULL,
    current_wasm_hash TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (network, contract_id)
);

CREATE TABLE wasm_artifacts (
    id BIGSERIAL PRIMARY KEY,
    network TEXT NOT NULL CHECK (network IN ('mainnet', 'testnet')),
    wasm_hash TEXT NOT NULL,
    contract_id TEXT,
    storage_key TEXT,
    retrieved_from TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (network, wasm_hash)
);

CREATE TABLE source_artifacts (
    id BIGSERIAL PRIMARY KEY,
    source_mode TEXT NOT NULL CHECK (
        source_mode IN (
            'public_git',
            'hosted_tarball',
            'ipfs',
            'content_addressed_private'
        )
    ),
    source_repo TEXT,
    source_rev TEXT,
    tarball_url TEXT,
    ipfs_reference TEXT,
    tarball_sha256 TEXT,
    storage_key TEXT,
    is_public BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        source_mode <> 'content_addressed_private'
        OR tarball_sha256 IS NOT NULL
    )
);

CREATE TABLE verification_requests (
    id UUID PRIMARY KEY,
    network TEXT NOT NULL CHECK (network IN ('mainnet', 'testnet')),
    contract_id TEXT,
    wasm_hash TEXT,
    source_artifact_id BIGINT REFERENCES source_artifacts(id),
    status TEXT NOT NULL CHECK (
        status IN (
            'queued',
            'running',
            'verified',
            'mismatch',
            'failed',
            'unsupported_source',
            'private_source_pending_auditor'
        )
    ),
    sep58_metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    error_summary TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (contract_id IS NOT NULL OR wasm_hash IS NOT NULL)
);

CREATE TABLE build_runs (
    id BIGSERIAL PRIMARY KEY,
    verification_request_id UUID NOT NULL REFERENCES verification_requests(id),
    build_image TEXT,
    build_image_digest TEXT,
    build_options TEXT,
    output_wasm_hash TEXT,
    status TEXT NOT NULL CHECK (
        status IN (
            'queued',
            'running',
            'verified',
            'mismatch',
            'failed',
            'unsupported_source',
            'private_source_pending_auditor'
        )
    ),
    log_summary TEXT,
    error_summary TEXT,
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE verifiers (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    public_key TEXT,
    homepage_url TEXT,
    last_seen_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE verifier_results (
    id BIGSERIAL PRIMARY KEY,
    verifier_id TEXT NOT NULL REFERENCES verifiers(id),
    network TEXT NOT NULL CHECK (network IN ('mainnet', 'testnet')),
    wasm_hash TEXT NOT NULL,
    contract_id TEXT,
    status TEXT NOT NULL CHECK (
        status IN (
            'queued',
            'running',
            'verified',
            'mismatch',
            'failed',
            'unsupported_source',
            'private_source_pending_auditor'
        )
    ),
    image_trust_level TEXT NOT NULL CHECK (
        image_trust_level IN (
            'unknown',
            'public_auditable',
            'sdf_trusted',
            'revoked'
        )
    ),
    result_payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    signature TEXT,
    error_summary TEXT,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (verifier_id, network, wasm_hash)
);

CREATE TABLE image_trust_records (
    id BIGSERIAL PRIMARY KEY,
    image_reference TEXT NOT NULL,
    image_digest TEXT,
    trust_level TEXT NOT NULL CHECK (
        trust_level IN (
            'unknown',
            'public_auditable',
            'sdf_trusted',
            'revoked'
        )
    ),
    allowlisted BOOLEAN NOT NULL DEFAULT false,
    revoked BOOLEAN NOT NULL DEFAULT false,
    provenance_url TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (image_reference, image_digest)
);

CREATE TABLE attestation_results (
    id BIGSERIAL PRIMARY KEY,
    network TEXT NOT NULL CHECK (network IN ('mainnet', 'testnet')),
    wasm_hash TEXT NOT NULL,
    source_repo TEXT,
    source_rev TEXT,
    builder_id TEXT,
    subject_digest TEXT,
    status TEXT NOT NULL CHECK (
        status IN ('not_checked', 'valid', 'invalid', 'unavailable')
    ),
    error_summary TEXT,
    checked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (network, wasm_hash, source_repo)
);

CREATE INDEX idx_verification_requests_target
    ON verification_requests (network, contract_id, wasm_hash);

CREATE INDEX idx_verifier_results_target
    ON verifier_results (network, wasm_hash);

CREATE INDEX idx_attestation_results_target
    ON attestation_results (network, wasm_hash);
