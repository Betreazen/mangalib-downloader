//! Cookie-jar сессионного сайта, который обновляется ответами сервера.
//!
//! Зачем: ReadManga (Spring Security, persistent remember-me) **ротирует**
//! `remember_me` (и `JSESSIONID`) через `Set-Cookie` при каждом входе по
//! «запомнить меня». Старое значение одноразовое: повтор сервер считает кражей и
//! гасит ВСЕ сессии пользователя (и в его браузере тоже). Статичный заголовок
//! `Cookie` из tokens.json сжигал вход со второго же запроса. Поэтому jar —
//! `CookieStore` reqwest: ответы (в том числе промежуточные редиректы) сразу
//! обновляют его, а изменения уходят в приёмник [`set_rotation_sink`] (оболочка
//! сохраняет токен туда же, где он лежит).
//!
//! Jar общий на процесс ([`SessionJar::shared`]): параллельные адаптеры и
//! проверка входа с одним и тем же (даже уже устаревшим) токеном работают с
//! одной и той же актуальной копией, а не повторяют сожжённое значение.

use std::sync::{Arc, Mutex, OnceLock};

use reqwest::header::HeaderValue;

/// Куки «запомнить меня», которые сервер ротирует. Без приёмника ротации
/// (CLI-прогоны, сервер) их не шлём: новое значение некуда сохранить, а повтор
/// старого после перезапуска разлогинил бы пользователя везде.
const REMEMBER_ME: &[&str] = &["remember_me", "remember-me"];

/// Сайты с ротирующейся сессией: их вход — **только на этом устройстве**. Один
/// jar на двух устройствах (синк логинов, мастер-токен) ротировался бы каждым
/// по-своему, и повтор чужого устаревшего значения сервер счёл бы кражей —
/// погасил бы все сессии пользователя. comx (DLE: `dle_user_id`/`dle_password`
/// статичны) не ротирует — синкается как раньше.
const DEVICE_LOCAL_SOURCES: &[&str] = &["readmanga"];

/// Вход на сайт не синкается между устройствами (см. [`DEVICE_LOCAL_SOURCES`]).
pub fn device_local(source_id: &str) -> bool {
    DEVICE_LOCAL_SOURCES.contains(&source_id)
}

/// Все такие сайты (миграция и сборка личных токенов в аккаунте).
pub fn device_local_sources() -> &'static [&'static str] {
    DEVICE_LOCAL_SOURCES
}

/// Сколько прежних значений токена jar помнит как «свои» (снимки tokens.json,
/// сделанные до ротации, должны попадать в тот же jar).
const HISTORY: usize = 16;

/// Приёмник ротации: `(id источника, прежний токен, новый токен)`.
type Sink = Box<dyn Fn(&str, &str, &str) + Send + Sync>;

static SINK: OnceLock<Sink> = OnceLock::new();

/// Общие jar'ы процесса (по одному на источник+домен).
static JARS: Mutex<Vec<Arc<SessionJar>>> = Mutex::new(Vec::new());

/// Поставить приёмник ротации (один раз на процесс, как `bridge::set_global`).
/// Зовётся синхронно под блокировкой jar'а — порядок сохранений не путается.
/// Приёмник сам решает, сохранять ли: обычно — только если в хранилище всё ещё
/// лежит `prev` (иначе гостевой jar окна входа перетёр бы настоящий вход).
pub fn set_rotation_sink(f: impl Fn(&str, &str, &str) + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(f));
}

/// Есть ли куда сохранять ротацию (иначе remember-me не шлём).
pub fn sink_installed() -> bool {
    SINK.get().is_some()
}

/// Регистрируемый домен хоста (два последних лейбла): `a.zazaza.me` → `zazaza.me`.
fn registrable(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host.to_string(); // IP (тесты, локальный стенд) — целиком
    }
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    parts[parts.len().saturating_sub(2)..]
        .join(".")
        .to_lowercase()
}

/// `Cookie: a=b; c=d` → пары (имя, значение). Не cookie-токен → `None`.
fn parse_jar(token: &str) -> Option<Vec<(String, String)>> {
    let t = token.trim();
    let body = t
        .strip_prefix("Cookie: ")
        .or_else(|| t.strip_prefix("cookie: "))?;
    let pairs: Vec<(String, String)> = body
        .split(';')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    (!pairs.is_empty()).then_some(pairs)
}

