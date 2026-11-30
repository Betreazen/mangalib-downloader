//! Модель библиотеки `Library/` — единственная точка доступа к метаданным
//! тайтла (manga.json — идентичность, state.json — прогресс/закладки).
//! Схемы и правила merge — docs/ARCHITECTURE.md («Библиотека на диске»).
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

fn new_uid() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Единая запись manga.json: тайтл без uid (v2) получает его здесь.
fn write_meta(path: &Path, meta: &mut MangaMeta) -> io::Result<()> {
    if meta.uid.is_empty() {
        meta.uid = new_uid();
    }
    write_atomic(
        path,
        &serde_json::to_vec_pretty(meta).map_err(io::Error::other)?,
    )
}

/// manga.json — идентичность тайтла, меняется редко; `sources` только пополняются.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MangaMeta {
    #[serde(default = "version_one")]
    pub version: u32,
    /// Стабильный id тайтла v3 (UUIDv7, спека S1 §4): связь с аккаунтом идёт
    /// через него, а не через имя папки. У тайтлов v2 пуст до `ensure_uids`.
    #[serde(default)]
    pub uid: String,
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
    /// Метка 18+ (D14) по совпадениям, с которых качали.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
}

impl MangaMeta {
    pub fn new(title: &str) -> Self {
        Self {
            version: 1,
            uid: new_uid(),
            title: title.into(),
            norm_title: normalize_title(title),
            sources: BTreeMap::new(),
            cover_url: String::new(),
            chapter_sources: BTreeMap::new(),
            adult: None,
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
    /// Масштаб читалки v3: "height" | "width" | "1:1"; пусто — по высоте.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub zoom: String,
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

/// Один тайтл в файле экспорта: идентичность + состояние.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportEntry {
    pub manga: MangaMeta,
    pub state: TitleState,
}

/// Файл экспорта состояния всей библиотеки (ТЗ «Экспорт состояния»).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportFile {
    #[serde(default = "version_one")]
    pub version: u32,
    #[serde(default)]
    pub exported_at: u64,
    #[serde(default)]
    pub titles: Vec<ExportEntry>,
}

/// Итог импорта: merged — тайтл был на диске (merge), created — создана
/// папка-заглушка без глав (кабинет покажет «не скачан»).
#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    pub merged: usize,
    pub created: usize,
    pub errors: Vec<String>,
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
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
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
#[derive(Clone)]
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
        adult: Option<bool>,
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
        // None < Some(false) < Some(true): «18+» хоть одного сайта не затирается.
        meta.adult = meta.adult.max(adult);
        write_meta(&path, &mut meta)?;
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
        write_meta(&path, &mut meta)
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

    /// Экспорт состояния всей библиотеки: все тайтлы с manga.json.
    /// Папки без manga.json пропускаются — без идентичности переносить нечего.
    pub fn export(&self) -> ExportFile {
        let exported_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut titles: Vec<ExportEntry> = self
            .titles()
            .into_iter()
            .map(|(dir, manga)| ExportEntry {
                state: self.read_state(&dir),
                manga,
            })
            .collect();
        titles.sort_by(|a, b| a.manga.title.cmp(&b.manga.title));
        ExportFile {
            version: 1,
            exported_at,
            titles,
        }
    }

