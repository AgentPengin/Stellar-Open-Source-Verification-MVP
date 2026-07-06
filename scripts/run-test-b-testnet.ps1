param(
    [string]$ApiBaseUrl = "http://127.0.0.1:8080",
    [string]$Identity = "stellar-rfs-tester",
    [int]$TimeoutSeconds = 900
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$configPath = Join-Path $projectRoot ".local-test\test-a-config.json"

if (-not (Test-Path -LiteralPath $configPath)) {
    throw "The sample is not prepared. Run .\scripts\prepare-test-a.ps1 first."
}

try {
    $health = Invoke-RestMethod "$ApiBaseUrl/healthz"
} catch {
    throw "Cannot reach the service at $ApiBaseUrl. Start it with .\scripts\start-local-service.ps1 in another PowerShell window."
}
if ($health.status -ne "ok") {
    throw "The service health check did not return status=ok."
}

if (-not (Get-Command stellar -ErrorAction SilentlyContinue)) {
    throw "Stellar CLI is not installed or is not available in PATH."
}

$config = Get-Content -Raw -Encoding UTF8 -LiteralPath $configPath | ConvertFrom-Json
if (-not (Test-Path -LiteralPath $config.built_wasm_path)) {
    throw "The sample Wasm file is missing. Run .\scripts\prepare-test-a.ps1 again."
}

Write-Host "1/4 Checking the testnet identity '$Identity'..."
$identityAddress = $null
try {
    $identityAddress = stellar keys address $Identity 2>$null
} catch {
    $identityAddress = $null
}
if (-not $identityAddress) {
    stellar keys generate $Identity --network testnet --fund
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to create and fund the Stellar testnet identity '$Identity'."
    }
    $identityAddress = stellar keys address $Identity
}
Write-Host "Testnet account: $identityAddress"

Write-Host "2/4 Deploying the exact prepared Wasm bytes to Stellar testnet..."
$contractId = stellar contract deploy `
    --wasm $config.built_wasm_path `
    --source $Identity `
    --network testnet `
    --optimize=false `
    --quiet
if ($LASTEXITCODE -ne 0 -or -not $contractId) {
    throw "The contract could not be deployed to Stellar testnet."
}
$contractId = ($contractId | Select-Object -Last 1).Trim()
Write-Host "Contract ID: $contractId"

Write-Host "3/4 Submitting verification using contract_id only..."
$body = @{
    network = "testnet"
    contract_id = $contractId
    source_mode = "public_git"
    sep58_metadata = @{
        bldimg = $config.image_tag
        bldopt = "cargo build --target wasm32v1-none --release --locked"
        wasm_output = $config.wasm_output
        source_repo = $config.source_repo
        source_rev = $config.source_rev
    }
} | ConvertTo-Json -Depth 5

$submission = Invoke-RestMethod `
    -Method Post `
    -Uri "$ApiBaseUrl/v1/verifications" `
    -ContentType "application/json" `
    -Body $body
Write-Host "Verification ID: $($submission.verification_id)"

Write-Host "4/4 Waiting for RPC lookup and rebuild verification..."
$deadline = (Get-Date).AddSeconds($TimeoutSeconds)
$lastStatus = $null
do {
    Start-Sleep -Seconds 5
    $result = Invoke-RestMethod "$ApiBaseUrl/v1/verifications/$($submission.verification_id)"
    if ($result.status -ne $lastStatus) {
        Write-Host ("  status = {0}" -f $result.status)
        $lastStatus = $result.status
    }
    if ($result.status -in @("verified", "mismatch", "failed", "unsupported_source")) {
        break
    }
} while ((Get-Date) -lt $deadline)

if ($result.status -notin @("verified", "mismatch", "failed", "unsupported_source")) {
    throw "Test B timed out after $TimeoutSeconds seconds. Last status: $($result.status)"
}

$contractSummary = Invoke-RestMethod "$ApiBaseUrl/v1/contracts/testnet/$contractId"
Write-Host ""
Write-Host "Final status       : $($result.status)"
Write-Host "On-chain Wasm hash : $($contractSummary.current_wasm_hash)"
Write-Host "Rebuilt Wasm hash  : $($result.latest_build_run.output_wasm_hash)"
if ($result.error_summary) {
    Write-Host "Error summary      : $($result.error_summary)"
}
if ($result.latest_build_run.log_summary) {
    Write-Host ""
    Write-Host "Build log summary:"
    Write-Host $result.latest_build_run.log_summary
}

if ($result.status -ne "verified") {
    throw "Test B did not pass. Read error_summary and the build log shown above."
}

Write-Host ""
Write-Host "TEST B PASSED: the service resolved the on-chain Wasm hash and rebuilt identical bytes."
