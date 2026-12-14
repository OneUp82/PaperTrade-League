//! Friend leagues: everyone gets 100 000 play kroner, and the apps share signed trade logs
//! directly with each other. There is no server that keeps the score.
//!
//! - A league is a header signed by the player who made it. Its id is also the gossip topic.
//! - Each player announces themselves with a signed member record (nickname, network address).
//! - Each player's orders and trades form a hash chain signed with their own key, so nobody can
//!   change, remove or invent another player's trades. Every app checks everything it receives.
//! - An order only counts when another member's app has signed that it saw it arrive, and the
//!   price comes from the exchange's own data afterwards. See `orders.rs`.
//! - Anyone in a league can make an invite code, so friends can bring in their own friends.

use crate::game::{self, fee_for, hex, unhex, verify_hex, Identity, Trade};
use crate::orders::{self, OrderView};
use crate::validate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS leagues(
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  start_ts INTEGER NOT NULL,
  end_ts INTEGER NOT NULL,
  creator TEXT NOT NULL,
  sig TEXT NOT NULL,
  joined_at INTEGER NOT NULL,
  cash REAL NOT NULL DEFAULT 100000,
  currency TEXT NOT NULL DEFAULT 'NOK'
);
CREATE TABLE IF NOT EXISTS league_members(
  league_id TEXT NOT NULL,
  player TEXT NOT NULL,
  nickname TEXT NOT NULL,
  node TEXT NOT NULL,
  joined_ts INTEGER NOT NULL,
  ann_ts INTEGER NOT NULL,
  sig TEXT NOT NULL,
  last_seen INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(league_id, player)
);
DROP TABLE IF EXISTS league_trades;
CREATE TABLE IF NOT EXISTS league_events(
  league_id TEXT NOT NULL,
  player TEXT NOT NULL,
  seq INTEGER NOT NULL,
  kind TEXT NOT NULL,
  ts INTEGER NOT NULL,
  symbol TEXT NOT NULL,
  name TEXT NOT NULL,
  side TEXT NOT NULL,
  qty REAL NOT NULL,
  otype TEXT NOT NULL,
  limit_price REAL NOT NULL,
  valid_to INTEGER NOT NULL,
  of_seq INTEGER NOT NULL,
  price REAL NOT NULL,
  currency TEXT NOT NULL,
  fx REAL NOT NULL,
  fee REAL NOT NULL,
  witness TEXT NOT NULL,
  w_at INTEGER NOT NULL,
  w_sig TEXT NOT NULL,
  tsa TEXT NOT NULL DEFAULT '',
  prev TEXT NOT NULL,
  hash TEXT NOT NULL,
  sig TEXT NOT NULL,
  received_at INTEGER NOT NULL,
  check_state TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(league_id, player, seq)
);
CREATE TABLE IF NOT EXISTS league_expect(
  league_id TEXT NOT NULL,
  player TEXT NOT NULL,
  seq INTEGER NOT NULL,
  state TEXT NOT NULL,
  at INTEGER NOT NULL,
  price REAL NOT NULL,
  fx REAL NOT NULL,
  PRIMARY KEY(league_id, player, seq)
);
CREATE TABLE IF NOT EXISTS league_values(
  league_id TEXT NOT NULL,
  day TEXT NOT NULL,
  value REAL NOT NULL,
  PRIMARY KEY(league_id, day)
);
CREATE TABLE IF NOT EXISTS net_identity(
  id INTEGER PRIMARY KEY CHECK(id = 1),
  secret BLOB NOT NULL
);
"#;

pub const MAX_MEMBERS: usize = 60;
pub const MAX_EVENTS: i64 = 10_000;
/// A player counts as online when their app said hello within this many seconds.
pub const ONLINE_SECS: i64 = 150;
/// Clocks differ a little between computers.
const CLOCK_SLACK: i64 = 600;

fn e(err: rusqlite::Error) -> String {
    format!("Lagringsfeil: {err}")
}

fn digest(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}

fn is_hex(s: &str, bytes: usize) -> bool {
    s.len() == bytes * 2 && s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

// ---------------------------------------------------------------- network key

/// The secret behind this install's network address. Separate from the player key, so the
/// address others connect to says nothing about who signs the trades.
pub fn net_secret(conn: &Connection) -> Result<[u8; 32], String> {
    let row: Option<Vec<u8>> =
        conn.query_row("SELECT secret FROM net_identity WHERE id = 1", [], |r| r.get(0)).optional().map_err(e)?;
    if let Some(b) = row {
        return b.try_into().map_err(|_| "The network key is damaged".to_string());
    }
    let secret = game::random_bytes::<32>()?;
    conn.execute("INSERT INTO net_identity(id, secret) VALUES (1, ?1)", [secret.to_vec()]).map_err(e)?;
    Ok(secret)
}

// ---------------------------------------------------------------- league header

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub id: String,
    pub name: String,
    pub start: i64,
    /// 0 = no end date.
    pub end: i64,
    pub creator: String,
    pub sig: String,
    /// The play money everyone starts with, chosen by the one who made the league.
    #[serde(default = "old_cash")]
    pub cash: f64,
    #[serde(default = "old_currency")]
    pub currency: String,
}

fn old_cash() -> f64 {
    game::OLD_CASH
}

fn old_currency() -> String {
    game::OLD_CURRENCY.into()
}

impl Header {
    /// Leagues with the old start money keep the old signed text, so they still check out.
    fn payload(&self) -> String {
        if self.cash == game::OLD_CASH && self.currency == game::OLD_CURRENCY {
            format!("kursvakt-league/1|{}|{}|{}|{}|{}", self.id, self.name, self.start, self.end, self.creator)
        } else {
            format!("kursvakt-league/2|{}|{}|{}|{}|{}|{:.0}|{}", self.id, self.name, self.start, self.end, self.creator, self.cash, self.currency)
        }
    }

    pub fn verify(&self) -> bool {
        game::start_money(&self.currency, self.cash).ok() == Some((self.currency.clone(), self.cash))
            && is_hex(&self.id, 32)
            && is_hex(&self.creator, 32)
            && validate::list_name(&self.name).as_deref() == Ok(self.name.as_str())
            && self.start > 1_600_000_000
            && (self.end == 0 || self.end > self.start)
            && verify_hex(&self.creator, &digest(&self.payload()), &self.sig)
    }

    pub fn ended(&self, now: i64) -> bool {
        self.end > 0 && now > self.end
    }

    pub fn topic(&self) -> [u8; 32] {
        unhex(&self.id).and_then(|b| b.try_into().ok()).unwrap_or([0; 32])
    }
}

#[allow(clippy::too_many_arguments)]
pub fn create(conn: &Connection, me: &Identity, node: &str, name: &str, days: i64, currency: &str, cash: f64, now: i64) -> Result<Header, String> {
    let name = validate::list_name(name)?;
    let (currency, cash) = game::start_money(currency, cash)?;
    if !(0..=366).contains(&days) {
        return Err("A league can last at most one year".into());
    }
    let mut h = Header {
        id: hex(&game::random_bytes::<32>()?),
        name,
        start: now,
        end: if days > 0 { now + days * 86_400 } else { 0 },
        creator: me.player_id(),
        sig: String::new(),
        cash,
        currency,
    };
    h.sig = me.sign_hex(&digest(&h.payload()));
    store_header(conn, &h, now)?;
    announce(conn, me, &h, node, now)?;
    Ok(h)
}

