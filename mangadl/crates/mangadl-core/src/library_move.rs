//! Перенос библиотеки в новую папку вывода (Настройки → «Папка на этом ПК»).
//!
//! Переезжает только `<корень>/Library/` — больше в корне вывода ничего
//! нашего нет (токены и аккаунт живут в домашней папке/папке приложения).
//!
//! Два пути:
//! - `rename` каталога целиком — когда в новом корне `Library/` ещё нет (или
//!   она пуста) и ОС согласна (тот же том): мгновенно;
//! - копирование файл за файлом со сверкой размера. Старое удаляется только
//!   после успешной копии ВСЕГО. Ошибка посреди копии → откат: удаляем ровно
//!   то, что создали сами (файлы и папки), чужое в новом месте и исходник не
//!   трогаем.
//!
//! Слияние с уже существующей `Library/` в новом месте: файл с тем же
//! размером пропускается, файл другого размера — конфликт: не перезаписываем,
//! а исходную папку этого тайтла оставляем на старом месте (отчёт `kept`).

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

/// Имя папки библиотеки в корне вывода (см. `Library::new`).
const LIB: &str = "Library";

#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error("Новая папка совпадает с текущей.")]
    Same,
    #[error("Нельзя перенести библиотеку внутрь неё самой (и наоборот): {0}")]
    Nested(String),
    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("Копия не совпала с оригиналом по размеру: {0}")]
    Verify(String),
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> MoveError + '_ {
    move |source| MoveError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// Что предстоит перенести — для диалога «Перенести N тайтлов, X ГБ?».
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MovePlan {
    pub titles: usize,
    pub files: u64,
    pub bytes: u64,
    /// Понадобится копирование (другой том или слияние) — нужно место.
    pub needs_copy: bool,
}

/// Payload события прогресса `library://move`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MoveProgress {
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_files: u64,
    pub total_files: u64,
    /// Текущий файл относительно `Library/` (пусто — rename/финал).
    pub current: String,
}

/// Итог переноса.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MoveReport {
    /// Каталог переехал одним rename (без копирования).
    pub renamed: bool,
    pub titles: usize,
    pub files: u64,
    pub bytes: u64,
    /// Уже лежали в новом месте с тем же размером — не копировались.
    pub skipped: u64,
    /// Файлы с другим размером в новом месте (путь от `Library/`): не тронуты.
    pub conflicts: Vec<String>,
    /// Папки тайтлов, оставшиеся на старом месте из-за конфликтов.
    pub kept: Vec<String>,
    /// Не удалось удалить старое после успешной копии (файл занят и т.п.).
    pub cleanup_errors: Vec<String>,
}

/// Содержимое `Library/`: папки (родитель раньше потомка) и файлы с размером.
#[derive(Default)]
struct Tree {
    dirs: Vec<PathBuf>,
    files: Vec<(PathBuf, u64)>,
    titles: usize,
}

impl Tree {
    fn bytes(&self) -> u64 {
        self.files.iter().map(|(_, n)| n).sum()
    }
}

/// Обход через `DirEntry::file_type()` (на Windows `is_dir()` — stat на файл).
fn walk(base: &Path, rel: &Path, tree: &mut Tree) -> Result<(), MoveError> {
    let dir = base.join(rel);
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map_err(io_err(&dir))?
        .collect::<Result<_, _>>()
        .map_err(io_err(&dir))?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let ft = e.file_type().map_err(io_err(&e.path()))?;
        let r = rel.join(e.file_name());
        if ft.is_dir() {
            if rel.as_os_str().is_empty() {
                tree.titles += 1;
            }
            tree.dirs.push(r.clone());
            walk(base, &r, tree)?;
        } else {
            let len = e.metadata().map_err(io_err(&e.path()))?.len();
            tree.files.push((r, len));
        }
    }
    Ok(())
}

fn scan(lib: &Path) -> Result<Tree, MoveError> {
    let mut tree = Tree::default();
    if lib.is_dir() {
        walk(lib, Path::new(""), &mut tree)?;
    }
    Ok(tree)
}

