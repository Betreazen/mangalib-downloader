//! Модель библиотеки `Library/` — единственная точка доступа к метаданным
//! тайтла (manga.json — идентичность, state.json — прогресс/закладки).
//! Схемы и правила merge — spec/reader-cabinet-top100/TZ.md.
//! state.json пишется только атомарно (tmp + rename) и только этим модулем.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::aggregator::normalize_title;
use crate::package::safe_name;

pub const META_FILE: &str = "manga.json";
pub const STATE_FILE: &str = "state.json";

fn version_one() -> u32 {
    1
}

/// manga.json — идентичность тайтла, меняется редко; `sources` только пополняются.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MangaMeta {
    #[serde(default = "version_one")]
    pub version: u32,
    pub title: String,
    pub norm_title: String,
    #[serde(default)]
    pub sources: BTreeMap<String, String>, // source_id -> manga_id на сайте
    #[serde(default)]
    pub cover_url: String,
    /// Откуда скачана каждая глава: ключ `"<том>-<номер>"` -> source_id.
    /// Перекачка перезаписывает (актуален последний источник).
    #[serde(default)]
    pub chapter_sources: BTreeMap<String, String>,
}

impl MangaMeta {
    pub fn new(title: &str) -> Self {
        Self {
            version: 1,
            title: title.into(),
            norm_title: normalize_title(title),
            sources: BTreeMap::new(),
            cover_url: String::new(),
            chapter_sources: BTreeMap::new(),
        }
    }
}

/// Тумблер «отслеживать» с меткой свежести.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tracked {
    pub value: bool,
    pub updated_at: u64,
}

/// Позиция чтения: ключ главы `"<том>-<номер>"` + страница.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub chapter: String,
    pub page: u32,
    pub updated_at: u64,
}

/// Отметка «глава прочитана».
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadMark {
    pub updated_at: u64,
}

/// Закладка на странице главы; ключ в карте — `"<глава>:<страница>"`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub chapter: String,
    pub page: u32,
    #[serde(default)]
    pub note: String,
    pub updated_at: u64,
}

/// Настройки читалки для тайтла. `mode`: "" = автовыбор по детекту вебтуна,
/// "pages"/"scroll" — ручной выбор пользователя (ТЗ: выбор запоминается).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReaderPrefs {
    pub rtl: bool,
    pub mirror: bool,
    #[serde(default)]
    pub mode: String,
    pub updated_at: u64,
}

/// state.json — всё мутабельное состояние тайтла; каждая запись несёт
/// `updated_at` (unix-секунды), merge — поштучно, побеждает более свежая.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TitleState {
    #[serde(default = "version_one")]
    pub version: u32,
    #[serde(default)]
    pub tracked: Option<Tracked>,
    #[serde(default)]
    pub progress: Option<Progress>,
    #[serde(default)]
    pub read: BTreeMap<String, ReadMark>,
    #[serde(default)]
    pub bookmarks: BTreeMap<String, Bookmark>,
    #[serde(default)]
    pub reader: Option<ReaderPrefs>,
}

impl Default for TitleState {
    fn default() -> Self {
        Self {
            version: 1,
            tracked: None,
            progress: None,
            read: BTreeMap::new(),
            bookmarks: BTreeMap::new(),
            reader: None,
        }
    }
}

/// Из двух опциональных записей берёт более свежую (при равенстве — левую).
fn newer<T: Clone>(a: &Option<T>, b: &Option<T>, ts: impl Fn(&T) -> u64) -> Option<T> {
    match (a, b) {
        (Some(x), Some(y)) => Some(if ts(y) > ts(x) { y.clone() } else { x.clone() }),
        (Some(x), None) => Some(x.clone()),
        (None, y) => y.clone(),
    }
}