fn store_header(conn: &Connection, h: &Header, now: i64) -> Result<(), String> {
    conn.execute(
        "INSERT OR IGNORE INTO leagues(id, name, start_ts, end_ts, creator, sig, joined_at, cash, currency) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![h.id, h.name, h.start, h.end, h.creator, h.sig, now, h.cash, h.currency],
    )
    .map_err(e)?;
    Ok(())
}

pub fn join(conn: &Connection, me: &Identity, node: &str, h: &Header, now: i64) -> Result<(), String> {
    if !h.verify() {
        return Err("The invite is invalid or has been changed".into());
    }
    if h.ended(now) {
        return Err("This league has already ended".into());
    }
    if header(conn, &h.id)?.is_some() {
        return Err("You are already in this league".into());
    }
    if members(conn, &h.id)?.len() >= MAX_MEMBERS {
        return Err("The league is full".into());
    }
    store_header(conn, h, now)?;
    announce(conn, me, h, node, now)
}

pub fn leave(conn: &Connection, id: &str) -> Result<(), String> {
    for t in ["league_events", "league_expect", "league_members", "league_values", "leagues"] {
        let col = if t == "leagues" { "id" } else { "league_id" };
        conn.execute(&format!("DELETE FROM {t} WHERE {col} = ?1"), [id]).map_err(e)?;
    }
    Ok(())
}

fn header_row(r: &rusqlite::Row) -> rusqlite::Result<Header> {
    Ok(Header { id: r.get(0)?, name: r.get(1)?, start: r.get(2)?, end: r.get(3)?, creator: r.get(4)?, sig: r.get(5)?, cash: r.get(6)?, currency: r.get(7)? })
}

pub fn header(conn: &Connection, id: &str) -> Result<Option<Header>, String> {
    conn.query_row("SELECT id, name, start_ts, end_ts, creator, sig, cash, currency FROM leagues WHERE id = ?1", [id], header_row)
        .optional()
        .map_err(e)
}

pub fn headers(conn: &Connection) -> Result<Vec<Header>, String> {
    let mut stmt = conn.prepare("SELECT id, name, start_ts, end_ts, creator, sig, cash, currency FROM leagues ORDER BY joined_at").map_err(e)?;
    let rows = stmt.query_map([], header_row).map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

// ---------------------------------------------------------------- members

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub player: String,
    pub nickname: String,
    pub node: String,
    pub joined: i64,
    pub at: i64,
    pub sig: String,
    #[serde(skip)]
    pub last_seen: i64,
}

fn member_payload(league: &str, m: &Member) -> String {
    format!("kursvakt-member/1|{league}|{}|{}|{}|{}|{}", m.player, m.nickname, m.node, m.joined, m.at)
}

/// Signs and stores our own member record, keeping the first join time.
pub fn announce(conn: &Connection, me: &Identity, h: &Header, node: &str, now: i64) -> Result<(), String> {
    let joined = member(conn, &h.id, &me.player_id())?.map(|m| m.joined).unwrap_or(now);
    let mut m = Member { player: me.player_id(), nickname: me.nickname.clone(), node: node.to_string(), joined, at: now, sig: String::new(), last_seen: now };
    m.sig = me.sign_hex(&digest(&member_payload(&h.id, &m)));
    conn.execute(
        "INSERT INTO league_members(league_id, player, nickname, node, joined_ts, ann_ts, sig, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(league_id, player) DO UPDATE SET nickname = ?3, node = ?4, ann_ts = ?6, sig = ?7, last_seen = ?8",
        params![h.id, m.player, m.nickname, m.node, m.joined, m.at, m.sig, now],
    )
    .map_err(e)?;
    Ok(())
}

fn member_row(r: &rusqlite::Row) -> rusqlite::Result<Member> {
    Ok(Member { player: r.get(0)?, nickname: r.get(1)?, node: r.get(2)?, joined: r.get(3)?, at: r.get(4)?, sig: r.get(5)?, last_seen: r.get(6)? })
}

const MEMBER_COLS: &str = "player, nickname, node, joined_ts, ann_ts, sig, last_seen";

pub fn member(conn: &Connection, league: &str, player: &str) -> Result<Option<Member>, String> {
    conn.query_row(&format!("SELECT {MEMBER_COLS} FROM league_members WHERE league_id = ?1 AND player = ?2"), [league, player], member_row)
        .optional()
        .map_err(e)
}

pub fn members(conn: &Connection, league: &str) -> Result<Vec<Member>, String> {
    let mut stmt = conn.prepare(&format!("SELECT {MEMBER_COLS} FROM league_members WHERE league_id = ?1 ORDER BY joined_ts")).map_err(e)?;
    let rows = stmt.query_map([league], member_row).map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

/// Checks and stores a member record from another app. Returns true if it was new or newer.
pub fn merge_member(conn: &Connection, h: &Header, m: &Member, now: i64) -> Result<bool, String> {
    let ok = is_hex(&m.player, 32)
        && is_hex(&m.node, 32)
        && validate::nickname(&m.nickname).as_deref() == Ok(m.nickname.as_str())
        && m.joined >= h.start - CLOCK_SLACK
        && (h.end == 0 || m.joined <= h.end)
        && m.at >= m.joined
        && m.at <= now + CLOCK_SLACK
        && verify_hex(&m.player, &digest(&member_payload(&h.id, m)), &m.sig);
    if !ok {
        return Ok(false);
    }
    match member(conn, &h.id, &m.player)? {
        Some(old) if old.at >= m.at => Ok(false),
        Some(_) => {
            // The join time stays what we saw first; only name and address can change.
            conn.execute(
                "UPDATE league_members SET nickname = ?3, node = ?4, ann_ts = ?5, sig = ?6 WHERE league_id = ?1 AND player = ?2",
                params![h.id, m.player, m.nickname, m.node, m.at, m.sig],
            )
            .map_err(e)?;
            Ok(true)
        }
        None => {
            if members(conn, &h.id)?.len() >= MAX_MEMBERS {
                return Ok(false);
            }
            conn.execute(
                "INSERT INTO league_members(league_id, player, nickname, node, joined_ts, ann_ts, sig, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
                params![h.id, m.player, m.nickname, m.node, m.joined, m.at, m.sig],
            )
            .map_err(e)?;
            Ok(true)
        }
    }
}

fn presence_payload(league: &str, player: &str, at: i64) -> String {
    format!("kursvakt-hello/1|{league}|{player}|{at}")
}

pub fn sign_presence(me: &Identity, league: &str, at: i64) -> String {
    me.sign_hex(&digest(&presence_payload(league, &me.player_id(), at)))
}

/// Marks a player as seen now if the signed hello is real and fresh.
pub fn mark_seen(conn: &Connection, league: &str, player: &str, at: i64, sig: &str, now: i64) -> Result<bool, String> {
    if (now - at).abs() > CLOCK_SLACK || !verify_hex(player, &digest(&presence_payload(league, player, at)), sig) {
        return Ok(false);
    }
    let n = conn
        .execute("UPDATE league_members SET last_seen = ?3 WHERE league_id = ?1 AND player = ?2", params![league, player, now])
        .map_err(e)?;
    Ok(n > 0)
}

// ---------------------------------------------------------------- the event log
//
// Each player's log is a hash chain of signed events:
// - "order": what the player wants. Before it is written, another member online signs a
//   receipt with their own clock. That time decides the price, so nobody can backdate an order.
// - "fill": the order was carried out. Its price comes from the exchange's one-minute data
//   (see orders.rs), so every app can check it.
// - "cancel": a limit order taken back (also with a witness receipt), or an order the cash
//   could not cover when the price came in.

/// How far apart the player's clock and the witness's clock may be.
pub const WITNESS_WINDOW: i64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Event {
    pub seq: i64,
    /// "order", "fill" or "cancel".
    pub kind: String,
    /// Order and cancel: when the player made it. Fill: the time of the price.
    pub ts: i64,
    pub symbol: String,
    pub name: String,
    pub side: String,
    pub qty: f64,
    /// Order: "market" or "limit".
    pub otype: String,
    pub limit: f64,
    pub valid_to: i64,
    /// Fill and cancel: the seq of the order.
    pub of: i64,
    /// Fill (and a cancel for lack of cash): price per share in the stock's own currency.
    pub price: f64,
    pub currency: String,
    pub fx: f64,
    pub fee: f64,
    /// The member who saw the order (or cancel) arrive, their time and their signature.
    pub witness: String,
    /// When the order counts from: the witness's time, or the public clock's.
    pub w_at: i64,
    pub w_sig: String,
    /// With nobody else online: a public timestamp (RFC 3161 token, base64) of the order instead.
    pub tsa: String,
    pub prev: String,
    pub hash: String,
    pub sig: String,
}

fn event_payload(league: &str, player: &str, v: &Event) -> String {
    format!(
        "kursvakt-levent/3|{league}|{player}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        v.seq, v.kind, v.ts, v.symbol, v.side, v.qty, v.otype, v.limit, v.valid_to, v.of, v.price, v.currency, v.fx, v.fee,
        v.witness, v.w_at, v.w_sig, v.tsa, v.prev
    )
}

impl Event {
    /// An order or a taken-back order whose time is proven, by a witness or a public clock.
    pub fn confirmed(&self) -> bool {
        self.w_at > 0
    }

    /// Made while nobody else in the league was online, with a public timestamp.
    pub fn solo(&self) -> bool {
        !self.tsa.is_empty()
    }
}

/// The fingerprint a public clock stamps for an order: the same one a witness signs.
pub fn intent_digest(league: &str, player: &str, v: &Event) -> [u8; 32] {
    let d = digest(&intent_payload(league, player, v));
    d.try_into().unwrap_or([0; 32])
}

/// Which public clock stamped an order ("Sectigo", "DigiCert").
pub fn clock_name(tsa: &str) -> &'static str {
    crate::tsa::signer(&data_encoding::BASE64.decode(tsa.as_bytes()).unwrap_or_default())
}

