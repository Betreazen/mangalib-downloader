//! Запись сырых ответов API в golden-фикстуры (TESTING §3 `record`, §4).
//! Адаптеры «капают» тела ответов в глобальный приёмник (`tap`); команда
//! `record`/QA-панель включает его на время прогона и складывает файлы в
//! `fixtures/<source>/recorded/`. Вне записи tap — no-op, накладных нет.
//! Глобальный Mutex — сознательная простота dev-инструмента (иначе пришлось бы
//! протаскивать рекордер через трейт всех источников).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Один записанный ответ: откуда пришёл и что пришло.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub url: String,
    pub body: String,
}

static SINK: Mutex<Option<Vec<Recorded>>> = Mutex::new(None);

/// Включить запись (сбрасывает накопленное).
pub fn start() {
    *SINK.lock().expect("record-мьютекс не отравлен") = Some(Vec::new());
}

/// Выключить запись и забрать накопленное.
pub fn take() -> Vec<Recorded> {
    SINK.lock()
        .expect("record-мьютекс не отравлен")
        .take()
        .unwrap_or_default()
}

/// Точка вызова из `get_text` адаптеров: если запись включена — сохранить тело.
pub(crate) fn tap(url: &str, body: &str) {
    if let Some(sink) = SINK.lock().expect("record-мьютекс не отравлен").as_mut() {
        sink.push(Recorded {
            url: url.to_string(),
            body: body.to_string(),
        });
    }
}

/// Каталог фикстур: `MANGADL_FIXTURES_DIR` или `fixtures/` крейта ядра
/// (dev-инструмент — машина запуска и есть машина сборки).
pub fn default_fixtures_dir() -> PathBuf {
    std::env::var_os("MANGADL_FIXTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures"))
}

/// Имя файла из URL: последний осмысленный сегмент пути + расширение по телу.
fn file_name(index: usize, url: &str, body: &str) -> String {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .trim_end_matches('/');
    let segment = path.rsplit('/').next().unwrap_or("response");
    let slug: String = segment
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let slug = if slug.is_empty() {
        "response".to_string()
    } else {
        slug
    };
    let trimmed = body.trim_start();
    let ext = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        "json"
    } else if trimmed.to_lowercase().starts_with("<!doctype") || trimmed.contains("<html") {
        "html"
    } else {
        "txt"
    };
    format!("{index:02}-{slug}.{ext}")
}

/// Сложить записанные ответы в `fixtures/<source>/recorded/NN-<slug>.<ext>`.
/// Существующие golden-файлы не трогаем — dev сам переносит/переименовывает.
pub fn save(
    source_id: &str,
    recorded: &[Recorded],
    fixtures_dir: &Path,
) -> std::io::Result<Vec<PathBuf>> {
    let dir = fixtures_dir.join(source_id).join("recorded");
    std::fs::create_dir_all(&dir)?;
    let mut saved = Vec::new();
    for (i, r) in recorded.iter().enumerate() {
        let path = dir.join(file_name(i + 1, &r.url, &r.body));
        std::fs::write(&path, &r.body)?;
        saved.push(path);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_is_noop_without_start() {
        take(); // сбросить возможное состояние
        tap("https://x/api", "{}");
        assert!(take().is_empty());
    }

    #[test]
    fn start_tap_take_roundtrip() {
        start();
        tap("https://x/api/search?q=1", r#"{"a":1}"#);
        tap("https://x/page", "<html></html>");
        let got = take();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].url, "https://x/api/search?q=1");
        // Повторный take — пусто (запись выключена).
        assert!(take().is_empty());
    }

    #[test]
    fn file_names_from_urls() {
        assert_eq!(
            file_name(1, "https://api.x/search/?q=берсерк", "{}"),
            "01-search.json"
        );
        assert_eq!(
            file_name(2, "https://x.ru/title/berserk", "<html>"),
            "02-berserk.html"
        );
        assert_eq!(file_name(3, "https://x.ru/", "просто текст"), "03-x.ru.txt");
    }

    #[test]
    fn save_writes_files() {
        let dir = std::env::temp_dir().join(format!("mangadl-record-{}", std::process::id()));
        let recorded = vec![Recorded {
            url: "https://a/b/chapters".into(),
            body: r#"{"ok":true}"#.into(),
        }];
        let saved = save("testsrc", &recorded, &dir).expect("файлы записаны");
        assert_eq!(saved.len(), 1);
        assert!(saved[0].ends_with("testsrc/recorded/01-chapters.json"));
        assert_eq!(
            std::fs::read_to_string(&saved[0]).expect("читается"),
            r#"{"ok":true}"#
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
