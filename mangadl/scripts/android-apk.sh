#!/usr/bin/env bash
# Сборка APK без tauri-cli (debug-подпись; SIGN=release — релизная) — обход двух грабель Windows (ANDROID-BUILD.md):
#   1) пробел в пути проекта ломает batch-обёртку NDK-линкера -> CARGO_TARGET_DIR
#      уводится на путь без пробелов;
#   2) `cargo tauri android build` кладёт .so в jniLibs симлинком, а Windows без
#      Developer Mode симлинки запрещает -> копируем сами и зовём Gradle напрямую.
#
#   ./scripts/android-apk.sh              # x86_64 (эмулятор), собрать + поставить
#   ./scripts/android-apk.sh aarch64      # arm64 (реальный телефон)
#   ./scripts/android-apk.sh x86_64 build # только собрать, без adb install
#
# Фронт вшивается в бинарь фичей tauri/custom-protocol (в tauri `dev` = её
# отсутствие). Без неё webview полезет на dev-сервер localhost:5173, которого
# внутри эмулятора нет.
set -euo pipefail

ARCH="${1:-x86_64}"
ACTION="${2:-install}"
# PROFILE=release — рабочий APK (~10x меньше и быстрее); дефолт debug для
# быстрого цикла разработки. Подпись — отдельно: SIGN=release (ниже), иначе debug.
PROFILE="${PROFILE:-debug}"
# EXTRA_FEATURES — доп. фичи крейта через запятую (E2E-стенд:
# "devtools,tauri/devtools" — e2e.env и отладка WebView по CDP в release).

case "$ARCH" in
  x86_64)  TARGET=x86_64-linux-android;    ABI=x86_64;    FLAVOR=X86_64; OUT=x86_64 ;;
  aarch64) TARGET=aarch64-linux-android;   ABI=arm64-v8a; FLAVOR=Arm64;  OUT=arm64 ;;
  *) echo "arch: x86_64 | aarch64" >&2; exit 2 ;;
esac

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/crates/mangadl-tauri"
GEN="$TAURI/gen/android"

: "${ANDROID_HOME:=$LOCALAPPDATA/Android/Sdk}"
: "${JAVA_HOME:?JAVA_HOME не задан (JDK 17)}"
NDK_HOME="${NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}"
NDKBIN="$NDK_HOME/toolchains/llvm/prebuilt/windows-x86_64/bin"
export ANDROID_HOME JAVA_HOME NDK_HOME
export PATH="$NDKBIN:$ANDROID_HOME/platform-tools:$PATH"
# Прямой cargo build (без tauri-cli) не настраивает cc-rs сам.
CLANG="$NDKBIN/${TARGET/-linux-android/}-linux-android24-clang.cmd"
U="${TARGET//-/_}"
export CC_$U="$CLANG"
export AR_$U="$NDKBIN/llvm-ar.exe"
# cargo не знает линкер для android-целей: .cargo/config.toml его не задаёт,
# а tauri-cli, который обычно подставляет его сам, здесь не участвует.
export CARGO_TARGET_$(echo "$U" | tr '[:lower:]' '[:upper:]')_LINKER="$CLANG"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-C:/mdlt}"
# Kotlin-обвязку wry/tauri (gen/android/.../generated: Rust.kt, WryActivity.kt…)
# пишут build.rs этих крейтов, только если заданы WRY_ANDROID_* — их обычно
# ставит tauri-cli, которого тут нет. Без них после обновления tauri/wry в APK
# остаются старые .kt, JNI-имена расходятся с .so, и приложение падает на
# старте с UnsatisfiedLinkError `Rust.create` (поймано стендом S5-03).
export WRY_ANDROID_PACKAGE=dev.mangadl.app
export WRY_ANDROID_LIBRARY=mangadl_tauri_lib
export WRY_ANDROID_KOTLIN_FILES_OUT_DIR="$GEN/app/src/main/java/dev/mangadl/app/generated"
export TAURI_ANDROID_PROJECT_PATH="$GEN"

# SIGN=release — релизная подпись (спека S5 § 14, D62): gradle-вариант Release,
# ключ из env MANGADL_ANDROID_KEYSTORE / _KEY_ALIAS / _KEY_PASSWORD, по умолчанию —
# из ~/.mangadl-secrets (как release.ps1). Пароль не печатается. Без SIGN —
# debug-подпись: её ждёт стенд (run-as, CDP), в т.ч. при PROFILE=release.
VARIANT=Debug
if [ "${SIGN:-}" = release ]; then
  VARIANT=Release
  SECRETS="${MANGADL_SECRETS:-$HOME/.mangadl-secrets}"
  export MANGADL_ANDROID_KEYSTORE="${MANGADL_ANDROID_KEYSTORE:-$SECRETS/android-release.jks}"
  export MANGADL_ANDROID_KEY_ALIAS="${MANGADL_ANDROID_KEY_ALIAS:-mangadl}"
  if [ -z "${MANGADL_ANDROID_KEY_PASSWORD:-}" ] && [ -f "$SECRETS/android-release.password" ]; then
    MANGADL_ANDROID_KEY_PASSWORD="$(tr -d '\r\n' < "$SECRETS/android-release.password")"
    export MANGADL_ANDROID_KEY_PASSWORD
  fi
  if [ ! -f "$MANGADL_ANDROID_KEYSTORE" ] || [ -z "${MANGADL_ANDROID_KEY_PASSWORD:-}" ]; then
    echo "нет релизного ключа: нужен $MANGADL_ANDROID_KEYSTORE и пароль (MANGADL_ANDROID_KEY_PASSWORD или android-release.password)" >&2
    exit 2
  fi
  # gradle получает путь Windows (Git Bash отдал бы /c/...)
  MANGADL_ANDROID_KEYSTORE="$(cygpath -w "$MANGADL_ANDROID_KEYSTORE")"
  # Сервер и Web Client ID вшиваются при компиляции (option_env!): без них
  # релиз ходил на 127.0.0.1:8787 — «offline» на телефоне (D76, как D63 у ПК).
  export MANGADL_SERVER="${MANGADL_SERVER:-https://193-181-219-218.sslip.io}"
  if [ -z "${MANGADL_GOOGLE_WEB_CLIENT_ID:-}" ] && [ -f "$SECRETS/google-oauth-web.json" ]; then
    MANGADL_GOOGLE_WEB_CLIENT_ID="$(node -e 'console.log(JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")).web.client_id)' "$(cygpath -w "$SECRETS/google-oauth-web.json")")"
    export MANGADL_GOOGLE_WEB_CLIENT_ID
  fi
  if [ -z "${MANGADL_GOOGLE_WEB_CLIENT_ID:-}" ]; then
    echo "нет MANGADL_GOOGLE_WEB_CLIENT_ID (и $SECRETS/google-oauth-web.json) — вход на телефоне не заработает" >&2
    exit 2
  fi
