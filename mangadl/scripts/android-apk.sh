#!/usr/bin/env bash
# Сборка debug-APK без tauri-cli — обход двух грабель Windows (ANDROID-BUILD.md):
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
# быстрого цикла разработки. APK при этом остаётся debug-подписанным.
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

# Токены лежат плейнтекстом в app-config-dir: не отдаём их в облачный
# Auto Backup. Манифест генерируется `cargo tauri android init` — патчим
# на месте (идемпотентно).
MANIFEST="$GEN/app/src/main/AndroidManifest.xml"
if ! grep -q 'android:allowBackup' "$MANIFEST"; then
  sed -i 's/<application/<application android:allowBackup="false"/' "$MANIFEST"
fi

echo "== APK =="
(cd "$GEN" && ./gradlew.bat "assemble${FLAVOR}Debug" \
  -x "rustBuild${FLAVOR}Debug" -x rustBuildUniversalDebug --console=plain)

APK="$GEN/app/build/outputs/apk/$OUT/debug/app-$OUT-debug.apk"
echo "APK: $APK"

if [ "$ACTION" = "install" ]; then
  echo "== установка =="
  adb install -r "$APK"
  adb shell monkey -p dev.mangadl.app -c android.intent.category.LAUNCHER 1 >/dev/null
fi
