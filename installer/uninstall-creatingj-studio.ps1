# CreatingJ Studio — Desinstalador Windows

$ErrorActionPreference = "SilentlyContinue"
$InstallDir = Join-Path $env:LOCALAPPDATA "CreatingJ Studio"

Get-Process creatingj-studio | Stop-Process -Force

foreach ($Key in @(
    "HKCU\Software\Classes\Directory\shell\CreatingJStudio",
    "HKCU\Software\Classes\Directory\Background\shell\CreatingJStudio",
    "HKCU\Software\Classes\*\shell\CreatingJStudio"
)) {
    & reg.exe delete $Key /f 2>$null | Out-Null
}

Remove-Item (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\CreatingJ Studio.lnk") -Force
Remove-Item (Join-Path ([Environment]::GetFolderPath("Desktop")) "CreatingJ Studio.lnk") -Force

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($UserPath) {
    $Filtered = ($UserPath -split ';' | Where-Object { $_ -and ($_ -ne $InstallDir) }) -join ';'
    [Environment]::SetEnvironmentVariable("Path", $Filtered, "User")
}

Remove-Item -Path $InstallDir -Recurse -Force
Write-Host "CreatingJ Studio desinstalado." -ForegroundColor Green
