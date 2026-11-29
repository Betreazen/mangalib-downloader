#!/bin/sh
# Откат MangaDL на сервере.
#   sudo sh rollback.sh          # снять сервис и блок Caddy; данные /var/lib/mangadl остаются
#   sudo sh rollback.sh --bin    # только вернуть прежний бинарь (.prev) и перезапустить
#   sudo sh rollback.sh --purge  # как без флагов + удалить данные, конфиг и пользователя
set -eu
CADDYFILE=${CADDYFILE:-/etc/rustcraft-web/Caddyfile}
CADDY_UNIT=${CADDY_UNIT:-rustcraft-web}
CADDY_BIN=${CADDY_BIN:-/opt/rustcraft-web/caddy}
CADDY_USER=${CADDY_USER:-rustcraft-web}
CADDY_HOME=${CADDY_HOME:-/var/lib/rustcraft-web}
NEIGHBOR_URL=${NEIGHBOR_URL:-https://rustcraft-mc.games/}
LOG=/var/log/mangadl-deploy.log

log() { echo "$(date -u +%FT%TZ) rollback: $*" | tee -a "$LOG"; }

if [ "${1:-}" = "--bin" ]; then
    [ -f /opt/mangadl/mangadl-server.prev ] || { log "нет .prev"; exit 1; }
    cp -p /opt/mangadl/mangadl-server.prev /opt/mangadl/mangadl-server
    systemctl restart mangadl-server
    log "бинарь возвращён из .prev"
    exit 0
fi

systemctl disable --now mangadl-server mangadl-backup.timer 2>/dev/null || true
rm -f /etc/systemd/system/mangadl-server.service /etc/systemd/system/mangadl-backup.service \
    /etc/systemd/system/mangadl-backup.timer /usr/local/bin/mdl-admin
systemctl daemon-reload
log "юниты и mdl-admin удалены"

if grep -q '^# mangadl begin' "$CADDYFILE"; then
    new="$CADDYFILE.mangadl-new"
    awk '/^# mangadl begin/{skip=1} !skip{print} /^# mangadl end/{skip=0}' "$CADDYFILE" >"$new"
    sudo -u "$CADDY_USER" env XDG_DATA_HOME="$CADDY_HOME" XDG_CONFIG_HOME="$CADDY_HOME" \
        "$CADDY_BIN" validate --config "$new" --adapter caddyfile >/dev/null 2>&1
    bak="$CADDYFILE.bak-mangadl-$(date +%Y%m%d-%H%M%S)"
    cp -p "$CADDYFILE" "$bak"
    cat "$new" >"$CADDYFILE"
    rm -f "$new"
    systemctl restart "$CADDY_UNIT"
    sleep 2
    curl -fsS -o /dev/null -m 15 "$NEIGHBOR_URL" && log "caddy: блок снят, $NEIGHBOR_URL ok (бэкап $bak)" ||
        log "caddy: блок снят, НО $NEIGHBOR_URL не отвечает — проверь (бэкап $bak)"
fi

if [ "${1:-}" = "--purge" ]; then
    rm -rf /opt/mangadl /etc/mangadl /var/lib/mangadl
    userdel mangadl 2>/dev/null || true
    log "purge: /opt/mangadl, /etc/mangadl, /var/lib/mangadl и пользователь удалены"
fi
