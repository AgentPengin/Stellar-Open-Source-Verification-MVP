param(
    [string]$ApiBaseUrl = "http://127.0.0.1:8080",
    [int]$TimeoutSeconds = 900
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$configPath = Join-Path $projectRoot ".local-test\test-a-config.json"

if (-not (Test-Path -LiteralPath $configPath)) {
    throw "Test A is not prepared. Run .\scripts\prepare-test-a.ps1 first."
}

try {
    $health = Invoke-RestMethod "$ApiBaseUrl/healthz"
} catch {
    throw "Cannot reach the service at $ApiBaseUrl. Start it with .\scripts\start-local-service.ps1 in another PowerShell window."
}

if ($health.status -ne "ok") {
    throw "The service health check did not return status=ok."
}

$config = Get-Content -Raw -Encoding UTF8 -LiteralPath $configPath | ConvertFrom-Json
$body = @{
    network = "testnet"
    wasm_hash = $config.wasm_hash
    source_mode = "public_git"
    sep58_metadata = @{
        bldimg = $config.image_tag
        bldopt = "cargo build --target wasm32v1-none --release --locked"
        wasm_output = $config.wasm_output
        source_repo = $config.source_repo
        source_rev = $config.source_rev
    }
} | ConvertTo-Json -Depth 5

Write-Host "Submitting Test A verification..."
$submission = Invoke-RestMethod `
    -Method Post `
    -Uri "$ApiBaseUrl/v1/verifications" `
    -ContentType "application/json" `
    -Body $body

Write-Host "Verification ID: $($submission.verification_id)"
Write-Host "Waiting for the worker to clone, build, and compare hashes..."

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
    throw "Test A timed out after $TimeoutSeconds seconds. Last status: $($result.status)"
}

Write-Host ""
Write-Host "Final status       : $($result.status)"
Write-Host "Target Wasm hash   : $($result.wasm_hash)"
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
    throw "Test A did not pass. Read error_summary and the build log shown above."
}

Write-Host ""
Write-Host "TEST A PASSED: the worker rebuilt the same source and produced the same Wasm hash."
