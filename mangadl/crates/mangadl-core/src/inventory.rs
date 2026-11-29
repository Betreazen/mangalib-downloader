//! Инвентарь устройства (S4, D22): какие главы тайтла лежат на диске, в
//! компактной форме для записи синка `inventory`. Плюс правило автоскачки
//! (D19): качать новые главы на этом устройстве или только уведомить.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::library::Library;
use crate::reader;
use crate::source::{canon_key, chapter_key};

/// Сколько отрезков показывать в подписи, дальше «…».
const LABEL_SEGMENTS: usize = 3;

/// Главы одного тома: отрезки подряд идущих целых номеров + остальное как есть.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolInv {
    pub runs: Vec<[u32; 2]>,
    #[serde(default)]
    pub other: Vec<String>,
}

/// Значение записи `inventory/<uid>/<device_id>` (спека S4 §3.1).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub count: usize,
    pub vols: BTreeMap<String, VolInv>,
}

/// Целый номер, который печатается обратно той же строкой («7», но не «007»):
/// только такие сворачиваются в отрезки без потери ключа.
fn as_int(s: &str) -> Option<u32> {
    s.parse::<u32>().ok().filter(|n| n.to_string() == s)
}

fn runs_of(nums: &BTreeSet<u32>) -> Vec<[u32; 2]> {
    let mut out: Vec<[u32; 2]> = Vec::new();
    for &n in nums {
        match out.last_mut() {
            Some(r) if r[1].checked_add(1) == Some(n) => r[1] = n,
            _ => out.push([n, n]),
        }
    }
    out
}

/// Ключ «<том>-<номер>» → (том, номер); ключ без «-» считается номером без тома.
fn split_key(key: &str) -> (&str, &str) {
    key.split_once('-').unwrap_or(("", key))
}

impl Inventory {
    pub fn from_keys<I, S>(keys: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let canon: BTreeSet<String> = keys.into_iter().map(|k| canon_key(k.as_ref())).collect();
        let mut ints: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        let mut other: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for key in &canon {
            let (vol, num) = split_key(key);
            match as_int(num) {
                Some(n) => {
                    ints.entry(vol.to_string()).or_default().insert(n);
                }
                None => other
                    .entry(vol.to_string())
                    .or_default()
                    .push(num.to_string()),
            }
        }
        let mut vols: BTreeMap<String, VolInv> = BTreeMap::new();
        for (vol, nums) in ints {
            vols.entry(vol).or_default().runs = runs_of(&nums);
        }
        for (vol, list) in other {
            vols.entry(vol).or_default().other = list; // уже отсортирован: из BTreeSet
        }
        Self {
            count: canon.len(),
            vols,
        }
    }

    pub fn keys(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for (vol, v) in &self.vols {
            for &[a, b] in &v.runs {
                out.extend((a..=b).map(|n| chapter_key(vol, &n.to_string())));
            }
            out.extend(v.other.iter().map(|o| chapter_key(vol, o)));
        }
        out
    }