fn header_of(cookies: &[(String, String)], skip_remember_me: bool) -> String {
    cookies
        .iter()
        .filter(|(k, _)| !(skip_remember_me && REMEMBER_ME.contains(&k.as_str())))
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Истекло ли по атрибутам `Expires` (`Thu, 01-Jan-1970 00:00:10 GMT` у Spring).
fn expired_at(expires: &str, now: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::DateTime::parse_from_rfc2822(&expires.replace('-', " ")).is_ok_and(|t| t <= now)
}

/// Применить один `Set-Cookie` к jar. Возвращает имя куки, если jar изменился.
fn apply_set_cookie(
    cookies: &mut Vec<(String, String)>,
    header: &str,
    domain: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<String> {
    let mut parts = header.split(';');
    let (name, value) = parts.next()?.split_once('=')?;
    let (name, value) = (name.trim(), value.trim().trim_matches('"'));
    if name.is_empty() {
        return None;
    }
    let (mut max_age, mut expires) = (None, None);
    for attr in parts {
        let (k, v) = attr.split_once('=').unwrap_or((attr, ""));
        match k.trim().to_ascii_lowercase().as_str() {
            "max-age" => max_age = v.trim().parse::<i64>().ok(),
            "expires" => expires = Some(v.trim().to_string()),
            // Чужой домен (браузер такую куку отверг бы) — не наша.
            "domain" => {
                let d = v.trim().trim_start_matches('.').to_lowercase();
                if d != domain && !d.ends_with(&format!(".{domain}")) {
                    return None;
                }
            }
            _ => {}
        }
    }
    // Max-Age главнее Expires (RFC 6265 §5.3).
    let delete = value.is_empty()
        || match max_age {
            Some(s) => s <= 0,
            None => expires.is_some_and(|e| expired_at(&e, now)),
        };
    let pos = cookies.iter().position(|(k, _)| k == name);
    match (delete, pos) {
        (true, Some(i)) => {
            cookies.remove(i);
        }
        (true, None) => return None,
        (false, Some(i)) if cookies[i].1 == value => return None,
        (false, Some(i)) => cookies[i].1 = value.to_string(),
        (false, None) => cookies.push((name.to_string(), value.to_string())),
    }
    Some(name.to_string())
}

struct JarState {
    cookies: Vec<(String, String)>,
    /// Все значения токена, которые этот jar уже имел (свежие — в конце).
    seen: Vec<String>,
}

/// Cookie-jar одного сайта (на его регистрируемом домене), см. модуль.
pub struct SessionJar {
    source_id: String,
    domain: String,
    /// Порт сайта — часть ключа общего jar'а (локальные стенды на одном IP).
    port: Option<u16>,
    state: Mutex<JarState>,
}

impl SessionJar {
    /// Новый jar из токена `Cookie: …` для сайта на `base_url`. Не cookie-токен
    /// или URL без хоста → `None`.
    pub fn new(source_id: &str, token: &str, base_url: &str) -> Option<Self> {
        let cookies = parse_jar(token)?;
        let url = reqwest::Url::parse(base_url).ok()?;
        let host = url.host_str()?.to_string();
        Some(Self {
            source_id: source_id.to_string(),
            domain: registrable(&host),
            port: url.port_or_known_default(),
            state: Mutex::new(JarState {
                cookies,
                seen: vec![token.trim().to_string()],
            }),
        })
    }

    /// Общий jar процесса: если `token` — текущее или прежнее значение уже
    /// живущего jar'а этого сайта, отдаём его (с актуальными куками), иначе
    /// заводим новый (новый вход) вместо старого.
    pub fn shared(source_id: &str, token: &str, base_url: &str) -> Option<Arc<Self>> {
        let fresh = Self::new(source_id, token, base_url)?;
        let mut jars = JARS.lock().unwrap_or_else(|p| p.into_inner());
        let same_site = |j: &Arc<Self>| {
            j.source_id == fresh.source_id && j.domain == fresh.domain && j.port == fresh.port
        };
        if let Some(j) = jars.iter().find(|j| same_site(j) && j.knows(token)) {
            return Some(j.clone());
        }
        jars.retain(|j| !same_site(j));
        let jar = Arc::new(fresh);
        jars.push(jar.clone());
        Some(jar)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, JarState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn knows(&self, token: &str) -> bool {
        let t = token.trim();
        self.lock().seen.iter().any(|s| s == t)
    }

    /// Текущий токен `Cookie: …` (то, что надо хранить в tokens.json).
    pub fn token(&self) -> String {
        format!("Cookie: {}", header_of(&self.lock().cookies, false))
    }

    fn matches(&self, url: &reqwest::Url) -> bool {
        url.host_str().is_some_and(|h| {
            let h = h.to_lowercase();
            h == self.domain || h.ends_with(&format!(".{}", self.domain))
        })
    }

    /// Применить `Set-Cookie` ответа с `url`; при изменении — приёмник ротации.
    fn absorb<'a>(&self, headers: impl Iterator<Item = &'a str>, url: &reqwest::Url) {
        if !self.matches(url) {
            return;
        }
        let mut st = self.lock();
        let prev = format!("Cookie: {}", header_of(&st.cookies, false));
        let now = chrono::Utc::now();
        let changed: Vec<String> = headers
            .filter_map(|h| apply_set_cookie(&mut st.cookies, h, &self.domain, now))
            .collect();
        if changed.is_empty() {
            return;
        }
        let next = format!("Cookie: {}", header_of(&st.cookies, false));
        tracing::debug!(
            source = %self.source_id,
            path = url.path(),
            cookies = ?changed,
            "сервер обновил куки сессии (Set-Cookie)"
        );
        if !st.seen.contains(&next) {
            st.seen.push(next.clone());
            let extra = st.seen.len().saturating_sub(HISTORY);
            st.seen.drain(..extra);
        }
        // Под блокировкой jar'а: сохранения одного jar'а идут строго по порядку.
        if let Some(sink) = SINK.get() {
            sink(&self.source_id, &prev, &next);
        }
    }

    /// Заголовок `Cookie` для запроса на `url` (чужим хостам — ничего).
    fn header_for(&self, url: &reqwest::Url, send_remember_me: bool) -> Option<HeaderValue> {
        if !self.matches(url) {
            return None;
        }
        let h = header_of(&self.lock().cookies, !send_remember_me);
        (!h.is_empty())
            .then(|| HeaderValue::from_str(&h).ok())
            .flatten()
    }
}

/// Вид jar'а для одного клиента reqwest: слать ли remember-me.
pub struct JarView {
    jar: Arc<SessionJar>,
    send_remember_me: bool,
}

impl JarView {
    pub fn new(jar: Arc<SessionJar>, send_remember_me: bool) -> Self {
        Self {
            jar,
            send_remember_me,
        }
    }
}

impl reqwest::cookie::CookieStore for JarView {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &reqwest::Url) {
        self.jar
            .absorb(headers.filter_map(|h| h.to_str().ok()), url);
    }

    fn cookies(&self, url: &reqwest::Url) -> Option<HeaderValue> {
        self.jar.header_for(url, self.send_remember_me)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> reqwest::Url {
        s.parse().expect("валидный URL")
    }

    fn jar(token: &str) -> SessionJar {
        SessionJar::new("t", token, "https://a.zazaza.me").expect("cookie-токен")
    }

    #[test]
    fn rotation_updates_and_deletes_by_name() {
        let j = jar("Cookie: JSESSIONID=s1; remember_me=r1; __ddg1_=d");
        j.absorb(
            [
                "remember_me=r2; Max-Age=2592000; Path=/; HttpOnly",
                "JSESSIONID=s2; Path=/; Secure",
                "__ddg1_=; Max-Age=0",
                "sso_timeout_1=x; Domain=.zazaza.me",
            ]
            .into_iter(),
            &url("https://a.zazaza.me/"),
        );
        assert_eq!(
            j.token(),
            "Cookie: JSESSIONID=s2; remember_me=r2; sso_timeout_1=x"
        );
        // Spring гасит куку прошедшим Expires с дефисами.
        j.absorb(
            ["remember_me=gone; Expires=Thu, 01-Jan-1970 00:00:10 GMT"].into_iter(),
            &url("https://a.zazaza.me/x"),
        );
        assert_eq!(j.token(), "Cookie: JSESSIONID=s2; sso_timeout_1=x");
    }

    #[test]
    fn foreign_hosts_neither_get_nor_set_cookies() {
        let j = jar("Cookie: JSESSIONID=s1");
        // Сессия SSO-домена (GroupLe) не должна перетереть сессию зеркала.
        j.absorb(
            ["JSESSIONID=grouple"].into_iter(),
            &url("https://3.grouple.co/internal/auth"),
        );
        j.absorb(
            ["JSESSIONID=evil; Domain=grouple.co"].into_iter(),
            &url("https://a.zazaza.me/"),
        );
        assert_eq!(j.token(), "Cookie: JSESSIONID=s1");
        assert!(j.header_for(&url("https://3.grouple.co/"), true).is_none());
        assert!(j.header_for(&url("https://b.zazaza.me/"), true).is_some());
    }

    #[test]
    fn remember_me_is_held_back_without_persistence() {
        let j = jar("Cookie: JSESSIONID=s1; remember_me=r1");
        let u = url("https://a.zazaza.me/");
        assert_eq!(
            j.header_for(&u, false).unwrap().to_str().unwrap(),
            "JSESSIONID=s1"
        );
        assert_eq!(
            j.header_for(&u, true).unwrap().to_str().unwrap(),
            "JSESSIONID=s1; remember_me=r1"
        );
    }

    #[test]
    fn shared_jar_is_found_by_stale_token_and_replaced_by_new_login() {
        let old = "Cookie: JSESSIONID=s1; remember_me=r1";
        let a = SessionJar::shared("shared-test", old, "https://a.zazaza.me").unwrap();
        a.absorb(["remember_me=r2"].into_iter(), &url("https://a.zazaza.me/"));
        // Снимок tokens.json до ротации попадает в тот же (уже обновлённый) jar.
        let b = SessionJar::shared("shared-test", old, "https://a.zazaza.me").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(b.token().contains("remember_me=r2"));
        let c = SessionJar::shared("shared-test", &b.token(), "https://a.zazaza.me").unwrap();
        assert!(Arc::ptr_eq(&a, &c));
        // Новый вход (другой jar) — новый общий jar.
        let d = SessionJar::shared("shared-test", "Cookie: JSESSIONID=n", "https://a.zazaza.me")
            .unwrap();
        assert!(!Arc::ptr_eq(&a, &d));
        assert!(SessionJar::shared("shared-test", "Bearer x", "https://a.zazaza.me").is_none());
    }
}