/// Checks a public timestamp on an event, and returns the clock's time.
fn tsa_time(league: &str, player: &str, v: &Event) -> Option<i64> {
    let token = data_encoding::BASE64.decode(v.tsa.as_bytes()).ok()?;
    crate::tsa::verify(&token, &intent_digest(league, player, v)).ok()
}

fn intent_payload(league: &str, player: &str, v: &Event) -> String {
    format!(
        "kursvakt-intent/2|{league}|{player}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        v.kind, v.ts, v.symbol, v.side, v.qty, v.otype, v.limit, v.valid_to, v.of, v.currency
    )
}

/// The fingerprint a witness signs: what the player asks for, and when they say they did.
pub fn intent_hex(league: &str, player: &str, v: &Event) -> String {
    hex(&digest(&intent_payload(league, player, v)))
}

pub fn sign_intent(me: &Identity, league: &str, v: &Event) -> String {
    me.sign_hex(&digest(&intent_payload(league, &me.player_id(), v)))
}

pub fn intent_signed(league: &str, player: &str, v: &Event, sig: &str) -> bool {
    verify_hex(player, &digest(&intent_payload(league, player, v)), sig)
}

fn receipt_payload(league: &str, intent: &str, witness: &str, at: i64) -> String {
    format!("kursvakt-receipt/2|{league}|{intent}|{witness}|{at}")
}

pub fn sign_receipt(me: &Identity, league: &str, intent: &str, at: i64) -> String {
    me.sign_hex(&digest(&receipt_payload(league, intent, &me.player_id(), at)))
}

pub fn receipt_ok(league: &str, intent: &str, witness: &str, at: i64, sig: &str) -> bool {
    verify_hex(witness, &digest(&receipt_payload(league, intent, witness, at)), sig)
}

#[derive(Debug, Clone)]
pub struct Stored {
    pub ev: Event,
    pub received_at: i64,
    pub check: String,
}

const EVENT_COLS: &str =
    "seq, kind, ts, symbol, name, side, qty, otype, limit_price, valid_to, of_seq, price, currency, fx, fee, witness, w_at, w_sig, prev, hash, sig, received_at, check_state, tsa";

