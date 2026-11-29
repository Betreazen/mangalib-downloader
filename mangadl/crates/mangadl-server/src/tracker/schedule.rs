//! Чистая логика серверного трекера (спека S3 §4.2, §4.4): когда опрашивать
//! цель, как ошибка сайта меняет его здоровье. Без IO и часов — `now` и
//! случайность передаются аргументами, поэтому всё проверяется юнит-тестами.

use mangadl_core::error::SourceError;

/// Разброс интервала опроса: 2 ч ± 20 %.
pub const JITTER: f64 = 0.2;
/// Столько 403/429 подряд — и сайт серверу «недоступен» (D33).
pub const STRIKES_TO_DOWN: u32 = 3;
/// Первый простой сайта и потолок удвоения.
pub const DOWN_FIRST_MS: i64 = 6 * 3600 * 1000;
pub const DOWN_MAX_MS: i64 = 24 * 3600 * 1000;

/// Что сервер думает о сайте.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteState {
    Ok,
    /// Режет сервер (403/429): до `until` не опрашиваем, потом один пробный опрос.
    Down,
    /// Нужен WebView-мост: проверяют только клиенты.
    Client,
}

impl SiteState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Down => "down",
            Self::Client => "client",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "down" => Self::Down,
            "client" => Self::Client,
            _ => Self::Ok,
        }
    }
}

/// Строка `tracker_sites`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteHealth {
    pub state: SiteState,
    /// 403/429 подряд.
    pub strikes: u32,
    /// `Down` до (мс).
    pub until: i64,
    /// Длина текущего простоя: следующий удваивается.
    pub down_ms: i64,
}

impl Default for SiteHealth {
    fn default() -> Self {
        Self {
            state: SiteState::Ok,
            strikes: 0,
            until: 0,
            down_ms: 0,
        }
    }
}

/// Итог одного `get_chapters` для машины здоровья.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    /// 403/429 после ретраев `http.rs`.
    Blocked,
    /// `NotImplemented`: адаптеру нужен мост.
    Bridge,
    /// Сеть, разбор, 404, нужен вход — беда цели, а не сайта.
    TargetFail,
}

/// Классификация ошибки адаптера. Статус берётся из текста `SourceError::Http`
/// (`"HTTP 403"`, в т.ч. `"HTTP 403 (редирект на …)"`): god-node не трогаем.
pub fn classify(e: &SourceError) -> Outcome {
    match e {
        SourceError::Http(_, msg) if msg.starts_with("HTTP 403") || msg.starts_with("HTTP 429") => {
            Outcome::Blocked
        }
        SourceError::NotImplemented(..) => Outcome::Bridge,
        _ => Outcome::TargetFail,
    }
}

/// Можно ли сейчас опрашивать сайт. `Down` с истёкшим `until` пускает пробный
/// опрос (вызывающий берёт одну цель).
pub fn site_ready(h: &SiteHealth, now: i64) -> bool {
    match h.state {
        SiteState::Ok => true,
        SiteState::Down => now >= h.until,
        SiteState::Client => false,
    }
}

/// Новое здоровье сайта после опроса.
pub fn next_health(h: SiteHealth, outcome: Outcome, now: i64) -> SiteHealth {
    match outcome {
        Outcome::Ok => SiteHealth::default(),
        Outcome::Bridge => SiteHealth {
            state: SiteState::Client,
            ..SiteHealth::default()
        },
        Outcome::TargetFail => h,
        Outcome::Blocked => {
            // Пробный опрос после простоя провалился — сразу следующий простой.
            let strikes = if h.state == SiteState::Down {
                STRIKES_TO_DOWN
            } else {
                h.strikes + 1
            };
            if strikes < STRIKES_TO_DOWN {
                return SiteHealth { strikes, ..h };
            }
            let down_ms = if h.down_ms == 0 {
                DOWN_FIRST_MS
            } else {
                (h.down_ms * 2).min(DOWN_MAX_MS)
            };
            SiteHealth {
                state: SiteState::Down,
                strikes,
                until: now + down_ms,
                down_ms,
            }
        }
    }
}

/// Следующий опрос цели: `interval ± 20 %`. `u` — случайное в `[0, 1)`.
pub fn next_poll_at(now: i64, interval_ms: i64, u: f64) -> i64 {
    let k = 1.0 - JITTER + 2.0 * JITTER * u.clamp(0.0, 1.0);
    now + (interval_ms as f64 * k) as i64
}

