# API Reference

Base path: `/v1`

All responses are JSON. Query endpoints are intended to remain public and free.
Write endpoints support optional `x-api-key` protection via `STELLAR_RFS_WRITE_API_KEY`
and a simple per-process rate limit via `STELLAR_RFS_WRITE_RATE_LIMIT_PER_MINUTE`.

## Submit Auto Verification From Contract ID

`POST /v1/verifications/auto`

Preferred RFS-ready MVP flow. The backend:

1. Reads `contract_id` from Stellar RPC.
2. Resolves the on-chain Wasm hash.
3. Fetches the on-chain Wasm bytes.
4. Parses SEP-58 `contractmetav0` metadata from the Wasm.
5. Infers the source mode and queues verification.

Request:

```json
{
  "network": "testnet",
  "contract_id": "C...",
  "sep58_metadata": {
    "source_path": "optional/service-extension",
    "wasm_output": "optional/service-extension"
  }
}
```

Rules:

- Metadata inside the Wasm is authoritative.
- Submission metadata may fill missing fields or service-extension fields.
- Conflicting submitted metadata returns `400`.
- If the Wasm has no SEP-58 metadata, the endpoint returns a clear manual-source error.
- If metadata only has `source_sha256`, the request becomes `private_source_pending_auditor`.

Response:

```json
{
  "verification_id": "uuid",
  "status": "queued",
  "polling_url": "/v1/verifications/uuid",
  "network": "testnet",
  "contract_id": "C...",
  "wasm_hash": "64_char_sha256_hex",
  "source_mode": "public_git",
  "sep58_metadata": {}
}
```

## Submit Verification

`POST /v1/verifications`

Creates a queued verification request. The background worker processes queued requests asynchronously.

Required fields:

- `network`: `mainnet` or `testnet`
- `contract_id` or `wasm_hash`
- `source_mode`: `public_git`, `hosted_tarball`, `ipfs`, or `content_addressed_private`
- `sep58_metadata`

Public Git example:

```json
{
  "network": "testnet",
  "wasm_hash": "0000000000000000000000000000000000000000000000000000000000000000",
  "source_mode": "public_git",
  "sep58_metadata": {
    "bldimg": "stellar/stellar-cli:latest",
    "bldopt": "cargo build --target wasm32v1-none --release --locked",
    "wasm_output": "target/wasm32v1-none/release/contract.wasm",
    "source_repo": "https://github.com/example/contract",
    "source_rev": "<full-commit-sha>"
  }
}
```

## Submit GitHub Verification For MVP UI

`POST /v1/verifications/github`

This convenience endpoint defaults to Testnet and only requires:

```json
{
  "contract_id": "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM",
  "source_repo": "https://github.com/example/contract"
}
```

The service resolves the GitHub default branch HEAD to a full commit SHA before
queueing. Optional advanced fields are `source_rev`, `source_path`,
`wasm_output`, `build_image`, and `build_command`.

For multi-contract repositories, the worker hashes the final Wasm artifacts and
selects the artifact matching the on-chain hash.

See [MVP UI integration](mvp-ui-integration.md) for the frontend flow.

Response:

```json
{
  "verification_id": "uuid",
  "status": "queued",
  "polling_url": "/v1/verifications/uuid"
}
```

## Upload Source Artifact

`POST /v1/source-artifacts`

Multipart form upload for `.tar.gz` or `.tar` source archives.

Input field:

- `file`: source tarball

Response:

```json
{
  "source_sha256": "64_char_sha256_hex",
  "source_uri": "rfs://sources/64_char_sha256_hex",
  "size_bytes": 12345
}
```

The backend stores local dev artifacts at `.local-test/source-artifacts/{sha256}.tar.gz`.
The worker can verify uploaded source through `POST /v1/verifications` using
`source_mode: "hosted_tarball"` and `sep58_metadata.source_uri: "rfs://sources/{sha256}"`.

Tarball safety checks reject path traversal, symlinks/hard links, unsupported entry types,
too many entries, and excessive unpacked size.

## Query Verification Request

`GET /v1/verifications/{id}`

Returns the stored verification request plus RFS-ready public fields:

- `status`
- `source_mode`
- `sep58_metadata`
- `source_artifact`
- `build_metadata`
- `image_trust_level`
- `attestation`
- `verifier_results`
- `latest_build_run`

`wasm_hash` must be exactly 64 hexadecimal characters. Uppercase input is
accepted and normalized to lowercase.

`sep58_metadata.wasm_output` is an optional Stellar RFS extension. It is a safe
relative path to the expected `.wasm` artifact. Set it when a repository can
produce more than one Wasm file.

## Query Contract

`GET /v1/contracts/{network}/{contract_id}`

Returns the known contract Wasm hash, latest verification request, latest build metadata,
SEP-55 attestation signal, image trust level, source artifact, and per-verifier results.

## Query Wasm

`GET /v1/wasm/{network}/{wasm_hash}`

Returns the latest verification, contract ID if known, SEP-55 attestation signal,
source artifact, build metadata, image trust level, and per-verifier results for a Wasm hash.

## List Verifiers

`GET /v1/verifiers`

Returns known verifier identities.

## Register Verifier

`POST /v1/verifiers`

Registers or updates a verifier identity before it submits results.

```json
{
  "id": "external-verifier",
  "display_name": "External Verifier",
  "public_key": null,
  "homepage_url": "https://example.com"
}
```

## Submit Verifier Result

`POST /v1/verifier-results`

Allows a registered independent verifier to publish a result for a deployed Wasm hash.
Dev mode allows unsigned results by default. Set
`STELLAR_RFS_ALLOW_UNSIGNED_VERIFIER_RESULTS=false` to require `signature`.

```json
{
  "verifier_id": "external-verifier",
  "network": "testnet",
  "wasm_hash": "64_char_sha256_hex",
  "contract_id": "optional_contract_id",
  "status": "verified",
  "image_trust_level": "sdf_trusted",
  "result_payload": {},
  "signature": null,
  "error_summary": null
}
```

## Upsert Image Trust Record

`POST /v1/image-trust-records`

Registers or updates a build image trust signal.

```json
{
  "image_reference": "stellar/stellar-cli:latest",
  "image_digest": null,
  "trust_level": "sdf_trusted",
  "allowlisted": true,
  "revoked": false,
  "provenance_url": "https://example.com/provenance"
}
```
