<#
  Подписанный релиз MangaDL + манифест обновлений (S4, D36). Только админ.
  Ключ: env TAURI_SIGNING_PRIVATE_KEY (+ _PASSWORD) — так делают стендовые
  прогоны с временным ключом; иначе файлы -KeyPath / -PasswordFile (по
  умолчанию настоящий ключ D58 в ~/.mangadl-secrets, вне репозитория). Ключ и
  пароль в лог не выводятся, env, выставленный скриптом, в конце убирается.
  Порядок публикации и min-client — docs/RELEASE.md.
#>
param(
  [string] $Endpoint = "https://193-181-219-218.sslip.io/v1/update/latest.json",
  [string] $PubKeyFile = (Join-Path $HOME ".mangadl-secrets/updater.key.pub"),
  [string] $KeyPath = (Join-Path $HOME ".mangadl-secrets/updater.key"),
  [string] $PasswordFile = (Join-Path $HOME ".mangadl-secrets/updater.key.password"),
  [string] $Notes = "",
  [string] $OutDir = "target/release-publish",
  [switch] $Publish,                            # выложить на сервер (после сборки или с -SkipBuild)
  [switch] $SkipBuild,                          # не собирать: выложить готовое из -OutDir
  [string] $SshHost = "tidewill",
  [string] $RemoteDir = "/var/lib/mangadl/releases",  # каталог релизов сервера (mangadl:mangadl)
  [string[]] $ExtraConfig = @()                 # доп. --config поверх (E2E)
)
$ErrorActionPreference = "Stop"
$ownKey = $false
trap {
  if ($ownKey) { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue }
  break
}
# Ключ нужен только сборке: -SkipBuild -Publish выкладывает готовое без него.
if (-not $SkipBuild -and -not $env:TAURI_SIGNING_PRIVATE_KEY) {
  if (-not (Test-Path $KeyPath)) { throw "Нет ключа подписи: ни TAURI_SIGNING_PRIVATE_KEY, ни $KeyPath (подписывает только админ, docs/RELEASE.md)." }
  $env:TAURI_SIGNING_PRIVATE_KEY = (Resolve-Path $KeyPath).Path
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = if (Test-Path $PasswordFile) { (Get-Content $PasswordFile -Raw).Trim() } else { "" }
  $ownKey = $true
}
if (-not $SkipBuild -and -not (Test-Path $PubKeyFile)) { throw "Нет открытого ключа: $PubKeyFile" }
Set-Location (Join-Path $PSScriptRoot "..")    # mangadl/

if (-not $SkipBuild) {
  $pub = (Get-Content $PubKeyFile -Raw).Trim()
  $overlay = Join-Path ([IO.Path]::GetTempPath()) "mangadl-release-$PID.json"
  @{ bundle = @{ createUpdaterArtifacts = $true }
     plugins = @{ updater = @{ pubkey = $pub; endpoints = @($Endpoint) } } } |
    ConvertTo-Json -Depth 6 | Set-Content $overlay -Encoding utf8
  $cfg = @("--config", $overlay)
  foreach ($c in $ExtraConfig) { $cfg += @("--config", (Resolve-Path $c).Path) }

  # tauri-cli ищет каталог фронта по первому package.json от mangadl/ и без
  # подсказки находит tools/e2e/package.json (стенд) — beforeBuildCommand
  # `npm --prefix ../ui …` уходит в tools/ui (ENOENT). Каталог фронта — явно.
  $env:TAURI_FRONTEND_PATH = (Resolve-Path ui).Path

  $bundle = "target/release/bundle/nsis"
  if (Test-Path $bundle) { Remove-Item "$bundle/*" -Force }   # чтобы не схватить старый setup.exe
  # Из папки крейта: beforeBuildCommand (`npm --prefix ../ui`) считает путь от
  # неё, а не от того места, откуда запущен скрипт (как в tools/e2e/build.mjs).
  Push-Location "crates/mangadl-tauri"
  try { cargo tauri build --bundles nsis @cfg -- --no-default-features }
  finally { Pop-Location }
  if ($LASTEXITCODE) { throw "cargo tauri build упал ($LASTEXITCODE)" }
  Remove-Item $overlay

  $setup = Get-ChildItem "$bundle/*_x64-setup.exe" | Select-Object -First 1
  if (-not $setup) { throw "нет *_x64-setup.exe в $bundle" }
  if ($setup.Name -notmatch '_(\d+\.\d+\.\d+[^_]*)_x64-setup\.exe$') { throw "не разобрал версию: $($setup.Name)" }
  $version = $Matches[1]
  $name = "MangaDL_${version}_x64-setup.exe"     # без пробелов: имя попадает в URL

  New-Item -ItemType Directory -Force "$OutDir/files" | Out-Null
  Copy-Item $setup.FullName "$OutDir/files/$name" -Force
  Copy-Item "$($setup.FullName).sig" "$OutDir/files/$name.sig" -Force
  $base = $Endpoint -replace 'latest\.json$', ''
  @{
    version  = $version
    notes    = $Notes
    pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = @{ "windows-x86_64" = @{
      signature = (Get-Content "$OutDir/files/$name.sig" -Raw).Trim()
      url       = "${base}files/$name" } }
  } | ConvertTo-Json -Depth 6 | Set-Content "$OutDir/latest.json" -Encoding utf8
  "Готово: $OutDir (версия $version)"
}

if ($Publish) {
  # Что выкладываем — из готового latest.json (и при -SkipBuild тоже).
  $manifest = Get-Content "$OutDir/latest.json" -Raw | ConvertFrom-Json
  $version = $manifest.version
  $name = "MangaDL_${version}_x64-setup.exe"
  foreach ($f in "$OutDir/files/$name", "$OutDir/files/$name.sig") { if (-not (Test-Path $f)) { throw "нет $f — сначала сборка" } }
  # Каталог релизов принадлежит mangadl: копия во временную папку, затем
  # sudo install. Сначала установщик и подпись, потом манифест — чтобы
  # latest.json не указывал на файл, которого ещё нет.
  ssh $SshHost "mkdir -p ~/mangadl-release"
  if ($LASTEXITCODE) { throw "ssh $SshHost не отвечает" }
  scp "$OutDir/files/$name" "$OutDir/files/$name.sig" "$OutDir/latest.json" "${SshHost}:mangadl-release/"
  if ($LASTEXITCODE) { throw "scp на $SshHost упал" }
  ssh $SshHost "sudo install -D -o mangadl -g mangadl -m 644 -t $RemoteDir/files ~/mangadl-release/$name ~/mangadl-release/$name.sig"
  if ($LASTEXITCODE) { throw "установщик не выложен в $RemoteDir/files" }
  ssh $SshHost "sudo install -o mangadl -g mangadl -m 644 ~/mangadl-release/latest.json $RemoteDir/latest.json && rm -f ~/mangadl-release/$name ~/mangadl-release/$name.sig ~/mangadl-release/latest.json"
  if ($LASTEXITCODE) { throw "latest.json не выложен" }
  # Проверка снаружи, как её увидят клиенты.
  $live = Invoke-RestMethod -Uri $Endpoint -Headers @{ "Cache-Control" = "no-cache" }
  if ($live.version -ne $version) { throw "сервер отдаёт latest.json = $($live.version), ждали $version" }
  $file = Invoke-WebRequest -Method Head -Uri $live.platforms.'windows-x86_64'.url
  if ($file.StatusCode -ne 200) { throw "установщик по URL отвечает $($file.StatusCode)" }
  "Опубликовано, latest.json = $version ($Endpoint)"
}

if ($ownKey) { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue }
