# RFS-Ready MVP Test Guide

This guide focuses on the public API and UI flows required for the hackathon
MVP.

## Verification Modes

The service supports:

1. Contract ID only with SEP-58 metadata auto-discovery.
2. GitHub shortcut for simple demos.
3. Generic public Git repositories.
4. Hosted tarball URL plus SHA-256.
5. Uploaded tarball stored as `rfs://sources/{sha256}`.
6. IPFS source through a configurable gateway.
7. Private content-addressed source pending auditor.

## Start The Backend

```powershell
Set-Location "D:\A-star\Stellar RFS"
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

Check health:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/healthz
```

## Run Fast API Smoke Test

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\demo-smoke.ps1
```

Expected:

```text
Smoke test passed. API surface is ready for hackathon demo.
```

## Start The UI

```powershell
.\scripts\start-ui.ps1
```

Open:

```text
http://127.0.0.1:4173
```

## UI Scenarios

### Verified

1. Click `Fill Verified sample`.
2. Click `Verify contract`.
3. Wait for completion.

Expected: `VERIFIED`, with identical on-chain and rebuilt Wasm hashes.

### Mismatch

1. Click `Verify another contract`.
2. Click `Fill Mismatch sample`.
3. Click `Verify contract`.

Expected: `MISMATCH`, with different on-chain and rebuilt Wasm hashes.

### Failed

1. Click `Verify another contract`.
2. Click `Fill Failed sample`.
3. Click `Verify contract`.

Expected: `FAILED`, with a visible error summary and build/source details.

### Contract ID Only

Use this when the deployed Wasm contains SEP-58 metadata.

1. Select `Contract ID only (SEP-58 auto)`.
2. Enter a Testnet Contract ID.
3. Submit.

If metadata is complete, the backend queues a rebuild automatically. If metadata
is missing, the UI shows a manual-source-required message.

## Public Query APIs

By verification ID:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/v1/verifications/<VERIFICATION_ID>
```

By contract:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/v1/contracts/testnet/<CONTRACT_ID>
```

By Wasm hash:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/v1/wasm/testnet/<WASM_HASH>
```

Expected public fields:

- `status`
- `source_mode`
- `sep58_metadata`
- `source_artifact`
- `build_metadata`
- `image_trust_level`
- `attestation`
- `verifier_results`

## Multi-Verifier Disagreement

Register an external verifier:

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/verifiers `
  -ContentType "application/json" `
  -Body '{"id":"external-verifier","display_name":"External Verifier"}'
```

Submit an external result:

```powershell
Invoke-RestMethod `
  -Method Post `
  -Uri http://127.0.0.1:8080/v1/verifier-results `
  -ContentType "application/json" `
  -Body '{
    "verifier_id": "external-verifier",
    "network": "testnet",
    "wasm_hash": "<WASM_HASH>",
    "status": "mismatch",
    "image_trust_level": "unknown",
    "result_payload": {},
    "signature": null
  }'
```

Query the Wasm summary and inspect `verifier_results`.
