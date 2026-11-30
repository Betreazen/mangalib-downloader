<#
  Подписанный релиз MangaDL + манифест обновлений (S4, D36). Только админ.
  Ключ: env TAURI_SIGNING_PRIVATE_KEY (+ _PASSWORD) — так делают стендовые
  прогоны с временным ключом; иначе файлы -KeyPath / -PasswordFile (по
  умолчанию настоящий ключ D58 в ~/.mangadl-secrets, вне репозитория). Ключ и
  пароль в лог не выводятся, env, выставленный скриптом, в конце убирается.
  В сборку вшиваются (option_env!, D63) Google OAuth Desktop client
  (MANGADL_GOOGLE_CLIENT_ID/_SECRET из -GoogleOAuthFile) и адрес сервера
  (MANGADL_SERVER = -Server); без них релиз не собирается, после сборки
  скрипт проверяет, что строки есть в exe. Secret в лог не выводится.
  Порядок публикации и min-client — docs/RELEASE.md.
#>
param(
  [string] $Endpoint = "https://193-181-219-218.sslip.io/v1/update/latest.json",
  [string] $PubKeyFile = (Join-Path $HOME ".mangadl-secrets/updater.key.pub"),
  [string] $KeyPath = (Join-Path $HOME ".mangadl-secrets/updater.key"),
  [string] $PasswordFile = (Join-Path $HOME ".mangadl-secrets/updater.key.password"),
  [string] $Notes = "",
  [string] $Server = "https://193-181-219-218.sslip.io",   # вшивается как MANGADL_SERVER
  [string] $GoogleOAuthFile = (Join-Path $HOME ".mangadl-secrets/google-oauth-desktop.json"),
  [string] $OutDir = "target/release-publish",
  [switch] $Publish,                            # выложить на сервер (после сборки или с -SkipBuild)
  [switch] $SkipBuild,                          # не собирать: выложить готовое из -OutDir
  [string] $Apk = "",                           # подписанный релизный APK → запись android-<arch> (S5 § 9)
  [string] $ApkArch = "aarch64",
  [string] $SshHost = "tidewill",
  [string] $RemoteDir = "/var/lib/mangadl/releases",  # каталог релизов сервера (mangadl:mangadl)
  [string[]] $ExtraConfig = @()                 # доп. --config поверх (E2E)
)
$ErrorActionPreference = "Stop"
$ownKey = $false
$ownBuildEnv = $false
function Clear-OwnEnv {
  if ($script:ownKey) { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue }
  if ($script:ownBuildEnv) { Remove-Item Env:MANGADL_GOOGLE_CLIENT_ID, Env:MANGADL_GOOGLE_CLIENT_SECRET, Env:MANGADL_SERVER -ErrorAction SilentlyContinue }
}
trap {
  Clear-OwnEnv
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
# Вшиваемое в сборку (D63): вход через Google и адрес сервера. Проверка ДО
# сборки — релиз без них ходит на 127.0.0.1 и не пускает войти.
if (-not $SkipBuild) {
  if (-not (Test-Path $GoogleOAuthFile)) { throw "Релиз без client ID собирать нельзя: нет $GoogleOAuthFile" }
  $g = (Get-Content $GoogleOAuthFile -Raw | ConvertFrom-Json).installed
  if (-not $g.client_id -or -not $g.client_secret) { throw "Релиз без client ID собирать нельзя: в $GoogleOAuthFile пустые installed.client_id/client_secret" }
  if ($Server -notmatch '^https?://') { throw "Релиз без адреса сервера собирать нельзя: -Server '$Server'" }
  $env:MANGADL_GOOGLE_CLIENT_ID = $g.client_id
  $env:MANGADL_GOOGLE_CLIENT_SECRET = $g.client_secret
  $env:MANGADL_SERVER = $Server.TrimEnd('/')
  $ownBuildEnv = $true
  "Вшиваю: client ID $($g.client_id.Substring(0, 12))…, сервер $env:MANGADL_SERVER"
}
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

  # option_env! читается при компиляции: свежая метка времени гарантирует
  # пересборку этих файлов с текущими значениями, а не кэш без них.
  foreach ($f in "crates/mangadl-tauri/src/auth.rs", "crates/mangadl-tauri/src/account_hub.rs") {
    (Get-Item $f).LastWriteTime = Get-Date
  }

  $bundle = "target/release/bundle/nsis"
  if (Test-Path $bundle) { Remove-Item "$bundle/*" -Force }   # чтобы не схватить старый setup.exe
  # Из папки крейта: beforeBuildCommand (`npm --prefix ../ui`) считает путь от
  # неё, а не от того места, откуда запущен скрипт (как в tools/e2e/build.mjs).
  Push-Location "crates/mangadl-tauri"
  try { cargo tauri build --bundles nsis @cfg -- --no-default-features }
  finally { Pop-Location }
  if ($LASTEXITCODE) { throw "cargo tauri build упал ($LASTEXITCODE)" }
  Remove-Item $overlay

  # Проверка вшитого: client ID и адрес сервера должны быть строками в exe.
  $exeText = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path "target/release/mangadl-tauri.exe")))
  foreach ($want in @($env:MANGADL_GOOGLE_CLIENT_ID, $env:MANGADL_SERVER)) {
    if ($exeText.IndexOf($want, [StringComparison]::Ordinal) -lt 0) { throw "В exe нет вшитой строки ($($want.Substring(0, [Math]::Min(24, $want.Length)))…) — сборка без client ID/сервера" }
  }
  $exeText = $null
  "Проверено: client ID и сервер вшиты в exe"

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

