# CONTEXT - Stellar RFS Project

Last updated: 2026-07-06

## Goal

This project implements a hackathon-ready MVP for Soroban contract source
verification on Stellar.

The core idea:

1. Read the deployed contract / Wasm hash from Stellar.
2. Fetch the claimed source code from metadata or user submission.
3. Rebuild the source into `.wasm`.
4. Hash the rebuilt Wasm.
5. Compare rebuilt Wasm hash with on-chain Wasm hash.
6. Return:
   - `verified`: hashes match.
   - `mismatch`: source builds, but hash differs.
   - `failed`: verification could not finish.
   - `unsupported_source`: policy or source mode is unsupported.
   - `private_source_pending_auditor`: only a private source hash is known.

The MVP focuses on SEP-58 rebuild verification. SEP-55/GitHub attestation is
tracked as a separate trust signal, not mixed into the main rebuild status.

## Current Status

The project is now an RFS-ready MVP, not a production-audited service.

Implemented:

- Rust workspace with Axum API.
- In-memory local demo mode by default.
- Optional PostgreSQL persistence when `STELLAR_RFS_DATABASE_URL` is configured.
- Background worker for queued verification requests.
- `POST /v1/verifications/auto`:
  - Contract ID -> Soroban RPC -> Wasm hash / Wasm bytes.
  - Parse SEP-58 `contractmetav0`.
  - Infer source mode.
  - Queue rebuild when metadata is complete.
- `POST /v1/verifications` for standard source submissions.
- `POST /v1/verifications/github` as a UI-friendly GitHub shortcut.
- `POST /v1/source-artifacts` for local content-addressed tarball upload.
- Public query APIs:
  - `GET /v1/verifications/{id}`
  - `GET /v1/contracts/{network}/{contract_id}`
  - `GET /v1/wasm/{network}/{wasm_hash}`
- Source modes:
  - public Git
  - hosted tarball
  - uploaded `rfs://sources/{sha256}` tarball
  - IPFS through configurable gateway
  - private content-addressed source pending auditor
- Build image digest pinning.
- Trusted image allowlist config/API.
- Basic Docker build limits.
- Tarball hardening:
  - rejects path traversal
  - rejects symlinks/hard links
  - limits entry count
  - limits unpacked size
- Multi-verifier result model.
- Static UI v2 with:
  - Contract ID only mode
  - GitHub shortcut
  - generic Git
  - hosted tarball
  - upload tarball
  - IPFS
  - verified/mismatch/failed sample buttons
- Hackathon docs:
  - `docs/hackathon-submission.md`
  - `docs/demo-script.md`
  - `docs/huong-dan-chay-ui-va-test-mvp.md`
  - `docs/huong-dan-test-rfs-ready-mvp.md`

## Important Local Demo Defaults

`.env.example` intentionally keeps PostgreSQL and Redis disabled.

Default local run:

```powershell
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

This starts the API with an in-memory store.

Optional PostgreSQL/Redis mode:

```powershell
docker compose up -d postgres redis
# Then uncomment STELLAR_RFS_DATABASE_URL in .env.
.\scripts\start-local-service.ps1 -UseDependencies
```

If the user sees `failed to connect to PostgreSQL`, check `.env` and comment out
`STELLAR_RFS_DATABASE_URL` for local demo mode.

If the user sees `failed to bind API listener`, port 8080 is already in use:

```powershell
Get-Process stellar-rfs-api -ErrorAction SilentlyContinue | Stop-Process -Force
```

## Main Files

- `crates/domain/src/lib.rs`: domain types and SEP-58 source-mode validation.
- `crates/api/src/main.rs`: API startup, config, store, worker spawn.
- `crates/api/src/routes/verifications.rs`: main API endpoints.
- `crates/api/src/store.rs`: in-memory/Postgres persistence.
- `crates/api/src/worker.rs`: rebuild pipeline and hash comparison.
- `crates/api/src/soroban_rpc.rs`: Contract ID / Wasm resolver.
- `crates/api/src/sep58.rs`: SEP-58 Wasm metadata parser and merge policy.
- `crates/api/src/source_artifacts.rs`: uploaded tarball storage and hardening.
- `stitch_design/stitch_stellar_source_verifier/app`: static UI.
- `scripts/demo-smoke.ps1`: fast API smoke test.

## MVP Demo Flow

Backend:

```powershell
Set-Location "D:\A-star\Stellar RFS"
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

UI:

```powershell
Set-Location "D:\A-star\Stellar RFS"
.\scripts\start-ui.ps1
```

Open:

```text
http://127.0.0.1:4173
```

Smoke test:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\demo-smoke.ps1
```

UI scenarios:

1. `Fill Verified sample` -> expected `VERIFIED`.
2. `Fill Mismatch sample` -> expected `MISMATCH`.
3. `Fill Failed sample` -> expected `FAILED`.
4. `Contract ID only (SEP-58 auto)`:
   - complete metadata -> auto verification
   - missing metadata -> clear manual-source-required message

## Not Production-Ready Yet

These are post-hackathon items:

- Production object storage.
- Distributed queue.
- Strong signed verifier identity.
- Full abuse protection and production rate limiting.
- Production deployment/uptime plan.
- Full security audit.
- Mainnet live regression suite.
- SDF-hosted trusted image allowlist synchronization.

## Guidance For Future Agents

- The user is non-technical. Explain in small concrete steps.
- Do not claim production readiness.
- Prefer hackathon demo reliability over adding large new architecture.
- Before reporting code complete, run:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
