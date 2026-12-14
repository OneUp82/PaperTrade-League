//! Orders, and the price they get.
//!
//! Nobody picks their own price, not the player and not their app. An order says what to do;
//! the price comes afterwards from the exchange's own one-minute data, which everyone can fetch
//! and check. Market orders get the price in the minute they were placed (or the opening price
//! if the exchange was closed). Limit orders get their limit price, or better, in the first
//! minute the stock trades there. Data from some exchanges arrives about 15 minutes late, so an
//! order waits until the minute it needs is in the data.

use crate::game::{self, fee_for};
use crate::yahoo::Candle;
use rusqlite::{params, Connection};
use serde::Serialize;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS game_orders(
  id INTEGER PRIMARY KEY,
  portfolio_id INTEGER NOT NULL,
  ts INTEGER NOT NULL,
  symbol TEXT NOT NULL,
  name TEXT NOT NULL,
  side TEXT NOT NULL,
  qty REAL NOT NULL,
  otype TEXT NOT NULL,
  limit_price REAL NOT NULL,
  valid_to INTEGER NOT NULL,
  currency TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'open',
  done_at INTEGER NOT NULL DEFAULT 0,
  fill_qty REAL NOT NULL DEFAULT 0,
  fill_price REAL NOT NULL DEFAULT 0,
  note TEXT NOT NULL DEFAULT ''
);
"#;

const BAR: i64 = 60;
/// A market order placed while the exchange is closed waits at most this long for it to open.
pub const MARKET_VALID: i64 = 7 * 86_400;
/// Limit orders can be valid for at most a week: one-minute data does not go back further.
pub const MAX_VALID_DAYS: i64 = 7;
/// After this long past its last valid minute, an order with no fill is shown as expired.
/// Covers exchanges whose data arrives late.
pub const EXPIRE_GRACE: i64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// Filled at this time and price (in the stock's own currency).
    At { at: i64, price: f64 },
    /// Its time ran out without the price being reached.
    Expired,
    /// The data does not reach far enough yet.
    Waiting,
}

/// What an order asks for, as far as the price goes.
#[derive(Debug, Clone, Copy)]
pub struct Spec<'a> {
    pub side: &'a str,
    /// "market" or "limit".
    pub otype: &'a str,
    pub limit: f64,
    /// When the order was made (for league orders: the witness's time).
    pub from: i64,
    pub valid_to: i64,
}

/// Yahoo's prices carry float noise (369.8999938...); four decimals is what the exchange shows.
fn tidy(p: f64) -> f64 {
    (p * 1e4).round() / 1e4
}

fn good_bar(b: &Candle) -> bool {
    [b.o, b.h, b.l, b.c].iter().all(|x| x.is_finite() && *x > 0.0) && b.l <= b.h
}

/// Works out an order's fill from one-minute bars (sorted by time). `data_time` is the newest
/// moment the data covers; a minute that is not over in the data is never used.
pub fn evaluate(s: &Spec, bars: &[Candle], data_time: i64) -> Fill {
    for b in bars {
        if b.t + BAR <= s.from || !good_bar(b) {
            continue;
        }
        if b.t > s.valid_to || b.t + BAR > data_time {
            break;
        }
        // The minute the order was placed in: its opening price came before the order.
        let inside = b.t <= s.from;
        let at = s.from.max(b.t);
        if s.otype == "market" {
            return Fill::At { at, price: tidy(if inside { b.c } else { b.o }) };
        }
        let l = s.limit;
        if s.side == "buy" && b.l <= l {
            return Fill::At { at, price: tidy(if !inside && b.o <= l { b.o } else { l }) };
        }
        if s.side == "sell" && b.h >= l {
            return Fill::At { at, price: tidy(if !inside && b.o >= l { b.o } else { l }) };
        }
    }
    if data_time > s.valid_to {
        Fill::Expired
    } else {
        Fill::Waiting
    }
}

