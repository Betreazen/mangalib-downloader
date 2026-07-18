//! Заглушки источников — порт `mangalib_dl/sources/stubs.py`.
//! Сайты из ТЗ без адаптера: видны в реестре и UI (статус "stub" + заметка
//! разведки), но методы возвращают NotImplemented. Так список сайтов честно
//! отражает ТЗ, а реализация добавляется по одному без правки реестра.

use async_trait::async_trait;

use crate::error::SourceError;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

/// Метаданные заглушки (порт классов-атрибутов Python).
pub struct StubMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub notes: &'static str,
}

/// Порядок как в STUB_SOURCES (Python).
pub static STUBS: [StubMeta; 8] = [
    StubMeta {
        id: "readmanga",
        name: "ReadManga / MintManga",
        base_url: "https://readmanga.live",
        notes: "GroupLE-движок; /search/suggestion отдаёт 404, нужен разбор HTML каталога.",
    },
    StubMeta {
        id: "mangabuff",
        name: "MangaBuff",
        base_url: "https://mangabuff.ru",
        notes: "HTML-скрапинг; карточки грузятся JS, поиск /search?q — цель для парсера.",
    },
    StubMeta {
        id: "newmanga",
        name: "NewManga (Zenmanga)",
        base_url: "https://newmanga.org",
        notes: "API-хост (api/neo.newmanga.org) из этой сети недоступен (502).",
    },
    StubMeta {
        id: "desu",
        name: "Desu.me",
        base_url: "https://desu.me",
        notes: "Домен desu.me из этой сети недоступен (502); есть JSON API /manga/api/.",
    },
    StubMeta {
        id: "mangapoisk",
        name: "MangaPoisk",
        base_url: "https://mangapoisk.live",
        notes: "Из этой сети недоступен (502).",
    },
    StubMeta {
        id: "comx",
        name: "Com-x.life",
        base_url: "https://com-x.life",
        notes: "DLE-движок с антибот-редиректом (_c?t=...); нужен обход cookie-челленджа.",
    },
    StubMeta {
        id: "mangaplus",
        name: "MANGA Plus (Shueisha)",
        base_url: "https://mangaplus.shueisha.co.jp",
        notes: "Protobuf API; из этой сети аккаунт/IP забанен. Нужен свой IP + protobuf-разбор.",
    },
    StubMeta {
        id: "webtoons",
        name: "WEBTOON",
        base_url: "https://www.webtoons.com",
        notes: "HTML-скрапинг доступен; изображения требуют Referer webtoons при скачивании.",
    },
];

pub struct StubSource {
    meta: &'static StubMeta,
}

impl StubSource {
    pub fn new(meta: &'static StubMeta) -> Self {
        Self { meta }
    }

    fn err(&self) -> SourceError {
        // Python: f"{name}: адаптер ещё не реализован ({notes})".
        SourceError::NotImplemented(
            self.meta.name.into(),
            format!("адаптер ещё не реализован; {}", self.meta.notes),
        )
    }
}

#[async_trait]
impl MangaSource for StubSource {
    fn id(&self) -> &'static str {
        self.meta.id
    }
    fn name(&self) -> &'static str {
        self.meta.name
    }
    fn base_url(&self) -> &'static str {
        self.meta.base_url
    }
    fn status(&self) -> SourceStatus {
        SourceStatus::Stub
    }

    async fn search(&self, _query: &str, _limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        Err(self.err())
    }

    async fn get_chapters(&self, _manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        Err(self.err())
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        _chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        Err(self.err())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stub_methods_raise_not_implemented() {
        let src = StubSource::new(&STUBS[0]);
        assert_eq!(src.id(), "readmanga");
        assert_eq!(src.status(), SourceStatus::Stub);
        let err = src.search("x", 5).await.expect_err("заглушка");
        assert!(matches!(err, SourceError::NotImplemented(_, _)));
        assert!(err.to_string().contains("ReadManga"));
    }
}
