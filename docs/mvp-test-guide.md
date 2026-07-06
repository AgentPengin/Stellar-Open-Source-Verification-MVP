# Step-By-Step MVP Test Guide

Use this guide when you want the shortest practical confidence check.

## 1. Validate The Code

```powershell
Set-Location "D:\A-star\Stellar RFS"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit
```

`cargo audit` may report warnings. A vulnerability-level failure should be
fixed before submission.

## 2. Start The Backend

```powershell
Copy-Item .env.example .env -Force
.\scripts\start-local-service.ps1
```

Expected API URL:

```text
http://127.0.0.1:8080
```

## 3. Start The UI

Open a second PowerShell:

```powershell
Set-Location "D:\A-star\Stellar RFS"
.\scripts\start-ui.ps1
```

Open:

```text
http://127.0.0.1:4173
```

## 4. Run The Three UI Outcomes

### Verified

Click `Fill Verified sample`, then `Verify contract`.

Expected: `VERIFIED`.

### Mismatch

Click `Verify another contract`, then `Fill Mismatch sample`, then
`Verify contract`.

Expected: `MISMATCH`.

### Failed

Click `Verify another contract`, then `Fill Failed sample`, then
`Verify contract`.

Expected: `FAILED`.

## 5. Test Your Own Contract

To avoid accidental mismatches:

1. Commit the contract source and `Cargo.lock`.
2. Push the exact commit to a public repository.
3. Build and deploy the Wasm from that commit.
4. Enter the Contract ID in the UI.
5. Enter the source repository.
6. In advanced options, enter the exact 40-character commit SHA.
7. Set `Source directory` if the contract is inside a monorepo.

Expected: `VERIFIED` if the deployed Wasm was built from the submitted source.

## 6. Stop The Demo

Press `Ctrl+C` in both backend and UI terminal windows.
