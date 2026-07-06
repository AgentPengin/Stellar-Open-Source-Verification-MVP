param(
    [switch]$UseDependencies,
    [switch]$SkipDependencies
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $projectRoot

if ($UseDependencies -and $SkipDependencies) {
    throw "Use only one switch: -UseDependencies or -SkipDependencies."
}

if ($UseDependencies) {
    Write-Host "Starting PostgreSQL and Redis..."
    docker compose up -d postgres redis
    if ($LASTEXITCODE -ne 0) {
        throw "Docker dependencies could not be started. Make sure Docker Desktop is running."
    }
} elseif (-not $SkipDependencies) {
    $envPath = Join-Path $projectRoot ".env"
    if (Test-Path -LiteralPath $envPath) {
        $activeDatabaseUrl = Select-String `
            -LiteralPath $envPath `
            -Pattern '^\s*STELLAR_RFS_DATABASE_URL\s*=' `
            -Quiet
        if ($activeDatabaseUrl) {
            throw ".env has STELLAR_RFS_DATABASE_URL enabled. Comment it out for in-memory demo mode, or run .\scripts\start-local-service.ps1 -UseDependencies after Docker Desktop is running."
        }
    }

    Write-Host "Using in-memory demo mode. PostgreSQL and Redis are not required." -ForegroundColor Yellow
}

Write-Host ""
Write-Host "Starting Stellar RFS at http://127.0.0.1:8080"
Write-Host "Keep this window open. Press Ctrl+C to stop the service."
Write-Host ""

cargo run -p stellar-rfs-api
if ($LASTEXITCODE -ne 0) {
    throw "The Stellar RFS service exited with an error."
}
