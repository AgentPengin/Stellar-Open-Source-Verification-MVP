param(
    [string]$ApiBase = "http://127.0.0.1:8080",
    [string]$ApiKey = ""
)

$ErrorActionPreference = "Stop"
$ApiBase = $ApiBase.TrimEnd("/")

$headers = @{}
if ($ApiKey.Trim()) {
    $headers["x-api-key"] = $ApiKey.Trim()
}

function Invoke-RfsJson {
    param(
        [Parameter(Mandatory = $true)][string]$Method,
        [Parameter(Mandatory = $true)][string]$Path,
        [object]$Body = $null
    )

    $parameters = @{
        Method = $Method
        Uri = "$ApiBase$Path"
        Headers = $headers
    }

    if ($null -ne $Body) {
        $parameters["ContentType"] = "application/json"
        $parameters["Body"] = ($Body | ConvertTo-Json -Depth 12)
    }

    Invoke-RestMethod @parameters
}

function Assert-Equal {
    param(
        [object]$Actual,
        [object]$Expected,
        [string]$Message
    )

    if ($Actual -ne $Expected) {
        throw "$Message Expected '$Expected', got '$Actual'."
    }
}

function Assert-True {
    param(
        [bool]$Condition,
        [string]$Message
    )

    if (-not $Condition) {
        throw $Message
    }
}

function Assert-HasProperty {
    param(
        [object]$Object,
        [string]$Property,
        [string]$Message
    )

    if (-not ($Object.PSObject.Properties.Name -contains $Property)) {
        throw $Message
    }
}

Write-Host "1/5 Health check..." -ForegroundColor Cyan
$health = Invoke-RestMethod -Method Get -Uri "$ApiBase/healthz"
Assert-Equal $health.status "ok" "Backend health check failed."

Write-Host "2/5 Private source pending flow..." -ForegroundColor Cyan
$wasmHash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
$sourceSha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
$verification = Invoke-RfsJson -Method Post -Path "/v1/verifications" -Body @{
    network = "testnet"
    wasm_hash = $wasmHash
    source_mode = "content_addressed_private"
    sep58_metadata = @{
        source_sha256 = $sourceSha
    }
}
Assert-Equal $verification.status "private_source_pending_auditor" "Private-source pending flow failed."

$verificationDetail = Invoke-RfsJson -Method Get -Path "/v1/verifications/$($verification.verification_id)"
Assert-Equal $verificationDetail.status "private_source_pending_auditor" "Verification detail status mismatch."
Assert-Equal $verificationDetail.source_mode "content_addressed_private" "Verification detail source_mode mismatch."

Write-Host "3/5 Multi-verifier disagreement API..." -ForegroundColor Cyan
Invoke-RfsJson -Method Post -Path "/v1/verifiers" -Body @{
    id = "external-smoke-verifier"
    display_name = "External Smoke Verifier"
} | Out-Null

Invoke-RfsJson -Method Post -Path "/v1/verifier-results" -Body @{
    verifier_id = "external-smoke-verifier"
    network = "testnet"
    wasm_hash = $wasmHash
    status = "mismatch"
    image_trust_level = "unknown"
    result_payload = @{}
    signature = $null
    error_summary = "smoke-test disagreement"
} | Out-Null

$wasmSummary = Invoke-RfsJson -Method Get -Path "/v1/wasm/testnet/$wasmHash"
Assert-Equal $wasmSummary.wasm_hash $wasmHash "Wasm summary hash mismatch."
Assert-True ($wasmSummary.verifier_results.Count -ge 1) "Wasm summary did not expose verifier_results."

Write-Host "4/5 Public contract summary schema..." -ForegroundColor Cyan
Assert-HasProperty $wasmSummary "status" "Public summary missing status."
Assert-HasProperty $wasmSummary "source_mode" "Public summary missing source_mode."
Assert-HasProperty $wasmSummary "sep58_metadata" "Public summary missing sep58_metadata."
Assert-HasProperty $wasmSummary "source_artifact" "Public summary missing source_artifact."
Assert-HasProperty $wasmSummary "build_metadata" "Public summary missing build_metadata."
Assert-HasProperty $wasmSummary "image_trust_level" "Public summary missing image_trust_level."
Assert-HasProperty $wasmSummary "verifier_results" "Public summary missing verifier_results."

Write-Host "5/5 Source artifact upload endpoint..." -ForegroundColor Cyan
if ($PSVersionTable.PSVersion.Major -lt 6) {
    Write-Warning "Skipping multipart upload smoke test. PowerShell 7+ is required for Invoke-RestMethod -Form."
} else {
    $tarCommand = Get-Command tar -ErrorAction SilentlyContinue
    if (-not $tarCommand) {
        Write-Warning "Skipping multipart upload smoke test. tar command was not found."
    } else {
        $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) "stellar-rfs-smoke-$([guid]::NewGuid())"
        $sourceRoot = Join-Path $tempRoot "source"
        New-Item -ItemType Directory -Path $sourceRoot | Out-Null
        Set-Content -LiteralPath (Join-Path $sourceRoot "Cargo.toml") -Value "[package]`nname = `"smoke`"`nversion = `"0.1.0`"`nedition = `"2021`"`n" -Encoding ASCII
        $tarball = Join-Path $tempRoot "source.tar.gz"
        & $tarCommand.Source -czf $tarball -C $tempRoot source

        $uploadParameters = @{
            Method = "Post"
            Uri = "$ApiBase/v1/source-artifacts"
            Headers = $headers
            Form = @{ file = Get-Item -LiteralPath $tarball }
        }
        $upload = Invoke-RestMethod @uploadParameters
        Assert-True ($upload.source_uri -like "rfs://sources/*") "Upload did not return rfs:// source URI."
        Assert-True ($upload.source_sha256.Length -eq 64) "Upload did not return 64-character source_sha256."

        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}

Write-Host ""
Write-Host "Smoke test passed. API surface is ready for hackathon demo." -ForegroundColor Green
