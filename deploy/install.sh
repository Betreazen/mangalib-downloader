#!/bin/sh
# Установка/обновление MangaDL на сервере (всё, что требует sudo). Запуск из
# каталога с артефактами (его заполняет deploy.sh):
#   sudo MANGADL_DOMAIN=<домен> sh install.sh          # пользователь, бинарь, юниты, Caddy
#   sudo MANGADL_DOMAIN=<домен> sh install.sh caddy    # только блок Caddy
# Каждое действие пишется в /var/log/mangadl-deploy.log — по нему видно, что
# откатывать (rollback.sh).
set -eu
: "${MANGADL_DOMAIN:?нужен MANGADL_DOMAIN}"
CADDYFILE=${CADDYFILE:-/etc/rustcraft-web/Caddyfile}
CADDY_UNIT=${CADDY_UNIT:-rustcraft-web}
CADDY_BIN=${CADDY_BIN:-/opt/rustcraft-web/caddy}
CADDY_USER=${CADDY_USER:-rustcraft-web}
CADDY_HOME=${CADDY_HOME:-/var/lib/rustcraft-web}
# Сайт-сосед: после рестарта Caddy обязан отвечать, иначе откат.
NEIGHBOR_URL=${NEIGHBOR_URL:-https://rustcraft-mc.games/}
HERE=$(cd "$(dirname "$0")" && pwd)
LOG=/var/log/mangadl-deploy.log

log() { echo "$(date -u +%FT%TZ) $*" | tee -a "$LOG"; }

# Вывод validate (JSON-лог Caddy) показываем только при ошибке.
caddy_validate() {
    out=$(sudo -u "$CADDY_USER" env XDG_DATA_HOME="$CADDY_HOME" XDG_CONFIG_HOME="$CADDY_HOME" \
        "$CADDY_BIN" validate --config "$1" --adapter caddyfile 2>&1) || {
        echo "$out" >&2
        return 1
    }
}

neighbor_ok() { curl -fsS -o /dev/null -m 15 "$NEIGHBOR_URL"; }

# Записать $1 в Caddyfile и перезапустить Caddy. В конфиге `admin off`, а у
# юнита нет ExecReload — reload невозможен, только restart (~1 с простоя).
# Сосед не ответил (а до правки отвечал) — вернуть бэкап $2.
caddy_switch() {
    was_ok=0
    neighbor_ok && was_ok=1
    cat "$1" >"$CADDYFILE" # cat >, а не mv: владелец и права файла остаются
    systemctl restart "$CADDY_UNIT"
    sleep 2
    if [ "$was_ok" = 1 ] && ! neighbor_ok; then
        log "caddy: $NEIGHBOR_URL не отвечает после restart — откат из $2"
        cat "$2" >"$CADDYFILE"
        systemctl restart "$CADDY_UNIT"
        exit 1
    fi
    log "caddy: $CADDY_UNIT перезапущен, $NEIGHBOR_URL ok (до правки: $was_ok)"
}

# Блок MangaDL между маркерами; повторный запуск не дублирует и без изменений
# Caddy не трогает.
caddy_apply() {
    new="$CADDYFILE.mangadl-new"
    awk '/^# mangadl begin/{skip=1} !skip{print} /^# mangadl end/{skip=0}' "$CADDYFILE" >"$new"
    {
        echo '# mangadl begin'
        sed "s/__MANGADL_DOMAIN__/$MANGADL_DOMAIN/" "$HERE/Caddyfile.mangadl"
        echo '# mangadl end'
    } >>"$new"
    if cmp -s "$new" "$CADDYFILE"; then
        rm -f "$new"
        log "caddy: без изменений"
        return
    fi
    if ! caddy_validate "$new"; then
        rm -f "$new"
        log "caddy: validate НЕ прошёл, Caddyfile не тронут"
        exit 1
    fi
    bak="$CADDYFILE.bak-mangadl-$(date +%Y%m%d-%H%M%S)"
    cp -p "$CADDYFILE" "$bak"
    log "caddy: бэкап $bak; вставляю блок $MANGADL_DOMAIN"
    caddy_switch "$new" "$bak"
    rm -f "$new"
}

# Задать ключ env-файла, только если он там пустой: секреты не перезаписываются
# при повторном деплое. Значение в журнал не пишется.
env_set() {
    f=/etc/mangadl/server.env
    if grep -q "^$1=$" "$f"; then
        sed -i "s|^$1=$|$1=$2|" "$f"
        log "env: задан $1"
    fi
}

# Дописать ключ, если его в env-файле нет совсем (новые переменные новых версий).
env_ensure() {
    f=/etc/mangadl/server.env
    if ! grep -q "^$1=" "$f"; then
        echo "$1=$2" >>"$f"
        log "env: добавлен $1=$2"
    fi
}

install_app() {
    [ -f "$HERE/mangadl-server" ] || { log "нет $HERE/mangadl-server"; exit 1; }
    if ! id mangadl >/dev/null 2>&1; then
        useradd --system --home-dir /var/lib/mangadl --no-create-home \
            --shell /usr/sbin/nologin mangadl
        log "useradd mangadl"
    fi
    install -d -m 0755 /opt/mangadl
    if [ -f /opt/mangadl/mangadl-server ]; then
        # Бэкап — ПРЕЖНИМ бинарём: `backup` открывает БД с миграциями, новый
        # применил бы свои до снимка.
        if [ -f /var/lib/mangadl/mangadl.db ]; then
            /usr/local/bin/mdl-admin backup /var/lib/mangadl/backups --keep 14 | tee -a "$LOG"
        fi
        cp -p /opt/mangadl/mangadl-server /opt/mangadl/mangadl-server.prev
    fi
    install -m 0755 "$HERE/mangadl-server" /opt/mangadl/mangadl-server.new
    mv -f /opt/mangadl/mangadl-server.new /opt/mangadl/mangadl-server
    install -m 0755 "$HERE/mdl-admin" /usr/local/bin/mdl-admin
    log "бинарь → /opt/mangadl/mangadl-server (прежний → .prev), /usr/local/bin/mdl-admin"
    install -d -m 0700 /etc/mangadl
    if [ ! -f /etc/mangadl/server.env ]; then
        # 0600 root: systemd читает EnvironmentFile до смены пользователя.
        install -m 0600 "$HERE/server.env.example" /etc/mangadl/server.env
        log "создан /etc/mangadl/server.env из шаблона"
    fi
    env_set MANGADL_TOKEN_KEY "$(/opt/mangadl/mangadl-server admin gen-key)"
    [ -n "${MANGADL_GOOGLE_CLIENT_IDS:-}" ] &&
        env_set MANGADL_GOOGLE_CLIENT_IDS "$MANGADL_GOOGLE_CLIENT_IDS"
    env_ensure MANGADL_RELEASES /var/lib/mangadl/releases
    # Раздача обновлений S4 (/v1/update/*): latest.json кладёт release.ps1;
    # пока релиза нет — заглушка 0.0.0, чтобы клиенты получали 200, а не 404.
    install -d -o mangadl -g mangadl -m 0755 /var/lib/mangadl/releases
    if [ ! -f /var/lib/mangadl/releases/latest.json ]; then
        echo '{"version":"0.0.0"}' >/var/lib/mangadl/releases/latest.json
        chown mangadl:mangadl /var/lib/mangadl/releases/latest.json
        log "releases: создан latest.json 0.0.0"
    fi
    for u in mangadl-server.service mangadl-backup.service mangadl-backup.timer; do
        install -m 0644 "$HERE/$u" "/etc/systemd/system/$u"
    done
    systemctl daemon-reload
    systemctl enable --now mangadl-backup.timer >/dev/null 2>&1
    systemctl enable mangadl-server >/dev/null 2>&1
    systemctl restart mangadl-server
    log "юниты установлены, mangadl-server перезапущен"
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        if curl -fsS -o /dev/null -m 3 http://127.0.0.1:8788/v1/health 2>/dev/null; then
            log "health ok"
            return
        fi
        sleep 1
    done
    log "health НЕ отвечает: journalctl -u mangadl-server -n 50"
    exit 1
}

# Обёртка мониторинга + узкое sudo-правило. Ставит пользователь сам (sudo с
# паролем): `install.sh status`. Правило проверяется visudo до установки.
install_status() {
    install -m 0755 -o root -g root "$HERE/mangadl-status" /usr/local/sbin/mangadl-status
    tmp=$(mktemp)
    cp "$HERE/sudoers-mangadl-status" "$tmp"
    if ! visudo -cf "$tmp" >/dev/null; then
        rm -f "$tmp"
        log "status: visudo НЕ принял правило, ничего не поставлено в sudoers.d"
        exit 1
    fi
    install -m 0440 -o root -g root "$tmp" /etc/sudoers.d/91-mangadl-status
    rm -f "$tmp"
    log "status: /usr/local/sbin/mangadl-status (0755) и /etc/sudoers.d/91-mangadl-status (0440)"
}

# Allowlist: deploy.sh кладёт его рядом (umask 077) — внести и сразу удалить.
allow_list() {
    f="$HERE/allowlist.txt"
    [ -s "$f" ] || { rm -f "$f"; return 0; }
    n=0
    while read -r e || [ -n "$e" ]; do
        e=$(printf %s "$e" | tr -d '\r ')
        [ -n "$e" ] || continue
        /usr/local/bin/mdl-admin admin allow "$e" >/dev/null && n=$((n + 1))
    done <"$f"
    rm -f "$f"
    echo "allowlist: $n адрес(ов)"
}

case "${1:-all}" in
caddy) caddy_apply ;;
status) install_status ;;
all)
    install_app
    caddy_apply
    allow_list
    ;;
*)
    echo "использование: install.sh [all|caddy|status]" >&2
    exit 2
    ;;
esac