/// How many to buy when the price turned out higher than the cash allows: as many as fit.
/// Whole shares for stocks, up to 8 decimals for crypto.
pub fn fit_qty(qty: f64, price_nok: f64, cash: f64, whole: bool, cur: &str) -> f64 {
    if price_nok <= 0.0 || !price_nok.is_finite() {
        return 0.0;
    }
    let cost = |q: f64| q * price_nok + fee_for(q * price_nok, cur);
    if cost(qty) <= cash + 1e-6 {
        return qty;
    }
    // Fee is either the minimum or a share of the amount; take the smaller of the two answers.
    let q = ((cash - game::fee_min(cur)) / price_nok).min(cash / (price_nok * (1.0 + game::FEE_RATE))).max(0.0);
    let mut q = if whole { q.floor() } else { (q * 1e8).floor() / 1e8 };
    while q > 0.0 && cost(q) > cash + 1e-6 {
        q = if whole { q - 1.0 } else { ((q - 1e-8) * 1e8).floor() / 1e8 };
    }
    q.max(0.0).min(qty)
}

/// True when a buy that was made smaller than ordered really could not afford one unit more.
pub fn reduced_fairly(cash_after: f64, price_nok: f64, whole: bool, cur: &str) -> bool {
    if whole {
        cash_after < price_nok + game::fee_min(cur)
    } else {
        cash_after < game::fee_min(cur) + 1.0
    }
}

// ---------------------------------------------------------------- practice orders

/// An order as the screen shows it, for practice and league portfolios alike.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderView {
    /// Number used to cancel it: the row id (practice) or the order's place in the log (league).
    pub id: i64,
    pub ts: i64,
    pub symbol: String,
    pub name: String,
    pub side: String,
    pub qty: f64,
    pub otype: String,
    pub limit: f64,
    pub valid_to: i64,
    pub currency: String,
    /// "open", "filled", "expired" or "cancelled".
    pub state: String,
    pub done_at: i64,
    pub fill_qty: f64,
    pub fill_price: f64,
    pub note: String,
    /// League only: which public clock timed it, when nobody else was online. Empty otherwise.
    pub clock: String,
}

fn e(err: rusqlite::Error) -> String {
    format!("Lagringsfeil: {err}")
}

pub struct NewOrder {
    pub symbol: String,
    pub name: String,
    pub side: String,
    pub qty: f64,
    pub otype: String,
    pub limit: f64,
    pub valid_to: i64,
    pub currency: String,
}

pub fn add_practice(conn: &Connection, portfolio: i64, o: &NewOrder, now: i64) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO game_orders(portfolio_id, ts, symbol, name, side, qty, otype, limit_price, valid_to, currency)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![portfolio, now, o.symbol, o.name, o.side, o.qty, o.otype, o.limit, o.valid_to, o.currency],
    )
    .map_err(e)?;
    Ok(conn.last_insert_rowid())
}

/// A note on an open order, e.g. that the broker placed it.
pub fn set_note(conn: &Connection, id: i64, note: &str) -> Result<(), String> {
    conn.execute("UPDATE game_orders SET note = ?2 WHERE id = ?1", params![id, note]).map_err(e)?;
    Ok(())
}

