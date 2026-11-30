#!/usr/bin/env bash
# Мониторинг сервера с ПК, только чтение.
#   deploy/status.sh
# Снаружи (всегда): health, /v1/update/latest.json, ответ /v1/events без
# сессии, сервис и диск. Изнутри (трекер, сбои клиентов, пользователи,
# журнал) — через обёртку /usr/local/sbin/mangadl-status по узкому
# sudo-правилу 91-mangadl-status; без правила этот раздел честно пропускается.
set -uo pipefail
host=${MANGADL_HOST:-tidewill}
domain=${MANGADL_DOMAIN:-193-181-219-218.sslip.io}
check() { # путь, ожидаемый код
    code=$(curl -s -o /tmp/mdl-status.$$ -m 15 -w "%{http_code}" -H "X-MangaDL-Version: 9.9.9" "https://$domain$1")
    printf '%-24s %s (ждём %s) %s\n' "$1" "$code" "$2" "$(head -c 80 /tmp/mdl-status.$$)"
    rm -f /tmp/mdl-status.$$
}
echo "== снаружи"
check /v1/health 200
check /v1/update/latest.json 200
check /v1/events 401
ssh "$host" '
echo "== сервис и диск"
systemctl is-active mangadl-server
systemctl show mangadl-server -p ActiveEnterTimestamp -p NRestarts --value | paste -sd " "
df -h /var/lib | tail -1
systemctl list-timers mangadl-backup.timer --no-pager | sed -n 2p
if sudo -n /usr/local/sbin/mangadl-status >/tmp/mdl-status.out 2>&1; then
    # Адреса пользователей наружу не выводим — только их число.
    awk "/^== пользователи/{u=1; print; next} /^== /{u=0} !u" /tmp/mdl-status.out |
        grep -v "^ник |" | tail -n 60
    echo "пользователей: $(awk "/^== пользователи/{u=1; next} /^== /{u=0} u" /tmp/mdl-status.out | grep -vc "^ник |")"
else
    echo "== изнутри: нет правила 91-mangadl-status (sudo без пароля) — трекер, сбои и журнал не видны"
fi
rm -f /tmp/mdl-status.out'
