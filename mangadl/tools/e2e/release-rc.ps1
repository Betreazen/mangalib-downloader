<#
  Релиз-кандидат S1: настоящий release.ps1 (S4, --no-default-features) с
  ВРЕМЕННЫМ ключом подписи (D46 / Q-S4-4, живёт в tempdir и удаляется) →
  тихая установка E2E-сборки (identifier dev.mangadl.app.e2e, настоящую
  установку не задевает) → сценарии стенда против tidewill без входа →
  удаление. Вход через Google не делается: это шаг пользователя.
    pwsh tools/e2e/release-rc.ps1 [-Scenarios rc-tidewill,v2-regression] [-BuildOnly] [-Keep]
#>
param(
  [string[]] $Scenarios = @("rc-tidewill"),
  [string] $Server = "https://193-181-219-218.sslip.io",
  [switch] $BuildOnly,
  [switch] $Keep
)
$ErrorActionPreference = "Stop"
# `pwsh -File … -Scenarios a,b` приходит одной строкой «a,b» — разбиваем.
$Scenarios = $Scenarios -split "," | ForEach-Object { $_.Trim() } | Where-Object { $_ }
$env:CARGO_BUILD_JOBS = "4"
Set-Location (Join-Path $PSScriptRoot "../..")          # mangadl/
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("mangadl-rc-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory $tmp | Out-Null
$app = Join-Path $tmp "app"
try {
  # Случайный пароль, а не `-p '""'`: pwsh 7 передаёт '""' буквально (две
  # кавычки), и подпись пустым паролем падает «Wrong password for that key».
  $pw = [guid]::NewGuid().ToString("N")
  cargo tauri signer generate --ci -w "$tmp\test.key" -p $pw
  if ($LASTEXITCODE) { throw "signer generate упал" }
  $env:TAURI_SIGNING_PRIVATE_KEY = "$tmp\test.key"
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $pw
  & ./scripts/release.ps1 -Endpoint "$Server/v1/update/latest.json" -PubKeyFile "$tmp\test.key.pub" `
    -OutDir "$tmp\rel" -ExtraConfig @("tools/e2e/e2e.conf.json")
  $setup = (Get-ChildItem "$tmp\rel\files\*-setup.exe")[0]
  "Установщик: $($setup.Name), $([math]::Round($setup.Length / 1MB, 1)) МБ"
  if ($BuildOnly) { return }

  Start-Process $setup.FullName -ArgumentList "/S", "/D=$app" -Wait
  $exe = (Get-ChildItem $app -Filter *.exe | Where-Object Name -notlike "uninstall*")[0].FullName
  $env:MANGADL_RC_SERVER = $Server
  # Все сценарии до конца, итог — сводкой: один провал не прячет остальные.
  $failed = @()
  foreach ($s in $Scenarios) {
    node tools/e2e/run.mjs $s --bin $exe --port 9221
    if ($LASTEXITCODE) { $failed += $s }
    "== ${s}: $(if ($LASTEXITCODE) { 'ПРОВАЛ' } else { 'OK' })"
  }
  if ($failed) { throw "провалились: $($failed -join ', ')" }
  "OK: релизная сборка против $Server — $($Scenarios -join ', ')"
} finally {
  Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$app*" } | Stop-Process -Force
  $un = Get-ChildItem $app -Filter "uninstall*.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($un) { Start-Process $un.FullName -ArgumentList "/S" -Wait }
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD, Env:MANGADL_RC_SERVER -ErrorAction SilentlyContinue
  if (-not $Keep) { Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue }
}
