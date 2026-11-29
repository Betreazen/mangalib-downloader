//! Сводный топ-100 (Ф4): сбор каталогов источников (catalog_top) +
//! байесовский балл IMDb `v/(v+m)·R + m/(v+m)·C` (решение ТЗ №12).
//! Группировка записей между сайтами — normalize_title + альт-названия
//! (тот же механизм, что в агрегаторе). Кэш и политика 24ч — в оболочке.

use std::collections::{BTreeMap, HashMap};

use futures::future::join_all;
use serde::{Deserialize, Serialize};

use crate::aggregator::normalize_title;
use crate::source::{CatalogEntry, MangaSource};

/// m в байесовской формуле (ТЗ №12).
pub const DEFAULT_M: f32 = 1000.0;
/// Сколько позиций тянем с каждого сайта (~топ-300, ТЗ №13).
pub const PER_SITE_LIMIT: usize = 300;

/// Оценка тайтла на конкретном сайте (для колонки «оценки по сайтам»).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SiteScore {
    /// Оценка, нормализованная к шкале 10.
    pub rating10: f32,
    pub votes: u32,
    pub url: String,
}

/// Строка сводного топа (место = индекс в списке).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TopEntry {
    pub title: String,
    pub norm_title: String,
    pub cover: String,
    /// Байесовский сводный балл (шкала 10).
    pub score: f32,
    /// Сумма голосов по сайтам.
    pub votes: u32,
    pub sites: BTreeMap<String, SiteScore>,
    /// 18+, если так сказал хоть один сайт (D14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
}

/// Параллельный сбор каталогов; сбой сайта — в warn-список, топ строится
/// по остальным (AC Ф4).
pub async fn collect(
    sources: &[Box<dyn MangaSource>],
    per_site: usize,
) -> (Vec<CatalogEntry>, Vec<String>) {
    let futs = sources
        .iter()
        .map(|s| async move { (s.id(), s.catalog_top(per_site).await) });
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for (id, res) in join_all(futs).await {
        match res {
            Ok(mut chunk) => entries.append(&mut chunk),
            Err(e) => errors.push(format!("{id}: {e}")),
        }
    }
    (entries, errors)
}

/// Оценка записи, нормализованная к 10.
fn rating10(e: &CatalogEntry) -> f32 {
    if e.rating_scale > 0.0 {
        e.rating / e.rating_scale * 10.0
    } else {
        0.0
    }
}