/// Абсолютный путь: существующая часть — канонически, хвост — как есть.
fn normalized(p: &Path) -> PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut tail = Vec::new();
    let mut cur = abs.as_path();
    loop {
        if let Ok(c) = cur.canonicalize() {
            return tail.iter().rev().fold(c, |acc: PathBuf, x| acc.join(x));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                cur = parent;
            }
            _ => return abs,
        }
    }
}

/// Компоненты для сравнения; на Windows регистр не важен.
fn key(p: &Path) -> Vec<String> {
    p.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let s = c.as_os_str().to_string_lossy().into_owned();
            if cfg!(windows) {
                s.to_lowercase()
            } else {
                s
            }
        })
        .collect()
}

/// Пары `Library/` старого и нового корня + запрет совпадения и вложенности.
fn libs(from_root: &Path, to_root: &Path) -> Result<(PathBuf, PathBuf), MoveError> {
    let (from, to) = (normalized(from_root), normalized(to_root));
    let (fk, tk) = (key(&from), key(&to));
    if fk == tk {
        return Err(MoveError::Same);
    }
    let (from_lib, to_lib) = (from.join(LIB), to.join(LIB));
    let (flk, tlk) = (key(&from_lib), key(&to_lib));
    if tlk.starts_with(&flk) || flk.starts_with(&tlk) {
        return Err(MoveError::Nested(to_root.display().to_string()));
    }
    Ok((from_lib, to_lib))
}

/// Ближайший существующий предок (папки назначения может ещё не быть).
fn existing(p: &Path) -> Option<&Path> {
    p.ancestors().find(|a| a.exists())
}

