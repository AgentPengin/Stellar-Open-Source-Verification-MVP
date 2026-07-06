# UI Demo Guide

This guide is for running the browser demo from start to finish.

## What The UI Demonstrates

The UI shows how a developer or judge can submit a deployed Soroban contract and
see whether the source rebuilds to the same Wasm hash.

Main outcomes:

- `VERIFIED`: source matches the deployed contract.
- `MISMATCH`: source builds, but it is not the deployed contract.
- `FAILED`: verification could not finish.

## Start Backend

```powershell
Set-Location "D:\A-star\Stellar RFS"
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

Health check:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/healthz
```

Expected:

```json
{"status":"ok"}
```

## Start UI

Open another PowerShell:

```powershell
Set-Location "D:\A-star\Stellar RFS"
.\scripts\start-ui.ps1
```

Open:

```text
http://127.0.0.1:4173
```

## Demo Verified

1. Click `Fill Verified sample`.
2. Click `Verify contract`.
3. Wait for the final result.

Expected:

- Badge: `VERIFIED`
- On-chain Wasm hash equals rebuilt Wasm hash.

## Demo Mismatch

1. Click `Verify another contract`.
2. Click `Fill Mismatch sample`.
3. Click `Verify contract`.

Expected:

- Badge: `MISMATCH`
- On-chain Wasm hash differs from rebuilt Wasm hash.

This is a successful negative test.

## Demo Failed

1. Click `Verify another contract`.
2. Click `Fill Failed sample`.
3. Click `Verify contract`.

Expected:

- Badge: `FAILED`
- Error details explain why verification could not finish.

## Contract ID Only Mode

Use `Contract ID only (SEP-58 auto)` when a contract Wasm includes SEP-58
metadata.

If metadata is present and complete, the backend can discover the source and
queue verification without requiring a manual GitHub link.

If metadata is missing, the UI asks for fallback source submission:

- GitHub shortcut
- Public Git repo
- Hosted tarball URL
- Uploaded tarball
- IPFS source

## Common Issues

### Port 8080 Is Already In Use

```powershell
Get-Process stellar-rfs-api -ErrorAction SilentlyContinue | Stop-Process -Force
```

Then restart the backend.

### PostgreSQL Connection Failed

For local demo mode, keep this line commented in `.env`:

```env
# STELLAR_RFS_DATABASE_URL=postgres://stellar_rfs:stellar_rfs@localhost:5432/stellar_rfs
```

### Docker Is Not Running

Start Docker Desktop and retry the verification.
