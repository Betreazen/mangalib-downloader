#!/usr/bin/env bash
# С ПК (Git Bash): сборка → копирование на сервер → install.sh → проверка снаружи.
#   deploy/deploy.sh          # полный деплой
#   deploy/deploy.sh caddy    # только блок Caddy
# Домен — одна переменная: MANGADL_DOMAIN (по умолчанию sslip.io-имя tidewill).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
host=${MANGADL_HOST:-tidewill}
domain=${MANGADL_DOMAIN:-193-181-219-218.sslip.io}
mode=${1:-all}
# Сервер изредка не отвечает на ssh сразу после серии подключений — повторы.
ssh() { command ssh -o ConnectTimeout=15 -o ConnectionAttempts=4 "$@"; }
scp() { command scp -o ConnectTimeout=15 -o ConnectionAttempts=4 "$@"; }
files=(install.sh rollback.sh Caddyfile.mangadl mangadl-server.service
    mangadl-backup.service mangadl-backup.timer server.env.example mdl-admin
    mangadl-status sudoers-mangadl-status)
if [ "$mode" = all ]; then
    "$here/build-linux.sh" mangadl-server
    files+=(out/mangadl-server)
fi
# Секреты — вне репозитория. Client ID Google секретом не считается, но в
# логи и отчёты его тоже не пишем; allowlist уходит по stdin.
secrets=${MANGADL_SECRETS:-$HOME/.mangadl-secrets}
win() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
cid=""
if [ -f "$secrets/google-oauth-desktop.json" ]; then
    cid=$(node -e "process.stdout.write(require(process.argv[1]).installed.client_id)" \
        "$(win "$secrets/google-oauth-desktop.json")")
fi
# Три подключения на выкатку: у sshd на tidewill fail2ban (лимит попыток).
# 1) папка, снять health-заглушку TLS (S3-03; [.] — не убить свой же шелл),
#    allowlist по stdin в файл 0600 — install.sh внесёт его и удалит.
al=/dev/null
[ "$mode" = all ] && [ -f "$secrets/allowlist.txt" ] && al=$secrets/allowlist.txt
ssh "$host" 'mkdir -p ~/mangadl-deploy && { pkill -f "http[.]server 8788"; umask 077;
    cat >~/mangadl-deploy/allowlist.txt; }' <"$al"
scp -q "${files[@]/#/$here/}" "$host:mangadl-deploy/"
# 3) -t: после отката временного sudo (STATUS) sudo один раз спросит пароль.
ssh -t "$host" "sudo MANGADL_DOMAIN=$domain MANGADL_GOOGLE_CLIENT_IDS=$cid sh ~/mangadl-deploy/install.sh $mode"
if [ "$mode" = all ]; then
    curl -fsS "https://$domain/v1/health"
    echo
fi