/// Один ли том у двух путей. Ошибка — «нет» (тогда понадобится место).
fn same_volume(a: &Path, b: &Path) -> bool {
    let (Some(a), Some(b)) = (existing(a), existing(b)) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((fs::metadata(a), fs::metadata(b)), (Ok(x), Ok(y)) if x.dev() == y.dev())
    }
    #[cfg(windows)]
    {
        // Префикс диска/UNC канонического пути (точки монтирования — редкость;
        // ошибёмся — rename просто не выйдет и пойдёт копирование).
        let prefix = |p: &Path| p.canonicalize().ok().and_then(|c| key(&c).first().cloned());
        matches!((prefix(a), prefix(b)), (Some(x), Some(y)) if x == y)
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

fn is_empty_dir(p: &Path) -> bool {
    fs::read_dir(p).is_ok_and(|mut d| d.next().is_none())
}

/// План переноса: сколько тайтлов/файлов/байт и нужно ли копирование.
pub fn plan(from_root: &Path, to_root: &Path) -> Result<MovePlan, MoveError> {
    let (from_lib, to_lib) = libs(from_root, to_root)?;
    let tree = scan(&from_lib)?;
    let target_free = !to_lib.exists() || is_empty_dir(&to_lib);
    Ok(MovePlan {
        titles: tree.titles,
        files: tree.files.len() as u64,
        bytes: tree.bytes(),
        needs_copy: !tree.files.is_empty() && !(target_free && same_volume(&from_lib, to_root)),
    })
}

/// То, что перенос создал в новом месте, — для отката при ошибке.
#[derive(Default)]
struct Created {
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl Created {
    fn dir(&mut self, d: &Path) -> Result<(), MoveError> {
        if d.exists() {
            return Ok(());
        }
        fs::create_dir(d).map_err(io_err(d))?;
        self.dirs.push(d.to_path_buf());
        Ok(())
    }

    /// Недостающие предки `d` и сама `d`, сверху вниз.
    fn dir_all(&mut self, d: &Path) -> Result<(), MoveError> {
        let missing: Vec<&Path> = d.ancestors().take_while(|a| !a.exists()).collect();
        for a in missing.into_iter().rev() {
            self.dir(a)?;
        }
        Ok(())
    }

    /// Откат: только своё, с конца; ошибки удаления не маскируют исходную.
    fn rollback(&self) {
        for f in self.files.iter().rev() {
            let _ = fs::remove_file(f);
        }
        for d in self.dirs.iter().rev() {
            let _ = fs::remove_dir(d);
        }
    }
}

/// Перенос `from_root/Library` → `to_root/Library`. `allow_rename = false`
/// имитирует другой том (тесты). Прогресс — после каждого файла.
pub fn move_library(
    from_root: &Path,
    to_root: &Path,
    allow_rename: bool,
    progress: &mut dyn FnMut(&MoveProgress),
) -> Result<MoveReport, MoveError> {
    let (from_lib, to_lib) = libs(from_root, to_root)?;
    let tree = scan(&from_lib)?;
    let mut report = MoveReport {
        titles: tree.titles,
        files: tree.files.len() as u64,
        bytes: tree.bytes(),
        ..Default::default()
    };
    if !from_lib.exists() {
        return Ok(report);
    }
    let mut created = Created::default();
    if let Err(e) = created.dir_all(to_root) {
        created.rollback();
        return Err(e);
    }
    if allow_rename && try_rename(&from_lib, &to_lib) {
        report.renamed = true;
        progress(&MoveProgress {
            done_bytes: report.bytes,
            total_bytes: report.bytes,
            done_files: report.files,
            total_files: report.files,
            current: String::new(),
        });
        return Ok(report);
    }
    if let Err(e) = copy_tree(
        &tree,
        &from_lib,
        &to_lib,
        &mut created,
        &mut report,
        progress,
    ) {
        created.rollback();
        return Err(e);
    }
    remove_source(&from_lib, &mut report);
    Ok(report)
}

/// rename всей папки, если в новом месте её нет или она пуста.
fn try_rename(from_lib: &Path, to_lib: &Path) -> bool {
    let existed = to_lib.exists();
    if existed && (!is_empty_dir(to_lib) || fs::remove_dir(to_lib).is_err()) {
        return false;
    }
    match fs::rename(from_lib, to_lib) {
        Ok(()) => true,
        Err(e) => {
            tracing::info!(error = %e, "rename библиотеки не вышел — копирую");
            if existed {
                let _ = fs::create_dir(to_lib);
            }
            false
        }
    }
}

fn copy_tree(
    tree: &Tree,
    from_lib: &Path,
    to_lib: &Path,
    created: &mut Created,
    report: &mut MoveReport,
    progress: &mut dyn FnMut(&MoveProgress),
) -> Result<(), MoveError> {
    created.dir(to_lib)?;
    for d in &tree.dirs {
        created.dir(&to_lib.join(d))?;
    }
    let mut p = MoveProgress {
        total_bytes: report.bytes,
        total_files: report.files,
        ..Default::default()
    };
    for (rel, len) in &tree.files {
        let (src, dst) = (from_lib.join(rel), to_lib.join(rel));
        p.current = rel.display().to_string();
        match fs::symlink_metadata(&dst) {
            Ok(m) if m.is_file() && m.len() == *len => report.skipped += 1,
            Ok(m) if m.is_file() => report.conflicts.push(p.current.clone()),
            Ok(_) => {
                return Err(MoveError::Io {
                    path: dst.display().to_string(),
                    source: io::Error::new(io::ErrorKind::AlreadyExists, "на месте файла папка"),
                })
            }
            Err(_) => {
                fs::copy(&src, &dst).map_err(io_err(&dst))?;
                created.files.push(dst.clone());
                let got = fs::metadata(&dst).map_err(io_err(&dst))?.len();
                if got != *len {
                    return Err(MoveError::Verify(dst.display().to_string()));
                }
            }
        }
        p.done_files += 1;
        p.done_bytes += len;
        progress(&p);
    }
    Ok(())
}

/// Удаление старого после успешной копии; тайтлы с конфликтами остаются.
fn remove_source(from_lib: &Path, report: &mut MoveReport) {
    let mut kept: Vec<String> = report
        .conflicts
        .iter()
        .filter_map(|c| Path::new(c).components().next())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    kept.dedup();
    let entries = match fs::read_dir(from_lib) {
        Ok(d) => d,
        Err(e) => {
            report
                .cleanup_errors
                .push(format!("{}: {e}", from_lib.display()));
            return;
        }
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if kept.contains(&name) {
            continue;
        }
        let path = e.path();
        let res = match e.file_type() {
            Ok(ft) if ft.is_dir() => fs::remove_dir_all(&path),
            _ => fs::remove_file(&path),
        };
        if let Err(err) = res {
            report
                .cleanup_errors
                .push(format!("{}: {err}", path.display()));
        }
    }
    if kept.is_empty() && report.cleanup_errors.is_empty() {
        if let Err(err) = fs::remove_dir(from_lib) {
            report
                .cleanup_errors
                .push(format!("{}: {err}", from_lib.display()));
        }
    }
    report.kept = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, rel: &str, body: &[u8]) {
        let p = root.join(LIB).join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }

    fn sample(root: &Path) {
        put(root, "Берсерк/Том 1 Глава 1/001.jpg", b"aaaa");
        put(root, "Берсерк/Том 1 Глава 1/002.jpg", b"bbbbbb");
        put(root, "Берсерк/manga.json", b"{}");
        put(root, "Ван-Пис/Глава 1/001.jpg", b"cc");
    }

    fn run(
        from: &Path,
        to: &Path,
        rename: bool,
    ) -> (Result<MoveReport, MoveError>, Vec<MoveProgress>) {
        let mut seen = Vec::new();
        let r = move_library(from, to, rename, &mut |p| seen.push(p.clone()));
        (r, seen)
    }

    #[test]
    fn plan_counts_titles_files_and_bytes() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        sample(&a);
        let p = plan(&a, &b).unwrap();
        assert_eq!((p.titles, p.files, p.bytes), (2, 4, 14));
        // Тот же том и пустое место назначения — rename, места не нужно.
        assert!(!p.needs_copy);
        put(&b, "Чужое/x.jpg", b"z");
        assert!(plan(&a, &b).unwrap().needs_copy, "слияние — копирование");
    }

    #[test]
    fn rename_moves_whole_library_at_once() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("новая").join("глубже"));
        sample(&a);
        let (r, seen) = run(&a, &b, true);
        let r = r.unwrap();
        assert!(r.renamed);
        assert_eq!((r.titles, r.files, r.bytes), (2, 4, 14));
        assert!(!a.join(LIB).exists());
        assert_eq!(
            fs::read(b.join(LIB).join("Ван-Пис/Глава 1/001.jpg")).unwrap(),
            b"cc"
        );
        assert_eq!(seen.last().unwrap().done_bytes, 14);
    }

    #[test]
    fn copy_path_verifies_and_removes_source_after_all() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        sample(&a);
        let (r, seen) = run(&a, &b, false);
        let r = r.unwrap();
        assert!(!r.renamed);
        assert_eq!((r.files, r.skipped), (4, 0));
        assert!(r.cleanup_errors.is_empty(), "{:?}", r.cleanup_errors);
        assert!(!a.join(LIB).exists(), "старое удалено");
        assert!(a.exists(), "старый корень вывода остаётся");
        assert_eq!(
            fs::read(b.join(LIB).join("Берсерк/Том 1 Глава 1/002.jpg")).unwrap(),
            b"bbbbbb"
        );
        // Прогресс — по файлу, монотонно до итога.
        assert_eq!(seen.len(), 4);
        assert!(seen.windows(2).all(|w| w[0].done_bytes <= w[1].done_bytes));
        let last = seen.last().unwrap();
        assert_eq!(
            (
                last.done_files,
                last.total_files,
                last.done_bytes,
                last.total_bytes
            ),
            (4, 4, 14, 14)
        );
        assert!(!last.current.is_empty());
    }

    #[test]
    fn merge_skips_same_size_and_keeps_conflicting_title() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        sample(&a);
        put(&b, "Ван-Пис/Глава 1/001.jpg", b"cc"); // тот же размер — пропуск
        put(&b, "Берсерк/manga.json", b"{\"x\":1}"); // другой размер — конфликт
        put(&b, "Чужое/1.jpg", b"q");
        let r = run(&a, &b, true).0.unwrap();
        assert!(!r.renamed, "в новом месте уже есть Library — только копия");
        assert_eq!(r.skipped, 1);
        assert_eq!(
            r.conflicts,
            vec![format!("Берсерк{}manga.json", std::path::MAIN_SEPARATOR)]
        );
        assert_eq!(r.kept, vec!["Берсерк".to_string()]);
        // Конфликтный файл не перезаписан, остальные главы тайтла докопированы.
        assert_eq!(
            fs::read(b.join(LIB).join("Берсерк/manga.json")).unwrap(),
            b"{\"x\":1}"
        );
        assert!(b.join(LIB).join("Берсерк/Том 1 Глава 1/001.jpg").exists());
        // Исходник конфликтного тайтла остался, остальное убрано.
        assert!(a.join(LIB).join("Берсерк/manga.json").exists());
        assert!(!a.join(LIB).join("Ван-Пис").exists());
        assert!(b.join(LIB).join("Чужое/1.jpg").exists());
    }

    #[test]
    fn nested_and_same_paths_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        sample(&a);
        assert!(matches!(plan(&a, &a), Err(MoveError::Same)));
        assert!(matches!(plan(&a, &a.join(LIB)), Err(MoveError::Nested(_))));
        assert!(matches!(
            plan(&a, &a.join(LIB).join("Берсерк")),
            Err(MoveError::Nested(_))
        ));
        // Старый корень сам оказался «Library» нового: from/Library внутри to/Library.
        let inner = t.path().join("x").join(LIB);
        put(&inner, "T/1.jpg", b"1");
        assert!(matches!(
            plan(&inner, &t.path().join("x")),
            Err(MoveError::Nested(_))
        ));
        assert!(matches!(
            run(&a, &a.join(LIB), true).0,
            Err(MoveError::Nested(_))
        ));
        assert!(a.join(LIB).join("Берсерк/manga.json").exists());
        // Подпапка корня (не Library) — можно.
        assert!(plan(&a, &a.join("sub")).is_ok());
    }

    #[test]
    fn failure_mid_copy_rolls_back_and_keeps_source() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        sample(&a);
        // Чужая папка на месте файла 002.jpg — копия этого файла невозможна.
        fs::create_dir_all(b.join(LIB).join("Берсерк/Том 1 Глава 1/002.jpg")).unwrap();
        put(&b, "Чужое/1.jpg", b"q");
        let (r, seen) = run(&a, &b, false);
        assert!(matches!(r, Err(MoveError::Io { .. })), "{r:?}");
        assert!(!seen.is_empty(), "до ошибки что-то скопировалось");
        // Исходник цел.
        for f in [
            "Берсерк/Том 1 Глава 1/001.jpg",
            "Берсерк/manga.json",
            "Ван-Пис/Глава 1/001.jpg",
        ] {
            assert!(a.join(LIB).join(f).exists(), "{f}");
        }
        // Скопированное нами — удалено, чужое — на месте.
        assert!(!b.join(LIB).join("Берсерк/Том 1 Глава 1/001.jpg").exists());
        assert!(!b.join(LIB).join("Ван-Пис").exists());
        assert!(b.join(LIB).join("Чужое/1.jpg").exists());
        assert!(b.join(LIB).join("Берсерк/Том 1 Глава 1/002.jpg").is_dir());
    }

    #[test]
    fn missing_library_is_a_no_op() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::create_dir_all(&a).unwrap();
        let r = run(&a, &b, true).0.unwrap();
        assert_eq!((r.titles, r.files, r.renamed), (0, 0, false));
        assert_eq!(plan(&a, &b).unwrap(), MovePlan::default());
    }
}