pub fn events(conn: &Connection, league: &str, player: &str) -> Result<Vec<Stored>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {EVENT_COLS} FROM league_events WHERE league_id = ?1 AND player = ?2 ORDER BY seq"))
        .map_err(e)?;
    let rows = stmt
        .query_map([league, player], |r| {
            Ok(Stored {
                ev: Event {
                    seq: r.get(0)?,
                    kind: r.get(1)?,
                    ts: r.get(2)?,
                    symbol: r.get(3)?,
                    name: r.get(4)?,
                    side: r.get(5)?,
                    qty: r.get(6)?,
                    otype: r.get(7)?,
                    limit: r.get(8)?,
                    valid_to: r.get(9)?,
                    of: r.get(10)?,
                    price: r.get(11)?,
                    currency: r.get(12)?,
                    fx: r.get(13)?,
                    fee: r.get(14)?,
                    witness: r.get(15)?,
                    w_at: r.get(16)?,
                    w_sig: r.get(17)?,
                    prev: r.get(18)?,
                    hash: r.get(19)?,
                    sig: r.get(20)?,
                    tsa: r.get(23)?,
                },
                received_at: r.get(21)?,
                check: r.get(22)?,
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

pub fn plain(stored: &[Stored]) -> Vec<Event> {
    stored.iter().map(|s| s.ev.clone()).collect()
}

/// (player, newest seq) for everyone we have events for.
pub fn heads(conn: &Connection, league: &str) -> Result<Vec<(String, i64)>, String> {
    let mut stmt = conn.prepare("SELECT player, MAX(seq) FROM league_events WHERE league_id = ?1 GROUP BY player").map_err(e)?;
    let rows = stmt.query_map([league], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

pub fn events_from(conn: &Connection, league: &str, player: &str, from_seq: i64, limit: usize) -> Result<Vec<Event>, String> {
    Ok(plain(&events(conn, league, player)?).into_iter().filter(|v| v.seq >= from_seq).take(limit).collect())
}

fn insert(conn: &Connection, league: &str, player: &str, v: &Event, received_at: i64, check: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO league_events(league_id, player, seq, kind, ts, symbol, name, side, qty, otype, limit_price, valid_to, of_seq,
           price, currency, fx, fee, witness, w_at, w_sig, prev, hash, sig, received_at, check_state, tsa)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
        params![
            league, player, v.seq, v.kind, v.ts, v.symbol, v.name, v.side, v.qty, v.otype, v.limit, v.valid_to, v.of, v.price,
            v.currency, v.fx, v.fee, v.witness, v.w_at, v.w_sig, v.prev, v.hash, v.sig, received_at, check, v.tsa
        ],
    )
    .map_err(e)?;
    Ok(())
}

fn finite_pos(x: f64) -> bool {
    x.is_finite() && x > 0.0 && x < 1e12
}

/// Basic shape of an event, before any signature work.
fn sane(v: &Event) -> bool {
    let common = v.seq > 0
        && validate::symbol(&v.symbol).as_deref() == Ok(v.symbol.as_str())
        && matches!(v.side.as_str(), "buy" | "sell")
        && v.currency.len() == 3
        && v.currency.chars().all(|c| c.is_ascii_alphabetic())
        && v.name.chars().count() <= 120
        && !v.name.chars().any(char::is_control)
        && (v.prev == "start" || is_hex(&v.prev, 32));
    if !common {
        return false;
    }
    let no_price = v.price == 0.0 && v.fx == 0.0 && v.fee == 0.0;
    // Confirmed by a witness, or by a public clock; never both, never half.
    let witnessed = (is_hex(&v.witness, 32) && v.w_sig.len() == 128 && v.tsa.is_empty())
        || (v.witness.is_empty() && v.w_sig.is_empty() && !v.tsa.is_empty() && v.tsa.len() <= crate::tsa::MAX_TOKEN * 4 / 3 + 4 && v.w_at > 0);
    let unwitnessed = v.witness.is_empty() && v.w_at == 0 && v.w_sig.is_empty() && v.tsa.is_empty();
    match v.kind.as_str() {
        "order" => {
            finite_pos(v.qty)
                && match v.otype.as_str() {
                    "market" => v.limit == 0.0,
                    "limit" => finite_pos(v.limit),
                    _ => false,
                }
                && v.valid_to > v.ts
                && v.valid_to - v.ts <= orders::MARKET_VALID
                && v.of == 0
                && no_price
                && witnessed
        }
        "fill" => {
            v.of > 0
                && finite_pos(v.qty)
                && finite_pos(v.price)
                && finite_pos(v.fx)
                && v.fee.is_finite()
                && v.fee >= 0.0
                && v.otype.is_empty()
                && v.limit == 0.0
                && v.valid_to == 0
                && unwitnessed
        }
        "cancel" => {
            v.of > 0
                && v.qty == 0.0
                && v.otype.is_empty()
                && v.limit == 0.0
                && v.valid_to == 0
                && v.fee == 0.0
                // Taken back by the player (witnessed), or not enough cash at the price (unwitnessed).
                && ((witnessed && v.price == 0.0 && v.fx == 0.0) || (unwitnessed && finite_pos(v.price) && finite_pos(v.fx)))
        }
        _ => false,
    }
}

/// The orders in a log, and whether each is still open.
fn order_state(log: &[Event]) -> HashMap<i64, (&Event, bool)> {
    let mut m: HashMap<i64, (&Event, bool)> = HashMap::new();
    for v in log {
        match v.kind.as_str() {
            "order" => {
                m.insert(v.seq, (v, true));
            }
            _ => {
                if let Some(o) = m.get_mut(&v.of) {
                    o.1 = false;
                }
            }
        }
    }
    m
}

/// Checks one new link against the chain so far. `log` is everything before it.
fn link_ok(h: &Header, joined: &[Member], player: &str, log: &[Event], v: &Event, now: i64) -> bool {
    let Some(me) = joined.iter().find(|m| m.player == player) else { return false };
    if v.ts < me.joined - CLOCK_SLACK || v.ts > now + CLOCK_SLACK || (h.end > 0 && v.ts > h.end + CLOCK_SLACK) {
        return false;
    }
    let witness_ok = |v: &Event| {
        if (v.w_at - v.ts).abs() > WITNESS_WINDOW || (h.end > 0 && v.w_at > h.end) {
            return false;
        }
        if v.solo() {
            return tsa_time(&h.id, player, v) == Some(v.w_at);
        }
        v.witness != player
            && joined.iter().any(|m| m.player == v.witness)
            && receipt_ok(&h.id, &intent_hex(&h.id, player, v), &v.witness, v.w_at, &v.w_sig)
    };
    if v.kind == "order" {
        return witness_ok(v);
    }
    let orders = order_state(log);
    let Some((o, open)) = orders.get(&v.of) else { return false };
    if !open || o.symbol != v.symbol || o.side != v.side || o.currency != v.currency {
        return false;
    }
    match v.kind.as_str() {
        "fill" => v.qty <= o.qty + 1e-9 && v.ts >= o.w_at - 1 && v.ts <= o.valid_to + 60,
        "cancel" if v.confirmed() => o.otype == "limit" && witness_ok(v),
        _ => o.side == "buy",
    }
}

/// Adds events from another app. Only the next links of the chain are taken, each one checked
/// against the player's signature and the rules above. Returns how many were added.
pub fn merge_events(conn: &Connection, h: &Header, player: &str, incoming: &[Event], now: i64) -> Result<usize, String> {
    let joined = members(conn, &h.id)?;
    if !joined.iter().any(|m| m.player == player) {
        return Ok(0);
    }
    let mut log = plain(&events(conn, &h.id, player)?);
    let mut added = 0;
    for v in incoming {
        let (seq, prev) = log.last().map(|x| (x.seq, x.hash.clone())).unwrap_or((0, "start".into()));
        if v.seq <= seq {
            continue;
        }
        if v.seq != seq + 1 || v.prev != prev || seq >= MAX_EVENTS || !sane(v) || !link_ok(h, &joined, player, &log, v, now) {
            break;
        }
        let d = digest(&event_payload(&h.id, player, v));
        if hex(&d) != v.hash || !verify_hex(player, &d, &v.sig) {
            break;
        }
        insert(conn, &h.id, player, v, now, "")?;
        log.push(v.clone());
        added += 1;
    }
    Ok(added)
}

/// Signs and stores one of our own events. Fills in seq, prev, hash and signature.
pub fn append(conn: &mut Connection, me: &Identity, h: &Header, mut v: Event, now: i64) -> Result<Event, String> {
    let player = me.player_id();
    let tx = conn.transaction().map_err(e)?;
    let log = plain(&events(&tx, &h.id, &player)?);
    if log.len() as i64 >= MAX_EVENTS {
        return Err("You have reached the limit on the number of trades in this league".into());
    }
    (v.seq, v.prev) = log.last().map(|x| (x.seq + 1, x.hash.clone())).unwrap_or((1, "start".into()));
    v.name = v.name.chars().filter(|c| !c.is_control()).take(120).collect();
    if !sane(&v) || !link_ok(h, &members(&tx, &h.id)?, &player, &log, &v, now) {
        return Err("The order could not be saved. Try again.".into());
    }
    let d = digest(&event_payload(&h.id, &player, &v));
    v.hash = hex(&d);
    v.sig = me.sign_hex(&d);
    insert(&tx, &h.id, &player, &v, now, "ok")?;
    tx.commit().map_err(e)?;
    Ok(v)
}

/// The fills in a log, as trades the portfolio maths understands.
pub fn trades(log: &[Event]) -> Vec<Trade> {
    log.iter()
        .filter(|v| v.kind == "fill")
        .map(|v| Trade {
            seq: v.seq,
            ts: v.ts,
            symbol: v.symbol.clone(),
            name: v.name.clone(),
            side: v.side.clone(),
            qty: v.qty,
            price: v.price,
            currency: v.currency.clone(),
            fx: v.fx,
            fee: v.fee,
            prev: v.prev.clone(),
            hash: v.hash.clone(),
            sig: v.sig.clone(),
        })
        .collect()
}

/// The orders in a log, for the screen.
pub fn order_views(log: &[Event], now: i64) -> Vec<OrderView> {
    let mut out: Vec<OrderView> = Vec::new();
    for v in log {
        if v.kind == "order" {
            out.push(OrderView {
                id: v.seq,
                ts: v.w_at,
                symbol: v.symbol.clone(),
                name: v.name.clone(),
                side: v.side.clone(),
                qty: v.qty,
                otype: v.otype.clone(),
                limit: v.limit,
                valid_to: v.valid_to,
                currency: v.currency.clone(),
                state: "open".into(),
                done_at: 0,
                fill_qty: 0.0,
                fill_price: 0.0,
                note: String::new(),
                clock: if v.solo() { clock_name(&v.tsa).into() } else { String::new() },
            });
        } else if let Some(o) = out.iter_mut().find(|o| o.id == v.of) {
            o.done_at = v.ts;
            if v.kind == "fill" {
                o.state = "filled".into();
                o.fill_qty = v.qty;
                o.fill_price = v.price;
                if v.qty < o.qty - 1e-9 {
                    o.note = "The price rose, so there was only money for part of the order.".into();
                }
            } else {
                o.state = "cancelled".into();
                if !v.confirmed() {
                    o.note = "You did not have enough money at the price the order got.".into();
                }
            }
        }
    }
    for o in out.iter_mut().filter(|o| o.state == "open" && now > o.valid_to + orders::EXPIRE_GRACE) {
        o.state = "expired".into();
    }
    out
}

/// Rule breaks that a normal app would never produce: spending money you don't have, selling
/// shares you don't own, the wrong fee, or making a buy smaller than the cash allowed.
pub fn audit(h: &Header, log: &[Event]) -> Vec<String> {
    let mut issues = Vec::new();
    let mut cash = h.cash;
    let cur = h.currency.as_str();
    let mut held: HashMap<String, f64> = HashMap::new();
    let orders = order_state(log);
    for v in log {
        let whole = |seq: i64| orders.get(&seq).map(|(o, _)| o.qty.fract() == 0.0).unwrap_or(true);
        match v.kind.as_str() {
            "fill" => {
                let amount = v.qty * v.price * v.fx;
                if (v.fee - fee_for(amount, cur)).abs() > 0.01 {
                    issues.push(format!("Trade {} has the wrong brokerage fee", v.seq));
                }
                let h = held.entry(v.symbol.clone()).or_insert(0.0);
                if v.side == "buy" {
                    cash -= amount + v.fee;
                    *h += v.qty;
                    if cash < -1.0 {
                        issues.push(format!("Trade {} used money the player did not have", v.seq));
                    }
                    let asked = orders.get(&v.of).map(|(o, _)| o.qty).unwrap_or(v.qty);
                    if v.qty < asked - 1e-9 && !orders::reduced_fairly(cash, v.price * v.fx, whole(v.of), cur) {
                        issues.push(format!("Trade {} was made smaller than the money allowed", v.seq));
                    }
                } else {
                    let asked = orders.get(&v.of).map(|(o, _)| o.qty).unwrap_or(v.qty);
                    if v.qty > *h + 1e-6 {
                        issues.push(format!("Trade {} sold shares the player did not own", v.seq));
                    }
                    if v.qty < asked - 1e-9 {
                        issues.push(format!("Trade {} sold fewer than the order said", v.seq));
                    }
                    *h -= v.qty;
                    cash += amount - v.fee;
                }
            }
            "cancel" if !v.confirmed() && !orders::reduced_fairly(cash, v.price * v.fx, whole(v.of), cur) => {
                issues.push(format!("Order {} was dropped although the money was enough", v.of));
            }
            _ => {}
        }
    }
    issues
}

pub fn set_check(conn: &Connection, league: &str, player: &str, seq: i64, state: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE league_events SET check_state = ?4 WHERE league_id = ?1 AND player = ?2 AND seq = ?3",
        params![league, player, seq, state],
    )
    .map_err(e)?;
    Ok(())
}

pub fn record_value(conn: &Connection, league: &str, day: &str, value: f64) -> Result<(), String> {
    conn.execute("INSERT OR REPLACE INTO league_values(league_id, day, value) VALUES (?1, ?2, ?3)", params![league, day, value])
        .map_err(e)?;
    Ok(())
}

pub fn values(conn: &Connection, league: &str) -> Result<Vec<(String, f64)>, String> {
    let mut stmt = conn.prepare("SELECT day, value FROM league_values WHERE league_id = ?1 ORDER BY day").map_err(e)?;
    let rows = stmt.query_map([league], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}


// ---------------------------------------------------------------- invite codes

const INVITE_PREFIX: &str = "ptl-league:";
/// Invites made before the app was renamed (Kursvakt) are still accepted.
const OLD_INVITE_PREFIX: &str = "kursvakt-liga:";
/// Version 2: leagues with witnessed orders (Kursvakt 0.3).
/// Version 3: orders may carry a public timestamp instead of a witness (Kursvakt 0.4).
/// Version 4: the league says what everyone starts with (PaperTrade League 0.5). Version 3
/// invites are still read: those leagues start with NOK 100 000.
const INVITE_VERSION: u8 = 4;
const OLD_INVITE_VERSION: u8 = 3;

/// An invite holds the signed league header and the network addresses of a few members,
/// so the new player has someone to connect to. It holds no names, e-mail or IP addresses.
pub fn invite(h: &Header, nodes: &[String]) -> String {
    let mut b = vec![INVITE_VERSION];
    for part in [&h.id, &h.creator, &h.sig] {
        b.extend(unhex(part).unwrap_or_default());
    }
    b.extend(h.start.to_be_bytes());
    b.extend(h.end.to_be_bytes());
    let name = h.name.as_bytes();
    b.push(name.len().min(255) as u8);
    b.extend(&name[..name.len().min(255)]);
    b.extend((h.cash.round() as u64).to_be_bytes());
    b.extend(h.currency.as_bytes().iter().copied().chain([b' '; 3]).take(3));
    let nodes: Vec<Vec<u8>> = nodes.iter().filter_map(|n| unhex(n)).filter(|n| n.len() == 32).take(4).collect();
    b.push(nodes.len() as u8);
    for n in nodes {
        b.extend(n);
    }
    format!("{INVITE_PREFIX}{}", data_encoding::BASE64URL_NOPAD.encode(&b))
}

pub fn parse_invite(code: &str) -> Result<(Header, Vec<String>), String> {
    let bad = || "The invite code is not valid. Check that you copied the whole code.".to_string();
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let body = code.strip_prefix(INVITE_PREFIX).or_else(|| code.strip_prefix(OLD_INVITE_PREFIX)).ok_or_else(bad)?;
    if body.len() > 2_000 {
        return Err(bad());
    }
    let b = data_encoding::BASE64URL_NOPAD.decode(body.as_bytes()).map_err(|_| bad())?;
    let mut pos = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let s = b.get(pos..pos + n).ok_or_else(bad)?;
        pos += n;
        Ok(s)
    };
    let version = take(1)?[0];
    match version {
        INVITE_VERSION | OLD_INVITE_VERSION => {}
        v if v < INVITE_VERSION => return Err("The invite was made by an older version of the app. Ask the person who sent it to update.".into()),
        _ => return Err("The invite was made by a newer version of the app. Update the app.".into()),
    }
    let id = hex(take(32)?);
    let creator = hex(take(32)?);
    let sig = hex(take(64)?);
    let start = i64::from_be_bytes(take(8)?.try_into().map_err(|_| bad())?);
    let end = i64::from_be_bytes(take(8)?.try_into().map_err(|_| bad())?);
    let len = take(1)?[0] as usize;
    let name = String::from_utf8(take(len)?.to_vec()).map_err(|_| bad())?;
    let (cash, currency) = if version == OLD_INVITE_VERSION {
        (game::OLD_CASH, game::OLD_CURRENCY.to_string())
    } else {
        let cash = u64::from_be_bytes(take(8)?.try_into().map_err(|_| bad())?) as f64;
        let currency = String::from_utf8(take(3)?.to_vec()).map_err(|_| bad())?;
        (cash, currency)
    };
    let count = take(1)?[0] as usize;
    let mut nodes = Vec::new();
    for _ in 0..count.min(4) {
        nodes.push(hex(take(32)?));
    }
    let h = Header { id, name, start, end, creator, sig, cash, currency };
    if !h.verify() {
        return Err("The invite is invalid or has been changed".into());
    }
    Ok((h, nodes))
}


// ---------------------------------------------------------------- expected fills of other players

/// What this app worked out an order of another player should give, from the exchange's data.
#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    /// "fill", "expired" or "waiting".
    pub state: String,
    pub at: i64,
    pub price: f64,
    pub fx: f64,
}

pub fn set_expect(conn: &Connection, league: &str, player: &str, seq: i64, x: &Expect) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO league_expect(league_id, player, seq, state, at, price, fx) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![league, player, seq, x.state, x.at, x.price, x.fx],
    )
    .map_err(e)?;
    Ok(())
}

pub fn expects(conn: &Connection, league: &str, player: &str) -> Result<HashMap<i64, Expect>, String> {
    let mut stmt = conn.prepare("SELECT seq, state, at, price, fx FROM league_expect WHERE league_id = ?1 AND player = ?2").map_err(e)?;
    let rows = stmt
        .query_map([league, player], |r| Ok((r.get::<_, i64>(0)?, Expect { state: r.get(1)?, at: r.get(2)?, price: r.get(3)?, fx: r.get(4)? })))
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(game::SCHEMA).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c
    }

    const T0: i64 = 1_800_000_000;
    const NODE_A: &str = "aa00000000000000000000000000000000000000000000000000000000000000";
    const NODE_B: &str = "bb00000000000000000000000000000000000000000000000000000000000000";

    /// Two apps: A makes the league, B joins with the invite, and they swap records.
    fn pair() -> (Connection, Identity, Connection, Identity, Header) {
        pair_at(T0)
    }
    fn pair_at(t0: i64) -> (Connection, Identity, Connection, Identity, Header) {
        let (a, b) = (db(), db());
        let ia = game::identity(&a, t0).unwrap();
        let ib = game::identity(&b, t0).unwrap();
        let h = create(&a, &ia, NODE_A, "Vennegjengen", 30, "NOK", 100_000.0, t0).unwrap();
        let code = invite(&h, &[NODE_A.into()]);
        let (h2, nodes) = parse_invite(&code).unwrap();
        assert_eq!(h, h2);
        assert_eq!(nodes, vec![NODE_A.to_string()]);
        join(&b, &ib, NODE_B, &h2, t0 + 100).unwrap();
        for m in members(&a, &h.id).unwrap() {
            merge_member(&b, &h, &m, t0 + 200).unwrap();
        }
        for m in members(&b, &h.id).unwrap() {
            merge_member(&a, &h, &m, t0 + 200).unwrap();
        }
        (a, ia, b, ib, h)
    }

    fn order(side: &str, qty: f64, otype: &str, limit: f64, ts: i64) -> Event {
        Event {
            kind: "order".into(),
            ts,
            symbol: "EQNR.OL".into(),
            name: "Equinor".into(),
            side: side.into(),
            qty,
            otype: otype.into(),
            limit,
            valid_to: ts + 86_400,
            currency: "NOK".into(),
            ..Default::default()
        }
    }

    /// The witness signs that the order arrived at `at`.
    fn witnessed(mut v: Event, h: &Header, player: &str, w: &Identity, at: i64) -> Event {
        let i = intent_hex(&h.id, player, &v);
        v.witness = w.player_id();
        v.w_at = at;
        v.w_sig = sign_receipt(w, &h.id, &i, at);
        v
    }

    fn fill(of: i64, side: &str, qty: f64, price: f64, ts: i64) -> Event {
        Event {
            kind: "fill".into(),
            ts,
            of,
            symbol: "EQNR.OL".into(),
            name: "Equinor".into(),
            side: side.into(),
            qty,
            price,
            currency: "NOK".into(),
            fx: 1.0,
            fee: fee_for(qty * price, "NOK"),
            ..Default::default()
        }
    }

    #[test]
    fn invite_round_trip_and_tamper() {
        let (a, _, b, _, h) = pair();
        assert_eq!(members(&a, &h.id).unwrap().len(), 2);
        assert_eq!(members(&b, &h.id).unwrap().len(), 2);
        let code = invite(&h, &[NODE_A.into(), NODE_B.into()]);
        // Changing one character of the name part breaks the signature or the format.
        let mut bad = code.clone().into_bytes();
        let i = bad.len() - 140;
        bad[i] = if bad[i] == b'A' { b'B' } else { b'A' };
        assert!(parse_invite(&String::from_utf8(bad).unwrap()).is_err());
        assert!(parse_invite("hei").is_err());
        assert!(parse_invite(&format!("{INVITE_PREFIX}AAAA")).is_err());
        // An invite from Kursvakt 0.2 says so.
        let mut old = data_encoding::BASE64URL_NOPAD.decode(code.strip_prefix(INVITE_PREFIX).unwrap().as_bytes()).unwrap();
        old[0] = 1;
        let old = format!("{INVITE_PREFIX}{}", data_encoding::BASE64URL_NOPAD.encode(&old));
        assert!(parse_invite(&old).unwrap_err().contains("older version"));
        // A friend of a friend can join with an invite made by B.
        let c = db();
        let ic = game::identity(&c, T0).unwrap();
        let (h3, nodes) = parse_invite(&code).unwrap();
        assert_eq!(nodes.len(), 2);
        join(&c, &ic, "cc00000000000000000000000000000000000000000000000000000000000000", &h3, T0 + 500).unwrap();
        assert!(join(&c, &ic, NODE_A, &h3, T0 + 600).is_err());
    }

    #[test]
    fn league_start_money_travels_signed() {
        let a = db();
        let ia = game::identity(&a, T0).unwrap();
        let h = create(&a, &ia, NODE_A, "Dollar", 30, "USD", 25_000.0, T0).unwrap();
        assert!(h.verify());
        let (back, _) = parse_invite(&invite(&h, &[NODE_A.into()])).unwrap();
        assert_eq!((back.cash, back.currency.as_str()), (25_000.0, "USD"));
        assert_eq!(header(&a, &h.id).unwrap().unwrap(), h);
        // Changing the money breaks the signature, and limits are checked.
        let mut more = h.clone();
        more.cash = 50_000.0;
        assert!(!more.verify());
        assert!(create(&a, &ia, NODE_A, "Too much", 30, "USD", 200_000.0, T0).is_err());
        // An old league (NOK 100 000) still checks out with its old signature.
        let old = create(&a, &ia, NODE_A, "Old", 30, "NOK", 100_000.0, T0).unwrap();
        assert!(old.payload().starts_with("kursvakt-league/1|"));
        let mut b = vec![OLD_INVITE_VERSION];
        for part in [&old.id, &old.creator, &old.sig] {
            b.extend(unhex(part).unwrap());
        }
        b.extend(old.start.to_be_bytes());
        b.extend(old.end.to_be_bytes());
        b.push(old.name.len() as u8);
        b.extend(old.name.as_bytes());
        b.push(0);
        let (v3, _) = parse_invite(&format!("{INVITE_PREFIX}{}", data_encoding::BASE64URL_NOPAD.encode(&b))).unwrap();
        assert_eq!(v3, old);
    }

    #[test]
    fn witnessed_orders_and_fills_travel_and_are_checked() {
        let (mut a, ia, b, ib, h) = pair();
        let pa = ia.player_id();
        let o = append(&mut a, &ia, &h, witnessed(order("buy", 100.0, "market", 0.0, T0 + 300), &h, &pa, &ib, T0 + 301), T0 + 301).unwrap();
        append(&mut a, &ia, &h, fill(o.seq, "buy", 100.0, 300.0, T0 + 301), T0 + 1300).unwrap();
        let l = append(&mut a, &ia, &h, witnessed(order("sell", 50.0, "limit", 320.0, T0 + 2000), &h, &pa, &ib, T0 + 2005), T0 + 2005).unwrap();
        append(&mut a, &ia, &h, fill(l.seq, "sell", 50.0, 320.0, T0 + 2400), T0 + 3500).unwrap();
        let mine = events_from(&a, &h.id, &pa, 1, 50).unwrap();
        assert_eq!(merge_events(&b, &h, &pa, &mine, T0 + 4000).unwrap(), 4);
        // Sending again adds nothing.
        assert_eq!(merge_events(&b, &h, &pa, &mine, T0 + 4000).unwrap(), 0);
        assert_eq!(heads(&b, &h.id).unwrap(), vec![(pa.clone(), 4)]);
        let log = plain(&events(&b, &h.id, &pa).unwrap());
        assert!(audit(&h, &log).is_empty());
        assert_eq!(trades(&log).len(), 2);
        let views = order_views(&log, T0 + 4000);
        assert_eq!(views.iter().map(|v| v.state.as_str()).collect::<Vec<_>>(), vec!["filled", "filled"]);
        assert_eq!(views[0].ts, T0 + 301, "the order's time is the witness's time");
    }

    #[test]
    fn orders_without_a_real_witness_are_refused() {
        let (mut a, ia, b, ib, h) = pair();
        let pa = ia.player_id();
        let base = order("buy", 10.0, "market", 0.0, T0 + 300);
        // No witness at all.
        assert!(append(&mut a, &ia, &h, base.clone(), T0 + 300).is_err());
        // Signing your own receipt.
        assert!(append(&mut a, &ia, &h, witnessed(base.clone(), &h, &pa, &ia, T0 + 300), T0 + 300).is_err());
        // A witness who is not in the league.
        let stranger = game::identity(&db(), T0).unwrap();
        assert!(append(&mut a, &ia, &h, witnessed(base.clone(), &h, &pa, &stranger, T0 + 300), T0 + 300).is_err());
        // Backdated: the witness saw it an hour after the time the player wrote.
        assert!(append(&mut a, &ia, &h, witnessed(base.clone(), &h, &pa, &ib, T0 + 3900), T0 + 3900).is_err());
        // A receipt for a different order (here: 1 share) reused for 10 shares.
        let mut one = witnessed(order("buy", 1.0, "market", 0.0, T0 + 300), &h, &pa, &ib, T0 + 301);
        one.qty = 10.0;
        assert!(append(&mut a, &ia, &h, one, T0 + 301).is_err());
        // A real one works, and B accepts it.
        append(&mut a, &ia, &h, witnessed(base, &h, &pa, &ib, T0 + 302), T0 + 302).unwrap();
        assert_eq!(merge_events(&b, &h, &pa, &events_from(&a, &h.id, &pa, 1, 50).unwrap(), T0 + 400).unwrap(), 1);
    }

    /// An order timed by a public clock instead of a witness.
    fn stamped(mut v: Event, h: &Header, player: &str, at: i64) -> Event {
        let tok = crate::tsa::fake_token(&intent_digest(&h.id, player, &v), at);
        v.w_at = at;
        v.tsa = data_encoding::BASE64.encode(&tok);
        v
    }

    #[test]
    fn orders_with_a_public_timestamp_work_when_alone() {
        let (mut a, ia, b, ib, h) = pair();
        let pa = ia.player_id();
        // Accepted, and the clock's time is when it counts from.
        let o = append(&mut a, &ia, &h, stamped(order("buy", 10.0, "limit", 300.0, T0 + 300), &h, &pa, T0 + 330), T0 + 330).unwrap();
        assert!(o.solo() && o.confirmed());
        assert_eq!(order_views(&plain(&events(&a, &h.id, &pa).unwrap()), T0 + 400)[0].ts, T0 + 330);
        // B checks the stamp itself when the order arrives, even hours later.
        assert_eq!(merge_events(&b, &h, &pa, &events_from(&a, &h.id, &pa, 1, 50).unwrap(), T0 + 9000).unwrap(), 1);
        // A limit order can be taken back alone too.
        let mut back = Event { kind: "cancel".into(), ts: T0 + 500, of: o.seq, symbol: o.symbol.clone(), name: o.name.clone(), side: "buy".into(), currency: "NOK".into(), ..Default::default() };
        back = stamped(back, &h, &pa, T0 + 501);
        append(&mut a, &ia, &h, back, T0 + 501).unwrap();
        assert_eq!(merge_events(&b, &h, &pa, &events_from(&a, &h.id, &pa, 2, 50).unwrap(), T0 + 9000).unwrap(), 1);
        let _ = ib;
    }

    #[test]
    fn wrong_or_moved_timestamps_are_refused() {
        let (mut a, ia, _b, ib, h) = pair();
        let pa = ia.player_id();
        let base = order("buy", 10.0, "market", 0.0, T0 + 300);
        // A stamp for 1 share reused for 10.
        let mut one = stamped(order("buy", 1.0, "market", 0.0, T0 + 300), &h, &pa, T0 + 301);
        one.qty = 10.0;
        assert!(append(&mut a, &ia, &h, one, T0 + 301).is_err());
        // The stamp says one time, the event claims another.
        let mut moved = stamped(base.clone(), &h, &pa, T0 + 301);
        moved.w_at = T0 + 250;
        assert!(append(&mut a, &ia, &h, moved, T0 + 301).is_err());
        // Stamped an hour after the time the player wrote: backdating.
        assert!(append(&mut a, &ia, &h, stamped(base.clone(), &h, &pa, T0 + 3900), T0 + 3900).is_err());
        // Garbage instead of a token.
        let mut junk = base.clone();
        (junk.w_at, junk.tsa) = (T0 + 301, "aGVp".into());
        assert!(append(&mut a, &ia, &h, junk, T0 + 301).is_err());
        // Witness and stamp at once is not allowed either.
        let mut both = witnessed(base.clone(), &h, &pa, &ib, T0 + 301);
        both.tsa = stamped(base.clone(), &h, &pa, T0 + 301).tsa;
        assert!(append(&mut a, &ia, &h, both, T0 + 301).is_err());
        // The real thing works.
        append(&mut a, &ia, &h, stamped(base, &h, &pa, T0 + 301), T0 + 301).unwrap();
    }

    /// A real public timestamp, end to end. Run with: cargo test live_solo_order -- --ignored
    #[test]
    #[ignore]
    fn live_solo_order() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let (mut a, ia, b, _ib, h) = pair_at(t - 1000);
        let pa = ia.player_id();
        let mut v = order("buy", 3.0, "market", 0.0, t);
        let (tok, at, who) = tauri::async_runtime::block_on(crate::tsa::stamp(&intent_digest(&h.id, &pa, &v))).unwrap();
        (v.w_at, v.tsa) = (at, data_encoding::BASE64.encode(&tok));
        println!("{who}: {} chars, clock {}s from ours", v.tsa.len(), at - t);
        append(&mut a, &ia, &h, v, t).unwrap();
        assert_eq!(merge_events(&b, &h, &pa, &events_from(&a, &h.id, &pa, 1, 50).unwrap(), t + 5).unwrap(), 1);
    }

    #[test]
    fn forged_or_changed_events_are_refused() {
        let (mut a, ia, b, ib, h) = pair();
        let pa = ia.player_id();
        let o = append(&mut a, &ia, &h, witnessed(order("buy", 100.0, "market", 0.0, T0 + 300), &h, &pa, &ib, T0 + 300), T0 + 300).unwrap();
        // A fill for something never ordered, and a fill for another stock.
        assert!(append(&mut a, &ia, &h, fill(99, "buy", 1.0, 300.0, T0 + 310), T0 + 400).is_err());
        let mut other = fill(o.seq, "buy", 1.0, 300.0, T0 + 310);
        other.symbol = "DNB.OL".into();
        assert!(append(&mut a, &ia, &h, other, T0 + 400).is_err());
        // More than ordered.
        assert!(append(&mut a, &ia, &h, fill(o.seq, "buy", 101.0, 300.0, T0 + 310), T0 + 400).is_err());
        // A market order cannot be taken back once sent.
        let back = Event { kind: "cancel".into(), of: o.seq, valid_to: 0, ..order("buy", 0.0, "", 0.0, T0 + 320) };
        assert!(append(&mut a, &ia, &h, witnessed(back, &h, &pa, &ib, T0 + 320), T0 + 320).is_err());
        append(&mut a, &ia, &h, fill(o.seq, "buy", 100.0, 300.0, T0 + 310), T0 + 1300).unwrap();
        // Filled twice.
        assert!(append(&mut a, &ia, &h, fill(o.seq, "buy", 1.0, 300.0, T0 + 310), T0 + 1400).is_err());
        let mine = events_from(&a, &h.id, &pa, 1, 50).unwrap();
        // Cheaper price after signing.
        let mut cheap = mine.clone();
        cheap[1].price = 1.0;
        assert_eq!(merge_events(&b, &h, &pa, &cheap, T0 + 2000).unwrap(), 1);
        // Passed off as someone else's, or from an unknown player.
        let c = db();
        for m in members(&b, &h.id).unwrap() {
            merge_member(&c, &h, &m, T0 + 200).unwrap();
        }
        assert_eq!(merge_events(&c, &h, &ib.player_id(), &mine, T0 + 2000).unwrap(), 0);
        assert_eq!(merge_events(&c, &h, NODE_A, &mine, T0 + 2000).unwrap(), 0);
        // Gap in the chain.
        assert_eq!(merge_events(&c, &h, &pa, &mine[1..], T0 + 2000).unwrap(), 0);
        assert_eq!(merge_events(&c, &h, &pa, &mine, T0 + 2000).unwrap(), 2);
    }

    #[test]
    fn limit_orders_can_be_taken_back_with_a_witness() {
        let (mut a, ia, _, ib, h) = pair();
        let pa = ia.player_id();
        let l = append(&mut a, &ia, &h, witnessed(order("buy", 10.0, "limit", 250.0, T0 + 300), &h, &pa, &ib, T0 + 300), T0 + 300).unwrap();
        let back = Event { kind: "cancel".into(), of: l.seq, valid_to: 0, ..order("buy", 0.0, "", 0.0, T0 + 900) };
        append(&mut a, &ia, &h, witnessed(back, &h, &pa, &ib, T0 + 901), T0 + 901).unwrap();
        let log = plain(&events(&a, &h.id, &pa).unwrap());
        assert_eq!(order_views(&log, T0 + 1000)[0].state, "cancelled");
        assert!(audit(&h, &log).is_empty());
    }

    #[test]
    fn audit_finds_overspending_and_unfair_changes() {
        let (mut a, ia, _, ib, h) = pair();
        let pa = ia.player_id();
        let mut at = T0 + 300;
        let mut put = |a: &mut Connection, v: Event| {
            at += 10;
            append(a, &ia, &h, v, at).unwrap()
        };
        // Bought 10 of 1000 ordered although the cash was enough for many more.
        let o = put(&mut a, witnessed(order("buy", 1000.0, "market", 0.0, T0 + 310), &h, &pa, &ib, T0 + 310));
        put(&mut a, fill(o.seq, "buy", 10.0, 100.0, T0 + 310));
        // Spent more than it had.
        let o = put(&mut a, witnessed(order("buy", 1000.0, "market", 0.0, T0 + 330), &h, &pa, &ib, T0 + 330));
        put(&mut a, fill(o.seq, "buy", 1000.0, 1000.0, T0 + 330));
        // Sold shares it did not own.
        let o = put(&mut a, witnessed(order("sell", 5.0, "market", 0.0, T0 + 350), &h, &pa, &ib, T0 + 350));
        put(&mut a, Event { symbol: "EQNR.OL".into(), ..fill(o.seq, "sell", 5.0, 100.0, T0 + 350) });
        let issues = audit(&h, &plain(&events(&a, &h.id, &pa).unwrap()));
        assert!(issues.iter().any(|i| i.contains("smaller than the money")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("did not have")), "{issues:?}");
        // (The sell is fine: 10 shares were bought first.)
        assert_eq!(issues.len(), 2, "{issues:?}");
        // Dropping an order "for lack of cash" while rich is caught too.
        let (mut a, ia, _, ib, h) = pair();
        let pa = ia.player_id();
        let o = append(&mut a, &ia, &h, witnessed(order("buy", 10.0, "market", 0.0, T0 + 300), &h, &pa, &ib, T0 + 300), T0 + 300).unwrap();
        let drop = Event { kind: "cancel".into(), of: o.seq, price: 300.0, fx: 1.0, ..order("buy", 0.0, "", 0.0, T0 + 400) };
        append(&mut a, &ia, &h, Event { valid_to: 0, ..drop }, T0 + 400).unwrap();
        assert_eq!(audit(&h, &plain(&events(&a, &h.id, &pa).unwrap())).len(), 1);
    }

    #[test]
    fn presence_and_member_rules() {
        let (a, _, b, ib, h) = pair();
        let at = T0 + 1000;
        let sig = sign_presence(&ib, &h.id, at);
        assert!(mark_seen(&a, &h.id, &ib.player_id(), at, &sig, at + 5).unwrap());
        assert!(!mark_seen(&a, &h.id, &ib.player_id(), at, &sig, at + 5000).unwrap());
        assert!(!mark_seen(&a, &h.id, &ib.player_id(), at + 1, &sig, at + 5).unwrap());
        // A changed nickname without a new signature is refused.
        let mut m = member(&b, &h.id, &ib.player_id()).unwrap().unwrap();
        m.nickname = "Juksemaker".into();
        m.at += 10;
        assert!(!merge_member(&a, &h, &m, T0 + 2000).unwrap());
        leave(&a, &h.id).unwrap();
        assert!(header(&a, &h.id).unwrap().is_none());
        assert!(members(&a, &h.id).unwrap().is_empty());
    }

    #[test]
    fn ended_league_refuses_orders() {
        let (mut a, ia, _, ib, h) = pair();
        let pa = ia.player_id();
        let late = h.end + 3600;
        assert!(append(&mut a, &ia, &h, witnessed(order("buy", 1.0, "market", 0.0, late), &h, &pa, &ib, late), late).is_err());
    }
}
