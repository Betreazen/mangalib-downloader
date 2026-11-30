#!/usr/bin/env bash
# Статическая Linux-сборка (x86_64 musl) в Docker на ПК — на серверах нет
# компилятора C. Кэш cargo и target живут в томах mangadl-probe-*, повторная
# сборка быстрая. Результат: deploy/out/<бинарь>.
#   deploy/build-linux.sh                    # mangadl-server + mangadl-cli
#   deploy/build-linux.sh mangadl-cli        # только указанные пакеты
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# MANGADL_SRC — собрать другую выгрузку (например, git archive проверенного v3).
src=$(cd "${MANGADL_SRC:-$here/../mangadl}" && pwd)
pkgs=("${@:-mangadl-server mangadl-cli}")
# shellcheck disable=SC2206
pkgs=(${pkgs[*]})
args=""
for p in "${pkgs[@]}"; do args+=" -p $p"; done
mkdir -p "$here/out"
# Git Bash: путь тома в формате Windows, без переписывания MSYS.
win() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
MSYS_NO_PATHCONV=1 docker run --rm \
  -v "$(win "$src"):/src" -v "$(win "$here/out"):/out" \
  -v mangadl-probe-target-musl:/target -v mangadl-probe-cargo:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" \
  -w /src rust:1-alpine sh -euc "
    apk add --no-cache musl-dev >/dev/null
    cargo build --release --locked $args
    for p in ${pkgs[*]}; do cp /target/release/\$p /out/; done
    ls -la /out"