/// Merge карты поштучно: записи не удаляются, по ключу побеждает свежая.
fn merge_map<T: Clone>(
    a: &BTreeMap<String, T>,
    b: &BTreeMap<String, T>,
    ts: impl Fn(&T) -> u64,
) -> BTreeMap<String, T> {
    let mut out = a.clone();
    for (k, v) in b {
        match out.get(k) {
            Some(cur) if ts(cur) >= ts(v) => {}
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

/// Чистая функция merge двух состояний: поштучно по ключам, побеждает больший
/// `updated_at`; никакая сторона не удаляет чужие записи.
pub fn merge_states(a: &TitleState, b: &TitleState) -> TitleState {
    TitleState {
        version: 1,
        tracked: newer(&a.tracked, &b.tracked, |t| t.updated_at),
        progress: newer(&a.progress, &b.progress, |p| p.updated_at),
        read: merge_map(&a.read, &b.read, |r| r.updated_at),
        bookmarks: merge_map(&a.bookmarks, &b.bookmarks, |bm| bm.updated_at),
        reader: newer(&a.reader, &b.reader, |r| r.updated_at),
    }
}

/// Атомарная запись: tmp + rename (fs::rename заменяет существующий файл
/// и на Windows — MOVEFILE_REPLACE_EXISTING).
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp); // не оставляем осиротевший tmp
    })
}

/// Чтение json-файла: нет файла — Ok(None); IO-ошибка (лок антивируса и т.п.) —
/// Err, чтобы последующая запись НЕ затёрла живой файл пустым; битый json —
/// warn, файл откладывается в `.corrupt` (данные не теряются молча), Ok(None).
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "битый json — откладываю в .corrupt");
            let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
            Ok(None)
        }
    }
}