    /// Тайтлы с manga.json: (имя папки, meta).
    pub fn titles(&self) -> Vec<(String, MangaMeta)> {
        let Ok(rd) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        rd.filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let dir = e.file_name().to_string_lossy().into_owned();
                self.read_meta(&dir).map(|m| (dir, m))
            })
            .collect()
    }

    /// Миграция v3: выдать uid тайтлам v2 без него. Возвращает число выданных.
    pub fn ensure_uids(&self) -> io::Result<usize> {
        let mut n = 0;
        for (dir, meta) in self.titles() {
            if meta.uid.is_empty() {
                self.set_uid(&dir, &new_uid())?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Переписать uid (алиас с сервера). Папка не переименовывается (спека §4).
    pub fn set_uid(&self, dir: &str, uid: &str) -> io::Result<()> {
        let _guard = WRITE_LOCK.lock().expect("лок библиотеки не отравлен");
        let path = self.title_dir(dir).join(META_FILE);
        let Some(mut meta) = read_json::<MangaMeta>(&path)? else {
            return Ok(());
        };
        meta.uid = uid.into();
        write_meta(&path, &mut meta)
    }

    /// Имя папки тайтла с этим uid. ponytail: полный обход Library/ —
    /// тайтлов сотни; индекс uid → папка, если станет горячо.
    pub fn dir_by_uid(&self, uid: &str) -> Option<String> {
        self.titles()
            .into_iter()
            .find(|(_, m)| m.uid == uid)
            .map(|(d, _)| d)
    }

    /// Импорт: тайтл есть на диске — merge (sources пополняются, state по
    /// updated_at); нет — папка-заглушка с manga.json+state.json без глав.
    /// Ошибка одного тайтла не прерывает импорт остальных.
    pub fn import(&self, file: &ExportFile) -> ImportReport {
        let mut report = ImportReport::default();
        for entry in &file.titles {
            let title = entry.manga.title.as_str();
            if title.is_empty() {
                report.errors.push("тайтл без названия — пропущен".into());
                continue;
            }
            match self.import_meta(&entry.manga) {
                Ok(existed) => {
                    if let Err(e) = self.write_state(title, &entry.state) {
                        report.errors.push(format!("{title}: state: {e}"));
                        continue;
                    }
                    if existed {
                        report.merged += 1;
                    } else {
                        report.created += 1;
                    }
                }
                Err(e) => report.errors.push(format!("{title}: {e}")),
            }
        }
        report
    }

    /// Merge manga.json при импорте: sources только пополняются, cover_url —
    /// если ещё пуст. chapter_sources тоже пополняются (локальная метка
    /// актуальнее и побеждает): для заглушки это единственное знание
    /// «какие главы с каких сайтов были» — на нём строится докачка (Ф5).
    /// Возвращает «тайтл уже был» (manga.json существовал).
    fn import_meta(&self, incoming: &MangaMeta) -> io::Result<bool> {
        let _guard = WRITE_LOCK.lock().expect("лок библиотеки не отравлен");
        let dir = self.title_dir(&incoming.title);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(META_FILE);
        let existing = read_json::<MangaMeta>(&path)?;
        let existed = existing.is_some();
        let mut meta = existing.unwrap_or_else(|| MangaMeta::new(&incoming.title));
        for (sid, mid) in &incoming.sources {
            meta.sources.insert(sid.clone(), mid.clone());
        }
        for (key, sid) in &incoming.chapter_sources {
            meta.chapter_sources
                .entry(key.clone())
                .or_insert_with(|| sid.clone());
        }
        if meta.cover_url.is_empty() {
            meta.cover_url = incoming.cover_url.clone();
        }
        write_meta(&path, &mut meta)?;
        Ok(existed)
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
    fn reader_zoom_is_optional_and_skipped_when_empty() {
        // state.json v2 без zoom читается; пустой zoom не пишется (формы v2 не меняются).
        let p: ReaderPrefs =
            serde_json::from_str(r#"{"rtl":true,"mirror":false,"updated_at":1}"#).unwrap();
        assert_eq!(p.zoom, "");
        assert!(!serde_json::to_string(&p).unwrap().contains("zoom"));
        let p = ReaderPrefs {
            zoom: "width".into(),
            ..p
        };
        assert!(serde_json::to_string(&p)
            .unwrap()
            .contains(r#""zoom":"width""#));
    }

    #[test]
    fn uid_is_given_once_and_survives_rewrites() {
        let (_tmp, lib) = lib();
        lib.ensure_title("Берсерк", "mangalib", "1", "", None)
            .unwrap();
        let uid = lib.read_meta("Берсерк").unwrap().uid;
        assert_eq!(uid.len(), 36);
        lib.ensure_title("Берсерк", "remanga", "7", "", None)
            .unwrap();
        lib.record_chapter_source("Берсерк", "1-1", "remanga")
            .unwrap();
        assert_eq!(lib.read_meta("Берсерк").unwrap().uid, uid);
        assert_eq!(
            lib.dir_by_uid(&uid).as_deref(),
            Some(safe_name("Берсерк").as_str())
        );
    }

    #[test]
    fn ensure_uids_migrates_v2_titles_and_set_uid_rewrites() {
        let (_tmp, lib) = lib();
        let dir = lib.title_dir("Old");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(META_FILE),
            r#"{"version":1,"title":"Old","norm_title":"old"}"#,
        )
        .unwrap();
        assert_eq!(lib.read_meta("Old").unwrap().uid, "", "v2 без uid читается");
        assert_eq!(lib.ensure_uids().unwrap(), 1);
        assert_eq!(lib.ensure_uids().unwrap(), 0);
        lib.set_uid("Old", "u-2").unwrap();
        assert_eq!(lib.read_meta("Old").unwrap().uid, "u-2");
        assert_eq!(lib.dir_by_uid("u-2").as_deref(), Some("Old"));
    }

    #[test]
    fn ensure_title_keeps_adult_once_any_source_says_yes() {
        let (_tmp, lib) = lib();
        lib.ensure_title("T", "a", "1", "", None).unwrap();
        assert_eq!(lib.read_meta("T").unwrap().adult, None);
        lib.ensure_title("T", "a", "1", "", Some(true)).unwrap();
        lib.ensure_title("T", "b", "2", "", Some(false)).unwrap();
        lib.ensure_title("T", "c", "3", "", None).unwrap();
        assert_eq!(lib.read_meta("T").unwrap().adult, Some(true));
        // Старый manga.json без поля читается как «неизвестно».
        let m: MangaMeta = serde_json::from_str(r#"{"title":"T","norm_title":"t"}"#).unwrap();
        assert_eq!(m.adult, None);
    }

    #[test]
    fn ensure_title_creates_then_appends_sources() {
        let (_tmp, lib) = lib();
        lib.ensure_title("Берсерк", "mangalib", "berserk", "https://c/1.jpg", None)
            .unwrap();
        // Докачка с другого источника — та же папка, sources пополняется.
        lib.ensure_title("Берсерк", "remanga", "berserk-r", "", None)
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
    fn export_import_roundtrip_into_empty_library_creates_stubs() {
        let (_tmp, lib) = self::lib();
        lib.ensure_title("Берсерк", "mangalib", "berserk", "https://c/1.jpg", None)
            .unwrap();
        // Метки глав — знание «что было скачано» — обязаны переехать в заглушку.
        lib.record_chapter_source("Берсерк", "1-1", "mangalib")
            .unwrap();
        lib.write_state(
            "Берсерк",
            &TitleState {
                read: BTreeMap::from([("1-1".into(), ReadMark { updated_at: 3 })]),
                ..Default::default()
            },
        )
        .unwrap();
        // Папка без manga.json в экспорт не попадает.
        std::fs::create_dir_all(lib.root().join("мусор")).unwrap();

        let file = lib.export();
        assert_eq!(file.version, 1);
        assert_eq!(file.titles.len(), 1);
        assert!(file.exported_at > 0);

        // Импорт в чистую библиотеку -> тайтл-заглушка без глав.
        let (_tmp2, lib2) = self::lib();
        let report = lib2.import(&file);
        assert_eq!(report.created, 1);
        assert_eq!(report.merged, 0);
        assert!(report.errors.is_empty());
        let meta = lib2.read_meta("Берсерк").expect("заглушка с manga.json");
        assert_eq!(meta.sources["mangalib"], "berserk");
        assert_eq!(meta.cover_url, "https://c/1.jpg");
        assert_eq!(
            meta.chapter_sources["1-1"], "mangalib",
            "chapter_sources переезжают — на них строится докачка (Ф5)"
        );
        assert_eq!(lib2.read_state("Берсерк").read.len(), 1);

        // Повторный импорт того же файла — уже merge, ничего не теряется.
        let report2 = lib2.import(&file);
        assert_eq!(report2.merged, 1);
        assert_eq!(report2.created, 0);
    }

    #[test]
    fn import_merges_state_and_appends_sources() {
        let (_tmp, lib) = lib();
        lib.ensure_title("T", "mangalib", "t-ml", "", None).unwrap();
        lib.write_state(
            "T",
            &TitleState {
                progress: Some(Progress {
                    chapter: "1-9".into(),
                    page: 4,
                    updated_at: 100, // локальный прогресс свежее импортного
                }),
                ..Default::default()
            },
        )
        .unwrap();

        let mut manga = MangaMeta::new("T");
        manga.sources.insert("remanga".into(), "t-rm".into());
        let file = ExportFile {
            version: 1,
            exported_at: 1,
            titles: vec![ExportEntry {
                manga,
                state: TitleState {
                    progress: Some(Progress {
                        chapter: "1-1".into(),
                        page: 0,
                        updated_at: 50,
                    }),
                    read: BTreeMap::from([("1-1".into(), ReadMark { updated_at: 2 })]),
                    ..Default::default()
                },
            }],
        };
        let report = lib.import(&file);
        assert_eq!(report.merged, 1, "{:?}", report.errors);
        let meta = lib.read_meta("T").unwrap();
        assert_eq!(meta.sources.len(), 2, "sources пополняются, не затираются");
        let st = lib.read_state("T");
        assert_eq!(
            st.progress.unwrap().chapter,
            "1-9",
            "свежий прогресс победил"
        );
        assert_eq!(st.read.len(), 1, "read-записи из импорта добавились");
    }

    #[test]
    fn import_broken_entry_does_not_stop_others() {
        let (_tmp, lib) = lib();
        let file = ExportFile {
            version: 1,
            exported_at: 1,
            titles: vec![
                ExportEntry {
                    manga: MangaMeta::new(""), // без названия — ошибка
                    state: TitleState::default(),
                },
                ExportEntry {
                    manga: MangaMeta::new("Живой"),
                    state: TitleState::default(),
                },
            ],
        };
        let report = lib.import(&file);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.created, 1, "ошибка одного тайтла не рвёт импорт");
        assert!(lib.read_meta("Живой").is_some());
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
