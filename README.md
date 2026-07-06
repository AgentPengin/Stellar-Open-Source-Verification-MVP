# Contract
Email: agentpengin.work@gmail.com
Phone Number: +84346221804

# Stellar Open Source Verification MVP

Hackathon-ready MVP for Soroban contract source verification on Stellar.

Repository: <https://github.com/AgentPengin/Stellar-Open-Source-Verification-MVP>

This service is intended to support:

- SEP-58 rebuild verification as the primary verification path.
- SEP-55/GitHub Attestation validation as a separate trust signal.
- Public API queries by contract ID or Wasm hash.
- Multi-verifier result aggregation.

## Current Status

RFS-ready MVP:

- Rust workspace.
- Domain model crate.
- Axum API crate.
- Health/version endpoints.
- Verification submission/query endpoints.
- Auto verification endpoint from `Contract ID -> on-chain Wasm -> SEP-58 metadata`.
- Source upload endpoint for content-addressed `rfs://sources/{sha256}` tarballs.
- PostgreSQL migration for the initial data model.
- PostgreSQL-backed verification request persistence when `STELLAR_RFS_DATABASE_URL` is set.
- In-memory verification request fallback when no database URL is configured.
- Background worker that polls queued verification requests.
- Public Git, hosted tarball, uploaded tarball, IPFS, and private source-hash paths.
- SEP-55 GitHub attestation signal recording.
- Multi-verifier result submission and image trust record APIs.
- Static UI v2 with Contract-ID-only mode and manual fallback modes.

## Local Run

Rust is required locally.

```powershell
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

The API loads `.env` automatically. For the local and testnet flows, follow
[docs/testnet-testing-guide.md](docs/testnet-testing-guide.md).
The default `.env.example` uses the in-memory store, so PostgreSQL and Redis are
not required for the hackathon demo.

Optional PostgreSQL/Redis persistence:

```powershell
docker compose up -d postgres redis
# Then uncomment STELLAR_RFS_DATABASE_URL in .env.
cargo run -p stellar-rfs-api
```

Docker self-host path:

```powershell
docker compose up --build
```

The API container mounts `/var/run/docker.sock` so the background worker can run trusted build images for rebuild verification. On Windows, run the Rust binary directly if Docker socket mounting is not available.

Health check:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/healthz
```

Fast API smoke test, without waiting for a full Docker rebuild:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\demo-smoke.ps1
```

Create a queued verification request:

Preferred auto flow:

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/verifications/auto `
  -ContentType 'application/json' `
  -Body '{
    "network": "testnet",
    "contract_id": "C...",
    "sep58_metadata": {
      "source_path": "optional/contract-dir",
      "wasm_output": "optional/path/to/output.wasm"
    }
  }'
```

Manual source flow:

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/verifications `
  -ContentType 'application/json' `
  -Body '{
    "network": "testnet",
    "wasm_hash": "0000000000000000000000000000000000000000000000000000000000000000",
    "source_mode": "public_git",
    "sep58_metadata": {
      "bldimg": "docker.io/stellar/stellar-cli:26.1.0@sha256:84e888c26f6370e1b72d48ab0859fe76e3a6e6e1260d7c7d0205e8bc48dad64f",
      "bldopt": "cargo build --target wasm32v1-none --release --locked",
      "wasm_output": "target/wasm32v1-none/release/hello_soroban.wasm",
      "source_repo": "https://github.com/example/contract",
      "source_rev": "<full-commit-sha>"
    }
  }'
```

Then query the returned `polling_url`:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/v1/verifications/<verification_id>
```

## Implementation Notes

- The service applies migrations at startup when PostgreSQL is configured.
- `GET /v1/contracts/{network}/{contract_id}` and `GET /v1/wasm/{network}/{wasm_hash}` currently return summaries from stored verification requests and artifact rows.
- The background worker polls `queued` requests, fetches source, runs Docker rebuilds, compares Wasm hashes, records build runs, and stores SEP-55 attestation signals.
- Requests can set `sep58_metadata.wasm_output` to identify the exact artifact.
  Without it, the worker accepts exactly one `.wasm` output and rejects
  ambiguous builds.
- Contract ID to Wasm hash resolution queries Soroban RPC (`getLedgerEntries`) first, then falls back to the local `contracts` table. Configure the RPC URLs with `STELLAR_RFS_SOROBAN_RPC_URL_TESTNET` / `STELLAR_RFS_SOROBAN_RPC_URL_MAINNET`.
- Auto verification can also fetch on-chain Wasm bytes and parse SEP-58 metadata before queueing the rebuild.
- Uploaded source tarballs are retained by sha256 under `STELLAR_RFS_SOURCE_ARTIFACT_DIR` and resolved through `rfs://sources/{sha256}`.
- Private source rebuilds can use a local staging directory via `STELLAR_RFS_PRIVATE_SOURCE_DIR`, with tarballs named by `tarball_sha256`.
- Build images are digest-pinned by default. `STELLAR_RFS_REQUIRE_DIGEST_PINNED_BUILD_IMAGE=true` rejects mutable tag-only references, and `STELLAR_RFS_TRUSTED_BUILD_IMAGES` provides a local allowlist for trusted image enforcement.
- Write endpoints can require `x-api-key` via `STELLAR_RFS_WRITE_API_KEY` and have a simple per-process rate limit via `STELLAR_RFS_WRITE_RATE_LIMIT_PER_MINUTE`.

Register an image trust record:

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/image-trust-records `
  -ContentType 'application/json' `
  -Body '{
    "image_reference": "docker.io/stellar/stellar-cli:26.1.0@sha256:84e888c26f6370e1b72d48ab0859fe76e3a6e6e1260d7c7d0205e8bc48dad64f",
    "image_digest": "sha256:84e888c26f6370e1b72d48ab0859fe76e3a6e6e1260d7c7d0205e8bc48dad64f",
    "trust_level": "sdf_trusted",
    "allowlisted": true,
    "revoked": false
  }'
```

## Documentation

- [API reference](docs/api.md)
- [Project submission info](docs/project-submission-info.md)
- [Hackathon submission guide](docs/hackathon-submission.md)
- [5-minute demo script](docs/demo-script.md)
- [RFS-ready MVP test guide](docs/rfs-ready-mvp-test-guide.md)
- [Step-by-step MVP test guide](docs/mvp-test-guide.md)
- [UI demo guide](docs/ui-demo-guide.md)
- [MVP UI integration](docs/mvp-ui-integration.md)
- [Image allowlist policy](docs/image-allowlist-policy.md)
- [Operations runbook](docs/runbook.md)
- [Threat model](docs/threat-model.md)

Submit an independent verifier result:

First register the verifier:

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/verifiers `
  -ContentType 'application/json' `
  -Body '{
    "id": "external-verifier",
    "display_name": "External Verifier"
  }'
```

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/verifier-results `
  -ContentType 'application/json' `
  -Body '{
    "verifier_id": "external-verifier",
    "network": "testnet",
    "wasm_hash": "0000000000000000000000000000000000000000000000000000000000000000",
    "status": "verified",
    "image_trust_level": "sdf_trusted",
    "result_payload": {}
  }'
```
