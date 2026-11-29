#!/usr/bin/env bash
# Мониторинг сервера с ПК: сервис, трекер (что реально опрашивается), сбои
# клиентов, ошибки журнала за сутки, диск и бэкапы. Только чтение.
#   deploy/status.sh            # tidewill
# Нужен sudo на сервере (mdl-admin читает БД сервиса, journalctl — журнал).
set -euo pipefail
host=${MANGADL_HOST:-tidewill}
domain=${MANGADL_DOMAIN:-193-181-219-218.sslip.io}
echo "== health снаружи"
curl -fsS -m 15 "https://$domain/v1/health" && echo
ssh "$host" 'set -e
echo "== сервис"
systemctl is-active mangadl-server
systemctl show mangadl-server -p ActiveEnterTimestamp -p NRestarts --value | paste -sd " "
echo "== трекер (admin tracker)"
sudo -n mdl-admin admin tracker
echo "== сбои клиентов за сутки (admin health)"
sudo -n mdl-admin admin health --days 1
echo "== пользователи"
sudo -n mdl-admin admin users | tail -n +2 | wc -l
echo "== ошибки и предупреждения журнала за 24 ч"
sudo -n journalctl -u mangadl-server --since "-24h" -p warning --no-pager -o cat | tail -15
sudo -n journalctl -u mangadl-server --since "-24h" --no-pager -o cat | grep -c "WARN\|ERROR" || true
echo "== диск и бэкапы"
df -h /var/lib | tail -1
if sudo -n test -d /var/lib/mangadl/backups; then sudo -n ls -la /var/lib/mangadl/backups | tail -3; else echo "бэкапов ещё нет"; fi
systemctl list-timers mangadl-backup.timer --no-pager | sed -n 2p'