    pub fn contains(&self, key: &str) -> bool {
        let key = canon_key(key);
        let (vol, num) = split_key(&key);
        let Some(v) = self.vols.get(vol) else {
            return false;
        };
        match as_int(num) {
            Some(n) => v.runs.iter().any(|&[a, b]| (a..=b).contains(&n)),
            None => v.other.iter().any(|o| o == num),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Отрезки номеров без учёта томов — полосы «Где лежит». Дробные и
    /// нечисловые главы не рвут отрезок и в полосах не видны.
    pub fn segments(&self) -> Vec<[u32; 2]> {
        let all: BTreeSet<u32> = self
            .vols
            .values()
            .flat_map(|v| v.runs.iter().flat_map(|&[a, b]| a..=b))
            .collect();
        runs_of(&all)
    }

    /// Подпись для чипов: «гл. 1–40, 45–60»; без целых номеров — «N гл.».
    pub fn label(&self) -> String {
        let parts: Vec<String> = self
            .segments()
            .iter()
            .map(|&[a, b]| {
                if a == b {
                    a.to_string()
                } else {
                    format!("{a}–{b}")
                }
            })
            .collect();
        match parts.len() {
            0 => format!("{} гл.", self.count),
            n if n > LABEL_SEGMENTS => format!(
                "гл. {}, … · {} гл.",
                parts[..LABEL_SEGMENTS].join(", "),
                self.count
            ),
            _ => format!("гл. {}", parts.join(", ")),
        }
    }
}

/// Инвентарь тайтла с диска (папка `Library/<dir>`).
pub fn scan_title(lib: &Library, dir: &str) -> Inventory {
    Inventory::from_keys(reader::chapter_keys(&lib.title_dir(dir)))
}

/// Правило устройства для новых глав tracked-тайтлов (запись `autodl_rule`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoMode {
    #[default]
    All,
    Selected,
    Notify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoAction {
    Download,
    Notify,
}

/// Качать ли новые главы тайтла на этом устройстве (спека S4 §6).
/// `title_flag` — запись `autodl` тайтла; без неё в режиме `selected`
/// решает `has_local` («на устройстве уже есть главы», D46/Q-S4-1).
pub fn decide(mode: AutoMode, title_flag: Option<bool>, has_local: bool) -> AutoAction {
    let download = match mode {
        AutoMode::All => true,
        AutoMode::Notify => false,
        AutoMode::Selected => title_flag.unwrap_or(has_local),
    };
    if download {
        AutoAction::Download
    } else {
        AutoAction::Notify
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn set(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn roundtrip_ints_fractions_text_and_volumes() {
        let keys = [
            "-1",
            "-2",
            "-3",
            "-5",
            "-40.5",
            "-Экстра",
            "2-11",
            "2-12",
            "2-20",
        ];
        let inv = Inventory::from_keys(keys);
        assert_eq!(inv.count, 9);
        assert_eq!(inv.vols[""].runs, vec![[1, 3], [5, 5]]);
        assert_eq!(
            inv.vols[""].other,
            vec!["40.5".to_string(), "Экстра".to_string()]
        );
        assert_eq!(inv.vols["2"].runs, vec![[11, 12], [20, 20]]);
        assert_eq!(inv.keys(), set(&keys));
    }

    #[test]
    fn canonical_keys_and_duplicates_collapse() {
        let inv = Inventory::from_keys(["-10.0", "-10", "1.0-3"]);
        assert_eq!(inv.count, 2);
        assert_eq!(inv.keys(), set(&["-10", "1-3"]));
        assert!(inv.contains("-10.0"));
        assert!(!inv.contains("-11"));
    }

    #[test]
    fn leading_zeros_are_not_ints() {
        // «007» и «7» — разные ключи: в отрезок ушёл бы «7», и ключ потерялся бы.
        let inv = Inventory::from_keys(["-007", "-7"]);
        assert_eq!(inv.keys(), set(&["-007", "-7"]));
    }

    #[test]
    fn long_run_is_compact() {
        let keys: Vec<String> = (1..=1100).map(|n| format!("-{n}")).collect();
        let inv = Inventory::from_keys(&keys);
        assert_eq!(inv.vols[""].runs, vec![[1, 1100]]);
        assert!(serde_json::to_string(&inv).unwrap().len() < 80);
        assert_eq!(inv.keys().len(), 1100);
    }

    #[test]
    fn random_sets_roundtrip() {
        // Детерминированный LCG вместо внешнего proptest.
        let mut x: u64 = 42;
        let mut next = || {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (x >> 33) as u32
        };
        for _ in 0..200 {
            let n = next() % 60;
            let keys: BTreeSet<String> = (0..n)
                .map(|_| {
                    let vol = ["", "1", "2"][(next() % 3) as usize];
                    match next() % 5 {
                        0 => format!("{vol}-{}.5", next() % 30),
                        1 => format!("{vol}-доп{}", next() % 3),
                        _ => format!("{vol}-{}", next() % 30),
                    }
                })
                .collect();
            assert_eq!(Inventory::from_keys(&keys).keys(), keys);
        }
    }

    #[test]
    fn label_and_segments_ignore_volumes_and_fractions() {
        let inv = Inventory::from_keys(["1-1", "1-2", "2-3", "-3.5", "-4", "-9"]);
        assert_eq!(inv.segments(), vec![[1, 4], [9, 9]]);
        assert_eq!(inv.label(), "гл. 1–4, 9");
        assert_eq!(Inventory::from_keys(["-Экстра"]).label(), "1 гл.");
        let many: Vec<String> = (0..10).map(|n| format!("-{}", n * 10)).collect();
        assert_eq!(
            Inventory::from_keys(&many).label(),
            "гл. 0, 10, 20, … · 10 гл."
        );
    }

    fn mk_chapter(title_dir: &Path, name: &str, pages: usize) {
        let dir = title_dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=pages {
            std::fs::write(dir.join(format!("{i:03}.jpg")), b"x").unwrap();
        }
    }

    #[test]
    fn scan_title_counts_only_chapters_with_pages() {
        let tmp = tempfile::tempdir().unwrap();
        let lib = Library::new(tmp.path());
        let t = lib.title_dir("Тайтл");
        mk_chapter(&t, "Глава 1", 2);
        mk_chapter(&t, "Том 2 Глава 10.0", 1);
        mk_chapter(&t, "Глава 3", 0); // пустая папка — не глава
        mk_chapter(&t, &format!("Глава 4{}", crate::storage::PART_SUFFIX), 1); // стейджинг
        assert_eq!(scan_title(&lib, "Тайтл").keys(), set(&["-1", "2-10"]));
    }

    #[test]
    fn decide_table() {
        use AutoAction::{Download, Notify};
        for (mode, flag, local, want) in [
            (AutoMode::All, None, false, Download),
            (AutoMode::All, Some(false), false, Download),
            (AutoMode::Notify, Some(true), true, Notify),
            (AutoMode::Selected, None, true, Download),
            (AutoMode::Selected, None, false, Notify),
            (AutoMode::Selected, Some(true), false, Download),
            (AutoMode::Selected, Some(false), true, Notify),
        ] {
            assert_eq!(decide(mode, flag, local), want, "{mode:?} {flag:?} {local}");
        }
    }

    #[test]
    fn auto_mode_serde_and_default() {
        assert_eq!(AutoMode::default(), AutoMode::All);
        assert_eq!(
            serde_json::to_value(AutoMode::Selected).unwrap(),
            "selected"
        );
        assert_eq!(
            serde_json::from_str::<AutoMode>("\"notify\"").unwrap(),
            AutoMode::Notify
        );
    }
}
