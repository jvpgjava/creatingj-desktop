# Empacota um bundle distribuivel (.zip) do CreatingJ Studio para Windows x64

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ScriptDir
$DistDir = Join-Path $RepoRoot "dist"
$StageDir = Join-Path $DistDir "CreatingJ-Studio-windows-x64"
$ZipPath = Join-Path $DistDir "CreatingJ-Studio-windows-x64.zip"

Push-Location $RepoRoot
try {
    cargo build --release -p creatingj-desktop-app
    if ($LASTEXITCODE -ne 0) { throw "Falha no build release." }
} finally {
    Pop-Location
}

if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

Copy-Item (Join-Path $RepoRoot "target\release\creatingj-studio.exe") (Join-Path $StageDir "creatingj-studio.exe")
Copy-Item (Join-Path $ScriptDir "install-creatingj-studio.ps1") (Join-Path $StageDir "install-creatingj-studio.ps1")
Copy-Item (Join-Path $ScriptDir "uninstall-creatingj-studio.ps1") (Join-Path $StageDir "uninstall-creatingj-studio.ps1")

@"
# CreatingJ Studio (Windows x64)

## Instalacao rapida
Clique com o botao direito em `install-creatingj-studio.ps1` -> **Executar com PowerShell**
ou rode no PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-creatingj-studio.ps1
```

Isso instala o CreatingJ Studio, cria o comando curto `cj .`, adiciona atalhos no Menu Iniciar e
adiciona "Abrir com CreatingJ Studio" no menu de contexto do Windows Explorer.
"@ | Set-Content -Path (Join-Path $StageDir "LEIA-ME.txt") -Encoding UTF8

Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ZipPath -Force
Write-Host "Pacote pronto para distribuicao: $ZipPath" -ForegroundColor Green