/// Чистая функция: группировка + байесовский балл + сортировка, первые limit.
pub fn build_top(entries: &[CatalogEntry], m: f32, limit: usize) -> Vec<TopEntry> {
    // C — среднее по всем собранным записям с оценкой (ТЗ «Ключевая логика»).
    let rated: Vec<f32> = entries
        .iter()
        .filter(|e| e.rating > 0.0)
        .map(rating10)
        .collect();
    let c = if rated.is_empty() {
        0.0
    } else {
        rated.iter().sum::<f32>() / rated.len() as f32
    };

    // Группировка: любое из названий (основное + альт) уже встречалось —
    // запись падает в ту же группу (механизм агрегатора).
    let mut groups: Vec<Vec<&CatalogEntry>> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for e in entries {
        let keys: Vec<String> = std::iter::once(e.title.as_str())
            .chain(e.alt_titles.iter().map(String::as_str))
            .map(normalize_title)
            .filter(|k| !k.is_empty())
            .collect();
        let gid = match keys.iter().find_map(|k| index.get(k).copied()) {
            Some(g) => g,
            None => {
                groups.push(Vec::new());
                groups.len() - 1
            }
        };
        for k in keys {
            index.entry(k).or_insert(gid);
        }
        groups[gid].push(e);
    }

    let mut out: Vec<TopEntry> = groups
        .into_iter()
        .map(|g| {
            let v: u32 = g.iter().map(|e| e.votes).sum();
            // R: среднее, взвешенное голосами; если голосов нет ни у кого
            // (senkuro-only) — простое среднее оценок.
            let (wsum, w) = g.iter().filter(|e| e.rating > 0.0 && e.votes > 0).fold(
                (0f64, 0f64),
                |(s, w), e| {
                    (
                        s + f64::from(rating10(e)) * f64::from(e.votes),
                        w + f64::from(e.votes),
                    )
                },
            );
            let r = if w > 0.0 {
                (wsum / w) as f32
            } else {
                let rs: Vec<f32> = g
                    .iter()
                    .filter(|e| e.rating > 0.0)
                    .map(|e| rating10(e))
                    .collect();
                if rs.is_empty() {
                    0.0
                } else {
                    rs.iter().sum::<f32>() / rs.len() as f32
                }
            };
            let vf = v as f32;
            let score = vf / (vf + m) * r + m / (vf + m) * c;
            // Представитель группы — запись с максимумом голосов.
            let best = g
                .iter()
                .max_by_key(|e| e.votes)
                .expect("группа не пуста по построению");
            TopEntry {
                title: best.title.clone(),
                norm_title: normalize_title(&best.title),
                cover: g
                    .iter()
                    .map(|e| &e.cover)
                    .find(|c| !c.is_empty())
                    .cloned()
                    .unwrap_or_default(),
                score,
                votes: v,
                adult: g.iter().map(|e| e.adult).max().flatten(),
                sites: g
                    .iter()
                    .map(|e| {
                        (
                            e.source_id.clone(),
                            SiteScore {
                                rating10: rating10(e),
                                votes: e.votes,
                                url: e.url.clone(),
                            },
                        )
                    })
                    .collect(),
            }
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.votes.cmp(&a.votes)));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::SourceError;
    use crate::source::{ChapterInfo, PageInfo, SearchResult};
    use async_trait::async_trait;

    fn entry(source: &str, title: &str, rating: f32, scale: f32, votes: u32) -> CatalogEntry {
        CatalogEntry {
            source_id: source.into(),
            manga_id: title.to_lowercase(),
            title: title.into(),
            rating,
            rating_scale: scale,
            votes,
            url: format!("https://{source}/{title}"),
            ..Default::default()
        }
    }

    #[test]
    fn adult_if_any_site_says_so() {
        let mut e1 = entry("a", "Т", 9.0, 10.0, 1000);
        e1.adult = Some(false);
        let mut e2 = entry("b", "Т", 9.0, 10.0, 1000);
        e2.adult = Some(true);
        assert_eq!(
            build_top(&[e1.clone(), e2], DEFAULT_M, 100)[0].adult,
            Some(true)
        );
        assert_eq!(build_top(&[e1], DEFAULT_M, 100)[0].adult, Some(false));
        let none = entry("a", "Т", 9.0, 10.0, 1000);
        assert_eq!(build_top(&[none], DEFAULT_M, 100)[0].adult, None);
    }

    #[test]
    fn scale_5_normalizes_to_10() {
        let top = build_top(&[entry("a", "T", 4.5, 5.0, 5000)], DEFAULT_M, 100);
        assert_eq!(top[0].sites["a"].rating10, 9.0);
    }

    #[test]
    fn few_votes_regress_to_mean_and_lose_to_popular() {
        // «Десятка» с 10 голосами регрессирует к среднему по каталогу (C)
        // и не побеждает 9.0 со 100k голосов. Фон задаёт реалистичный C≈7.5.
        let mut entries = vec![
            entry("a", "Малоголосый", 10.0, 10.0, 10),
            entry("a", "Популярный", 9.0, 10.0, 100_000),
        ];
        for i in 0..8 {
            entries.push(entry("a", &format!("Фон{i}"), 7.0, 10.0, 50_000));
        }
        let top = build_top(&entries, DEFAULT_M, 100);
        assert_eq!(top[0].title, "Популярный");
        let few = top.iter().find(|t| t.title == "Малоголосый").unwrap();
        // Балл малоголосого прижат к C, а не к его собственной десятке.
        assert!(few.score < 8.0, "score={}", few.score);
    }

    #[test]
    fn same_title_from_two_sites_merges_votes_and_sites() {
        let mut e1 = entry("a", "Берсерк", 9.0, 10.0, 1000);
        e1.alt_titles = vec!["Berserk".into()];
        // На втором сайте — под альт-названием: группировка по альтам.
        let e2 = entry("b", "Berserk", 9.6, 10.0, 3000);
        let top = build_top(&[e1, e2], DEFAULT_M, 100);
        assert_eq!(top.len(), 1, "записи слились в один тайтл");
        let t = &top[0];
        assert_eq!(t.votes, 4000);
        assert_eq!(t.sites.len(), 2);
        // Представитель — сайт с максимумом голосов.
        assert_eq!(t.title, "Berserk");
        // R взвешен голосами: ближе к 9.6, чем к простому среднему.
        assert!(t.sites["a"].rating10 == 9.0 && t.sites["b"].rating10 == 9.6);
    }

    #[test]
    fn voteless_site_shown_but_not_weighted() {
        // senkuro: оценка без голосов — в sites есть, на балл группы с
        // голосами не влияет.
        let top = build_top(
            &[
                entry("ml", "T", 9.0, 10.0, 10_000),
                entry("senkuro", "T", 2.0, 10.0, 0),
            ],
            DEFAULT_M,
            100,
        );
        let t = &top[0];
        assert_eq!(t.sites.len(), 2);
        // R = 9.0 (только взвешенная часть), балл между C и R, но выше 8:
        // низкая безголосая оценка не утянула вниз.
        assert!(t.score > 8.0, "score={}", t.score);
    }

    #[test]
    fn limit_and_sorting_desc() {
        let entries: Vec<CatalogEntry> = (0..150)
            .map(|i| entry("a", &format!("T{i}"), 5.0 + (i as f32) * 0.03, 10.0, 50_000))
            .collect();
        let top = build_top(&entries, DEFAULT_M, 100);
        assert_eq!(top.len(), 100);
        assert!(top[0].score >= top[99].score);
        assert_eq!(top[0].title, "T149");
    }

    /// Фейковый источник для collect: либо отдаёт записи, либо падает.
    struct FakeCatalog {
        id: &'static str,
        fail: bool,
    }

    #[async_trait]
    impl crate::source::MangaSource for FakeCatalog {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &'static str {
            "Fake"
        }
        fn base_url(&self) -> &'static str {
            "https://fake.test"
        }
        async fn search(&self, _q: &str, _l: usize) -> Result<Vec<SearchResult>, SourceError> {
            unreachable!()
        }
        async fn get_chapters(&self, _m: &str) -> Result<Vec<ChapterInfo>, SourceError> {
            unreachable!()
        }
        async fn get_pages(
            &self,
            _m: &str,
            _c: &ChapterInfo,
        ) -> Result<Vec<PageInfo>, SourceError> {
            unreachable!()
        }
        async fn catalog_top(&self, _limit: usize) -> Result<Vec<CatalogEntry>, SourceError> {
            if self.fail {
                return Err(SourceError::Http(self.id.into(), "сайт лежит".into()));
            }
            Ok(vec![entry(self.id, "T", 9.0, 10.0, 5000)])
        }
    }

    #[tokio::test]
    async fn collect_tolerates_failing_site() {
        // AC Ф4: сбой сайта -> топ строится по остальным.
        let sources: Vec<Box<dyn MangaSource>> = vec![
            Box::new(FakeCatalog {
                id: "bad",
                fail: true,
            }),
            Box::new(FakeCatalog {
                id: "good",
                fail: false,
            }),
        ];
        let (entries, errors) = collect(&sources, 300).await;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source_id, "good");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("bad"));
        assert_eq!(build_top(&entries, DEFAULT_M, 100).len(), 1);
    }

    #[test]
    fn default_catalog_top_is_not_implemented() {
        // God-node: у источников без каталога метод честно говорит «нет».
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let src = crate::registry::create_source("mangadex", None).unwrap();
        let err = rt.block_on(src.catalog_top(10)).unwrap_err();
        assert!(matches!(err, SourceError::NotImplemented(..)));
    }
}
