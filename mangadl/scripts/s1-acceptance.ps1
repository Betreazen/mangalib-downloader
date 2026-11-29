# Приёмка S1: вход через Google в MangaDL против сервера на tidewill.
# Запуск (из mangadl/):  .\scripts\s1-acceptance.ps1            # данные во временной папке
#                        .\scripts\s1-acceptance.ps1 -RealProfile  # обычный профиль + Credential Manager
# Сценарий и что должно получиться — docs/v3/S1-SIM.md, «Приёмка на tidewill».
param(
    [switch]$RealProfile,
    [string]$Server = "https://193-181-219-218.sslip.io",
    [string]$Exe = "target\e2e\mangadl-tauri.exe",
    [string]$Secrets = "$env:USERPROFILE\.mangadl-secrets\google-oauth-desktop.json"
)
$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) {
    throw "Нет $Exe — соберите: node tools/e2e/build.mjs"
}
if (-not (Test-Path $Secrets)) {
    throw "Нет файла OAuth-клиента $Secrets"
}
# Client ID/secret Desktop-клиента — только в окружение процесса, не в файлы.
$oauth = (Get-Content $Secrets -Raw | ConvertFrom-Json).installed
$env:MANGADL_GOOGLE_CLIENT_ID = $oauth.client_id
$env:MANGADL_GOOGLE_CLIENT_SECRET = $oauth.client_secret
$env:MANGADL_SERVER = $Server

$health = Invoke-RestMethod "$Server/v1/health"
Write-Host "Сервер $Server отвечает: версия $($health.version), минимум клиента $($health.min_client)"

if ($RealProfile) {
    Remove-Item Env:MANGADL_HOME -ErrorAction SilentlyContinue
    Write-Host "Данные — в обычном профиле приложения, сессия — в Windows Credential Manager (MangaDL)."
} else {
    $env:MANGADL_HOME = Join-Path $env:TEMP "mangadl-acceptance"
    New-Item -ItemType Directory -Force $env:MANGADL_HOME | Out-Null
    Write-Host "Данные — во временной папке $env:MANGADL_HOME (настоящий профиль не трогается)."
}

Write-Host "Запускаю $Exe. В окне: F12 → Console → команды из docs/v3/S1-SIM.md."
Start-Process -FilePath $Exe -Wait
