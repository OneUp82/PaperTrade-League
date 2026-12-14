//! Loans in the practice portfolio, the way a broker lends against shares: interest is counted
//! per day (so paying back early costs less), the loan must be paid back within a set time,
//! and if the shares fall too far the broker sells some of them to get its money back.

use rusqlite::{params, Connection};
use serde::Serialize;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS game_loans(
  id INTEGER PRIMARY KEY,
  portfolio_id INTEGER NOT NULL,
  ts INTEGER NOT NULL,
  kind TEXT NOT NULL,
  amount REAL NOT NULL,
  forced INTEGER NOT NULL DEFAULT 0
);
"#;

/// Yearly interest, counted per day on what is borrowed.
pub const RATE: f64 = 0.10;
/// You can borrow at most as much as your own money (equity), which doubles what you can buy.
pub const MAX_OF_EQUITY: f64 = 1.0;
/// The loan must be paid back this long after it was taken.
pub const TERM_DAYS: i64 = 90;
/// Margin call: when what you owe is more than this share of everything you have (cash and
/// shares), the broker sells shares until you are back at `SAFE_SHARE`.
pub const CALL_SHARE: f64 = 0.70;
pub const SAFE_SHARE: f64 = 0.50;

const YEAR: f64 = 365.0 * 86_400.0;

fn e(err: rusqlite::Error) -> String {
    format!("Storage error: {err}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub ts: i64,
    /// "borrow" or "repay".
    pub kind: String,
    pub amount: f64,
    pub forced: bool,
}

pub fn entries(conn: &Connection, portfolio: i64) -> Result<Vec<Entry>, String> {
    let mut stmt = conn.prepare("SELECT ts, kind, amount, forced FROM game_loans WHERE portfolio_id = ?1 ORDER BY id").map_err(e)?;
    let rows = stmt
        .query_map([portfolio], |r| Ok(Entry { ts: r.get(0)?, kind: r.get(1)?, amount: r.get(2)?, forced: r.get::<_, i64>(3)? != 0 }))
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

pub fn add(conn: &Connection, portfolio: i64, ts: i64, kind: &str, amount: f64, forced: bool) -> Result<(), String> {
    conn.execute(
        "INSERT INTO game_loans(portfolio_id, ts, kind, amount, forced) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![portfolio, ts, kind, amount, forced as i64],
    )
    .map_err(e)?;
    Ok(())
}

/// Where the loan stands at a time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Borrowed and not yet paid back.
    pub principal: f64,
    /// Interest counted so far and not yet paid.
    pub interest: f64,
    pub interest_paid: f64,
    /// Money in minus money out: what the loan has added to the cash.
    pub net_cash: f64,
    /// When the current loan was taken (only meaningful while something is owed).
    pub opened: i64,
}

impl State {
    pub fn owed(&self) -> f64 {
        self.principal + self.interest
    }

    pub fn due(&self) -> i64 {
        if self.owed() > 0.005 { self.opened + TERM_DAYS * 86_400 } else { 0 }
    }
}

/// Replays the entries. A payment covers the interest first, then what was borrowed.
pub fn state(entries: &[Entry], now: i64) -> State {
    let mut s = State::default();
    let mut last = 0;
    let accrue = |s: &mut State, last: i64, to: i64| {
        if s.principal > 0.0 && to > last {
            s.interest += s.principal * RATE * (to - last) as f64 / YEAR;
        }
    };
    for x in entries {
        accrue(&mut s, last, x.ts);
        last = x.ts;
        match x.kind.as_str() {
            "borrow" => {
                if s.owed() < 0.005 {
                    s.opened = x.ts;
                }
                s.principal += x.amount;
                s.net_cash += x.amount;
            }
            "repay" => {
                let to_interest = x.amount.min(s.interest);
                s.interest -= to_interest;
                s.interest_paid += to_interest;
                s.principal = (s.principal - (x.amount - to_interest)).max(0.0);
                s.net_cash -= x.amount;
                if s.owed() < 0.005 {
                    (s.principal, s.interest, s.opened) = (0.0, 0.0, 0);
                }
            }
            _ => {}
        }
    }
    accrue(&mut s, last, now);
    s
}

/// What the screen shows about the loan.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub owed: f64,
    pub principal: f64,
    pub interest: f64,
    pub interest_paid: f64,
    pub rate: f64,
    pub due: i64,
    /// How much more can be borrowed now.
    pub can_borrow: f64,
    /// What is owed as a share of cash and shares (0–1).
    pub share: f64,
    pub call_share: f64,
    pub safe_share: f64,
    pub term_days: i64,
    /// "ok", "warning" (close to a margin call), "call" (shares are being sold) or "overdue".
    pub status: String,
    /// Shares sold by the broker to cover the loan, so far.
    pub forced_repaid: f64,
}

