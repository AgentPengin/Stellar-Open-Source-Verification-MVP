# 5-Minute Demo Script

This is the shortest path for judging the MVP.

## Before The Demo

You need:

- Docker Desktop running.
- Rust/Cargo installed.
- Git installed.
- Python 3 installed for the static UI server.

Open PowerShell in the project:

```powershell
Set-Location "D:\A-star\Stellar RFS"
```

## 1. Start The Backend

```powershell
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

Expected:

- API starts at `http://127.0.0.1:8080`.
- Log says it is using in-memory demo mode.
- No PostgreSQL setup is required.

Health check in another PowerShell:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/healthz
```

Expected:

```json
{"status":"ok"}
```

## 2. Run Fast API Smoke Test

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\demo-smoke.ps1
```

Expected:

```text
Smoke test passed. API surface is ready for hackathon demo.
```

This checks the API shape without waiting for a full rebuild.

## 3. Start The UI

Open another PowerShell:

```powershell
Set-Location "D:\A-star\Stellar RFS"
.\scripts\start-ui.ps1
```

Open:

```text
http://127.0.0.1:4173
```

## 4. Demo Verified

In the UI:

1. Click `Fill Verified sample`.
2. Click `Verify contract`.
3. Wait for the result.

Expected:

- Badge: `VERIFIED`
- On-chain Wasm hash equals rebuilt Wasm hash.

The first run can take several minutes because Docker and Rust dependencies may
need to warm up.

## 5. Demo Mismatch

1. Click `Verify another contract`.
2. Click `Fill Mismatch sample`.
3. Click `Verify contract`.

Expected:

- Badge: `MISMATCH`
- On-chain Wasm hash differs from rebuilt Wasm hash.

This is a successful negative test.

## 6. Demo Failed

1. Click `Verify another contract`.
2. Click `Fill Failed sample`.
3. Click `Verify contract`.

Expected:

- Badge: `FAILED`
- Error explains that the source/build path cannot be processed.

This proves the UI and API surface a real failure instead of hiding it.

## 7. Explain Contract-ID-Only Mode

Select `Contract ID only (SEP-58 auto)`.

Explain:

- If the deployed Wasm contains SEP-58 metadata, the backend can find the source
  automatically.
- If the Wasm does not contain metadata, the UI asks for manual fallback source:
  Git, tarball, uploaded tarball, or IPFS.

In plain language:

> SEP-58 is the build instruction note stored inside the contract Wasm.

## 8. Stop The Demo

Press `Ctrl+C` in the backend and UI PowerShell windows.
