//! Симулятор сходимости (спека §13): два клиента, случайные правки, офлайн,
//! перестановка синков. Детерминирован по seed. Зовут тест и `mangadl-cli sim`.
use mangadl_sync::ipc::HistoryKind;
use mangadl_sync::Kind;
use serde_json::json;

use crate::{client::SyncClient, Account, AccountError};

pub struct SimConfig {
    pub seed: u64,
    pub steps: usize,
    pub titles: usize,
}

#[derive(Debug)]
pub struct SimReport {
    pub edits: usize,
    pub syncs: usize,
    pub records: usize,
}

/// splitmix64 — хватает для перестановок, зависимость не нужна.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn coin(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }
}

fn edit(acc: &Account, rng: &mut Rng, titles: usize) -> Result<(), AccountError> {
    let uid = format!("t{}", rng.below(titles as u64));
    let ch = format!("1-{}", rng.below(8));
    match rng.below(7) {
        0 => acc.put_local(Kind::Tracked, &uid, "", Some(json!(rng.coin(2)))),
        1 => {
            let v = json!({"chapter": ch, "page": rng.below(30)});
            acc.put_local(Kind::Progress, &uid, "", Some(v))
        }
        2 => {
            let v = (!rng.coin(4)).then(|| json!({}));
            acc.put_local(Kind::Read, &uid, &ch, v)
        }
        3 => {
            let key = format!("{ch}:{}", rng.below(5));
            let v = (!rng.coin(3)).then(|| json!({"chapter": ch, "page": 1, "note": ""}));
            acc.put_local(Kind::Bookmark, &uid, &key, v)
        }
        4 => {
            let theme = ["ink", "paper", "dark"][rng.below(3) as usize];
            acc.put_local(Kind::Setting, "", "theme", Some(json!(theme)))
        }
        5 => {
            let q = format!("q{}", rng.below(70));
            acc.history_push(HistoryKind::Search, &q, json!({"q": q}))
                .map(|_| true)
        }
        _ => {
            let v = json!({"rtl": rng.coin(2), "mirror": false, "mode": ""});
            acc.put_local(Kind::Reader, &uid, "", Some(v))
        }
    }
    .map(|_| ())
}

fn err(e: AccountError) -> String {
    e.to_string()
}

pub async fn run(
    a: &Account,
    ca: &SyncClient,
    b: &Account,
    cb: &SyncClient,
    cfg: &SimConfig,
) -> Result<SimReport, String> {
    let mut rng = Rng(cfg.seed);
    let (mut edits, mut syncs) = (0, 0);
    let mut offline = [0u64; 2];
    for _ in 0..cfg.steps {
        let who = rng.below(2) as usize;
        let (acc, cl) = if who == 0 { (a, ca) } else { (b, cb) };
        match rng.below(10) {
            0..=5 => {
                edit(acc, &mut rng, cfg.titles).map_err(err)?;
                edits += 1;
            }
            6 => offline[who] = rng.below(15),
            _ if offline[who] > 0 => offline[who] -= 1,
            _ => {
                cl.sync(acc).await.map_err(err)?;
                syncs += 1;
            }
        }
    }
    for (acc, cl) in [(a, ca), (b, cb), (a, ca)] {
        cl.sync(acc).await.map_err(err)?;
        syncs += 1;
    }
    let (ra, rb) = (a.all_records().map_err(err)?, b.all_records().map_err(err)?);
    if let Some((x, y)) = ra.iter().zip(&rb).find(|(x, y)| x != y) {
        return Err(format!("расхождение: A={x:?} B={y:?}"));
    }
    if ra.len() != rb.len() {
        return Err(format!(
            "разное число записей: A={} B={}",
            ra.len(),
            rb.len()
        ));
    }
    Ok(SimReport {
        edits,
        syncs,
        records: ra.len(),
    })
}
