//! The practice game: a portfolio of play money with a signed, hash-chained trade log.
//!
//! Every trade is signed with this install's own key and points to the hash of the trade
//! before it. Nobody can then change or remove a trade without it showing, which is what
//! lets friends' apps share logs with each other later on.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS identity(
  id INTEGER PRIMARY KEY CHECK(id = 1),
  secret BLOB NOT NULL,
  nickname TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS portfolios(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  start_cash REAL NOT NULL,
  created_at INTEGER NOT NULL,
  active INTEGER NOT NULL DEFAULT 1,
  currency TEXT NOT NULL DEFAULT 'NOK'
);
CREATE TABLE IF NOT EXISTS trades(
  portfolio_id INTEGER NOT NULL REFERENCES portfolios(id),
  seq INTEGER NOT NULL,
  ts INTEGER NOT NULL,
  symbol TEXT NOT NULL,
  name TEXT NOT NULL,
  side TEXT NOT NULL,
  qty REAL NOT NULL,
  price REAL NOT NULL,
  currency TEXT NOT NULL,
  fx REAL NOT NULL,
  fee REAL NOT NULL,
  prev TEXT NOT NULL,
  hash TEXT NOT NULL,
  sig TEXT NOT NULL,
  PRIMARY KEY(portfolio_id, seq)
);
CREATE TABLE IF NOT EXISTS game_values(
  portfolio_id INTEGER NOT NULL,
  day TEXT NOT NULL,
  value REAL NOT NULL,
  PRIMARY KEY(portfolio_id, day)
);
"#;

/// The currencies play money can be in, with the smallest and largest start amount.
pub const MONEY: &[(&str, f64, f64)] = &[("USD", 1_000.0, 100_000.0), ("EUR", 1_000.0, 100_000.0), ("NOK", 10_000.0, 1_000_000.0)];
/// What a new practice portfolio gets unless the player picks something else.
pub const DEFAULT_CURRENCY: &str = "USD";
pub const DEFAULT_CASH: f64 = 10_000.0;
/// Leagues and portfolios from before 0.5 all started with NOK 100 000.
pub const OLD_CURRENCY: &str = "NOK";
pub const OLD_CASH: f64 = 100_000.0;

/// Checks a chosen currency and start amount. The amount is rounded to whole units.
pub fn start_money(currency: &str, cash: f64) -> Result<(String, f64), String> {
    let (cur, min, max) = MONEY.iter().find(|(c, _, _)| *c == currency).ok_or("Choose USD, EUR or NOK")?;
    let cash = cash.round();
    if !cash.is_finite() || cash < *min || cash > *max {
        return Err(format!("The start amount must be between {min:.0} and {max:.0} {cur}"));
    }
    Ok((cur.to_string(), cash))
}

/// Brokerage fee, similar to online brokers: 0.05 % of the amount, at least 29 kr or 3 dollars/euros.
pub const FEE_RATE: f64 = 0.0005;

pub fn fee_min(currency: &str) -> f64 {
    if currency == "NOK" { 29.0 } else { 3.0 }
}

pub fn fee_for(amount: f64, currency: &str) -> f64 {
    (amount * FEE_RATE).max(fee_min(currency))
}

fn e(err: rusqlite::Error) -> String {
    format!("Lagringsfeil: {err}")
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

// ---------------------------------------------------------------- identity

pub struct Identity {
    key: SigningKey,
    pub nickname: String,
}

impl Identity {
    /// The public ID other players see. It cannot be faked without the secret key.
    pub fn player_id(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    /// Signs a digest with this install's key, as hex.
    pub fn sign_hex(&self, digest: &[u8]) -> String {
        hex(&self.key.sign(digest).to_bytes())
    }
}

/// Checks a hex signature over a digest against a hex public key.
pub fn verify_hex(player: &str, digest: &[u8], sig: &str) -> bool {
    let Some(key) = unhex(player).and_then(|b| <[u8; 32]>::try_from(b).ok()).and_then(|b| VerifyingKey::from_bytes(&b).ok()) else {
        return false;
    };
    let Some(sig) = unhex(sig).and_then(|b| <[u8; 64]>::try_from(b).ok()) else { return false };
    key.verify(digest, &Signature::from_bytes(&sig)).is_ok()
}

const ADJ: &[&str] = &[
    "Calm", "Brave", "Sly", "Quick", "Wise", "Stubborn", "Happy", "Wild", "Quiet", "Fit", "Patient", "Sharp",
];
const ANIMALS: &[&str] = &[
    "Bull", "Bear", "Owl", "Fox", "Eagle", "Moose", "Hare", "Wolf", "Lynx", "Seal", "Salmon", "Falcon",
];

pub(crate) fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|x| format!("Could not get random numbers: {x}"))?;
    Ok(b)
}