pub fn practice_orders(conn: &Connection, portfolio: i64) -> Result<Vec<OrderView>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, ts, symbol, name, side, qty, otype, limit_price, valid_to, currency, state, done_at, fill_qty, fill_price, note
             FROM game_orders WHERE portfolio_id = ?1 ORDER BY id",
        )
        .map_err(e)?;
    let rows = stmt
        .query_map([portfolio], |r| {
            Ok(OrderView {
                id: r.get(0)?,
                ts: r.get(1)?,
                symbol: r.get(2)?,
                name: r.get(3)?,
                side: r.get(4)?,
                qty: r.get(5)?,
                otype: r.get(6)?,
                limit: r.get(7)?,
                valid_to: r.get(8)?,
                currency: r.get(9)?,
                state: r.get(10)?,
                done_at: r.get(11)?,
                fill_qty: r.get(12)?,
                fill_price: r.get(13)?,
                note: r.get(14)?,
                clock: String::new(),
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

pub fn close_practice(conn: &Connection, id: i64, state: &str, at: i64, qty: f64, price: f64, note: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE game_orders SET state = ?2, done_at = ?3, fill_qty = ?4, fill_price = ?5, note = CASE WHEN ?6 = '' THEN note ELSE ?6 END WHERE id = ?1 AND state = 'open'",
        params![id, state, at, qty, price, note],
    )
    .map_err(e)?;
    Ok(())
}

/// Cash and shares already promised to open orders, so new orders cannot spend them twice.
pub fn reserved(open: &[OrderView], symbol: &str, cur: &str, est_price_nok: impl Fn(&OrderView) -> f64) -> (f64, f64) {
    let mut cash = 0.0;
    let mut shares = 0.0;
    for o in open.iter().filter(|o| o.state == "open") {
        if o.side == "buy" {
            let amount = o.qty * est_price_nok(o);
            cash += amount + fee_for(amount, cur);
        } else if o.symbol == symbol {
            shares += o.qty;
        }
    }
    (cash, shares)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(t: i64, o: f64, h: f64, l: f64, c: f64) -> Candle {
        Candle { t, o, h, l, c, v: 100.0 }
    }

    // Minutes from 10:00 (as seconds from some start).
    const T: i64 = 1_800_000_000;

    fn bars() -> Vec<Candle> {
        vec![
            bar(T, 100.0, 101.0, 99.5, 100.5),
            bar(T + 60, 100.5, 100.8, 98.0, 98.2),
            bar(T + 120, 98.2, 99.0, 97.9, 98.9),
            bar(T + 180, 99.5, 103.0, 99.4, 102.5),
            bar(T + 240, 102.5, 102.9, 102.0, 102.1),
        ]
    }

    fn market(side: &str, from: i64) -> Spec<'_> {
        Spec { side, otype: "market", limit: 0.0, from, valid_to: from + MARKET_VALID }
    }

    #[test]
    fn market_order_gets_the_price_of_its_own_minute() {
        // Placed at 10:01:20: the 10:01 minute ends at 98.2.
        let s = market("buy", T + 80);
        assert_eq!(evaluate(&s, &bars(), T + 300), Fill::At { at: T + 80, price: 98.2 });
    }

    #[test]
    fn nothing_is_used_before_the_minute_is_over_in_the_data() {
        let s = market("buy", T + 80);
        // The data only reaches 10:01:50, so the 10:01 minute is not complete.
        assert_eq!(evaluate(&s, &bars(), T + 110), Fill::Waiting);
    }

    #[test]
    fn market_order_while_closed_gets_the_opening_price() {
        let s = market("buy", T - 3600);
        assert_eq!(evaluate(&s, &bars(), T + 300), Fill::At { at: T, price: 100.0 });
    }

    #[test]
    fn limit_buy_waits_for_the_price_and_gets_the_limit() {
        let s = Spec { side: "buy", otype: "limit", limit: 98.5, from: T + 10, valid_to: T + 3600 };
        assert_eq!(evaluate(&s, &bars(), T + 300), Fill::At { at: T + 60, price: 98.5 });
    }

    #[test]
    fn limit_gets_the_better_price_when_the_minute_opens_past_it() {
        // Sell at 99.2 or better; 10:02 tops out at 99.0, and 10:03 opens at 99.5.
        let s = Spec { side: "sell", otype: "limit", limit: 99.2, from: T + 150, valid_to: T + 3600 };
        assert_eq!(evaluate(&s, &bars(), T + 300), Fill::At { at: T + 180, price: 99.5 });
    }

    #[test]
    fn limit_that_is_never_reached_expires() {
        let s = Spec { side: "buy", otype: "limit", limit: 90.0, from: T, valid_to: T + 200 };
        assert_eq!(evaluate(&s, &bars(), T + 150), Fill::Waiting);
        assert_eq!(evaluate(&s, &bars(), T + 300), Fill::Expired);
    }

    #[test]
    fn fit_qty_buys_as_many_as_the_cash_allows() {
        assert_eq!(fit_qty(10.0, 100.0, 5_000.0, true, "NOK"), 10.0);
        // 1 000 kr: 9 shares cost 900 + 29 fee.
        assert_eq!(fit_qty(10.0, 100.0, 1_000.0, true, "NOK"), 9.0);
        assert_eq!(fit_qty(10.0, 100.0, 50.0, true, "NOK"), 0.0);
        let q = fit_qty(1.0, 1_000_000.0, 10_000.0, false, "NOK");
        assert!(q > 0.0 && q * 1_000_000.0 + fee_for(q * 1_000_000.0, "NOK") <= 10_000.0 + 1e-6);
        assert!(reduced_fairly(10_000.0 - q * 1_000_000.0 - fee_for(q * 1_000_000.0, "NOK"), 1_000_000.0, false, "NOK"));
    }
}
