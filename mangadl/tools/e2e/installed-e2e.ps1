<#
  E2E на УСТАНОВЛЕННОЙ сборке (сценарии S4, общий стенд tools/e2e) (спека §11.4): тосты + обновление 0.0.1 → 0.0.2
  + отказ по битой подписи. Временный ключ подписи (D46/Q-S4-4) живёт в tempdir
  и удаляется в конце. Сборка с identifier dev.mangadl.app.e2e ставится тихо в
  tempdir и удаляется: настоящая установка пользователя не задевается.
#>
param([switch] $Keep)
$ErrorActionPreference = "Stop"
$env:CARGO_BUILD_JOBS = "4"
Set-Location (Join-Path $PSScriptRoot "../..")          # mangadl/
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("mangadl-s4-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory $tmp | Out-Null
$app = Join-Path $tmp "app"
# Страховка: установщик обновления перезапускает приложение — пусть и этот
# процесс (наследует env) живёт в tempdir, а не в профиле пользователя.
$env:MANGADL_HOME = Join-Path $tmp "home"
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $tmp "home\webview2"
$srv = $null
try {
  # Случайный пароль временного ключа: пустой не годится — `$env:X = ""` в
  # PowerShell удаляет переменную, а `-p '""'` даёт пароль из двух кавычек.
  $pw = [guid]::NewGuid().ToString("N")
  cargo tauri signer generate --ci -w "$tmp\test.key" -p $pw
  if ($LASTEXITCODE) { throw "signer generate упал" }
  $env:TAURI_SIGNING_PRIVATE_KEY = "$tmp\test.key"
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $pw
  $endpoint = "http://127.0.0.1:8789/latest.json"
  foreach ($v in "0.0.1", "0.0.2") {
    $ver = Join-Path $tmp "ver-$v.json"
    @{ version = $v } | ConvertTo-Json | Set-Content $ver -Encoding utf8
    # -Server: E2E-сборка вшивает локальный адрес, а не боевой (D63).
    & ./scripts/release.ps1 -Endpoint $endpoint -PubKeyFile "$tmp\test.key.pub" -Server "http://127.0.0.1:8789" `
      -OutDir "$tmp\rel-$v" -ExtraConfig @("tools/e2e/e2e.conf.json", $ver)
  }
  # Битая подпись: копия 0.0.2 с подменённым .sig от 0.0.1.
  Copy-Item "$tmp\rel-0.0.2" "$tmp\rel-bad" -Recurse
  $bad = Get-Content "$tmp\rel-bad\latest.json" -Raw | ConvertFrom-Json
  $bad.platforms.'windows-x86_64'.signature = (Get-Content (Get-ChildItem "$tmp\rel-0.0.1\files\*.sig")[0] -Raw).Trim()
  $bad | ConvertTo-Json -Depth 6 | Set-Content "$tmp\rel-bad\latest.json" -Encoding utf8

  $setup = (Get-ChildItem "$tmp\rel-0.0.1\files\*-setup.exe")[0].FullName
  Start-Process $setup -ArgumentList "/S", "/D=$app" -Wait
  $exe = (Get-ChildItem $app -Filter *.exe | Where-Object Name -notlike "uninstall*")[0].FullName

  $run = { param($scenario, $dir)
    $s = Start-Process node -ArgumentList "tools/e2e/lib/serve-releases.mjs", $dir, "8789" -PassThru -WindowStyle Hidden
    try { node tools/e2e/run.mjs $scenario --bin $exe --port 9224
          if ($LASTEXITCODE) { throw "сценарий $scenario упал" } }
    finally { Stop-Process $s -ErrorAction SilentlyContinue } }

  & $run notify "$tmp\rel-0.0.2"
  & $run updater-badsig "$tmp\rel-bad"
  & $run updater "$tmp\rel-0.0.2"

  $deadline = (Get-Date).AddMinutes(3)
  do { Start-Sleep 2; $pv = (Get-Item $exe).VersionInfo.ProductVersion } until ($pv -like "0.0.2*" -or (Get-Date) -gt $deadline)
  if ($pv -notlike "0.0.2*") { throw "после обновления версия $pv, ждали 0.0.2" }
  "OK: тосты, отказ битой подписи, обновление 0.0.1 → 0.0.2"
} finally {
  Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$app*" } | Stop-Process -Force
  $un = Get-ChildItem $app -Filter "uninstall*.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($un) { Start-Process $un.FullName -ArgumentList "/S" -Wait }
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
  if (-not $Keep) { Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue }
}