fn random_nickname() -> Result<String, String> {
    let r = random_bytes::<3>()?;
    Ok(format!(
        "{} {} {}",
        ADJ[r[0] as usize % ADJ.len()],
        ANIMALS[r[1] as usize % ANIMALS.len()],
        10 + (r[2] as usize % 90)
    ))
}

pub fn identity(conn: &Connection, now: i64) -> Result<Identity, String> {
    let row: Option<(Vec<u8>, String)> = conn
        .query_row("SELECT secret, nickname FROM identity WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(e)?;
    if let Some((secret, nickname)) = row {
        let bytes: [u8; 32] = secret.try_into().map_err(|_| "The player profile is damaged".to_string())?;
        return Ok(Identity { key: SigningKey::from_bytes(&bytes), nickname });
    }
    let secret = random_bytes::<32>()?;
    let nickname = random_nickname()?;
    conn.execute(
        "INSERT INTO identity(id, secret, nickname, created_at) VALUES (1, ?1, ?2, ?3)",
        params![secret.to_vec(), nickname, now],
    )
    .map_err(e)?;
    Ok(Identity { key: SigningKey::from_bytes(&secret), nickname })
}

pub fn set_nickname(conn: &Connection, name: &str) -> Result<(), String> {
    conn.execute("UPDATE identity SET nickname = ?1 WHERE id = 1", [name]).map_err(e)?;
    Ok(())
}

// ---------------------------------------------------------------- portfolios and trades

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Portfolio {
    pub id: i64,
    pub name: String,
    pub start_cash: f64,
    pub created_at: i64,
    /// What the play money is counted in: USD, EUR or NOK.
    pub currency: String,
    /// Cash the loan has added (borrowed minus paid back). Filled in by the caller.
    #[serde(skip)]
    pub loan_cash: f64,
}

impl Portfolio {
    /// The cash the trades start from: the start money plus what the loan has added.
    pub fn cash_base(&self) -> f64 {
        self.start_cash + self.loan_cash
    }
}

pub fn active_portfolio(conn: &Connection, now: i64) -> Result<Portfolio, String> {
    let row = conn
        .query_row(
            "SELECT id, name, start_cash, created_at, currency FROM portfolios WHERE active = 1 ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok(Portfolio { id: r.get(0)?, name: r.get(1)?, start_cash: r.get(2)?, created_at: r.get(3)?, currency: r.get(4)?, loan_cash: 0.0 }),
        )
        .optional()
        .map_err(e)?;
    match row {
        Some(p) => Ok(p),
        None => new_portfolio(conn, now, DEFAULT_CURRENCY, DEFAULT_CASH),
    }
}

/// Starts over with fresh play money. Old portfolios are kept, just not active; one that was
/// never used (no trades, no orders) is simply replaced, so choosing the start money is free.
pub fn new_portfolio(conn: &Connection, now: i64, currency: &str, cash: f64) -> Result<Portfolio, String> {
    let (currency, cash) = start_money(currency, cash)?;
    // Orders and loans live in their own tables, which the unit tests here do not create.
    let has = |t: &str| conn.query_row("SELECT 1 FROM sqlite_master WHERE name = ?1", [t], |_| Ok(())).optional().map(|x| x.is_some()).map_err(e);
    let mut unused = String::new();
    for t in ["game_orders", "game_loans"] {
        if has(t)? {
            unused.push_str(&format!(" AND NOT EXISTS (SELECT 1 FROM {t} WHERE portfolio_id = portfolios.id)"));
        }
    }
    conn.execute(&format!("DELETE FROM portfolios WHERE active = 1 AND NOT EXISTS (SELECT 1 FROM trades WHERE portfolio_id = portfolios.id){unused}"), [])
        .map_err(e)?;
    conn.execute("DELETE FROM game_values WHERE portfolio_id NOT IN (SELECT id FROM portfolios)", []).map_err(e)?;
    conn.execute("UPDATE portfolios SET active = 0", []).map_err(e)?;
    conn.execute(
        "INSERT INTO portfolios(name, start_cash, created_at, active, currency) VALUES ('Practice portfolio', ?1, ?2, 1, ?3)",
        params![cash, now, currency],
    )
    .map_err(e)?;
    Ok(Portfolio { id: conn.last_insert_rowid(), name: "Practice portfolio".into(), start_cash: cash, created_at: now, currency, loan_cash: 0.0 })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Trade {
    pub seq: i64,
    pub ts: i64,
    pub symbol: String,
    pub name: String,
    /// "buy" or "sell".
    pub side: String,
    pub qty: f64,
    /// Price per share in the stock's own currency.
    pub price: f64,
    pub currency: String,
    /// Kroner per unit of the stock's currency at the time of the trade.
    pub fx: f64,
    pub fee: f64,
    pub prev: String,
    pub hash: String,
    pub sig: String,
}

/// What gets hashed and signed. Changing any field changes the hash.
fn payload(player: &str, p: &Portfolio, t: &Trade) -> String {
    format!(
        "kursvakt-trade/1|{player}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        p.created_at, t.seq, t.ts, t.symbol, t.side, t.qty, t.price, t.currency, t.fx, t.fee, t.prev
    )
}

pub fn trades(conn: &Connection, portfolio: i64) -> Result<Vec<Trade>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT seq, ts, symbol, name, side, qty, price, currency, fx, fee, prev, hash, sig
             FROM trades WHERE portfolio_id = ?1 ORDER BY seq",
        )
        .map_err(e)?;
    let rows = stmt
        .query_map([portfolio], |r| {
            Ok(Trade {
                seq: r.get(0)?,
                ts: r.get(1)?,
                symbol: r.get(2)?,
                name: r.get(3)?,
                side: r.get(4)?,
                qty: r.get(5)?,
                price: r.get(6)?,
                currency: r.get(7)?,
                fx: r.get(8)?,
                fee: r.get(9)?,
                prev: r.get(10)?,
                hash: r.get(11)?,
                sig: r.get(12)?,
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

/// The new trade, before it is signed and stored.
pub struct Order {
    pub symbol: String,
    pub name: String,
    pub side: String,
    pub qty: f64,
    pub price: f64,
    pub currency: String,
    pub fx: f64,
}

/// Checks the order against cash and holdings, then signs and stores it.
pub fn place(conn: &mut Connection, id: &Identity, p: &Portfolio, order: Order, now: i64) -> Result<Trade, String> {
    let tx = conn.transaction().map_err(e)?;
    let existing = trades(&tx, p.id)?;
    let book = Book::from_trades(p.cash_base(), &existing);
    let amount = order.qty * order.price * order.fx;
    let fee = fee_for(amount, &p.currency);
    match order.side.as_str() {
        "buy" => {
            if amount + fee > book.cash + 1e-6 {
                return Err(format!(
                    "You do not have enough money. The purchase costs {} {:.0} including brokerage, and you have {} {:.0}.",
                    p.currency,
                    amount + fee,
                    p.currency,
                    book.cash
                ));
            }
        }
        "sell" => {
            let have = book.holdings.iter().find(|h| h.symbol == order.symbol).map(|h| h.qty).unwrap_or(0.0);
            if order.qty > have + 1e-9 {
                return Err(format!("You only own {} of this. Short selling is not part of the game yet.", trim_qty(have)));
            }
        }
        _ => return Err("Unknown order type".into()),
    }
    let (seq, prev) = existing.last().map(|t| (t.seq + 1, t.hash.clone())).unwrap_or((1, "start".into()));
    let mut t = Trade {
        seq,
        ts: now,
        symbol: order.symbol,
        name: order.name,
        side: order.side,
        qty: order.qty,
        price: order.price,
        currency: order.currency,
        fx: order.fx,
        fee,
        prev,
        hash: String::new(),
        sig: String::new(),
    };
    let digest = Sha256::digest(payload(&id.player_id(), p, &t).as_bytes());
    t.hash = hex(&digest);
    t.sig = hex(&id.key.sign(&digest).to_bytes());
    tx.execute(
        "INSERT INTO trades(portfolio_id, seq, ts, symbol, name, side, qty, price, currency, fx, fee, prev, hash, sig)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![p.id, t.seq, t.ts, t.symbol, t.name, t.side, t.qty, t.price, t.currency, t.fx, t.fee, t.prev, t.hash, t.sig],
    )
    .map_err(e)?;
    tx.commit().map_err(e)?;
    Ok(t)
}

/// True when every trade is signed by `player`, hashes correctly and points to the one before it.
pub fn verify_chain(player: &str, p: &Portfolio, trades: &[Trade]) -> bool {
    let Some(key) = unhex(player).and_then(|b| <[u8; 32]>::try_from(b).ok()).and_then(|b| VerifyingKey::from_bytes(&b).ok()) else {
        return false;
    };
    let mut prev = "start".to_string();
    for (i, t) in trades.iter().enumerate() {
        if t.seq != i as i64 + 1 || t.prev != prev {
            return false;
        }
        let digest = Sha256::digest(payload(player, p, t).as_bytes());
        if hex(&digest) != t.hash {
            return false;
        }
        let Some(sig) = unhex(&t.sig).and_then(|b| <[u8; 64]>::try_from(b).ok()) else { return false };
        if key.verify(&digest, &Signature::from_bytes(&sig)).is_err() {
            return false;
        }
        prev = t.hash.clone();
    }
    true
}

pub fn trim_qty(q: f64) -> String {
    let s = format!("{q:.8}");
    s.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
}

// ---------------------------------------------------------------- holdings

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub symbol: String,
    pub name: String,
    pub qty: f64,
    /// What the shares still held cost in total, in kroner, fees included.
    pub cost_nok: f64,
    pub currency: String,
}

#[derive(Debug, Clone)]
pub struct Book {
    pub cash: f64,
    pub holdings: Vec<Holding>,
    /// Profit or loss on shares already sold, in kroner, after fees.
    pub realized: f64,
    pub fees: f64,
}

impl Book {
    pub fn from_trades(start_cash: f64, trades: &[Trade]) -> Self {
        let mut b = Book { cash: start_cash, holdings: Vec::new(), realized: 0.0, fees: 0.0 };
        for t in trades {
            let amount = t.qty * t.price * t.fx;
            b.fees += t.fee;
            let pos = match b.holdings.iter().position(|h| h.symbol == t.symbol) {
                Some(i) => i,
                None => {
                    b.holdings.push(Holding {
                        symbol: t.symbol.clone(),
                        name: t.name.clone(),
                        qty: 0.0,
                        cost_nok: 0.0,
                        currency: t.currency.clone(),
                    });
                    b.holdings.len() - 1
                }
            };
            let h = &mut b.holdings[pos];
            if t.side == "buy" {
                b.cash -= amount + t.fee;
                h.qty += t.qty;
                h.cost_nok += amount + t.fee;
            } else {
                let avg = if h.qty > 0.0 { h.cost_nok / h.qty } else { 0.0 };
                b.cash += amount - t.fee;
                b.realized += amount - t.fee - avg * t.qty;
                h.qty -= t.qty;
                h.cost_nok -= avg * t.qty;
                if h.qty < 1e-9 {
                    h.qty = 0.0;
                    h.cost_nok = 0.0;
                }
            }
        }
        b.holdings.retain(|h| h.qty > 0.0);
        b
    }
}

pub fn record_value(conn: &Connection, portfolio: i64, day: &str, value: f64) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO game_values(portfolio_id, day, value) VALUES (?1, ?2, ?3)",
        params![portfolio, day, value],
    )
    .map_err(e)?;
    Ok(())
}

pub fn values(conn: &Connection, portfolio: i64) -> Result<Vec<(String, f64)>, String> {
    let mut stmt = conn.prepare("SELECT day, value FROM game_values WHERE portfolio_id = ?1 ORDER BY day").map_err(e)?;
    let rows = stmt.query_map([portfolio], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Connection, Identity, Portfolio) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let id = identity(&conn, 1000).unwrap();
        let p = new_portfolio(&conn, 1000, "NOK", 100_000.0).unwrap();
        (conn, id, p)
    }

    fn order(side: &str, qty: f64, price: f64) -> Order {
        Order { symbol: "EQNR.OL".into(), name: "Equinor".into(), side: side.into(), qty, price, currency: "NOK".into(), fx: 1.0 }
    }

    #[test]
    fn identity_is_stable_and_has_a_nickname() {
        let (conn, id, _) = setup();
        let again = identity(&conn, 2000).unwrap();
        assert_eq!(id.player_id(), again.player_id());
        assert_eq!(id.player_id().len(), 64);
        assert!(id.nickname.split(' ').count() == 3);
    }

    #[test]
    fn buy_sell_and_book_keeping() {
        let (mut conn, id, p) = setup();
        place(&mut conn, &id, &p, order("buy", 100.0, 300.0), 1100).unwrap();
        place(&mut conn, &id, &p, order("sell", 40.0, 330.0), 1200).unwrap();
        let tr = trades(&conn, p.id).unwrap();
        let b = Book::from_trades(p.start_cash, &tr);
        // Buy: 30 000 + 29 fee. Sell: 13 200 - 29 fee.
        assert!((b.cash - (100_000.0 - 30_029.0 + 13_171.0)).abs() < 1e-6);
        assert_eq!(b.holdings[0].qty, 60.0);
        // 40 shares cost 40 * 300.29 = 12 011.6; sold for 13 171.
        assert!((b.realized - (13_171.0 - 12_011.6)).abs() < 1e-6);
        assert!(verify_chain(&id.player_id(), &p, &tr));
    }

    #[test]
    fn refuses_overspending_and_overselling() {
        let (mut conn, id, p) = setup();
        assert!(place(&mut conn, &id, &p, order("buy", 1000.0, 300.0), 1100).is_err());
        assert!(place(&mut conn, &id, &p, order("sell", 1.0, 300.0), 1100).is_err());
        assert!(trades(&conn, p.id).unwrap().is_empty());
    }

    #[test]
    fn tampering_breaks_the_chain() {
        let (mut conn, id, p) = setup();
        place(&mut conn, &id, &p, order("buy", 10.0, 300.0), 1100).unwrap();
        place(&mut conn, &id, &p, order("buy", 10.0, 310.0), 1200).unwrap();
        let tr = trades(&conn, p.id).unwrap();
        let mut cheaper = tr.clone();
        cheaper[0].price = 100.0;
        assert!(!verify_chain(&id.player_id(), &p, &cheaper));
        let mut backdated = tr.clone();
        backdated[1].ts = 900;
        assert!(!verify_chain(&id.player_id(), &p, &backdated));
        assert!(!verify_chain(&id.player_id(), &p, &tr[1..]));
        let other = Identity { key: SigningKey::from_bytes(&[7u8; 32]), nickname: String::new() };
        assert!(!verify_chain(&other.player_id(), &p, &tr));
    }

    #[test]
    fn borrowed_cash_can_be_spent() {
        let (mut conn, id, mut p) = setup();
        assert!(place(&mut conn, &id, &p, order("buy", 400.0, 300.0), 1100).is_err());
        p.loan_cash = 50_000.0;
        place(&mut conn, &id, &p, order("buy", 400.0, 300.0), 1100).unwrap();
        let b = Book::from_trades(p.cash_base(), &trades(&conn, p.id).unwrap());
        assert!((b.cash - (150_000.0 - 120_000.0 - 60.0)).abs() < 1e-6);
    }

    #[test]
    fn fee_has_a_minimum() {
        assert_eq!(fee_for(1000.0, "NOK"), 29.0);
        assert_eq!(fee_for(1000.0, "USD"), 3.0);
        assert!((fee_for(200_000.0, "NOK") - 100.0).abs() < 1e-9);
    }

    #[test]
    fn start_money_is_checked_and_an_unused_portfolio_is_replaced() {
        assert_eq!(start_money("USD", 10_000.4).unwrap(), ("USD".to_string(), 10_000.0));
        assert!(start_money("USD", 100_001.0).is_err());
        assert!(start_money("NOK", 5_000.0).is_err());
        assert!(start_money("NOK", 1_000_000.0).is_ok());
        assert!(start_money("SEK", 10_000.0).is_err());
        assert!(start_money("EUR", f64::NAN).is_err());
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let first = active_portfolio(&conn, 1000).unwrap();
        assert_eq!((first.currency.as_str(), first.start_cash), (DEFAULT_CURRENCY, DEFAULT_CASH));
        let chosen = new_portfolio(&conn, 1001, "EUR", 50_000.0).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM portfolios", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(active_portfolio(&conn, 1002).unwrap().currency, "EUR");
        assert_eq!(chosen.start_cash, 50_000.0);
    }
}
