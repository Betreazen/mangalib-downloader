//! Агрегатор — порт `mangalib_dl/sources/aggregator.py` 1:1.
//! Поиск по всем сайтам -> группировка одинаковых тайтлов -> выбор источника
//! с максимумом уникальных глав («самый актуальный»).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use futures::future::join_all;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// Потолок на один источник в поиске/уточнении: один медленный или зависший
/// сайт (напр. headless-мост или анти-бот) не должен вешать весь агрегат.
/// Мост укладывается в ~20с; берём с запасом.
const SOURCE_OP_TIMEOUT: Duration = Duration::from_secs(30);

/// Источники, чей ПОИСК требует headless-мост (открывает окно webview).
/// В «поиске по всем» их пропускаем: открытие окна во время IPC-команды поиска
/// ломает доставку ответа в главное окно (UI виснет на «Ищу…», хотя ядро
/// отработало). Такие источники доступны в поштучном тесте/по прямому запросу.
/// inkstory — там же: с 2026-11 api.inkstory.net снят с DNS, сайт за
/// DDoS-Guard + Anubis; мёртвый хост тормозил бы каждый поиск ретраями
/// (за HTTP-прокси — до таймаута соединения).
const SKIP_IN_AGGREGATE_SEARCH: &[&str] = &["newmanga", "inkstory"];

use crate::registry;
use crate::source::{ChapterInfo, MangaSource, SearchResult};
use crate::tokens;

/// Один тайтл на одном сайте + фактическое число глав (после уточнения).
/// Deserialize — для IPC `enrich_title` (фронт возвращает тайтл на уточнение).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SourceMatch {
    pub result: SearchResult,
    pub chapters_count: Option<u32>, // None = ещё не уточняли
}

impl SourceMatch {
    pub fn source_id(&self) -> &str {
        &self.result.source_id
    }
}

/// Один и тот же тайтл, найденный на нескольких сайтах.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AggregatedTitle {
    pub key_title: String,
    pub matches: Vec<SourceMatch>,
}

impl AggregatedTitle {
    /// Источник с наибольшим числом глав — для скачивания.
    /// При равенстве берём первый (как Python `max`). None — только на пустой
    /// группе (структура Deserialize, `matches: []` может прийти извне по IPC).
    pub fn best(&self) -> Option<&SourceMatch> {
        self.matches.iter().reduce(|best, m| {
            if m.chapters_count.unwrap_or(0) > best.chapters_count.unwrap_or(0) {
                m
            } else {
                best
            }
        })
    }

    pub fn total_chapters(&self) -> u32 {
        self.matches
            .iter()
            .map(|m| m.chapters_count.unwrap_or(0))
            .max()
            .unwrap_or(0)
    }

    pub fn sorted_matches(&self) -> Vec<&SourceMatch> {
        let mut v: Vec<&SourceMatch> = self.matches.iter().collect();
        v.sort_by_key(|m| std::cmp::Reverse(m.chapters_count.unwrap_or(0)));
        v
    }
}

