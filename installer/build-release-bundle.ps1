# Gera o instalador grafico standalone (CreatingJ-Studio-Setup.exe) com a logo oficial
# e tambem um pacote .zip portatil em dist\

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ScriptDir
$DistDir = Join-Path $RepoRoot "dist"
$StageDir = Join-Path $DistDir "CreatingJ-Studio-windows-x64"
$ZipPath = Join-Path $DistDir "CreatingJ-Studio-windows-x64.zip"
$SetupOut = Join-Path $DistDir "CreatingJ-Studio-Setup.exe"

Push-Location $RepoRoot
try {
    Write-Host "[1/2] Compilando CreatingJ Studio (release)..." -ForegroundColor Cyan
    cargo build --release -p creatingj-desktop-app
    if ($LASTEXITCODE -ne 0) { throw "Falha no build de creatingj-studio." }

    Write-Host "[2/2] Compilando Instalador Grafico Standalone (CreatingJ-Studio-Setup.exe)..." -ForegroundColor Cyan
    cargo build --release -p creatingj-installer-app --features embedded-payload
    if ($LASTEXITCODE -ne 0) { throw "Falha no build do instalador." }
} finally {
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
Copy-Item -Force (Join-Path $RepoRoot "target\release\creatingj-studio-setup.exe") $SetupOut

if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

Copy-Item (Join-Path $RepoRoot "target\release\creatingj-studio.exe") (Join-Path $StageDir "creatingj-studio.exe")
Copy-Item (Join-Path $RepoRoot "assets\creatingj-ide.ico") (Join-Path $StageDir "creatingj-ide.ico")
Copy-Item (Join-Path $ScriptDir "install-creatingj-studio.ps1") (Join-Path $StageDir "install-creatingj-studio.ps1")
Copy-Item (Join-Path $ScriptDir "uninstall-creatingj-studio.ps1") (Join-Path $StageDir "uninstall-creatingj-studio.ps1")
Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ZipPath -Force

# Gera latest.json com SHA-256 oficial para o Auto-Updater e o Portal Web (/downloads/latest.json)
$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
$VerMatch = [regex]::Match($CargoToml, '(?m)^version\s*=\s*"([^"]+)"')
$StudioVersion = if ($VerMatch.Success) { $VerMatch.Groups[1].Value } else { "0.1.0" }
$SetupHash = (Get-FileHash -Path $SetupOut -Algorithm SHA256).Hash.ToLowerInvariant()
$ManifestObj = [ordered]@{
    version     = $StudioVersion
    downloadUrl = "https://creatingj.jgnx.com.br/downloads/CreatingJ-Studio-Setup.exe"
    portableUrl = "https://creatingj.jgnx.com.br/downloads/CreatingJ-Studio-windows-x64.zip"
    sha256      = $SetupHash
    notes       = "CreatingJ Studio v$StudioVersion - IDE nativa em Rust com API Client completo, Banco de Dados, Docker/Portas, Mapa Visual de Arquitetura, Analisador de Logs e Auto-Updater."
}
$ManifestPath = Join-Path $DistDir "latest.json"
$ManifestObj | ConvertTo-Json -Depth 4 | Set-Content -Path $ManifestPath -Encoding UTF8

Write-Host "Instalador grafico pronto (arquivo unico!): $SetupOut" -ForegroundColor Green
Write-Host "Pacote portatil pronto: $ZipPath" -ForegroundColor Green
Write-Host "Manifesto Auto-Updater pronto: $ManifestPath (SHA256: $SetupHash)" -ForegroundColor Green