/// Первый опрос новой цели размазан по всему интервалу: после деплоя сайты
/// не получают сотни запросов разом.
pub fn first_poll_at(now: i64, interval_ms: i64, u: f64) -> i64 {
    now + (interval_ms as f64 * u.clamp(0.0, 1.0)) as i64
}

/// Новые ключи: есть сейчас, не было в прошлый раз. Первый опрос (`prev = None`)
/// новыми ничего не считает (спека §4.3). Порядок — как пришло с сайта.
pub fn new_keys(prev: Option<&[String]>, now: &[String]) -> Vec<String> {
    let Some(prev) = prev else {
        return Vec::new();
    };
    let old: std::collections::HashSet<&str> = prev.iter().map(String::as_str).collect();
    now.iter()
        .filter(|k| !old.contains(k.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600 * 1000;

    fn http(msg: &str) -> SourceError {
        SourceError::Http("u".into(), msg.into())
    }

    #[test]
    fn classify_by_status_text() {
        assert_eq!(classify(&http("HTTP 403")), Outcome::Blocked);
        assert_eq!(classify(&http("HTTP 429")), Outcome::Blocked);
        assert_eq!(
            classify(&http("HTTP 403 (редирект на /x)")),
            Outcome::Blocked
        );
        assert_eq!(classify(&http("HTTP 404")), Outcome::TargetFail);
        assert_eq!(
            classify(&http("Запрос не удался после 4 попыток")),
            Outcome::TargetFail
        );
        assert_eq!(
            classify(&SourceError::NotImplemented("n".into(), "мост".into())),
            Outcome::Bridge
        );
        assert_eq!(
            classify(&SourceError::AuthRequired("n".into())),
            Outcome::TargetFail
        );
    }

    #[test]
    fn three_blocks_in_a_row_take_site_down_then_probe_doubles() {
        let mut h = SiteHealth::default();
        h = next_health(h, Outcome::Blocked, 0);
        h = next_health(h, Outcome::TargetFail, 0); // беда цели серию не рвёт
        h = next_health(h, Outcome::Blocked, 0);
        assert_eq!((h.state, h.strikes), (SiteState::Ok, 2));
        h = next_health(h, Outcome::Blocked, 10);
        assert_eq!(h.state, SiteState::Down);
        assert_eq!(h.until, 10 + 6 * H);
        assert!(!site_ready(&h, 10 + 6 * H - 1));
        assert!(site_ready(&h, 10 + 6 * H), "после простоя — пробный опрос");
        // Проба снова 429 → простой вдвое дольше, потолок 24 ч.
        h = next_health(h, Outcome::Blocked, 100);
        assert_eq!(h.until, 100 + 12 * H);
        h = next_health(h, Outcome::Blocked, 0);
        h = next_health(h, Outcome::Blocked, 0);
        assert_eq!(h.down_ms, 24 * H);
        // Удачная проба — сайт снова ok, счётчики с нуля.
        assert_eq!(next_health(h, Outcome::Ok, 0), SiteHealth::default());
    }

    #[test]
    fn success_resets_strikes_and_bridge_is_permanent() {
        let h = next_health(SiteHealth::default(), Outcome::Blocked, 0);
        assert_eq!(next_health(h, Outcome::Ok, 0).strikes, 0);
        let c = next_health(SiteHealth::default(), Outcome::Bridge, 0);
        assert_eq!(c.state, SiteState::Client);
        assert!(!site_ready(&c, i64::MAX));
        assert_eq!(SiteState::parse(c.state.as_str()), SiteState::Client);
    }

    #[test]
    fn poll_times_stay_within_jitter() {
        let i = 2 * H;
        assert_eq!(next_poll_at(0, i, 0.0), (i as f64 * 0.8) as i64);
        assert_eq!(next_poll_at(0, i, 1.0), (i as f64 * 1.2) as i64);
        assert_eq!(next_poll_at(5, i, 0.5), 5 + i);
        assert_eq!(first_poll_at(0, i, 0.0), 0);
        assert_eq!(first_poll_at(0, i, 0.999), (i as f64 * 0.999) as i64);
    }

    #[test]
    fn first_poll_has_no_new_keys() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(new_keys(None, &s(&["1-1", "1-2"])).is_empty());
        assert_eq!(
            new_keys(Some(&s(&["1-1"])), &s(&["1-1", "1-2", "1-3"])),
            s(&["1-2", "1-3"])
        );
        assert!(
            new_keys(Some(&s(&["1-1", "1-2"])), &s(&["1-1"])).is_empty(),
            "пропажа — не новое"
        );
    }
}
