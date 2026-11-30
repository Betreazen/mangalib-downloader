<#
  Подписанный релиз MangaDL + манифест обновлений (S4, D36). Запускает только
  админ: приватный ключ в $env:TAURI_SIGNING_PRIVATE_KEY (путь или содержимое),
  пароль — $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD. Порядок публикации и
  min-client — docs/RELEASE.md.
#>
param(
  [Parameter(Mandatory)] [string] $Endpoint,    # https://<сервер>/v1/update/latest.json
  [Parameter(Mandatory)] [string] $PubKeyFile,  # *.key.pub
  [string] $Notes = "",
  [string] $OutDir = "target/release-publish",
  [string] $Upload = "",                        # ssh-цель каталога релизов: host:/path
  [string[]] $ExtraConfig = @()                 # доп. --config поверх (E2E)
)
$ErrorActionPreference = "Stop"
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) { throw "Нет TAURI_SIGNING_PRIVATE_KEY: подписывает только админ (docs/RELEASE.md)." }
Set-Location (Join-Path $PSScriptRoot "..")    # mangadl/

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

if ($Upload) {
  # Сначала установщик, потом манифест: манифест не должен указывать в пустоту.
  scp "$OutDir/files/$name" "$OutDir/files/$name.sig" "$Upload/files/"
  if ($LASTEXITCODE) { throw "scp установщика упал" }
  scp "$OutDir/latest.json" "$Upload/latest.json"
  if ($LASTEXITCODE) { throw "scp манифеста упал" }
  "Опубликовано в $Upload"
}