/// `assets` is cash plus the value of the shares, both in the portfolio's currency.
pub fn view(s: &State, entries: &[Entry], assets: f64, now: i64) -> View {
    let owed = s.owed();
    let equity = assets - owed;
    let share = if assets > 0.0 { owed / assets } else if owed > 0.0 { 1.0 } else { 0.0 };
    let status = if owed < 0.005 {
        "ok"
    } else if now > s.due() {
        "overdue"
    } else if share > CALL_SHARE {
        "call"
    } else if share > (CALL_SHARE + SAFE_SHARE) / 2.0 {
        "warning"
    } else {
        "ok"
    };
    let can_borrow = if status == "ok" { (equity * MAX_OF_EQUITY - owed).max(0.0) } else { 0.0 };
    View {
        owed,
        principal: s.principal,
        interest: s.interest,
        interest_paid: s.interest_paid,
        rate: RATE,
        due: s.due(),
        can_borrow: (can_borrow * 100.0).floor() / 100.0,
        share,
        call_share: CALL_SHARE,
        safe_share: SAFE_SHARE,
        term_days: TERM_DAYS,
        status: status.into(),
        forced_repaid: entries.iter().filter(|x| x.forced && x.kind == "repay").map(|x| x.amount).sum(),
    }
}

/// How much must be paid back now to get out of a margin call or an overdue loan, by using
/// cash and selling shares. Overdue: everything. Margin call: enough to be back at `SAFE_SHARE`.
pub fn needed(v: &View, assets: f64) -> f64 {
    match v.status.as_str() {
        "overdue" => v.owed,
        // Selling x of the shares and paying x back: (owed - x) / (assets - x) <= SAFE_SHARE.
        "call" => ((v.owed - SAFE_SHARE * assets) / (1.0 - SAFE_SHARE)).clamp(0.0, v.owed),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(ts: i64, kind: &str, amount: f64) -> Entry {
        Entry { ts, kind: kind.into(), amount, forced: false }
    }

    #[test]
    fn interest_is_counted_per_day_and_paid_first() {
        let day = 86_400;
        let es = vec![b(0, "borrow", 10_000.0)];
        let s = state(&es, 365 * day);
        assert!((s.interest - 1_000.0).abs() < 1e-6);
        assert_eq!(s.due(), TERM_DAYS * day);
        // Paying back after 30 days costs a twelfth as much interest.
        let early = state(&[b(0, "borrow", 10_000.0), b(30 * day, "repay", 10_000.0 + 10_000.0 * RATE * 30.0 / 365.0)], 40 * day);
        assert_eq!(early.owed(), 0.0);
        assert!((early.interest_paid - 82.19).abs() < 0.01);
        // A part payment covers the interest first.
        let part = state(&[b(0, "borrow", 10_000.0), b(73 * day, "repay", 1_000.0)], 73 * day);
        assert!((part.interest_paid - 200.0).abs() < 1e-6);
        assert!((part.principal - 9_200.0).abs() < 1e-6);
        assert!((part.net_cash - 9_000.0).abs() < 1e-6);
    }

    #[test]
    fn margin_call_and_overdue() {
        let es = vec![b(0, "borrow", 10_000.0)];
        let s = state(&es, 0);
        // 10 000 own money + 10 000 borrowed, all in shares.
        let ok = view(&s, &es, 20_000.0, 0);
        assert_eq!(ok.status, "ok");
        assert_eq!(ok.can_borrow, 0.0);
        assert_eq!(view(&s, &es, 15_000.0, 0).status, "warning");
        // The shares fell to 13 000: owed is 77 % of it.
        let call = view(&s, &es, 13_000.0, 0);
        assert_eq!(call.status, "call");
        let x = needed(&call, 13_000.0);
        assert!(((10_000.0 - x) / (13_000.0 - x) - SAFE_SHARE).abs() < 1e-9);
        let late = view(&s, &es, 30_000.0, TERM_DAYS * 86_400 + 1);
        assert_eq!(late.status, "overdue");
        assert_eq!(needed(&late, 30_000.0), 10_000.0);
        // With 20 000 of own money and no loan, 20 000 can be borrowed.
        assert_eq!(view(&State::default(), &[], 20_000.0, 0).can_borrow, 20_000.0);
    }
}