if ($Apk) {
  # APK той же версии, что и релиз: в files/ и запись android-<arch> в
  # latest.json (url, version, sha256). Приложение на Android открывает url.
  if (-not (Test-Path $Apk)) { throw "нет APK: $Apk" }
  $m = Get-Content "$OutDir/latest.json" -Raw | ConvertFrom-Json -AsHashtable
  $apkName = "MangaDL-$($m.version).apk"
  Copy-Item $Apk "$OutDir/files/$apkName" -Force
  $base = $Endpoint -replace 'latest\.json$', ''
  # signature обязательна: updater ПК (tauri) разбирает ВСЕ платформы манифеста,
  # и запись без signature роняет проверку обновлений на ПК («missing field
  # `signature`», 0.3.5). APK проверяется по sha256, подпись ему не нужна.
  $m.platforms["android-$ApkArch"] = @{
    url       = "${base}files/$apkName"
    version   = $m.version
    sha256    = (Get-FileHash "$OutDir/files/$apkName" -Algorithm SHA256).Hash.ToLower()
    signature = ""
  }
  $m | ConvertTo-Json -Depth 6 | Set-Content "$OutDir/latest.json" -Encoding utf8
  "APK в манифесте: android-$ApkArch → $apkName"
}

if ($Publish) {
  # Что выкладываем — из готового latest.json (и при -SkipBuild тоже).
  $manifest = Get-Content "$OutDir/latest.json" -Raw | ConvertFrom-Json
  $version = $manifest.version
  $name = "MangaDL_${version}_x64-setup.exe"
  foreach ($f in "$OutDir/files/$name", "$OutDir/files/$name.sig") { if (-not (Test-Path $f)) { throw "нет $f — сначала сборка" } }
  # Каталог релизов принадлежит mangadl: копия в домашнюю папку, затем sudo
  # install. Два подключения, не больше: на tidewill fail2ban режет серии ssh.
  # Сначала установщик и подпись, потом манифест (через && в одной команде) —
  # чтобы latest.json не указывал на файл, которого ещё нет.
  $extra = @(Get-ChildItem "$OutDir/files/MangaDL-$version.apk" -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
  $local = @("$OutDir/files/$name", "$OutDir/files/$name.sig") + ($extra | ForEach-Object { "$OutDir/files/$_" }) + @("$OutDir/latest.json")
  scp @local "${SshHost}:"
  if ($LASTEXITCODE) { throw "scp на $SshHost упал" }
  $files = (@($name, "$name.sig") + $extra | ForEach-Object { "~/$_" }) -join " "
  ssh $SshHost "sudo install -D -o mangadl -g mangadl -m 644 -t $RemoteDir/files $files && sudo install -o mangadl -g mangadl -m 644 ~/latest.json $RemoteDir/latest.json && rm -f $files ~/latest.json"
  if ($LASTEXITCODE) { throw "выкладка в $RemoteDir не прошла (latest.json не обновлён, если упал установщик)" }
  # Проверка снаружи, как её увидят клиенты.
  $live = Invoke-RestMethod -Uri $Endpoint -Headers @{ "Cache-Control" = "no-cache" }
  if ($live.version -ne $version) { throw "сервер отдаёт latest.json = $($live.version), ждали $version" }
  foreach ($p in $live.platforms.PSObject.Properties) {
    if ($null -eq $p.Value.signature) { throw "у платформы $($p.Name) нет signature — updater ПК не разберёт манифест" }
  }
  $file = Invoke-WebRequest -Method Head -Uri $live.platforms.'windows-x86_64'.url
  if ($file.StatusCode -ne 200) { throw "установщик по URL отвечает $($file.StatusCode)" }
  if ($extra) {
    $apkUrl = $live.platforms."android-$ApkArch".url
    if ((Invoke-WebRequest -Method Head -Uri $apkUrl).StatusCode -ne 200) { throw "APK по URL недоступен: $apkUrl" }
  }
  "Опубликовано, latest.json = $version ($Endpoint)"
}

Clear-OwnEnv
