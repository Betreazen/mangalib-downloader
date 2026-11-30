//! DTO HTTP API v1 и константы протокола (спека S1 §6).

use serde::{Deserialize, Serialize};

use crate::Record;

pub const VERSION_HEADER: &str = "x-mangadl-version";
pub const PUSH_LIMIT: usize = 500;
pub const PULL_LIMIT: usize = 2000;
pub const HISTORY_LIMIT: usize = 50;
/// Сайты, для которых разрешён мастер-токен (D32).
pub const MASTER_SOURCES: &[&str] = &["mangalib", "yaoilib", "hentailib", "remanga"];
/// Настройки, которые живут в аккаунте; остальные — на устройстве.
pub const SYNCED_SETTINGS: &[&str] = &[
    "theme",
    "makeCbz",
    "skipExisting",
    "trackerHours",
    "adult",
    "reports",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub version: String,
    pub min_client: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub platform: String,
    /// Постоянный id установки (Q-S4-2): повторный вход не плодит устройства.
    #[serde(default)]
    pub install_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoogleAuthRequest {
    pub id_token: String,
    pub device: DeviceInfo,
    /// Android Credential Manager (S5): сервер сверяет с claim `nonce`.
    #[serde(default)]
    pub nonce: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: String,
    pub nick: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthResponse {
    pub session: String,
    pub user: UserInfo,
    pub device_id: String,
}

/// Строка `GET /v1/devices` (S4 §5, UI «Мои устройства»). Сколько глав на
/// устройстве, клиент считает сам по записям `inventory`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub app_version: String,
    pub created_at: i64,
    pub last_seen: i64,
    /// Устройство, с которого пришёл запрос.
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Me {
    pub id: String,
    pub nick: Option<String>,
    pub email: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NickRequest {
    pub nick: String,
}

/// `GET /v1/nick/available?nick=` → свободен ли ник (свой текущий — свободен).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NickAvailability {
    pub available: bool,
    /// `bad_nick` (правила D20) или `nick_taken`.
    pub reason: Option<String>,
}

/// Текст правил ника для человека (сервер и клиент говорят одинаково).
pub const NICK_RULES: &str = "ник: 3–24 символа, буквы, цифры и _";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncRequest {
    pub cursor: i64,
    pub push: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alias {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncResponse {
    pub cursor: i64,
    pub pull: Vec<Record>,
    pub more: bool,
    pub aliases: Vec<Alias>,
    /// Текущий ник аккаунта: смена на другом устройстве доходит синком.
    #[serde(default)]
    pub nick: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportItem {
    pub source_id: Option<String>,
    pub step: String,
    pub kind: String,
    pub count: u32,
    pub app_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportsRequest {
    pub items: Vec<ReportItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
    pub message: String,
}

/// Правила ника D20: 3–24 символа, латиница, кириллица, цифры, `_`.
pub fn valid_nick(s: &str) -> bool {
    let n = s.chars().count();
    (3..=24).contains(&n)
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || c == '_'
                || ('А'..='я').contains(&c)
                || c == 'Ё'
                || c == 'ё'
        })
}

/// `a < b` для версий вида `x.y.z` (нечисловые части считаются нулём).
pub fn version_lt(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> { s.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (mut x, mut y) = (parse(a), parse(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x < y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nick_rules() {
        for ok in ["abc", "Луффи_99", "Ёжик", "a_b_c_d_e_f_g_h_i_j_k_l_"] {
            assert!(valid_nick(ok), "{ok}");
        }
        for bad in ["ab", "a b c", "ник!", "", "abcdefghijklmnopqrstuvwxy"] {
            assert!(!valid_nick(bad), "{bad}");
        }
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_lt("0.9.0", "0.10.0"));
        assert!(version_lt("1.2", "1.2.1"));
        assert!(!version_lt("1.2.0", "1.2"));
        assert!(!version_lt("2.0.0", "1.9.9"));
    }

    #[test]
    fn sync_request_shape() {
        let v = serde_json::to_value(SyncRequest::default()).unwrap();
        assert_eq!(v, serde_json::json!({"cursor": 0, "push": []}));
    }

    #[test]
    fn device_info_without_install_id_parses() {
        let d: DeviceInfo = serde_json::from_str(r#"{"name":"ПК","platform":"windows"}"#).unwrap();
        assert_eq!(d.install_id, None);
    }
}
