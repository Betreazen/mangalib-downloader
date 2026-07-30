//! Абстракция выходного хранилища.
//! Ядро пишет только через этот трейт — на Android место `FsStorage`
//! займёт реализация поверх SAF (follow-up).

use std::path::PathBuf;

use async_trait::async_trait;

use crate::{error::SourceError, package};

/// Суффикс папки-стейджинга: глава качается в `<Глава>~part` и получает
/// финальное имя только rename-ом целиком скачанной. Инвариант: `exists()`
/// финального имени = «глава полная»; обрыв/крэш оставляет лишь `~part`-хвост,
/// который скан читалки игнорирует, а следующая скачка сносит.
pub const PART_SUFFIX: &str = "~part";

#[async_trait]
pub trait OutputStorage: Send + Sync {
    async fn write_page(
        &self,
        chapter_dir: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), SourceError>;
    /// Собирает CBZ из картинок в `chapter_dir` в файл `out_name` (оба — от корня).
    async fn make_cbz(&self, chapter_dir: &str, out_name: &str) -> Result<(), SourceError>;
    /// Для skip-existing/докачки.
    fn exists(&self, chapter_dir: &str) -> bool;
    /// Рекурсивное удаление папки (форс-перекачка главы не должна
    /// оставлять хвосты старых страниц). Нет папки — не ошибка.
    /// async: рекурсивное удаление большой главы — блокирующий I/O.
    async fn remove_dir(&self, dir: &str) -> Result<(), SourceError>;
    /// Публикация целиком скачанной главы: rename стейджинга в финальное имя.
    async fn rename_dir(&self, from: &str, to: &str) -> Result<(), SourceError>;
}

/// Хранилище поверх обычной файловой системы (desktop и app-dir Android).
pub struct FsStorage {
    root: PathBuf,
}

impl FsStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

#[async_trait]
impl OutputStorage for FsStorage {
    async fn write_page(
        &self,
        chapter_dir: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), SourceError> {
        let dir = self.root.join(chapter_dir);
        tokio::fs::create_dir_all(&dir).await?;
        tokio::fs::write(dir.join(name), bytes).await?;
        Ok(())
    }

    async fn make_cbz(&self, chapter_dir: &str, out_name: &str) -> Result<(), SourceError> {
        let images = self.root.join(chapter_dir);
        let out = self.root.join(out_name);
        tokio::task::spawn_blocking(move || package::make_cbz(&images, &out).map(|_| ()))
            .await
            .map_err(|e| SourceError::Io(std::io::Error::other(e.to_string())))?
    }

    fn exists(&self, chapter_dir: &str) -> bool {
        self.root.join(chapter_dir).exists()
    }

    async fn remove_dir(&self, dir: &str) -> Result<(), SourceError> {
        let path = self.root.join(dir);
        // На tokio-воркере remove_dir_all большой главы стопорил бы рантайм
        // (IPC, прогресс) — особенно заметно на Android с малым числом воркеров.
        tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(SourceError::Io(e)),
        })
        .await
        .map_err(|e| SourceError::Io(std::io::Error::other(e.to_string())))?
    }

    async fn rename_dir(&self, from: &str, to: &str) -> Result<(), SourceError> {
        Ok(tokio::fs::rename(self.root.join(from), self.root.join(to)).await?)
    }
}