/// Лок всех записей библиотеки: read-merge-write не должен гоняться сам с собой.
/// ponytail: один глобальный Mutex — записи мелкие и редкие; per-title локи,
/// если когда-нибудь станет горячо.
static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Доступ к `Library/` на диске. Корень — `<корень вывода>/Library`.
/// Обычная ФС на обеих платформах (Android — app external files dir).
pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn new(output_root: impl Into<PathBuf>) -> Self {
        Self {
            root: output_root.into().join("Library"),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Папка тайтла: `Library/<safe-имя>` — то же имя строит service для страниц.
    pub fn title_dir(&self, title: &str) -> PathBuf {
        self.root.join(safe_name(title))
    }

    /// Создаёт папку тайтла и manga.json (или дополняет существующий):
    /// привязка `source_id -> manga_id` добавляется, cover_url — если ещё пуст.
    pub fn ensure_title(
        &self,
        title: &str,
        source_id: &str,
        manga_id: &str,
        cover_url: &str,
    ) -> io::Result<PathBuf> {
        let _guard = WRITE_LOCK.lock().expect("лок библиотеки не отравлен");
        let dir = self.title_dir(title);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(META_FILE);
        let mut meta = read_json::<MangaMeta>(&path)?.unwrap_or_else(|| MangaMeta::new(title));
        meta.sources.insert(source_id.into(), manga_id.into());
        if meta.cover_url.is_empty() && !cover_url.is_empty() {
            meta.cover_url = cover_url.into();
        }
        write_atomic(
            &path,
            &serde_json::to_vec_pretty(&meta).map_err(io::Error::other)?,
        )?;
        Ok(dir)
    }

    /// manga.json тайтла, если тайтл есть в библиотеке (чтение — терпимое).
    pub fn read_meta(&self, title: &str) -> Option<MangaMeta> {
        read_json(&self.title_dir(title).join(META_FILE))
            .ok()
            .flatten()
    }

    /// state.json тайтла; нет или недоступен — дефолтное состояние (для показа).
    pub fn read_state(&self, title: &str) -> TitleState {
        read_json(&self.title_dir(title).join(STATE_FILE))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// Отмечает источник скачанной главы в manga.json (`chapter_sources`).
    /// Зовётся service-ом после успешной скачки главы; перекачка перезаписывает.
    pub fn record_chapter_source(
        &self,
        title: &str,
        chapter_key: &str,
        source_id: &str,
    ) -> io::Result<()> {
        let _guard = WRITE_LOCK.lock().expect("лок библиотеки не отравлен");
        let path = self.title_dir(title).join(META_FILE);
        let mut meta = read_json::<MangaMeta>(&path)?.unwrap_or_else(|| MangaMeta::new(title));
        meta.chapter_sources
            .insert(chapter_key.into(), source_id.into());
        write_atomic(
            &path,
            &serde_json::to_vec_pretty(&meta).map_err(io::Error::other)?,
        )
    }

    /// Явное удаление закладки пользователем — единственная операция, удаляющая
    /// запись (merge никогда не удаляет). Без tombstone: импорт старого экспорта
    /// может вернуть закладку — осознанный компромисс v2.
    pub fn remove_bookmark(&self, title: &str, key: &str) -> io::Result<TitleState> {
        let _guard = WRITE_LOCK.lock().expect("лок библиотеки не отравлен");
        let path = self.title_dir(title).join(STATE_FILE);
        let mut st = read_json::<TitleState>(&path)?.unwrap_or_default();
        st.bookmarks.remove(key);
        write_atomic(
            &path,
            &serde_json::to_vec_pretty(&st).map_err(io::Error::other)?,
        )?;
        Ok(st)
    }

    /// Merge патча с диском + атомарная запись; возвращает итог.
    /// IO-ошибка чтения — Err (не затираем живой файл дефолтом).
    /// Патч — левый операнд merge: при равных `updated_at` побеждает он
    /// (иначе два сохранения в одну секунду молча теряли бы второе).
    pub fn write_state(&self, title: &str, patch: &TitleState) -> io::Result<TitleState> {
        let _guard = WRITE_LOCK.lock().expect("лок библиотеки не отравлен");
        let dir = self.title_dir(title);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(STATE_FILE);
        let disk = read_json::<TitleState>(&path)?.unwrap_or_default();
        let merged = merge_states(patch, &disk);
        write_atomic(
            &path,
            &serde_json::to_vec_pretty(&merged).map_err(io::Error::other)?,
        )?;
        Ok(merged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> (tempfile::TempDir, Library) {
        let tmp = tempfile::tempdir().unwrap();
        let lib = Library::new(tmp.path());
        (tmp, lib)
    }

    #[test]
    fn ensure_title_creates_then_appends_sources() {
        let (_tmp, lib) = lib();
        lib.ensure_title("Берсерк", "mangalib", "berserk", "https://c/1.jpg")
            .unwrap();
        // Докачка с другого источника — та же папка, sources пополняется.
        lib.ensure_title("Берсерк", "remanga", "berserk-r", "")
            .unwrap();

        let meta = lib.read_meta("Берсерк").expect("manga.json создан");
        assert_eq!(meta.title, "Берсерк");
        assert_eq!(meta.norm_title, "берсерк");
        assert_eq!(meta.sources.len(), 2);
        assert_eq!(meta.sources["mangalib"], "berserk");
        assert_eq!(meta.sources["remanga"], "berserk-r");
        // cover_url не затирается пустым при втором вызове.
        assert_eq!(meta.cover_url, "https://c/1.jpg");
    }

    #[test]
    fn state_roundtrip_atomic_no_tmp_leftover() {
        let (_tmp, lib) = lib();
        let patch = TitleState {
            progress: Some(Progress {
                chapter: "1-5".into(),
                page: 12,
                updated_at: 10,
            }),
            ..Default::default()
        };
        let merged = lib.write_state("T", &patch).unwrap();
        assert_eq!(merged, lib.read_state("T"));
        assert_eq!(lib.read_state("T").progress.unwrap().page, 12);
        // Повторная запись перезаписывает атомарно, tmp не остаётся.
        lib.write_state("T", &TitleState::default()).unwrap();
        let names: Vec<String> = std::fs::read_dir(lib.title_dir("T"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![STATE_FILE.to_string()]);
    }

    #[test]
    fn read_state_missing_or_broken_is_default() {
        let (_tmp, lib) = lib();
        assert_eq!(lib.read_state("нет такого"), TitleState::default());
        std::fs::create_dir_all(lib.title_dir("X")).unwrap();
        std::fs::write(lib.title_dir("X").join(STATE_FILE), b"{broken").unwrap();
        assert_eq!(lib.read_state("X"), TitleState::default());
        // Битый файл не потерян молча — отложен в .corrupt.
        assert!(lib.title_dir("X").join("state.json.corrupt").exists());
    }

    #[test]
    fn write_state_same_second_second_write_wins() {
        // Два сохранения с одинаковым updated_at (unix-секунды!) — второе
        // не должно молча теряться: патч побеждает ничью.
        let (_tmp, lib) = lib();
        let mk = |page| TitleState {
            progress: Some(Progress {
                chapter: "1-1".into(),
                page,
                updated_at: 5,
            }),
            ..Default::default()
        };
        lib.write_state("T", &mk(1)).unwrap();
        let merged = lib.write_state("T", &mk(2)).unwrap();
        assert_eq!(merged.progress.unwrap().page, 2);
        assert_eq!(lib.read_state("T").progress.unwrap().page, 2);
    }

    #[test]
    fn merge_newer_wins_nothing_deleted() {
        let a = TitleState {
            tracked: Some(Tracked {
                value: true,
                updated_at: 5,
            }),
            progress: Some(Progress {
                chapter: "1-1".into(),
                page: 3,
                updated_at: 100,
            }),
            read: BTreeMap::from([("1-1".into(), ReadMark { updated_at: 1 })]),
            bookmarks: BTreeMap::from([(
                "1-1:3".into(),
                Bookmark {
                    chapter: "1-1".into(),
                    page: 3,
                    note: "старая".into(),
                    updated_at: 7,
                },
            )]),
            ..Default::default()
        };
        let b = TitleState {
            version: 1,
            tracked: Some(Tracked {
                value: false,
                updated_at: 9, // свежее -> побеждает
            }),
            progress: Some(Progress {
                chapter: "1-2".into(),
                page: 1,
                updated_at: 50, // старее -> проигрывает
            }),
            read: BTreeMap::from([("1-2".into(), ReadMark { updated_at: 2 })]),
            bookmarks: BTreeMap::from([(
                "1-1:3".into(),
                Bookmark {
                    chapter: "1-1".into(),
                    page: 3,
                    note: "новая".into(),
                    updated_at: 8, // конфликт ключа -> свежая
                },
            )]),
            reader: Some(ReaderPrefs {
                rtl: true,
                updated_at: 1,
                ..Default::default()
            }),
        };
        let m = merge_states(&a, &b);
        assert!(!m.tracked.unwrap().value);
        assert_eq!(m.progress.unwrap().chapter, "1-1");
        assert_eq!(m.read.len(), 2, "read-записи объединяются, не удаляются");
        assert_eq!(m.bookmarks["1-1:3"].note, "новая");
        assert!(m.reader.unwrap().rtl, "односторонняя запись переезжает");
        // Симметрия по составу ключей: merge(b, a) не теряет записи.
        let m2 = merge_states(&b, &a);
        assert_eq!(m2.read.len(), 2);
        assert_eq!(m2.bookmarks["1-1:3"].note, "новая");
    }

    #[test]
    fn merge_equal_updated_at_keeps_left() {
        let mk = |note: &str| TitleState {
            bookmarks: BTreeMap::from([(
                "k".into(),
                Bookmark {
                    chapter: "1-1".into(),
                    page: 1,
                    note: note.into(),
                    updated_at: 5,
                },
            )]),
            ..Default::default()
        };
        // Равные updated_at — детерминированно остаётся левая (локальная).
        assert_eq!(merge_states(&mk("a"), &mk("b")).bookmarks["k"].note, "a");
    }
}