/// Ключ для сопоставления тайтлов между сайтами: латиница/кириллица,
/// без пунктуации, регистра и лишних пробелов (NFKD, как в Python).
pub fn normalize_title(s: &str) -> String {
    let lowered: String = s.nfkd().collect::<String>().to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut prev_space = true; // срезает ведущие пробелы
    for ch in lowered.chars() {
        let keep = ch.is_ascii_digit()
            || ch.is_ascii_lowercase()
            || ('а'..='я').contains(&ch)
            || ch == 'ё';
        if keep {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim_end().to_string()
}

/// Нормализованные названия результата. Совпадение тайтлов — полное равенство
/// любого из них (favors recall — см. заметку ponytail в Python-оригинале).
fn title_keys(r: &SearchResult) -> HashSet<String> {
    r.all_titles()
        .filter(|t| !t.is_empty())
        .map(normalize_title)
        .collect()
}

/// Ошибка одного источника при поиске/уточнении: (source_id, сообщение).
/// Аналог колбэка `on_error` в Python — сбой одного сайта не роняет остальных.
pub type SourceFailure = (String, String);

pub struct Aggregator {
    pub tokens: HashMap<String, String>,
}

impl Aggregator {
    /// tokens: {source_id: bearer}; None — подхватываем tokens.json.
    pub fn new(tokens: Option<HashMap<String, String>>) -> Self {
        Self {
            tokens: tokens.unwrap_or_else(tokens::load_tokens),
        }
    }

    fn make(&self, source_id: &str) -> Option<Box<dyn MangaSource>> {
        registry::create_source(source_id, self.tokens.get(source_id).cloned())
    }

    /// Ищет по всем источникам параллельно и группирует одинаковые тайтлы.
    pub async fn search_all(
        &self,
        query: &str,
        source_ids: Option<&[String]>,
        limit_per_source: usize,
    ) -> (Vec<AggregatedTitle>, Vec<SourceFailure>) {
        let ids: Vec<String> = match source_ids {
            // Явный список (напр. поштучный тест) — уважаем как есть, мост можно.
            Some(ids) => ids.to_vec(),
            // «Поиск по всем» — без мостовых источников (окно во время IPC вешает UI).
            None => registry::all_source_ids(true)
                .into_iter()
                .filter(|id| !SKIP_IN_AGGREGATE_SEARCH.contains(id))
                .map(str::to_string)
                .collect(),
        };
        tracing::debug!(
            query,
            sources = ids.len(),
            "search_all: опрашиваю источники"
        );
        // Каждый источник — в СВОЕЙ задаче: блокирующий/паникующий сайт не
        // стопорит остальных, а таймаут срабатывает на таймере другого воркера
        // (иначе один залипший источник вешал весь поиск — «Ищу…» бесконечно).
        let query = query.to_string();
        let handles: Vec<_> = ids
            .into_iter()
            .map(|sid| {
                let token = self.tokens.get(&sid).cloned();
                let query = query.clone();
                tokio::spawn(async move {
                    let Some(src) = registry::create_source(&sid, token) else {
                        return Err((sid.clone(), format!("Неизвестный источник: {sid}")));
                    };
                    tracing::debug!(source = %sid, "search_all: старт источника");
                    let r = match tokio::time::timeout(
                        SOURCE_OP_TIMEOUT,
                        src.search(&query, limit_per_source),
                    )
                    .await
                    {
                        Ok(r) => r.map_err(|e| (sid.clone(), e.to_string())),
                        Err(_) => {
                            tracing::warn!(source = %sid, "search_all: таймаут источника");
                            Err((
                                sid.clone(),
                                format!("таймаут {}с", SOURCE_OP_TIMEOUT.as_secs()),
                            ))
                        }
                    };
                    tracing::debug!(source = %sid, ok = r.is_ok(), "search_all: финиш источника");
                    r
                })
            })
            .collect();
        let mut flat = Vec::new();
        let mut errors = Vec::new();
        for h in handles {
            match h.await {
                Ok(Ok(found)) => flat.extend(found),
                Ok(Err(err)) => {
                    tracing::debug!(source = %err.0, error = %err.1, "источник упал при поиске");
                    errors.push(err);
                }
                Err(join_err) => {
                    // Задача источника паникнула — не роняем весь поиск.
                    tracing::warn!(error = %join_err, "задача источника паникнула");
                    errors.push(("?".into(), format!("сбой задачи: {join_err}")));
                }
            }
        }
        let groups = Self::group(flat);
        tracing::info!(
            query,
            titles = groups.len(),
            errors = errors.len(),
            "search_all: готово"
        );
        (groups, errors)
    }

    /// Склейка результатов по нормализованному названию — порт `_group`.
    pub fn group(results: Vec<SearchResult>) -> Vec<AggregatedTitle> {
        let mut groups: Vec<AggregatedTitle> = Vec::new();
        // Ключи группы = объединение ключей её членов: «пересекается с любым
        // членом» ⇔ «пересекается с объединением». Нормализация (NFKD +
        // аллокации) — раз на результат, а не на каждую пару сравнения.
        let mut group_keys: Vec<HashSet<String>> = Vec::new();
        for r in results {
            let keys = title_keys(&r);
            let m = SourceMatch {
                chapters_count: r.chapters_count,
                result: r,
            };
            match group_keys.iter().position(|g| !g.is_disjoint(&keys)) {
                Some(i) => {
                    group_keys[i].extend(keys);
                    groups[i].matches.push(m);
                }
                None => {
                    group_keys.push(keys);
                    groups.push(AggregatedTitle {
                        key_title: m.result.title.clone(),
                        matches: vec![m],
                    });
                }
            }
        }
        groups
    }

    /// Уточняет число глав там, где поиск его не отдал. Считаем уникальные
    /// номера глав (а не строки веток), иначе сайт с 3 переводами кажется
    /// «полнее». Ошибка источника -> count 0 (как в Python).
    pub async fn enrich_counts(&self, title: &mut AggregatedTitle) -> Vec<SourceFailure> {
        let futs = title
            .matches
            .iter_mut()
            .filter(|m| m.chapters_count.is_none())
            .map(|m| async move {
                let sid = m.result.source_id.clone();
                let counted = async {
                    let src = self
                        .make(&sid)
                        .ok_or_else(|| format!("Неизвестный источник: {sid}"))?;
                    let chapters =
                        tokio::time::timeout(SOURCE_OP_TIMEOUT, src.get_chapters(&m.result.manga_id))
                            .await
                            .map_err(|_| format!("таймаут {}с", SOURCE_OP_TIMEOUT.as_secs()))?
                            .map_err(|e| e.to_string())?;
                    Ok::<u32, String>(unique_chapter_count(&chapters))
                }
                .await;
                match counted {
                    Ok(n) => {
                        tracing::debug!(source = %sid, chapters = n, "enrich_counts: посчитал главы");
                        m.chapters_count = Some(n);
                        None
                    }
                    Err(e) => {
                        tracing::debug!(source = %sid, error = %e, "enrich_counts: не смог, count=0");
                        m.chapters_count = Some(0);
                        Some((sid, e))
                    }
                }
            });
        join_all(futs).await.into_iter().flatten().collect()
    }
}

/// Инвариант «актуальнее»: уникальные главы по (том, номер), НЕ по веткам.
/// Ключ канонизирован (source::chapter_key): «10» и «10.0» — одна глава.
pub fn unique_chapter_count(chapters: &[ChapterInfo]) -> u32 {
    chapters
        .iter()
        .map(ChapterInfo::key)
        .collect::<HashSet<_>>()
        .len() as u32
}

#[cfg(test)]
mod tests {
    //! Порт исходных Python-тестов агрегатора (паритет поведения).

    use super::*;

    fn sr(source_id: &str, title: &str, alts: &[&str], chapters: Option<u32>) -> SearchResult {
        SearchResult {
            source_id: source_id.into(),
            manga_id: title.to_lowercase(),
            title: title.into(),
            alt_titles: alts.iter().map(|s| s.to_string()).collect(),
            chapters_count: chapters,
            ..Default::default()
        }
    }

    fn m(source_id: &str, title: &str, chapters: Option<u32>) -> SourceMatch {
        SourceMatch {
            result: sr(source_id, title, &[], None),
            chapters_count: chapters,
        }
    }

    #[test]
    fn normalize_strips_punctuation_and_case() {
        assert_eq!(normalize_title("Berserk!!!  "), "berserk");
        assert_eq!(normalize_title("Атака Титанов"), "атака титанов");
        assert_eq!(normalize_title("One-Piece: Gold"), "one piece gold");
    }

    #[test]
    fn group_merges_same_title_across_sources() {
        let results = vec![
            sr("mangalib", "Berserk", &[], Some(380)),
            sr("senkuro", "Берсерк", &["Berserk"], Some(390)),
            sr("mangahub", "Naruto", &[], Some(700)),
        ];
        let groups = Aggregator::group(results);
        // Berserk и Берсерк(alt=Berserk) склеиваются в одну группу.
        assert_eq!(groups.len(), 2);
        let berserk = groups
            .iter()
            .find(|g| g.key_title.contains("erserk") || g.key_title.contains("ерсерк"))
            .expect("группа Берсерка");
        assert_eq!(berserk.matches.len(), 2);
        let ids: HashSet<&str> = berserk.matches.iter().map(|m| m.source_id()).collect();
        assert_eq!(ids, HashSet::from(["mangalib", "senkuro"]));
    }

    #[test]
    fn group_joins_through_member_titles() {
        // C совпадает не с первым членом группы (A), а с B — по его alt.
        // Ключи группы — объединение ключей членов, как и было попарно.
        let groups = Aggregator::group(vec![
            sr("a", "Berserk", &[], None),
            sr("b", "Берсерк", &["Berserk"], None),
            sr("c", "Берсерк!", &[], None),
            sr("d", "Naruto", &[], None),
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].matches.len(), 3);
        assert_eq!(groups[0].key_title, "Berserk");
    }

    #[test]
    fn best_picks_source_with_most_chapters() {
        let g = AggregatedTitle {
            key_title: "Berserk".into(),
            matches: vec![
                m("a", "Berserk", Some(50)),
                m("b", "Berserk", Some(380)),
                m("c", "Berserk", Some(200)),
            ],
        };
        assert_eq!(g.best().expect("непустая группа").source_id(), "b");
        assert_eq!(g.total_chapters(), 380);
        let sorted: Vec<Option<u32>> = g
            .sorted_matches()
            .iter()
            .map(|m| m.chapters_count)
            .collect();
        assert_eq!(sorted, vec![Some(380), Some(200), Some(50)]);
    }

    #[test]
    fn best_handles_unknown_counts() {
        let g = AggregatedTitle {
            key_title: "X".into(),
            matches: vec![m("a", "X", None), m("b", "X", Some(5))],
        };
        assert_eq!(g.best().expect("непустая группа").source_id(), "b");
    }

    #[test]
    fn best_on_empty_group_is_none_not_panic() {
        // matches: [] может прийти извне по IPC (структура Deserialize).
        let g = AggregatedTitle {
            key_title: "X".into(),
            matches: vec![],
        };
        assert!(g.best().is_none());
    }

    #[test]
    fn no_match_keeps_titles_separate() {
        let groups = Aggregator::group(vec![
            sr("a", "Naruto", &[], None),
            sr("b", "Bleach", &[], None),
        ]);
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn unique_count_ignores_branches() {
        // Инвариант: 2 ветки одной главы = 1 уникальная глава.
        let chapters = vec![
            ChapterInfo {
                chapter_id: "1/1".into(),
                volume: "1".into(),
                number: "1".into(),
                branch_id: Some("10".into()),
                ..Default::default()
            },
            ChapterInfo {
                chapter_id: "1/1".into(),
                volume: "1".into(),
                number: "1".into(),
                branch_id: Some("20".into()),
                ..Default::default()
            },
            ChapterInfo {
                chapter_id: "1/2".into(),
                volume: "1".into(),
                number: "2".into(),
                ..Default::default()
            },
        ];
        assert_eq!(unique_chapter_count(&chapters), 2);
    }
}
