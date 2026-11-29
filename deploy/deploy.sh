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
files=(install.sh rollback.sh Caddyfile.mangadl mangadl-server.service
    mangadl-backup.service mangadl-backup.timer server.env.example mdl-admin)
if [ "$mode" = all ]; then
    "$here/build-linux.sh" mangadl-server
    files+=(out/mangadl-server)
fi
ssh "$host" 'mkdir -p ~/mangadl-deploy'
scp -q "${files[@]/#/$here/}" "$host:mangadl-deploy/"
ssh "$host" "sudo MANGADL_DOMAIN=$domain sh ~/mangadl-deploy/install.sh $mode"
if [ "$mode" = all ]; then
    curl -fsS "https://$domain/v1/health"
    echo
fi