fi

echo "== фронт =="
npm --prefix "$ROOT/ui" run build

echo "== .so ($TARGET, $PROFILE) =="
cargo build --manifest-path "$ROOT/Cargo.toml" -p mangadl-tauri --lib \
  --target "$TARGET" --no-default-features \
  --features "tauri/custom-protocol${EXTRA_FEATURES:+,$EXTRA_FEATURES}" \
  $([ "$PROFILE" = release ] && echo --release)

mkdir -p "$GEN/app/src/main/jniLibs/$ABI"
cp "$CARGO_TARGET_DIR/$TARGET/$PROFILE/libmangadl_tauri_lib.so" "$GEN/app/src/main/jniLibs/$ABI/"
# Символы Rust раздувают .so до сотен МБ, а gradle-strip их не берёт
# (симлинк-обход) — стрипаем сами, иначе APK ~600 МБ вместо десятков.
# NO_STRIP=1 — оставить символы (нативные стеки через debuggerd с именами функций).
[ "${NO_STRIP:-}" = 1 ] || "$NDKBIN/llvm-strip.exe" --strip-unneeded "$GEN/app/src/main/jniLibs/$ABI/libmangadl_tauri_lib.so"
# Релиз: сервер и Web Client ID должны быть в .so (option_env! молча берёт
# дефолт 127.0.0.1, если env не дошёл до компиляции — cargo мог взять кэш).
if [ "${SIGN:-}" = release ]; then
  SO="$GEN/app/src/main/jniLibs/$ABI/libmangadl_tauri_lib.so"
  for s in "$MANGADL_SERVER" "$MANGADL_GOOGLE_WEB_CLIENT_ID"; do
    grep -qaF "$s" "$SO" || { echo "в .so нет «$s» — пересоберите (touch crates/mangadl-tauri/src/lib.rs)" >&2; exit 3; }
  done
  echo "Проверено: сервер и Web Client ID вшиты в .so"
fi

# Токены лежат плейнтекстом в app-config-dir: не отдаём их в облачный
# Auto Backup. Манифест генерируется `cargo tauri android init` — патчим
# на месте (идемпотентно).
MANIFEST="$GEN/app/src/main/AndroidManifest.xml"
if ! grep -q 'android:allowBackup' "$MANIFEST"; then
  sed -i 's/<application/<application android:allowBackup="false"/' "$MANIFEST"
fi
# Релизная подпись: gen/android не в git — подключаем scripts/android-signing.gradle
# (идемпотентно; без ключа в env он ничего не делает).
GRADLE_APP="$GEN/app/build.gradle.kts"
if ! grep -q 'android-signing.gradle' "$GRADLE_APP"; then
  printf '\napply(from = "../../../../../scripts/android-signing.gradle")\n' >> "$GRADLE_APP"
fi

# Версия APK: tauri.properties пишет только `cargo tauri android build`, которого
# скрипт не зовёт — иначе там навсегда 0.1.0 и обновление поверх не встаёт.
# versionCode — формула tauri-cli: major*1000000 + minor*1000 + patch.
VER=$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed 's/.*"\(.*\)".*/\1/')
IFS=. read -r VMAJ VMIN VPAT <<<"$VER"
printf 'tauri.android.versionName=%s\ntauri.android.versionCode=%s\n' \
  "$VER" "$((VMAJ * 1000000 + VMIN * 1000 + VPAT))" >"$GEN/app/tauri.properties"

echo "== APK =="
(cd "$GEN" && ./gradlew.bat "assemble${FLAVOR}${VARIANT}" \
  -x "rustBuild${FLAVOR}${VARIANT}" -x "rustBuildUniversal${VARIANT}" --console=plain)

V=$(echo "$VARIANT" | tr 'A-Z' 'a-z')
APK="$GEN/app/build/outputs/apk/$OUT/$V/app-$OUT-$V.apk"
echo "APK: $APK"

if [ "$ACTION" = "install" ]; then
  echo "== установка =="
  adb install -r "$APK"
  adb shell monkey -p dev.mangadl.app -c android.intent.category.LAUNCHER 1 >/dev/null
fi
