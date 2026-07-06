# Testnet Testing Guide

This guide explains how to validate the MVP from local checks to a real Stellar
Testnet verification.

## What The Service Verifies

A Soroban contract is deployed as Wasm. The verifier checks whether a submitted
source tree rebuilds to the same Wasm hash that is deployed on Stellar.

Result meanings:

- `verified`: rebuilt Wasm hash matches the target Wasm hash.
- `mismatch`: source builds successfully, but the hash is different.
- `failed`: the verifier could not clone, download, build, or resolve data.

## Prerequisites

Install:

- Docker Desktop
- Rust/Cargo
- Git
- Stellar CLI, required only for the live Testnet script

Check tools:

```powershell
docker --version
cargo --version
git --version
stellar --version
```

If Stellar CLI is missing:

```powershell
cargo install --locked stellar-cli
```

## Prepare The Project

```powershell
Set-Location "D:\A-star\Stellar RFS"
Copy-Item .env.example .env -Force
```

Start Docker Desktop before running rebuild verification.

## Source Checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all checks pass.

## Start The API

Open PowerShell window 1:

```powershell
Set-Location "D:\A-star\Stellar RFS"
.\scripts\start-local-service.ps1
```

The default mode uses the in-memory store. PostgreSQL and Redis are optional.

Health check from PowerShell window 2:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/healthz
```

Expected:

```json
{"status":"ok"}
```

## Test A: Local Rebuild Verification

This test does not use Stellar. It verifies the API, worker, Git checkout,
Docker rebuild, Wasm discovery, and hash comparison.

```powershell
.\scripts\prepare-test-a.ps1
.\scripts\run-test-a.ps1
```

Expected final output:

```text
Final status       : verified
TEST A PASSED
```

## Test B: Live Stellar Testnet Verification

Run this after Test A passes.

```powershell
.\scripts\run-test-b-testnet.ps1
```

The script:

1. Creates or reuses a Testnet identity.
2. Funds it through Friendbot.
3. Deploys the sample Wasm to Testnet.
4. Submits a verification request with only the Contract ID.
5. Lets the backend resolve the on-chain Wasm hash through Soroban RPC.
6. Rebuilds the source and compares hashes.

Expected final output:

```text
Final status       : verified
TEST B PASSED
```

## Query A Verification

```powershell
$id = "<VERIFICATION_ID>"
Invoke-RestMethod "http://127.0.0.1:8080/v1/verifications/$id"
```

Important fields:

- `status`
- `wasm_hash`
- `sep58_metadata`
- `latest_build_run.output_wasm_hash`
- `error_summary`

## Troubleshooting

If port 8080 is already in use:

```powershell
Get-Process stellar-rfs-api -ErrorAction SilentlyContinue | Stop-Process -Force
```

If PostgreSQL connection fails, keep local demo mode by commenting this line in
`.env`:

```env
# STELLAR_RFS_DATABASE_URL=postgres://stellar_rfs:stellar_rfs@localhost:5432/stellar_rfs
```

If Docker is not running, start Docker Desktop and retry the verification.
