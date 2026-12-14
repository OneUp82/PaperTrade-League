//! Local SQLite storage: lists, settings, and everything fetched, so the app works offline.

use crate::news::NewsItem;
use crate::yahoo::Candle;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchList {
    pub id: i64,
    pub name: String,
    /// "marked", "sektor", "ravare" for built-in lists, "mine" for lists the user made.
    pub group: String,
    pub symbols: Vec<String>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS lists(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS list_items(
  list_id INTEGER NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
  symbol TEXT NOT NULL,
  position INTEGER NOT NULL,
  PRIMARY KEY(list_id, symbol)
);
CREATE TABLE IF NOT EXISTS candles(
  symbol TEXT NOT NULL,
  interval TEXT NOT NULL,
  t INTEGER NOT NULL,
  o REAL NOT NULL, h REAL NOT NULL, l REAL NOT NULL, c REAL NOT NULL, v REAL NOT NULL,
  PRIMARY KEY(symbol, interval, t)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS snapshots(
  kind TEXT NOT NULL,
  key TEXT NOT NULL,
  json TEXT NOT NULL,
  fetched_at INTEGER NOT NULL,
  PRIMARY KEY(kind, key)
);
CREATE TABLE IF NOT EXISTS news(
  symbol TEXT NOT NULL,
  url TEXT NOT NULL,
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  source TEXT NOT NULL,
  label TEXT NOT NULL,
  domain TEXT NOT NULL,
  published INTEGER NOT NULL,
  PRIMARY KEY(symbol, url)
);
CREATE INDEX IF NOT EXISTS news_by_time ON news(symbol, published);
CREATE TABLE IF NOT EXISTS settings(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
"#;

use crate::universe as u;

/// A built-in list. `since` is the seed version that introduced it.
struct Seed {
    name: &'static str,
    group: &'static str,
    since: u32,
    symbols: &'static [&'static str],
}

const DEFAULT_LISTS: &[Seed] = &[
    Seed { name: "Norway", group: "marked", since: 1, symbols: u::OSLO },
    Seed { name: "USA", group: "marked", since: 1, symbols: u::USA },
    Seed { name: "Europe", group: "marked", since: 3, symbols: u::EUROPE },
    Seed { name: "Asia", group: "marked", since: 1, symbols: u::ASIA },
    Seed { name: "Indices", group: "marked", since: 3, symbols: u::INDICES },
    Seed { name: "Crypto", group: "marked", since: 2, symbols: u::CRYPTO },
    Seed { name: "Tech", group: "sektor", since: 1, symbols: u::TECH },
    Seed { name: "Semiconductors & AI", group: "sektor", since: 3, symbols: u::SEMIS },
    Seed { name: "Oil & gas", group: "sektor", since: 3, symbols: u::OIL_GAS },
    Seed { name: "Renewable energy", group: "sektor", since: 3, symbols: u::RENEWABLE },
    Seed { name: "Shipping", group: "sektor", since: 3, symbols: u::SHIPPING },
    Seed { name: "Seafood", group: "sektor", since: 3, symbols: u::SEAFOOD },
    Seed { name: "Banks & finance", group: "sektor", since: 3, symbols: u::FINANCE },
    Seed { name: "Defence", group: "sektor", since: 3, symbols: u::DEFENCE },
    Seed { name: "Health & pharma", group: "sektor", since: 3, symbols: u::HEALTH },
    Seed { name: "Gaming & entertainment", group: "sektor", since: 3, symbols: u::GAMING },
    Seed { name: "Cars & EVs", group: "sektor", since: 3, symbols: u::CARS },
    Seed { name: "Commodities", group: "ravare", since: 3, symbols: u::COMMODITIES },
    Seed { name: "Currencies", group: "ravare", since: 3, symbols: u::FX },
];

/// Built-in symbols that Yahoo no longer has prices for.
const DELISTED: &[&str] = &["CADLR.OL"];

/// Raise when the built-in lists grow, so existing users get the new symbols too.
const SEED_VERSION: u32 = 3;

fn e(err: rusqlite::Error) -> String {
    format!("Storage error: {err}")
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(e)?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(conn: Connection) -> Result<Self, String> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;").map_err(e)?;
        conn.execute_batch(SCHEMA).map_err(e)?;
        if conn.prepare("SELECT grp FROM lists LIMIT 0").is_err() {
            conn.execute_batch("ALTER TABLE lists ADD COLUMN grp TEXT NOT NULL DEFAULT 'mine'").map_err(e)?;
        }
        conn.execute_batch(crate::game::SCHEMA).map_err(e)?;
        if conn.prepare("SELECT currency FROM portfolios LIMIT 0").is_err() {
            conn.execute_batch("ALTER TABLE portfolios ADD COLUMN currency TEXT NOT NULL DEFAULT 'NOK'").map_err(e)?;
        }
        // Leagues from Kursvakt 0.3 cannot talk to 0.4 (orders may now carry a public timestamp
        // and are signed in a new format), so their data is cleared once.
        if conn.prepare("SELECT tsa FROM league_events LIMIT 0").is_err() && conn.prepare("SELECT 1 FROM league_events LIMIT 0").is_ok() {
            conn.execute_batch(
                "DROP TABLE IF EXISTS league_events; DROP TABLE IF EXISTS league_expect; DROP TABLE IF EXISTS league_values;
                 DROP TABLE IF EXISTS league_members; DROP TABLE IF EXISTS leagues;",
            )
            .map_err(e)?;
        }
        conn.execute_batch(crate::league::SCHEMA).map_err(e)?;
        if conn.prepare("SELECT currency FROM leagues LIMIT 0").is_err() {
            conn.execute_batch("ALTER TABLE leagues ADD COLUMN cash REAL NOT NULL DEFAULT 100000; ALTER TABLE leagues ADD COLUMN currency TEXT NOT NULL DEFAULT 'NOK';").map_err(e)?;
        }
        conn.execute_batch(crate::orders::SCHEMA).map_err(e)?;
        conn.execute_batch(crate::loan::SCHEMA).map_err(e)?;
        conn.execute_batch(crate::addons::SCHEMA).map_err(e)?;
        let db = Self { conn };
        // Symbols that stopped trading are taken out of the built-in lists (never out of the user's own).
        for dead in DELISTED {
            db.conn
                .execute("DELETE FROM list_items WHERE symbol = ?1 AND list_id IN (SELECT id FROM lists WHERE grp != 'mine')", [dead])
                .map_err(e)?;
        }
        let count: i64 = db.conn.query_row("SELECT COUNT(*) FROM lists", [], |r| r.get(0)).map_err(e)?;
        if count == 0 {
            for seed in DEFAULT_LISTS {
                let id = db.list_create_in(seed.name, seed.group)?;
                for s in seed.symbols {
                    db.list_add(id, s)?;
                }
            }
            db.set_setting("seed.version", &SEED_VERSION.to_string())?;
        } else {
            let have: u32 = db.setting("seed.version")?.and_then(|v| v.parse().ok()).unwrap_or(1);
            if have < SEED_VERSION {
                db.upgrade_lists(have)?;
            }
        }
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Adds new built-in symbols to lists that still have their built-in names, at the end.
    /// Nothing is removed. A list the user renamed or deleted is left alone; lists that are
    /// newer than the user's seed version are created.
    fn upgrade_lists(&self, have: u32) -> Result<(), String> {
        let lists = self.lists()?;
        for seed in DEFAULT_LISTS {
            let id = match lists.iter().find(|l| l.name == seed.name) {
                Some(l) => {
                    self.conn
                        .execute("UPDATE lists SET grp = ?1 WHERE id = ?2 AND grp = 'mine'", params![seed.group, l.id])
                        .map_err(e)?;
                    l.id
                }
                None if seed.since > have => self.list_create_in(seed.name, seed.group)?,
                None => continue,
            };
            for s in seed.symbols {
                self.list_add(id, s)?;
            }
        }
        self.set_setting("seed.version", &SEED_VERSION.to_string())
    }

    // ---------- lists ----------

    pub fn lists(&self) -> Result<Vec<WatchList>, String> {
        let mut stmt = self.conn.prepare("SELECT id, name, grp FROM lists ORDER BY position, id").map_err(e)?;
        let heads: Vec<(i64, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)?;
        let mut items = self
            .conn
            .prepare("SELECT symbol FROM list_items WHERE list_id = ?1 ORDER BY position")
            .map_err(e)?;
        heads
            .into_iter()
            .map(|(id, name, group)| {
                let symbols = items
                    .query_map([id], |r| r.get(0))
                    .map_err(e)?
                    .collect::<Result<Vec<String>, _>>()
                    .map_err(e)?;
                Ok(WatchList { id, name, group, symbols })
            })
            .collect()
    }

    pub fn list_create(&self, name: &str) -> Result<i64, String> {
        self.list_create_in(name, "mine")
    }

    fn list_create_in(&self, name: &str, group: &str) -> Result<i64, String> {
        let pos: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM lists", [], |r| r.get(0))
            .map_err(e)?;
        self.conn.execute("INSERT INTO lists(name, position, grp) VALUES (?1, ?2, ?3)", params![name, pos, group]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_rename(&self, id: i64, name: &str) -> Result<(), String> {
        self.conn.execute("UPDATE lists SET name = ?1 WHERE id = ?2", params![name, id]).map_err(e)?;
        Ok(())
    }

    pub fn list_delete(&self, id: i64) -> Result<(), String> {
        self.conn.execute("DELETE FROM lists WHERE id = ?1", [id]).map_err(e)?;
        Ok(())
    }

    pub fn list_add(&self, id: i64, symbol: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO list_items(list_id, symbol, position)
                 SELECT ?1, ?2, COALESCE(MAX(position), -1) + 1 FROM list_items WHERE list_id = ?1",
                params![id, symbol],
            )
            .map_err(e)?;
        Ok(())
    }

    pub fn list_remove(&self, id: i64, symbol: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM list_items WHERE list_id = ?1 AND symbol = ?2", params![id, symbol])
            .map_err(e)?;
        Ok(())
    }

    pub fn list_reorder(&mut self, id: i64, symbols: &[String]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(e)?;
        for (i, s) in symbols.iter().enumerate() {
            tx.execute(
                "UPDATE list_items SET position = ?1 WHERE list_id = ?2 AND symbol = ?3",
                params![i as i64, id, s],
            )
            .map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    pub fn lists_reorder(&mut self, ids: &[i64]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(e)?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE lists SET position = ?1 WHERE id = ?2", params![i as i64, id]).map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    // ---------- candles ----------

    pub fn save_candles(&mut self, symbol: &str, interval: &str, candles: &[Candle]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(e)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO candles(symbol, interval, t, o, h, l, c, v)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(e)?;
            for c in candles {
                stmt.execute(params![symbol, interval, c.t, c.o, c.h, c.l, c.c, c.v]).map_err(e)?;
            }
        }
        tx.commit().map_err(e)
    }

    pub fn candles(&self, symbol: &str, interval: &str, from: i64, to: i64) -> Result<Vec<Candle>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT t, o, h, l, c, v FROM candles
                 WHERE symbol = ?1 AND interval = ?2 AND t >= ?3 AND t <= ?4 ORDER BY t",
            )
            .map_err(e)?;
        let rows = stmt
            .query_map(params![symbol, interval, from, to], |r| {
                Ok(Candle { t: r.get(0)?, o: r.get(1)?, h: r.get(2)?, l: r.get(3)?, c: r.get(4)?, v: r.get(5)? })
            })
            .map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    pub fn last_candle_time(&self, symbol: &str, interval: &str) -> Result<Option<i64>, String> {
        self.conn
            .query_row(
                "SELECT MAX(t) FROM candles WHERE symbol = ?1 AND interval = ?2",
                params![symbol, interval],
                |r| r.get(0),
            )
            .map_err(e)
    }

    // ---------- snapshots (latest quote, meta, key figures, fx) ----------

    pub fn put_snapshot<T: Serialize>(&self, kind: &str, key: &str, value: &T, now: i64) -> Result<(), String> {
        let json = serde_json::to_string(value).map_err(|x| x.to_string())?;
        self.conn
            .execute(
                "INSERT OR REPLACE INTO snapshots(kind, key, json, fetched_at) VALUES (?1, ?2, ?3, ?4)",
                params![kind, key, json, now],
            )
            .map_err(e)?;
        Ok(())
    }

    pub fn get_snapshot<T: serde::de::DeserializeOwned>(&self, kind: &str, key: &str) -> Result<Option<(T, i64)>, String> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT json, fetched_at FROM snapshots WHERE kind = ?1 AND key = ?2",
                params![kind, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(e)?;
        Ok(row.and_then(|(json, at)| serde_json::from_str(&json).ok().map(|v| (v, at))))
    }

    // ---------- news ----------

    pub fn save_news(&mut self, symbol: &str, items: &[NewsItem]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(e)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO news(symbol, url, kind, title, source, label, domain, published)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(e)?;
            for n in items {
                stmt.execute(params![symbol, n.url, n.kind, n.title, n.source, n.label, n.domain, n.published])
                    .map_err(e)?;
            }
        }
        tx.commit().map_err(e)
    }

    pub fn news(&self, symbol: &str, from: i64, to: i64) -> Result<Vec<NewsItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT kind, title, url, source, label, domain, published FROM news
                 WHERE symbol = ?1 AND published >= ?2 AND published <= ?3
                 ORDER BY published DESC LIMIT 300",
            )
            .map_err(e)?;
        let rows = stmt
            .query_map(params![symbol, from, to], |r| {
                Ok(NewsItem {
                    kind: r.get(0)?,
                    title: r.get(1)?,
                    url: r.get(2)?,
                    source: r.get(3)?,
                    label: r.get(4)?,
                    domain: r.get(5)?,
                    published: r.get(6)?,
                })
            })
            .map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    // ---------- settings ----------

    pub fn setting(&self, key: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .map_err(e)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute("INSERT OR REPLACE INTO settings(key, value) VALUES (?1, ?2)", params![key, value])
            .map_err(e)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_default_lists_and_edits_them() {
        let mut db = Db::memory();
        let lists = db.lists().unwrap();
        assert_eq!(lists.len(), DEFAULT_LISTS.len());
        assert_eq!(lists[0].name, "Norway");
        assert_eq!(lists[0].group, "marked");
        assert!(lists[1].symbols.len() > 100);
        let id = db.list_create("Mine favoritter").unwrap();
        db.list_add(id, "NVDA").unwrap();
        db.list_add(id, "EQNR.OL").unwrap();
        db.list_add(id, "NVDA").unwrap();
        db.list_reorder(id, &["EQNR.OL".into(), "NVDA".into()]).unwrap();
        let mine = db.lists().unwrap().into_iter().find(|l| l.id == id).unwrap();
        assert_eq!(mine.symbols, ["EQNR.OL", "NVDA"]);
        db.list_remove(id, "NVDA").unwrap();
        db.list_delete(id).unwrap();
        assert_eq!(db.lists().unwrap().len(), DEFAULT_LISTS.len());
    }

    #[test]
    fn upgrade_keeps_user_changes() {
        let db = Db::memory();
        // Pretend an old install: small Norge list, no Krypto, user removed nothing yet.
        let lists = db.lists().unwrap();
        let norge = lists[0].id;
        let id_of = |n: &str| lists.iter().find(|l| l.name == n).unwrap().id;
        // Version 2 user: deleted "USA" themselves, has no "Shipping" yet.
        db.list_delete(id_of("USA")).unwrap();
        db.list_delete(id_of("Shipping")).unwrap();
        db.list_remove(norge, "DNB.OL").unwrap();
        db.list_create("Mine").unwrap();
        db.upgrade_lists(2).unwrap();
        let lists = db.lists().unwrap();
        assert!(!lists.iter().any(|l| l.name == "USA"), "a list the user deleted stays deleted");
        assert!(lists.iter().any(|l| l.name == "Shipping"), "new list is created");
        assert_eq!(lists.iter().find(|l| l.name == "Mine").unwrap().group, "mine");
        assert_eq!(lists.iter().find(|l| l.id == norge).unwrap().symbols[0], "EQNR.OL");
        assert_eq!(db.setting("seed.version").unwrap().as_deref(), Some("3"));
    }

    #[test]
    fn candles_round_trip_and_upsert() {
        let mut db = Db::memory();
        let c = |t, c| Candle { t, o: c, h: c, l: c, c, v: 1.0 };
        db.save_candles("NVDA", "1d", &[c(1, 1.0), c(2, 2.0)]).unwrap();
        db.save_candles("NVDA", "1d", &[c(2, 2.5), c(3, 3.0)]).unwrap();
        let got = db.candles("NVDA", "1d", 0, 10).unwrap();
        assert_eq!(got.iter().map(|x| x.c).collect::<Vec<_>>(), [1.0, 2.5, 3.0]);
        assert_eq!(db.last_candle_time("NVDA", "1d").unwrap(), Some(3));
        assert_eq!(db.last_candle_time("AAPL", "1d").unwrap(), None);
    }

    #[test]
    fn settings_and_snapshots() {
        let db = Db::memory();
        db.set_setting("chart.style", "{\"a\":1}").unwrap();
        assert_eq!(db.setting("chart.style").unwrap().as_deref(), Some("{\"a\":1}"));
        db.put_snapshot("fx", "USD", &10.5f64, 42).unwrap();
        assert_eq!(db.get_snapshot::<f64>("fx", "USD").unwrap(), Some((10.5, 42)));
    }
}
