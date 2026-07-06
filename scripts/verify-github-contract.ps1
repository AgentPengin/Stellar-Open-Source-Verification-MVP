param(
    [Parameter(Mandatory = $true)]
    [string]$ContractId,

    [Parameter(Mandatory = $true)]
    [string]$GitHubRepo,

    [string]$ApiBaseUrl = "http://127.0.0.1:8080",
    [string]$SourcePath,
    [string]$WasmOutput,
    [int]$TimeoutSeconds = 900
)

$ErrorActionPreference = "Stop"

try {
    $health = Invoke-RestMethod "$ApiBaseUrl/healthz"
} catch {
    throw "Cannot reach the service at $ApiBaseUrl. Start it with .\scripts\start-local-service.ps1."
}
if ($health.status -ne "ok") {
    throw "The service health check did not return status=ok."
}

$request = @{
    contract_id = $ContractId
    source_repo = $GitHubRepo
}
if ($SourcePath) {
    $request.source_path = $SourcePath
}
if ($WasmOutput) {
    $request.wasm_output = $WasmOutput
}

Write-Host "Submitting GitHub contract verification..."
$submission = Invoke-RestMethod `
    -Method Post `
    -Uri "$ApiBaseUrl/v1/verifications/github" `
    -ContentType "application/json" `
    -Body ($request | ConvertTo-Json)

Write-Host "Verification ID : $($submission.verification_id)"
Write-Host "Locked commit   : $($submission.resolved_source_rev)"
Write-Host "Build image     : $($submission.build_image)"
Write-Host "Build command   : $($submission.build_command)"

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
    throw "Verification timed out after $TimeoutSeconds seconds."
}

Write-Host ""
Write-Host "Final status       : $($result.status)"
Write-Host "On-chain Wasm hash : $($result.wasm_hash)"
Write-Host "Rebuilt Wasm hash  : $($result.latest_build_run.output_wasm_hash)"
if ($result.error_summary) {
    Write-Host "Error summary      : $($result.error_summary)"
}
if ($result.latest_build_run.log_summary) {
    Write-Host ""
    Write-Host "Build log summary:"
    Write-Host $result.latest_build_run.log_summary
}

if ($result.status -notin @("verified", "mismatch")) {
    throw "Verification could not complete. Read error_summary and build log above."
}
