param(
    [string]$ImageTag = "hello-soroban-builder:1"
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$sampleRoot = Join-Path $projectRoot "examples\hello-soroban"
$localTestRoot = Join-Path $projectRoot ".local-test"
$sourceRepo = Join-Path $localTestRoot "hello-soroban-repo"
$configPath = Join-Path $localTestRoot "test-a-config.json"
$wasmRelativePath = "target/wasm32v1-none/release/hello_soroban.wasm"
$wasmPath = Join-Path $sourceRepo ($wasmRelativePath -replace "/", "\")

Set-Location $projectRoot

docker info *> $null
if ($LASTEXITCODE -ne 0) {
    throw "Docker Desktop is not running. Start Docker Desktop and wait until it reports that the engine is running."
}

Write-Host "1/4 Building the pinned Soroban build image..."
docker build `
    -f "examples/hello-soroban/build-image.Dockerfile" `
    -t $ImageTag `
    "examples/hello-soroban"
if ($LASTEXITCODE -ne 0) {
    throw "Failed to build Docker image $ImageTag."
}

Write-Host "2/4 Creating a clean local Git repository for the sample contract..."
if (Test-Path -LiteralPath $localTestRoot) {
    $resolved = Resolve-Path -LiteralPath $localTestRoot
    if (-not $resolved.Path.StartsWith($projectRoot + [IO.Path]::DirectorySeparatorChar)) {
        throw "Refusing to remove a path outside the project: $($resolved.Path)"
    }
    Remove-Item -LiteralPath $resolved.Path -Recurse -Force
}

New-Item -ItemType Directory -Path $sourceRepo -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $sampleRoot "Cargo.toml") -Destination $sourceRepo
Copy-Item -LiteralPath (Join-Path $sampleRoot "Cargo.lock") -Destination $sourceRepo
Copy-Item -LiteralPath (Join-Path $sampleRoot "rust-toolchain.toml") -Destination $sourceRepo
Copy-Item -LiteralPath (Join-Path $sampleRoot "src") -Destination $sourceRepo -Recurse
Set-Content -LiteralPath (Join-Path $sourceRepo ".gitignore") -Value "/target/`n"

git -C $sourceRepo init --quiet
git -C $sourceRepo config user.name "Stellar RFS Local Test"
git -C $sourceRepo config user.email "local-test@stellar-rfs.invalid"
git -C $sourceRepo add .
git -C $sourceRepo commit --quiet -m "Local hello-soroban test source"
if ($LASTEXITCODE -ne 0) {
    throw "Failed to create the local test Git commit."
}
$sourceRev = (git -C $sourceRepo rev-parse HEAD).Trim()

Write-Host "3/4 Building the sample contract from the committed source..."
docker run --rm `
    --mount "type=bind,source=$sourceRepo,target=/workspace" `
    -w /workspace `
    $ImageTag `
    cargo build --target wasm32v1-none --release --locked
if ($LASTEXITCODE -ne 0) {
    throw "The sample Soroban contract failed to build."
}

if (-not (Test-Path -LiteralPath $wasmPath)) {
    throw "The expected Wasm file was not created at $wasmPath."
}

Write-Host "4/4 Calculating the target SHA-256 hash..."
$wasmHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $wasmPath).Hash.ToLowerInvariant()

$config = [ordered]@{
    image_tag          = $ImageTag
    source_repo        = $sourceRepo
    source_rev         = $sourceRev
    wasm_hash          = $wasmHash
    wasm_output        = $wasmRelativePath
    built_wasm_path    = $wasmPath
}
$config | ConvertTo-Json | Set-Content -Encoding UTF8 -LiteralPath $configPath

Write-Host ""
Write-Host "Test A source is ready."
Write-Host "Source commit : $sourceRev"
Write-Host "Target hash   : $wasmHash"
Write-Host "Config file   : $configPath"
Write-Host ""
Write-Host "Next command: .\scripts\run-test-a.ps1"
