param(
    [int]$Port = 4173
)

$ErrorActionPreference = "Stop"

$projectRoot = Split-Path -Parent $PSScriptRoot
$uiDirectory = Join-Path $projectRoot "stitch_design\stitch_stellar_source_verifier\app"

if (-not (Test-Path -LiteralPath (Join-Path $uiDirectory "index.html"))) {
    throw "UI entry point not found: $uiDirectory\index.html"
}

$pythonCommand = Get-Command python -ErrorAction SilentlyContinue
if (-not $pythonCommand) {
    $pythonCommand = Get-Command py -ErrorAction SilentlyContinue
}

if (-not $pythonCommand) {
    throw "Python was not found. Install Python 3 or serve the UI directory with another static web server."
}

Write-Host ""
Write-Host "Stellar Source Verifier UI" -ForegroundColor Cyan
Write-Host "URL: http://127.0.0.1:$Port" -ForegroundColor Green
Write-Host "Directory: $uiDirectory"
Write-Host "Press Ctrl+C to stop the UI."
Write-Host ""

if ($pythonCommand.Name -eq "py.exe" -or $pythonCommand.Name -eq "py") {
    & $pythonCommand.Source -3 -m http.server $Port --bind 127.0.0.1 --directory $uiDirectory
} else {
    & $pythonCommand.Source -m http.server $Port --bind 127.0.0.1 --directory $uiDirectory
}
