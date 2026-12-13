# CreatingJ Studio — Instalador Windows (sem privilegios de administrador)
# Instala o binario, cria atalho `cj` no PATH, Menu Iniciar, Area de Trabalho
# e menu de contexto "Abrir com CreatingJ Studio" no Windows Explorer.

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "CreatingJ Studio"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$SourceExe = Join-Path $ScriptDir "creatingj-studio.exe"
if (-not (Test-Path $SourceExe)) {
    $CargoExe = Join-Path $env:USERPROFILE ".cargo\bin\creatingj-studio.exe"
    if (Test-Path $CargoExe) {
        $SourceExe = $CargoExe
    } else {
        throw "Binario creatingj-studio.exe nao encontrado ao lado do instalador nem em $CargoExe."
    }
}

Write-Host "Instalando CreatingJ Studio em $InstallDir ..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

Get-Process creatingj-studio -ErrorAction SilentlyContinue | Stop-Process -Force
Copy-Item -Force $SourceExe (Join-Path $InstallDir "creatingj-studio.exe")

$TargetExe = Join-Path $InstallDir "creatingj-studio.exe"
$CjCmd = Join-Path $InstallDir "cj.cmd"
@"
@echo off
setlocal
if "%~1"=="" (
    start "" "%~dp0creatingj-studio.exe"
) else (
    start "" "%~dp0creatingj-studio.exe" %*
)
"@ | Set-Content -Path $CjCmd -Encoding ASCII

# Adiciona ao PATH do usuario
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $UserPath) { $UserPath = "" }
$Parts = $UserPath -split ';' | Where-Object { $_ -and ($_ -ne $InstallDir) }
$NewPath = ($Parts + $InstallDir) -join ';'
[Environment]::SetEnvironmentVariable("Path", $NewPath, "User")

# Cria configuracao inicial apontando para o servidor CreatingJ se nao existir
$CfgDir = Join-Path $env:USERPROFILE ".creatingj"
$CfgFile = Join-Path $CfgDir "studio-settings.json"
if (-not (Test-Path $CfgFile)) {
    New-Item -ItemType Directory -Force -Path $CfgDir | Out-Null
    @"
{
  "theme": "dark",
  "layout_mode": "editor",
  "show_sidebar": true,
  "show_bottom_panel": true,
  "show_ai_panel": true,
  "editor": {
    "font_size": 13.5,
    "tab_size": 4,
    "insert_spaces": true,
    "show_line_numbers": true,
    "low_power_reactive": true,
    "wrap_guide_column": 100,
    "show_minimap": true,
    "show_inline_blame": true,
    "sticky_scroll": true,
    "auto_close_pairs": true,
    "format_on_save": false
  },
  "platform": {
    "api_base_url": "https://api-creatingj.jgnx.com.br",
    "web_app_url": "https://creatingj.jgnx.com.br",
    "max_context_bytes": 32768
  },
  "recent_workspaces": []
}
"@ | Set-Content -Path $CfgFile -Encoding UTF8
}

# Atalhos no Menu Iniciar e Area de Trabalho
$WshShell = New-Object -ComObject WScript.Shell
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
foreach ($ShortcutPath in @(
    (Join-Path $StartMenuDir "CreatingJ Studio.lnk"),
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "CreatingJ Studio.lnk")
)) {
    $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $TargetExe
    $Shortcut.WorkingDirectory = $env:USERPROFILE
    $Shortcut.Description = "CreatingJ Studio — Nao existe limite para sua imaginacao."
    $Shortcut.Save()
}

# Menu de contexto do Windows Explorer (HKCU, sem precisar de Admin — usa reg.exe para evitar expansao de '*')
$IconPath = Join-Path $InstallDir "creatingj-ide.ico"
$IconRef = if (Test-Path $IconPath) { "$IconPath,0" } else { "$TargetExe,0" }
$MenuEntries = @(
    @{ Key = "HKCU\Software\Classes\Directory\shell\CreatingJStudio"; Cmd = "`"$TargetExe`" `"%1`"" },
    @{ Key = "HKCU\Software\Classes\Directory\Background\shell\CreatingJStudio"; Cmd = "`"$TargetExe`" `"%V`"" },
    @{ Key = "HKCU\Software\Classes\*\shell\CreatingJStudio"; Cmd = "`"$TargetExe`" `"%1`"" }
)
foreach ($Entry in $MenuEntries) {
    & reg.exe add $Entry.Key /ve /d "Abrir com CreatingJ Studio" /f | Out-Null
    & reg.exe add $Entry.Key /v Icon /d $IconRef /f | Out-Null
    & reg.exe add "$($Entry.Key)\command" /ve /d $Entry.Cmd /f | Out-Null
}

Write-Host "CreatingJ Studio instalado com sucesso!" -ForegroundColor Green
Write-Host "Use 'cj .' ou 'creatingj-studio .' em qualquer terminal (abra um novo terminal se o PATH ainda nao atualizou)." -ForegroundColor Yellow
