pub mod addons;
mod company;
mod db;
mod game;
mod league;
mod loan;
mod net;
mod news;
mod orders;
mod p2p;
mod time;
mod tsa;
mod universe;
mod validate;
mod yahoo;

use jiff::civil::Date;
use db::{Db, WatchList};
use net::Net;
use news::NewsItem;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};
use yahoo::{Candle, Meta, SearchHit, Stats};

struct AppState {
    db: Mutex<Db>,
    net: Net,
    p2p: p2p::P2p,
}

type Res<T> = Result<T, String>;

use time::{add_days, date_of, day_start, days_between, now, today};

fn lock(state: &AppState) -> Res<MutexGuard<'_, Db>> {
    state.db.lock().map_err(|_| "Storage is unavailable".to_string())
}

fn is_daily(interval: &str) -> bool {
    matches!(interval, "1d" | "1wk" | "1mo")
}

/// Daily bars get one fixed time per exchange date (local noon), so the same day is never stored twice.
fn normalize_daily(candles: &mut [Candle], gmtoffset: i64) {
    for c in candles.iter_mut() {
        let local = c.t + gmtoffset;
        c.t = local.div_euclid(86_400) * 86_400 + 43_200 - gmtoffset;
    }
}

fn local_date(t: i64, gmtoffset: i64) -> Date {
    date_of(t + gmtoffset)
}

// ---------------------------------------------------------------- quotes

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Quote {
    symbol: String,
    name: String,
    exchange: String,
    currency: String,
    price: Option<f64>,
    previous_close: Option<f64>,
    change: Option<f64>,
    change_pct: Option<f64>,
    spark: Vec<f64>,
    market_state: String,
    market_time: Option<i64>,
    fetched_at: i64,
    stale: bool,
    error: Option<String>,
    #[serde(default)]
    quote_type: String,
    #[serde(default)]
    market_cap: Option<f64>,
}

impl Quote {
    fn from_chart(d: &yahoo::ChartData, t: i64) -> Self {
        let m = &d.meta;
        let change = m.price.zip(m.previous_close).map(|(p, c)| p - c);
        let change_pct = change.zip(m.previous_close).filter(|(_, c)| *c != 0.0).map(|(ch, c)| ch / c * 100.0);
        let step = (d.candles.len() / 80).max(1);
        let mut spark: Vec<f64> = d.candles.iter().step_by(step).map(|c| c.c).collect();
        if let (Some(last), Some(p)) = (spark.last_mut(), m.price) {
            *last = p;
        }
        Quote {
            symbol: m.symbol.clone(),
            name: m.name.clone(),
            exchange: m.exchange.clone(),
            currency: m.currency.clone(),
            price: m.price,
            previous_close: m.previous_close,
            change,
            change_pct,
            spark,
            market_state: m.market_state(t).to_string(),
            market_time: m.market_time,
            fetched_at: t,
            stale: false,
            error: None,
            quote_type: m.instrument_type.clone(),
            market_cap: None,
        }
    }

    fn missing(symbol: String, error: String) -> Self {
        Quote {
            symbol,
            name: String::new(),
            exchange: String::new(),
            currency: String::new(),
            price: None,
            previous_close: None,
            change: None,
            change_pct: None,
            spark: Vec::new(),
            market_state: "closed".into(),
            market_time: None,
            fetched_at: 0,
            stale: true,
            error: Some(error),
            quote_type: String::new(),
            market_cap: None,
        }
    }
}

impl Quote {
    fn from_batch(b: &yahoo::BatchQuote, spark: Vec<f64>, t: i64) -> Self {
        Quote {
            symbol: b.symbol.clone(),
            name: b.name.clone(),
            exchange: b.exchange.clone(),
            currency: b.currency.clone(),
            price: b.price,
            previous_close: b.previous_close,
            change: b.change,
            change_pct: b.change_pct,
            spark,
            market_state: b.market_state.to_string(),
            market_time: b.market_time,
            fetched_at: t,
            stale: false,
            error: None,
            quote_type: b.quote_type.clone(),
            market_cap: b.market_cap,
        }
    }
}

/// How many single-stock chart requests may run at once.
const CHART_PARALLEL: usize = 6;

/// Fetches 1-day charts for several symbols, a few at a time.
async fn charts_1d(net: &Net, symbols: Vec<String>) -> Vec<(String, Result<yahoo::ChartData, net::NetError>)> {
    let mut out = Vec::new();
    for chunk in symbols.chunks(CHART_PARALLEL) {
        let tasks: Vec<_> = chunk
            .iter()
            .cloned()
            .map(|s| {
                let net = net.clone();
                tauri::async_runtime::spawn(async move {
                    let r = yahoo::chart(&net, &s, "1d", "5m", false).await;
                    (s, r)
                })
            })
            .collect();
        for t in tasks {
            if let Ok(r) = t.await {
                out.push(r);
            }
        }
    }
    out
}

/// Prices for many symbols: one batch request per 50, plus charts for the small price lines
/// (refreshed at most every 10 minutes while a market is open, every hour otherwise).
async fn fetch_quotes(state: &AppState, symbols: Vec<String>, with_spark: bool) -> Res<Vec<Quote>> {
    let t = now();
    let batch: HashMap<String, yahoo::BatchQuote> = yahoo::quote_batch(&state.net, &symbols)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|b| (b.symbol.clone(), b))
        .collect();

    let mut need_chart = Vec::new();
    let mut sparks: HashMap<String, Vec<f64>> = HashMap::new();
    {
        let db = lock(state)?;
        for s in &symbols {
            match batch.get(s) {
                None => need_chart.push(s.clone()),
                Some(b) => {
                    let cached = db.get_snapshot::<Vec<f64>>("spark", s)?;
                    let max_age = if b.market_state == "closed" { 3600 } else { 600 };
                    match cached {
                        Some((sp, at)) if !with_spark || t - at < max_age => {
                            sparks.insert(s.clone(), sp);
                        }
                        _ if with_spark => need_chart.push(s.clone()),
                        _ => {}
                    }
                }
            }
        }
    }

    let charts: HashMap<String, Result<yahoo::ChartData, net::NetError>> =
        charts_1d(&state.net, need_chart).await.into_iter().collect();

    let db = lock(state)?;
    let mut out = Vec::with_capacity(symbols.len());
    for sym in symbols {
        let chart = charts.get(&sym).and_then(|r| r.as_ref().ok());
        let q = match (batch.get(&sym), chart) {
            (Some(b), _) => {
                let spark = match chart {
                    Some(c) => {
                        let sp = Quote::from_chart(c, t).spark;
                        db.put_snapshot("spark", &sym, &sp, t)?;
                        sp
                    }
                    None => sparks.remove(&sym).unwrap_or_default(),
                };
                Quote::from_batch(b, spark, t)
            }
            (None, Some(c)) => {
                let mut q = Quote::from_chart(c, t);
                q.symbol = sym.clone();
                db.put_snapshot("spark", &sym, &q.spark, t)?;
                q
            }
            (None, None) => {
                let err = match charts.get(&sym) {
                    Some(Err(e)) => e.to_string(),
                    _ => "No contact with the data source".to_string(),
                };
                match db.get_snapshot::<Quote>("quote", &sym)? {
                    Some((mut q, at)) => {
                        q.stale = true;
                        q.fetched_at = at;
                        q.market_state = "closed".into();
                        q.error = Some(err);
                        q
                    }
                    None => Quote::missing(sym.clone(), err),
                }
            }
        };
        if !q.stale {
            db.put_snapshot("quote", &sym, &q, t)?;
        }
        out.push(q);
    }
    Ok(out)
}

#[tauri::command]
async fn quotes(state: State<'_, AppState>, symbols: Vec<String>, spark: Option<bool>) -> Res<Vec<Quote>> {
    let symbols = validate::symbols(&symbols)?;
    fetch_quotes(&state, symbols, spark.unwrap_or(true)).await
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Movers {
    gainers: Vec<Quote>,
    losers: Vec<Quote>,
    fetched_at: i64,
    stale: bool,
    error: Option<String>,
}

/// Today's biggest gains and falls: among the built-in list for a market, or Yahoo's list for the whole US market.
#[tauri::command]
async fn movers(state: State<'_, AppState>, market: String) -> Res<Movers> {
    const N: usize = 12;
    let t = now();
    let result = if market == "usa_all" {
        let g = yahoo::screener(&state.net, "day_gainers", N as u32).await;
        let l = yahoo::screener(&state.net, "day_losers", N as u32).await;
        match (g, l) {
            (Ok(g), Ok(l)) => Ok(Movers {
                gainers: g.iter().map(|b| Quote::from_batch(b, Vec::new(), t)).collect(),
                losers: l.iter().map(|b| Quote::from_batch(b, Vec::new(), t)).collect(),
                fetched_at: t,
                stale: false,
                error: None,
            }),
            (Err(e), _) | (_, Err(e)) => Err(e.to_string()),
        }
    } else {
        let list = universe::market(&market).ok_or("Unknown market")?;
        let symbols: Vec<String> = list.iter().filter(|s| !s.starts_with('^')).map(|s| s.to_string()).collect();
        let mut qs: Vec<Quote> = fetch_quotes(&state, symbols, false)
            .await?
            .into_iter()
            .filter(|q| q.change_pct.is_some())
            .collect();
        let all_stale = !qs.is_empty() && qs.iter().all(|q| q.stale);
        qs.sort_by(|a, b| b.change_pct.partial_cmp(&a.change_pct).unwrap_or(std::cmp::Ordering::Equal));
        let gainers: Vec<Quote> = qs.iter().filter(|q| q.change_pct > Some(0.0)).take(N).cloned().collect();
        let losers: Vec<Quote> = qs.iter().rev().filter(|q| q.change_pct < Some(0.0)).take(N).cloned().collect();
        if all_stale {
            Err("No contact with the data source".to_string())
        } else {
            Ok(Movers { gainers, losers, fetched_at: t, stale: false, error: None })
        }
    };
    let db = lock(&state)?;
    match result {
        Ok(m) => {
            db.put_snapshot("movers", &market, &m, t)?;
            Ok(m)
        }
        Err(err) => match db.get_snapshot::<Movers>("movers", &market)? {
            Some((mut m, at)) => {
                m.stale = true;
                m.fetched_at = at;
                m.error = Some(err);
                Ok(m)
            }
            None => Err(err),
        },
    }
}

// ---------------------------------------------------------------- practice game and leagues

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameHolding {
    symbol: String,
    name: String,
    qty: f64,
    cost_nok: f64,
    currency: String,
    price: Option<f64>,
    fx: Option<f64>,
    value_nok: Option<f64>,
    day_change_pct: Option<f64>,
    stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameState {
    player_id: String,
    nickname: String,
    portfolio: game::Portfolio,
    /// The league this portfolio belongs to, or None for the private practice portfolio.
    league: Option<String>,
    cash: f64,
    holdings: Vec<GameHolding>,
    realized: f64,
    fees: f64,
    value: f64,
    trades: Vec<game::Trade>,
    orders: Vec<orders::OrderView>,
    history: Vec<(String, f64)>,
    chain_ok: bool,
    fee_rate: f64,
    fee_min: f64,
    /// Cash that can be used for new buys: cash minus what open buy orders have reserved.
    free_cash: f64,
    reserved: f64,
    /// The practice portfolio's loan; leagues have none.
    loan: Option<loan::View>,
}

/// Which portfolio a game call is about: the practice one, or ours in a league.
enum Scope {
    Practice,
    League(league::Header),
}

fn scope_of(db: &Db, league_id: Option<&str>) -> Res<Scope> {
    match league_id {
        None | Some("") => Ok(Scope::Practice),
        Some(id) => league::header(db.conn(), id)?.map(Scope::League).ok_or_else(|| "League not found".to_string()),
    }
}

/// The active practice portfolio, with the cash its loan has added.
fn practice_portfolio(db: &Db, t: i64) -> Res<game::Portfolio> {
    let mut p = game::active_portfolio(db.conn(), t)?;
    p.loan_cash = loan::state(&loan::entries(db.conn(), p.id)?, t).net_cash;
    Ok(p)
}

/// Our portfolio, trades and orders for a scope.
fn scope_book(db: &Db, scope: &Scope, me: &game::Identity, t: i64) -> Res<(game::Portfolio, Vec<game::Trade>, Vec<orders::OrderView>)> {
    match scope {
        Scope::Practice => {
            let p = practice_portfolio(db, t)?;
            let trades = game::trades(db.conn(), p.id)?;
            let mut os = orders::practice_orders(db.conn(), p.id)?;
            for o in os.iter_mut().filter(|o| o.state == "open" && t > o.valid_to + orders::EXPIRE_GRACE) {
                o.state = "expired".into();
            }
            Ok((p, trades, os))
        }
        Scope::League(h) => {
            let joined = league::member(db.conn(), &h.id, &me.player_id())?.map(|m| m.joined).unwrap_or(h.start);
            let p = game::Portfolio { id: 0, name: h.name.clone(), start_cash: h.cash, created_at: joined, currency: h.currency.clone(), loan_cash: 0.0 };
            let log = league::plain(&league::events(db.conn(), &h.id, &me.player_id())?);
            Ok((p, league::trades(&log), league::order_views(&log, t)))
        }
    }
}

async fn game_snapshot(state: &AppState, league_id: Option<&str>) -> Res<GameState> {
    let t = now();
    let (id, scope, p, trades, orders) = {
        let db = lock(state)?;
        let id = game::identity(db.conn(), t)?;
        let scope = scope_of(&db, league_id)?;
        let (p, trades, orders) = scope_book(&db, &scope, &id, t)?;
        (id, scope, p, trades, orders)
    };
    let book = game::Book::from_trades(p.cash_base(), &trades);
    let symbols: Vec<String> = book.holdings.iter().map(|h| h.symbol.clone()).collect();
    let quotes = if symbols.is_empty() { Vec::new() } else { fetch_quotes(state, symbols, false).await? };
    // Cash already promised to open buy orders cannot be spent on anything else.
    let est = open_order_estimates(state, &orders, &p.currency).await?;
    let mut fxs = HashMap::new();
    for o in orders.iter().filter(|o| o.state == "open") {
        if !fxs.contains_key(&o.currency) {
            fxs.insert(o.currency.clone(), fx_to(state, &o.currency, &p.currency).await?.unwrap_or(1.0));
        }
    }
    let (reserved, _) = orders::reserved(&orders, "", &p.currency, |o| order_estimate(o, &est, &fxs));
    let mut holdings = Vec::new();
    let mut value = book.cash;
    for h in &book.holdings {
        let q = quotes.iter().find(|q| q.symbol == h.symbol);
        let fx = fx_to(state, &h.currency, &p.currency).await?;
        let price = q.and_then(|q| q.price);
        let value_nok = price.zip(fx).map(|(p, f)| p * f * h.qty);
        // Without a price, count the shares at what they cost, so the total stays sensible.
        value += value_nok.unwrap_or(h.cost_nok);
        holdings.push(GameHolding {
            symbol: h.symbol.clone(),
            name: h.name.clone(),
            qty: h.qty,
            cost_nok: h.cost_nok,
            currency: h.currency.clone(),
            price,
            fx,
            value_nok,
            day_change_pct: q.and_then(|q| q.change_pct),
            stale: q.map(|q| q.stale).unwrap_or(true),
        });
    }
    let db = lock(state)?;
    // A loan is part of what you have only after it is paid back: the value is what you own.
    let loan = match &scope {
        Scope::Practice => {
            let entries = loan::entries(db.conn(), p.id)?;
            let v = loan::view(&loan::state(&entries, t), &entries, value, t);
            value -= v.owed;
            Some(v)
        }
        Scope::League(_) => None,
    };
    let day = today().to_string();
    let (history, chain_ok, league) = match &scope {
        Scope::Practice => {
            game::record_value(db.conn(), p.id, &day, value)?;
            (game::values(db.conn(), p.id)?, game::verify_chain(&id.player_id(), &p, &trades), None)
        }
        Scope::League(h) => {
            if !h.ended(t) {
                league::record_value(db.conn(), &h.id, &day, value)?;
            }
            let log = league::plain(&league::events(db.conn(), &h.id, &id.player_id())?);
            (league::values(db.conn(), &h.id)?, league::audit(h, &log).is_empty(), Some(h.id.clone()))
        }
    };
    let fee_min = game::fee_min(&p.currency);
    Ok(GameState {
        player_id: id.player_id(),
        nickname: id.nickname,
        portfolio: p,
        league,
        cash: book.cash,
        free_cash: (book.cash - reserved).max(0.0),
        reserved,
        holdings,
        realized: book.realized,
        fees: book.fees,
        value,
        trades,
        orders,
        history,
        chain_ok,
        fee_rate: game::FEE_RATE,
        fee_min,
        loan,
    })
}

#[tauri::command]
async fn game_state(state: State<'_, AppState>, league: Option<String>) -> Res<GameState> {
    game_snapshot(&state, league.as_deref()).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameQuote {
    symbol: String,
    name: String,
    /// The newest price in the data. Orders get the exchange's price afterwards, not this one.
    price: f64,
    currency: String,
    fx: f64,
    /// What the play money is counted in; fx turns the stock's currency into this.
    base: String,
    market_state: String,
    market_open: bool,
    /// About how many minutes behind the exchange the prices are, when it is open.
    delay_min: Option<i64>,
    tradable: bool,
    reason: Option<String>,
    /// Shares we own and have not already put up for sale in an open order.
    owned: f64,
    /// Cash not already promised to open buy orders.
    cash: f64,
    whole_shares: bool,
}

/// Estimated cost per share in kroner of each open buy order, to hold back cash for them.
async fn open_order_estimates(state: &AppState, open: &[orders::OrderView], base: &str) -> Res<HashMap<String, f64>> {
    let mut out = HashMap::new();
    let market: Vec<String> = open.iter().filter(|o| o.state == "open" && o.side == "buy").map(|o| o.symbol.clone()).collect();
    if market.is_empty() {
        return Ok(out);
    }
    for q in fetch_quotes(state, market, false).await? {
        if let (Some(p), Some(f)) = (q.price, fx_to(state, &q.currency, base).await?) {
            out.insert(q.symbol, p * f);
        }
    }
    Ok(out)
}

fn order_estimate(o: &orders::OrderView, est: &HashMap<String, f64>, fx: &HashMap<String, f64>) -> f64 {
    let f = fx.get(&o.currency).copied().unwrap_or(1.0);
    if o.otype == "limit" {
        o.limit * f
    } else {
        est.get(&o.symbol).copied().unwrap_or(o.limit * f)
    }
}

/// The newest price, whether it can be traded, and what we have to trade with.
async fn game_price(state: &AppState, symbol: &str, league_id: Option<&str>) -> Res<GameQuote> {
    let q = yahoo::quote_batch(&state.net, &[symbol.to_string()])
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .ok_or("Could not find the price right now")?;
    let price = q.price.filter(|p| *p > 0.0 && p.is_finite()).ok_or("Could not find the price right now")?;
    // What the play money is counted in: the practice portfolio's currency or the league's.
    let base = {
        let db = lock(state)?;
        match scope_of(&db, league_id)? {
            Scope::Practice => game::active_portfolio(db.conn(), now())?.currency,
            Scope::League(h) => h.currency,
        }
    };
    let fx = fx_to(state, &q.currency, &base).await?.ok_or("Could not find the exchange rate right now")?;
    let crypto = q.quote_type == "CRYPTOCURRENCY";
    let t = now();
    let open = q.market_state == "open" || crypto;
    let mut reason = match q.quote_type.as_str() {
        "EQUITY" | "ETF" | "CRYPTOCURRENCY" => None,
        "INDEX" => Some("An index is an average of many stocks and cannot be bought directly. Funds that follow the index (index funds/ETFs) can be bought.".to_string()),
        "FUTURE" => Some("Commodity contracts (futures) are not part of the game. They use leverage and expire, and are not suited for beginners.".to_string()),
        "CURRENCY" => Some("Currencies cannot be traded in the game.".to_string()),
        _ => Some("This type of security cannot be traded in the game.".to_string()),
    };
    let (mut owned, mut cash, open_orders) = {
        let db = lock(state)?;
        let me = game::identity(db.conn(), t)?;
        let scope = scope_of(&db, league_id)?;
        if let Scope::League(h) = &scope {
            if h.ended(t) {
                reason = Some("The league has ended, so you can no longer trade in it.".into());
            }
        }
        let (p, trades, os) = scope_book(&db, &scope, &me, t)?;
        let book = game::Book::from_trades(p.cash_base(), &trades);
        (book.holdings.iter().find(|h| h.symbol == q.symbol).map(|h| h.qty).unwrap_or(0.0), book.cash, os)
    };
    let est = open_order_estimates(state, &open_orders, &base).await?;
    let mut fxs = HashMap::new();
    for o in open_orders.iter().filter(|o| o.state == "open") {
        if !fxs.contains_key(&o.currency) {
            fxs.insert(o.currency.clone(), fx_to(state, &o.currency, &base).await?.unwrap_or(1.0));
        }
    }
    let (held_cash, held_shares) = orders::reserved(&open_orders, &q.symbol, &base, |o| order_estimate(o, &est, &fxs));
    cash -= held_cash;
    owned -= held_shares;
    let delay_min = q.market_time.filter(|_| open && !crypto).map(|m| ((t - m) / 60).max(0));
    Ok(GameQuote {
        symbol: q.symbol,
        name: q.name,
        price,
        currency: q.currency,
        fx,
        base,
        market_state: q.market_state.to_string(),
        market_open: open,
        delay_min,
        tradable: reason.is_none(),
        reason,
        owned: owned.max(0.0),
        cash,
        whole_shares: !crypto,
    })
}

#[tauri::command]
async fn game_quote(state: State<'_, AppState>, symbol: String, league: Option<String>) -> Res<GameQuote> {
    let symbol = validate::symbol(&symbol)?;
    game_price(&state, &symbol, league.as_deref()).await
}

/// Places an order. Practice orders are stored right away; league orders are first witnessed by
/// another member online, then signed into our log and shared. The price comes later.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn game_order(
    state: State<'_, AppState>,
    symbol: String,
    side: String,
    qty: f64,
    otype: String,
    limit: Option<f64>,
    days: Option<i64>,
    league: Option<String>,
) -> Res<GameState> {
    let symbol = validate::symbol(&symbol)?;
    if side != "buy" && side != "sell" {
        return Err("Unknown order type".into());
    }
    if otype != "market" && otype != "limit" {
        return Err("Unknown order type".into());
    }
    if !qty.is_finite() || qty <= 0.0 || qty > 1e9 {
        return Err("The quantity must be a positive number".into());
    }
    let limit = if otype == "limit" {
        let l = limit.filter(|l| l.is_finite() && *l > 0.0 && *l < 1e9).ok_or("Enter a limit price above 0")?;
        (l * 1e4).round() / 1e4
    } else {
        0.0
    };
    let days = days.unwrap_or(1).clamp(1, orders::MAX_VALID_DAYS);
    let league = league.filter(|l| !l.is_empty());
    let q = game_price(&state, &symbol, league.as_deref()).await?;
    if let Some(r) = q.reason {
        return Err(r);
    }
    if league.is_none() && side == "buy" && loan_blocks_buying(&state).await? {
        return Err("Your loan has to be paid back before you can buy more. Sell shares or pay back with cash.".into());
    }
    let qty = if q.whole_shares {
        if qty.fract() != 0.0 {
            return Err("Shares are bought in whole numbers".into());
        }
        qty
    } else {
        (qty * 1e8).round() / 1e8
    };
    // Check against what is free now, at the newest price (or the limit).
    let unit = if otype == "limit" { limit * q.fx } else { q.price * q.fx };
    if side == "buy" {
        let cost = qty * unit + game::fee_for(qty * unit, &q.base);
        if cost > q.cash + 1e-6 {
            return Err(format!("You do not have enough free cash. The order costs about {} {:.0} including brokerage, and you have {} {:.0} free.", q.base, cost, q.base, q.cash.max(0.0)));
        }
    } else if qty > q.owned + 1e-9 {
        return Err(format!("You only have {} available to sell.", game::trim_qty(q.owned)));
    }
    let t = now();
    let valid_to = if otype == "limit" { t + days * 86_400 } else { t + orders::MARKET_VALID };
    let new = orders::NewOrder { symbol, name: q.name, side, qty, otype, limit, valid_to, currency: q.currency };
    let target = {
        let db = lock(&state)?;
        match scope_of(&db, league.as_deref())? {
            Scope::Practice => {
                let p = game::active_portfolio(db.conn(), t)?;
                orders::add_practice(db.conn(), p.id, &new, t)?;
                None
            }
            Scope::League(h) => Some((h, game::identity(db.conn(), t)?)),
        }
    };
    if let Some((h, me)) = target {
        let ev = league::Event {
            kind: "order".into(),
            ts: t,
            symbol: new.symbol,
            name: new.name,
            side: new.side,
            qty: new.qty,
            otype: new.otype,
            limit: new.limit,
            valid_to: new.valid_to,
            currency: new.currency,
            ..Default::default()
        };
        witness_and_append(&state, &h, &me, ev).await?;
    }
    // A market order on an exchange without delay may be ready at once.
    let _ = run_orders(&state).await;
    game_snapshot(&state, league.as_deref()).await
}

/// Gets a witness for one of our league events, then signs, stores and shares it. With nobody
/// else online, a public clock stamps the order instead; it is shared as soon as someone is.
async fn witness_and_append(state: &AppState, h: &league::Header, me: &game::Identity, mut ev: league::Event) -> Res<league::Event> {
    let player = me.player_id();
    let sig = league::sign_intent(me, &h.id, &ev);
    match state.p2p.witness(&h.id, &player, &ev, &sig).await {
        Ok((witness, at, w_sig)) => (ev.witness, ev.w_at, ev.w_sig) = (witness, at, w_sig),
        Err(_) => {
            let (token, at, _) = tsa::stamp(&league::intent_digest(&h.id, &player, &ev)).await?;
            if (at - ev.ts).abs() > league::WITNESS_WINDOW {
                return Err("Your computer's clock is off by more than two minutes. Set the clock (in Windows: Settings → Time & language → Sync now) and try again.".into());
            }
            (ev.w_at, ev.tsa) = (at, data_encoding::BASE64.encode(&token));
        }
    }
    let ev = league::append(lock(state)?.conn_mut(), me, h, ev, now())?;
    state.p2p.publish(&h.id, &player, &ev).await;
    Ok(ev)
}

/// Takes back an open limit order. In a league this is witnessed too, so nobody can take an
/// order back after seeing that it went badly.
#[tauri::command]
async fn game_cancel(state: State<'_, AppState>, id: i64, league: Option<String>) -> Res<GameState> {
    let league = league.filter(|l| !l.is_empty());
    let t = now();
    // Fill first anything that is already due, so a cancel cannot undo a trade that happened.
    let _ = run_orders(&state).await;
    let target = {
        let db = lock(&state)?;
        let me = game::identity(db.conn(), t)?;
        let scope = scope_of(&db, league.as_deref())?;
        let (_, _, os) = scope_book(&db, &scope, &me, t)?;
        let o = os.into_iter().find(|o| o.id == id).ok_or("Order not found")?;
        if o.state != "open" {
            return Err("The order has already been filled or closed".into());
        }
        if o.otype != "limit" {
            return Err("A market order cannot be cancelled. It has been sent and is only waiting for the price.".into());
        }
        match scope {
            Scope::Practice => {
                orders::close_practice(db.conn(), id, "cancelled", t, 0.0, 0.0, "Du trakk ordren tilbake.")?;
                None
            }
            Scope::League(h) => Some((h, me, o)),
        }
    };
    if let Some((h, me, o)) = target {
        let ev = league::Event {
            kind: "cancel".into(),
            ts: t,
            of: o.id,
            symbol: o.symbol,
            name: o.name,
            side: o.side,
            currency: o.currency,
            ..Default::default()
        };
        witness_and_append(&state, &h, &me, ev).await?;
    }
    game_snapshot(&state, league.as_deref()).await
}

/// One-minute bars from a time until now, and how far the data reaches.
async fn minute_bars(state: &AppState, symbol: &str, from: i64) -> Option<(Vec<Candle>, i64)> {
    let to = now();
    // Yahoo keeps one-minute data for a limited time; a week is always there.
    let from = from.max(to - orders::MAX_VALID_DAYS * 86_400) - 120;
    let d = yahoo::chart_period(&state.net, symbol, from, to + 60, "1m").await.ok()?;
    let data_time = d.meta.market_time?;
    Some((d.candles, data_time))
}

/// Kroner per unit of a currency for trades at a time: the close of the day before. Fixed and
/// the same for everyone, so other apps can check it.
async fn fx_for_trade(state: &AppState, cur: &str, at: i64) -> Option<f64> {
    let (base, divisor) = match cur {
        "GBp" | "GBX" => ("GBP".to_string(), 100.0),
        "ZAc" => ("ZAR".to_string(), 100.0),
        "ILA" => ("ILS".to_string(), 100.0),
        c => (c.to_ascii_uppercase(), 1.0),
    };
    if base == "NOK" {
        return Some(1.0 / divisor);
    }
    let day = at.div_euclid(86_400);
    let key = format!("{base}@{day}");
    if let Ok(Some((r, _))) = lock(state).ok()?.get_snapshot::<f64>("fx_day", &key) {
        return Some(r / divisor);
    }
    let bars = yahoo::chart_period(&state.net, &format!("{base}NOK=X"), at - 10 * 86_400, at, "1d").await.ok()?.candles;
    let r = bars.iter().rfind(|c| c.t + 86_400 <= day * 86_400 + 3 * 3600).map(|c| c.c)?;
    lock(state).ok()?.put_snapshot("fx_day", &key, &r, now()).ok()?;
    Some(r / divisor)
}

/// Units of `base` per unit of `cur` for trades at a time, from the same fixed day rates.
async fn fx_for_trade_to(state: &AppState, cur: &str, base: &str, at: i64) -> Option<f64> {
    let a = fx_for_trade(state, cur, at).await?;
    let b = if base == "NOK" { 1.0 } else { fx_for_trade(state, base, at).await? };
    (b > 0.0).then(|| a / b)
}

/// An open order of ours, from either portfolio kind.
struct Pending {
    league: Option<league::Header>,
    /// The currency the portfolio counts in.
    base: String,
    o: orders::OrderView,
}

/// Fills our open orders whose price is now in the exchange's data. Runs in the background
/// every half minute, and right after an order. Returns true if anything changed.
async fn run_orders(state: &AppState) -> Res<bool> {
    let t = now();
    let (me, pending) = {
        let db = lock(state)?;
        let me = game::identity(db.conn(), t)?;
        let mut v = Vec::new();
        let (pf, _, os) = scope_book(&db, &Scope::Practice, &me, t)?;
        v.extend(os.into_iter().filter(|o| o.state == "open").map(|o| Pending { league: None, base: pf.currency.clone(), o }));
        for h in league::headers(db.conn())? {
            let (_, _, os) = scope_book(&db, &Scope::League(h.clone()), &me, t)?;
            v.extend(os.into_iter().filter(|o| o.state == "open").map(|o| Pending { league: Some(h.clone()), base: h.currency.clone(), o }));
        }
        (me, v)
    };
    if pending.is_empty() {
        return Ok(false);
    }
    let mut by_symbol: HashMap<String, Vec<Pending>> = HashMap::new();
    for p in pending {
        by_symbol.entry(p.o.symbol.clone()).or_default().push(p);
    }
    let mut changed = false;
    let mut to_publish = Vec::new();
    for (symbol, list) in by_symbol {
        let from = list.iter().map(|p| p.o.ts).min().unwrap_or(t);
        let Some((bars, data_time)) = minute_bars(state, &symbol, from).await else { continue };
        for p in list {
            let o = &p.o;
            let spec = orders::Spec { side: &o.side, otype: &o.otype, limit: o.limit, from: o.ts, valid_to: o.valid_to };
            match orders::evaluate(&spec, &bars, data_time) {
                orders::Fill::Waiting => {}
                orders::Fill::Expired => {
                    if p.league.is_none() {
                        orders::close_practice(lock(state)?.conn(), o.id, "expired", data_time, 0.0, 0.0, "The price never reached the limit before the order expired.")?;
                        changed = true;
                    }
                }
                orders::Fill::At { at, price } => {
                    let Some(fx) = fx_for_trade_to(state, &o.currency, &p.base, at).await else { continue };
                    let whole = o.qty.fract() == 0.0;
                    let mut db = lock(state)?;
                    match &p.league {
                        None => {
                            let pf = practice_portfolio(&db, t)?;
                            let book = game::Book::from_trades(pf.cash_base(), &game::trades(db.conn(), pf.id)?);
                            let qty = if o.side == "buy" {
                                orders::fit_qty(o.qty, price * fx, book.cash, whole, &pf.currency)
                            } else {
                                o.qty.min(book.holdings.iter().find(|h| h.symbol == o.symbol).map(|h| h.qty).unwrap_or(0.0))
                            };
                            if qty <= 0.0 {
                                orders::close_practice(db.conn(), o.id, "cancelled", at, 0.0, price, "You did not have enough money at the price the order got.")?;
                            } else {
                                let order = game::Order { symbol: o.symbol.clone(), name: o.name.clone(), side: o.side.clone(), qty, price, currency: o.currency.clone(), fx };
                                game::place(db.conn_mut(), &me, &pf, order, at)?;
                                let note = if qty < o.qty { "The price rose, so there was only money for part of the order." } else { "" };
                                orders::close_practice(db.conn(), o.id, "filled", at, qty, price, note)?;
                            }
                        }
                        Some(h) => {
                            let log = league::plain(&league::events(db.conn(), &h.id, &me.player_id())?);
                            let book = game::Book::from_trades(h.cash, &league::trades(&log));
                            let qty = if o.side == "buy" { orders::fit_qty(o.qty, price * fx, book.cash, whole, &h.currency) } else { o.qty };
                            let base = league::Event {
                                of: o.id,
                                symbol: o.symbol.clone(),
                                name: o.name.clone(),
                                side: o.side.clone(),
                                currency: o.currency.clone(),
                                price,
                                fx,
                                ..Default::default()
                            };
                            let ev = if qty <= 0.0 {
                                league::Event { kind: "cancel".into(), ts: at, ..base }
                            } else {
                                let amount = qty * price * fx;
                                league::Event { kind: "fill".into(), ts: at, qty, fee: game::fee_for(amount, &h.currency), ..base }
                            };
                            let ev = league::append(db.conn_mut(), &me, h, ev, t)?;
                            to_publish.push((h.id.clone(), ev));
                        }
                    }
                    changed = true;
                }
            }
        }
    }
    for (lid, ev) in to_publish {
        state.p2p.publish(&lid, &me.player_id(), &ev).await;
    }
    Ok(changed)
}

#[tauri::command]
fn game_rename(state: State<'_, AppState>, nickname: String) -> Res<()> {
    let name = validate::nickname(&nickname)?;
    let db = lock(&state)?;
    game::identity(db.conn(), now())?;
    game::set_nickname(db.conn(), &name)
}

/// True when the practice loan is overdue or in a margin call.
async fn loan_blocks_buying(state: &AppState) -> Res<bool> {
    let owes = {
        let db = lock(state)?;
        let p = game::active_portfolio(db.conn(), now())?;
        loan::state(&loan::entries(db.conn(), p.id)?, now()).owed() > 0.005
    };
    if !owes {
        return Ok(false);
    }
    let g = game_snapshot(state, None).await?;
    Ok(g.loan.map(|l| l.status == "call" || l.status == "overdue").unwrap_or(false))
}

/// Borrows play money for the practice portfolio, up to what the rules allow right now.
#[tauri::command]
async fn game_borrow(state: State<'_, AppState>, amount: f64) -> Res<GameState> {
    if !amount.is_finite() || amount < 1.0 {
        return Err("Enter an amount to borrow".into());
    }
    let amount = (amount * 100.0).round() / 100.0;
    let g = game_snapshot(&state, None).await?;
    let l = g.loan.ok_or("Loans are only for the practice portfolio")?;
    if l.status != "ok" {
        return Err("You cannot borrow more while the loan is being called in.".into());
    }
    if amount > l.can_borrow + 0.005 {
        return Err(format!("You can borrow at most {} {:.0} right now.", g.portfolio.currency, l.can_borrow));
    }
    {
        let db = lock(&state)?;
        let p = game::active_portfolio(db.conn(), now())?;
        loan::add(db.conn(), p.id, now(), "borrow", amount, false)?;
    }
    game_snapshot(&state, None).await
}

/// Pays back the practice loan from cash: all of it, or an amount.
#[tauri::command]
async fn game_repay(state: State<'_, AppState>, amount: Option<f64>) -> Res<GameState> {
    let g = game_snapshot(&state, None).await?;
    let l = g.loan.ok_or("Loans are only for the practice portfolio")?;
    if l.owed < 0.005 {
        return Err("You have no loan to pay back".into());
    }
    let amount = match amount {
        Some(a) if a.is_finite() && a > 0.0 => ((a * 100.0).round() / 100.0).min(l.owed),
        Some(_) => return Err("Enter an amount to pay back".into()),
        None => l.owed,
    };
    if amount > g.free_cash + 0.005 {
        return Err(format!("You only have {} {:.0} in cash. Sell some shares first.", g.portfolio.currency, g.free_cash));
    }
    {
        let db = lock(&state)?;
        let p = game::active_portfolio(db.conn(), now())?;
        loan::add(db.conn(), p.id, now(), "repay", amount, false)?;
    }
    game_snapshot(&state, None).await
}

/// What a broker does with a loan in trouble: when it is overdue, or what is owed has grown
/// too large next to the shares, cash pays it back first, and shares are sold for the rest.
/// Runs in the background with the order check.
async fn enforce_loan(state: &AppState) -> Res<()> {
    let t = now();
    let owes = {
        let db = lock(state)?;
        let p = game::active_portfolio(db.conn(), t)?;
        loan::state(&loan::entries(db.conn(), p.id)?, t).owed() > 0.005
    };
    if !owes {
        return Ok(());
    }
    let g = game_snapshot(state, None).await?;
    let Some(l) = g.loan.as_ref() else { return Ok(()) };
    let assets = g.value + l.owed;
    let mut need = loan::needed(l, assets);
    if need < 0.01 {
        return Ok(());
    }
    let db = lock(state)?;
    let p = practice_portfolio(&db, t)?;
    let open = orders::practice_orders(db.conn(), p.id)?;
    // Cash promised to open buy orders is not touched; those orders are cancelled instead.
    for o in open.iter().filter(|o| o.state == "open" && o.side == "buy") {
        orders::close_practice(db.conn(), o.id, "cancelled", t, 0.0, 0.0, "Cancelled by the broker: the loan had to be paid back first.")?;
    }
    let pay = g.cash.min(need);
    if pay >= 0.01 {
        loan::add(db.conn(), p.id, t, "repay", (pay * 100.0).floor() / 100.0, true)?;
        need -= pay;
    }
    // Sell shares for the rest, biggest holdings first, unless sales are already on their way.
    if need < 1.0 || open.iter().any(|o| o.state == "open" && o.side == "sell") {
        return Ok(());
    }
    let mut holdings: Vec<&GameHolding> = g.holdings.iter().filter(|x| x.qty > 0.0).collect();
    holdings.sort_by(|a, b| b.value_nok.unwrap_or(b.cost_nok).total_cmp(&a.value_nok.unwrap_or(a.cost_nok)));
    // A little extra for brokerage and prices moving before the sale.
    let mut left = need * 1.03 + game::fee_min(&p.currency);
    for x in holdings {
        if left <= 0.0 {
            break;
        }
        let value = x.value_nok.unwrap_or(x.cost_nok);
        if value <= 0.0 {
            continue;
        }
        let per = value / x.qty;
        let whole = x.qty.fract() == 0.0;
        let mut qty = (left / per).min(x.qty);
        qty = if whole { qty.ceil().min(x.qty) } else { (qty * 1e8).ceil() / 1e8 };
        let o = orders::NewOrder {
            symbol: x.symbol.clone(),
            name: x.name.clone(),
            side: "sell".into(),
            qty,
            otype: "market".into(),
            limit: 0.0,
            valid_to: t + orders::MARKET_VALID,
            currency: x.currency.clone(),
        };
        let id = orders::add_practice(db.conn(), p.id, &o, t)?;
        orders::set_note(db.conn(), id, "Sold by the broker to pay back the loan.")?;
        left -= qty * per;
    }
    Ok(())
}

#[tauri::command]
fn game_restart(state: State<'_, AppState>, currency: String, cash: f64) -> Res<()> {
    let db = lock(&state)?;
    game::new_portfolio(db.conn(), now(), &currency, cash).map(|_| ())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LeagueInfo {
    id: String,
    name: String,
    start: i64,
    end: i64,
    ended: bool,
    members: usize,
    online: usize,
    mine: bool,
    cash: f64,
    currency: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Leagues {
    leagues: Vec<LeagueInfo>,
    /// Other players online across all leagues, each counted once.
    online: usize,
    network: bool,
}

fn league_infos(db: &Db, t: i64) -> Res<Leagues> {
    let me = game::identity(db.conn(), t)?.player_id();
    let mut seen = std::collections::HashSet::new();
    let mut leagues = Vec::new();
    for h in league::headers(db.conn())? {
        let members = league::members(db.conn(), &h.id)?;
        let online: Vec<&league::Member> = members.iter().filter(|m| m.player != me && t - m.last_seen < league::ONLINE_SECS).collect();
        seen.extend(online.iter().map(|m| m.player.clone()));
        leagues.push(LeagueInfo {
            id: h.id.clone(),
            name: h.name.clone(),
            start: h.start,
            end: h.end,
            ended: h.ended(t),
            members: members.len(),
            online: online.len(),
            mine: h.creator == me,
            cash: h.cash,
            currency: h.currency.clone(),
        });
    }
    Ok(Leagues { leagues, online: seen.len(), network: false })
}

#[tauri::command]
async fn league_list(state: State<'_, AppState>) -> Res<Leagues> {
    let mut l = league_infos(&*lock(&state)?, now())?;
    l.network = state.p2p.running().await;
    Ok(l)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn league_create(app: tauri::AppHandle, state: State<'_, AppState>, name: String, days: i64, currency: String, cash: f64) -> Res<String> {
    let id = {
        let db = lock(&state)?;
        let t = now();
        let me = game::identity(db.conn(), t)?;
        let node = p2p::node_id(&league::net_secret(db.conn())?);
        league::create(db.conn(), &me, &node, &name, days, &currency, cash, t)?.id
    };
    state.p2p.join(&app, &id, Vec::new()).await?;
    Ok(id)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InvitePreview {
    name: String,
    start: i64,
    end: i64,
    cash: f64,
    currency: String,
}

#[tauri::command]
fn league_peek(code: String) -> Res<InvitePreview> {
    let (h, _) = league::parse_invite(&code)?;
    Ok(InvitePreview { name: h.name, start: h.start, end: h.end, cash: h.cash, currency: h.currency })
}

#[tauri::command]
async fn league_join(app: tauri::AppHandle, state: State<'_, AppState>, code: String) -> Res<String> {
    let (h, nodes) = league::parse_invite(&code)?;
    {
        let db = lock(&state)?;
        let t = now();
        let me = game::identity(db.conn(), t)?;
        let node = p2p::node_id(&league::net_secret(db.conn())?);
        league::join(db.conn(), &me, &node, &h, t)?;
    }
    state.p2p.join(&app, &h.id, nodes).await?;
    Ok(h.id)
}

/// An invite anyone in the league can share. It carries our address and those of the
/// members seen most recently, so the new player has several apps to connect to.
#[tauri::command]
fn league_invite(state: State<'_, AppState>, id: String) -> Res<String> {
    let db = lock(&state)?;
    let h = league::header(db.conn(), &id)?.ok_or("League not found")?;
    let me = p2p::node_id(&league::net_secret(db.conn())?);
    let mut members = league::members(db.conn(), &id)?;
    members.sort_by_key(|m| std::cmp::Reverse(m.last_seen));
    let mut nodes = vec![me.clone()];
    nodes.extend(members.into_iter().map(|m| m.node).filter(|n| *n != me).take(3));
    Ok(league::invite(&h, &nodes))
}

#[tauri::command]
async fn league_leave(state: State<'_, AppState>, id: String) -> Res<()> {
    state.p2p.leave(&id).await;
    league::leave(lock(&state)?.conn(), &id)?;
    if league::headers(lock(&state)?.conn())?.is_empty() {
        state.p2p.shutdown().await;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BoardRow {
    player: String,
    nickname: String,
    me: bool,
    online: bool,
    last_seen: i64,
    joined: i64,
    value: f64,
    return_pct: f64,
    trades: usize,
    holdings: usize,
    best: Option<(String, f64)>,
    issues: Vec<String>,
    unchecked: usize,
    open_orders: usize,
    /// Orders made while nobody else was online, with a public timestamp.
    solo_orders: usize,
    /// Of those, how many reached this app more than 15 minutes after they were made.
    shared_late: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Board {
    league: LeagueInfo,
    rows: Vec<BoardRow>,
    neighbors: usize,
    network: bool,
}

/// Daily bars for a symbol around some times, from Yahoo, or None if it cannot be reached.
async fn daily_bars(state: &AppState, symbol: &str, from: i64, to: i64) -> Option<Vec<Candle>> {
    yahoo::chart_period(&state.net, symbol, from - 4 * 86_400, to + 2 * 86_400, "1d").await.ok().map(|d| d.candles)
}

/// True if a price fits the day's range (with some slack).
fn fits_day(bars: &[Candle], ts: i64, price: f64, slack: f64) -> bool {
    bars.iter()
        .filter(|c| (c.t - ts).abs() < 2 * 86_400)
        .any(|c| price >= c.l.min(c.c) * (1.0 - slack) && price <= c.h.max(c.c) * (1.0 + slack))
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    b > 0.0 && ((a - b) / b).abs() <= rel
}

/// Works out, from the exchange's own data, what other players' orders should have given, and
/// checks their fills and cancels against it. Done a few symbols at a time; what cannot be
/// checked yet is tried again later.
async fn check_league(state: &AppState, id: &str, me: &str) -> Res<()> {
    let t = now();
    let base = league::header(lock(state)?.conn(), id)?.ok_or("League not found")?.currency;
    struct Todo {
        player: String,
        order: league::Event,
    }
    let todo: Vec<Todo> = {
        let db = lock(state)?;
        let mut v = Vec::new();
        for m in league::members(db.conn(), id)? {
            if m.player == me {
                continue;
            }
            let ex = league::expects(db.conn(), id, &m.player)?;
            let log = league::events(db.conn(), id, &m.player)?;
            for s in &log {
                let known = ex.get(&s.ev.seq).map(|x| x.state != "waiting").unwrap_or(false);
                // Work it out again when a fill or cancel for it has arrived since.
                let unchecked = log.iter().any(|c| c.ev.of == s.ev.seq && c.ev.kind != "order" && c.check.is_empty());
                if s.ev.kind == "order" && (!known || unchecked) {
                    v.push(Todo { player: m.player.clone(), order: s.ev.clone() });
                }
            }
        }
        v
    };
    let mut by_symbol: HashMap<String, Vec<Todo>> = HashMap::new();
    for x in todo {
        by_symbol.entry(x.order.symbol.clone()).or_default().push(x);
    }
    for (symbol, list) in by_symbol.into_iter().take(15) {
        let from = list.iter().map(|x| x.order.w_at).min().unwrap_or(t);
        if t - from > 25 * 86_400 {
            // Too old for one-minute data: fall back to the day's range.
            for x in &list {
                let Some(bars) = daily_bars(state, &symbol, x.order.w_at, x.order.valid_to.min(t)).await else { continue };
                let db = lock(state)?;
                for s in league::events(db.conn(), id, &x.player)?.into_iter().filter(|s| s.ev.of == x.order.seq && s.ev.kind == "fill") {
                    let ok = fits_day(&bars, s.ev.ts, s.ev.price, 0.01);
                    league::set_check(db.conn(), id, &x.player, s.ev.seq, if ok { "ok" } else { "bad" })?;
                }
                league::set_expect(db.conn(), id, &x.player, x.order.seq, &league::Expect { state: "old".into(), at: 0, price: 0.0, fx: 0.0 })?;
            }
            continue;
        }
        let Some((bars, data_time)) = minute_bars(state, &symbol, from).await else { continue };
        for x in list {
            let o = &x.order;
            let spec = orders::Spec { side: &o.side, otype: &o.otype, limit: o.limit, from: o.w_at, valid_to: o.valid_to };
            let expect = match orders::evaluate(&spec, &bars, data_time) {
                orders::Fill::Waiting => continue,
                orders::Fill::Expired => league::Expect { state: "expired".into(), at: data_time, price: 0.0, fx: 0.0 },
                orders::Fill::At { at, price } => {
                    let Some(fx) = fx_for_trade_to(state, &o.currency, &base, at).await else { continue };
                    league::Expect { state: "fill".into(), at, price, fx }
                }
            };
            let db = lock(state)?;
            league::set_expect(db.conn(), id, &x.player, o.seq, &expect)?;
            // Check what the player wrote for this order against it.
            for s in league::events(db.conn(), id, &x.player)?.into_iter().filter(|s| s.ev.of == o.seq) {
                let v = &s.ev;
                let ok = match (v.kind.as_str(), !v.confirmed(), expect.state.as_str()) {
                    // A fill or a "not enough cash" drop must have the price and time of the data.
                    ("fill", _, "fill") | ("cancel", true, "fill") => {
                        close(v.price, expect.price, 0.005) && close(v.fx, expect.fx, 0.005) && (v.ts - expect.at).abs() <= 120
                    }
                    ("fill", _, _) | ("cancel", true, _) => false,
                    // Taking back a limit order is fine only before the price got there.
                    ("cancel", false, "fill") => v.w_at <= expect.at + 60,
                    _ => true,
                };
                league::set_check(db.conn(), id, &x.player, v.seq, if ok { "ok" } else { "bad" })?;
            }
        }
    }
    Ok(())
}

/// Close on or before a time, for valuing a league that has ended.
async fn close_at(state: &AppState, symbol: &str, at: i64) -> Option<f64> {
    let key = format!("{symbol}@{at}");
    if let Ok(Some((p, _))) = lock(state).ok()?.get_snapshot::<f64>("league_close", &key) {
        return Some(p);
    }
    let bars = yahoo::chart_period(&state.net, symbol, at - 10 * 86_400, at + 86_400, "1d").await.ok()?.candles;
    let p = bars.iter().rfind(|c| c.t <= at).map(|c| c.c)?;
    lock(state).ok()?.put_snapshot("league_close", &key, &p, now()).ok()?;
    Some(p)
}

/// A player's trades as the league counts them: the fills they wrote, plus fills their app has
/// not written yet but which the exchange's data says happened. Nobody can dodge a bad trade
/// by keeping their app closed.
fn counted_trades(h: &league::Header, log: &[league::Event], ex: &HashMap<i64, league::Expect>) -> Vec<game::Trade> {
    let mut out = league::trades(log);
    let closed: std::collections::HashSet<i64> = log.iter().filter(|v| v.kind != "order").map(|v| v.of).collect();
    let mut due: Vec<(&league::Event, &league::Expect)> = log
        .iter()
        .filter(|v| v.kind == "order" && !closed.contains(&v.seq))
        .filter_map(|v| ex.get(&v.seq).filter(|x| x.state == "fill").map(|x| (v, x)))
        .collect();
    due.sort_by_key(|(_, x)| x.at);
    for (o, x) in due {
        let book = game::Book::from_trades(h.cash, &out);
        let qty = if o.side == "buy" {
            orders::fit_qty(o.qty, x.price * x.fx, book.cash, o.qty.fract() == 0.0, &h.currency)
        } else {
            o.qty.min(book.holdings.iter().find(|h| h.symbol == o.symbol).map(|h| h.qty).unwrap_or(0.0))
        };
        if qty > 0.0 {
            let amount = qty * x.price * x.fx;
            out.push(game::Trade {
                seq: o.seq,
                ts: x.at,
                symbol: o.symbol.clone(),
                name: o.name.clone(),
                side: o.side.clone(),
                qty,
                price: x.price,
                currency: o.currency.clone(),
                fx: x.fx,
                fee: game::fee_for(amount, &h.currency),
                prev: String::new(),
                hash: String::new(),
                sig: String::new(),
            });
        }
    }
    out
}

#[tauri::command]
async fn league_board(state: State<'_, AppState>, id: String) -> Res<Board> {
    let t = now();
    let (me, h) = {
        let db = lock(&state)?;
        (game::identity(db.conn(), t)?.player_id(), league::header(db.conn(), &id)?.ok_or("League not found")?)
    };
    let _ = check_league(&state, &id, &me).await;
    let (members, logs) = {
        let db = lock(&state)?;
        let members = league::members(db.conn(), &id)?;
        let mut logs = Vec::new();
        for m in &members {
            let stored = league::events(db.conn(), &id, &m.player)?;
            let ex = if m.player == me { HashMap::new() } else { league::expects(db.conn(), &id, &m.player)? };
            logs.push((stored, ex));
        }
        (members, logs)
    };
    let counted: Vec<Vec<game::Trade>> = logs.iter().map(|(s, ex)| counted_trades(&h, &league::plain(s), ex)).collect();
    let books: Vec<game::Book> = counted.iter().map(|c| game::Book::from_trades(h.cash, c)).collect();
    let mut symbols: Vec<String> = books.iter().flat_map(|b| b.holdings.iter().map(|x| x.symbol.clone())).collect();
    symbols.sort();
    symbols.dedup();
    let ended = h.ended(t);
    let mut prices: HashMap<String, f64> = HashMap::new();
    if ended {
        for s in &symbols {
            if let Some(p) = close_at(&state, s, h.end).await {
                prices.insert(s.clone(), p);
            }
        }
    } else if !symbols.is_empty() {
        for q in fetch_quotes(&state, symbols.clone(), false).await? {
            if let Some(p) = q.price {
                prices.insert(q.symbol, p);
            }
        }
    }
    let mut fx: HashMap<String, Option<f64>> = HashMap::new();
    for b in &books {
        for x in &b.holdings {
            if !fx.contains_key(&x.currency) {
                fx.insert(x.currency.clone(), fx_to(&state, &x.currency, &h.currency).await?);
            }
        }
    }
    let mut rows = Vec::new();
    for (((m, (stored, _)), book), counted) in members.iter().zip(&logs).zip(&books).zip(&counted) {
        let mut value = book.cash;
        let mut best: Option<(String, f64)> = None;
        for x in &book.holdings {
            let v = prices.get(&x.symbol).zip(fx.get(&x.currency).copied().flatten()).map(|(p, f)| p * f * x.qty);
            let v = v.unwrap_or(x.cost_nok);
            value += v;
            let pct = if x.cost_nok > 0.0 { (v / x.cost_nok - 1.0) * 100.0 } else { 0.0 };
            if best.as_ref().map(|(_, b)| pct > *b).unwrap_or(true) {
                best = Some((x.symbol.clone(), pct));
            }
        }
        let log = league::plain(stored);
        let mut issues = league::audit(&h, &log);
        let bad_fills = stored.iter().filter(|s| s.check == "bad" && s.ev.kind == "fill").count();
        if bad_fills > 0 {
            issues.push(if bad_fills == 1 { "1 trade does not match the exchange price".to_string() } else { format!("{bad_fills} trades do not match the exchange price") });
        }
        let bad_cancels = stored.iter().filter(|s| s.check == "bad" && s.ev.kind == "cancel").count();
        if bad_cancels > 0 {
            issues.push(if bad_cancels == 1 { "1 order was cancelled after the price was reached".to_string() } else { format!("{bad_cancels} orders were cancelled after the price was reached") });
        }
        let mine = m.player == me;
        let open_orders = league::order_views(&log, t).iter().filter(|o| o.state == "open").count();
        let solo: Vec<_> = stored.iter().filter(|s| s.ev.kind == "order" && s.ev.solo()).collect();
        let shared_late = if mine { 0 } else { solo.iter().filter(|s| s.received_at - s.ev.w_at > SHARED_LATE).count() };
        rows.push(BoardRow {
            player: m.player.clone(),
            nickname: m.nickname.clone(),
            me: mine,
            online: mine || t - m.last_seen < league::ONLINE_SECS,
            last_seen: if mine { t } else { m.last_seen },
            joined: m.joined,
            value,
            return_pct: (value / h.cash - 1.0) * 100.0,
            trades: counted.len(),
            holdings: book.holdings.len(),
            best,
            issues,
            unchecked: if mine { 0 } else { stored.iter().filter(|s| s.ev.kind != "order" && s.check.is_empty()).count() },
            open_orders,
            solo_orders: solo.len(),
            shared_late,
        });
    }
    rows.sort_by(|a, b| a.issues.is_empty().cmp(&b.issues.is_empty()).reverse().then(b.return_pct.total_cmp(&a.return_pct)));
    let info = league_infos(&*lock(&state)?, t)?.leagues.into_iter().find(|l| l.id == id).ok_or("League not found")?;
    Ok(Board { league: info, rows, neighbors: state.p2p.neighbors(&id).await, network: state.p2p.running().await })
}

/// A solo order that reaches the others later than this is shown as shared late.
const SHARED_LATE: i64 = 15 * 60;

/// One line in a league's live trade log.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FeedItem {
    /// When it happened: when the order was witnessed, or the time of the trade's price.
    ts: i64,
    /// When this app got it, for the order of the list.
    seen: i64,
    nickname: String,
    me: bool,
    /// "order", "fill", "cancel" (taken back) or "nocash".
    kind: String,
    side: String,
    qty: f64,
    symbol: String,
    name: String,
    otype: String,
    limit: f64,
    price: f64,
    currency: String,
    amount_nok: f64,
    /// The order behind it was made with nobody else online, and timed by a public clock.
    solo: bool,
    /// Which public clock, for solo orders.
    clock: String,
}

#[tauri::command]
fn league_feed(state: State<'_, AppState>, id: String) -> Res<Vec<FeedItem>> {
    let db = lock(&state)?;
    let me = game::identity(db.conn(), now())?.player_id();
    let mut out = Vec::new();
    for m in league::members(db.conn(), &id)? {
        let stored = league::events(db.conn(), &id, &m.player)?;
        let solo_orders: HashMap<i64, String> = stored
            .iter()
            .filter(|s| s.ev.kind == "order" && s.ev.solo())
            .map(|s| (s.ev.seq, league::clock_name(&s.ev.tsa).to_string()))
            .collect();
        for s in stored {
            let v = s.ev;
            let clock = if v.solo() { solo_orders.get(&v.seq) } else if v.kind == "fill" { solo_orders.get(&v.of) } else { None };
            let clock = clock.cloned().or_else(|| v.solo().then(|| league::clock_name(&v.tsa).to_string()));
            let kind = match (v.kind.as_str(), !v.confirmed()) {
                ("cancel", true) => "nocash",
                (k, _) => k,
            };
            out.push(FeedItem {
                ts: if v.kind == "fill" { v.ts } else { v.w_at.max(v.ts) },
                seen: s.received_at,
                nickname: m.nickname.clone(),
                me: m.player == me,
                kind: kind.to_string(),
                side: v.side,
                qty: v.qty,
                symbol: v.symbol,
                name: v.name,
                otype: v.otype,
                limit: v.limit,
                price: v.price,
                currency: v.currency,
                amount_nok: v.qty * v.price * v.fx,
                solo: clock.is_some(),
                clock: clock.unwrap_or_default(),
            });
        }
    }
    out.sort_by(|a, b| b.seen.cmp(&a.seen).then(b.ts.cmp(&a.ts)));
    out.truncate(300);
    Ok(out)
}

// ---------------------------------------------------------------- history

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct History {
    symbol: String,
    range: String,
    interval: String,
    candles: Vec<Candle>,
    meta: Meta,
    stale: bool,
    fetched_at: i64,
    error: Option<String>,
}

struct RangeSpec {
    range: &'static str,
    interval: &'static str,
    prepost: bool,
    /// How far back from the newest stored bar to show when offline. 0 = everything.
    window: i64,
}

fn range_spec(r: &str) -> Res<RangeSpec> {
    const D: i64 = 86_400;
    let (range, interval, prepost, window) = match r {
        "1d" => ("1d", "2m", true, 16 * 3600),
        "5d" => ("5d", "15m", true, 7 * D),
        "1mo" => ("1mo", "60m", false, 31 * D),
        "6mo" => ("6mo", "1d", false, 183 * D),
        "ytd" => ("ytd", "1d", false, -1),
        "1y" => ("1y", "1d", false, 366 * D),
        "5y" => ("5y", "1wk", false, 5 * 366 * D),
        "max" => ("max", "1mo", false, 0),
        _ => return Err("Unknown period".into()),
    };
    Ok(RangeSpec { range, interval, prepost, window })
}

fn offline_history(db: &Db, symbol: &str, range: &str, interval: &str, window: i64, err: String) -> Res<History> {
    let Some(last) = db.last_candle_time(symbol, interval)? else {
        return Err(format!("{err}. No saved prices for {symbol} yet."));
    };
    let from = match window {
        0 => 0,
        -1 => time::year_start(last),
        w => last - w,
    };
    let candles = db.candles(symbol, interval, from, last)?;
    let (meta, fetched_at) = db
        .get_snapshot::<Meta>(&format!("meta.{range}"), symbol)?
        .or(db.get_snapshot::<Meta>("meta", symbol)?)
        .unwrap_or_else(|| (Meta { symbol: symbol.to_string(), ..Default::default() }, 0));
    Ok(History {
        symbol: symbol.to_string(),
        range: range.to_string(),
        interval: interval.to_string(),
        candles,
        meta,
        stale: true,
        fetched_at,
        error: Some(err),
    })
}

fn store_chart(db: &mut Db, symbol: &str, range: &str, interval: &str, data: &mut yahoo::ChartData, t: i64) -> Res<()> {
    if is_daily(interval) {
        normalize_daily(&mut data.candles, data.meta.gmtoffset);
    }
    db.save_candles(symbol, interval, &data.candles)?;
    db.put_snapshot(&format!("meta.{range}"), symbol, &data.meta, t)?;
    db.put_snapshot("meta", symbol, &data.meta, t)?;
    Ok(())
}

#[tauri::command]
async fn history(state: State<'_, AppState>, symbol: String, range: String) -> Res<History> {
    let symbol = validate::symbol(&symbol)?;
    let spec = range_spec(&range)?;
    match yahoo::chart(&state.net, &symbol, spec.range, spec.interval, spec.prepost).await {
        Ok(mut data) => {
            let t = now();
            store_chart(&mut *lock(&state)?, &symbol, spec.range, spec.interval, &mut data, t)?;
            Ok(History {
                symbol,
                range,
                interval: spec.interval.into(),
                candles: data.candles,
                meta: data.meta,
                stale: false,
                fetched_at: t,
                error: None,
            })
        }
        Err(err) => offline_history(&*lock(&state)?, &symbol, spec.range, spec.interval, spec.window, err.to_string()),
    }
}

/// Chart for two chosen dates, with the finest bars Yahoo still has for that time.
#[tauri::command]
async fn history_custom(state: State<'_, AppState>, symbol: String, from: String, to: String) -> Res<History> {
    let symbol = validate::symbol(&symbol)?;
    let (mut f, mut t) = (validate::date(&from)?, validate::date(&to)?);
    if t < f {
        std::mem::swap(&mut f, &mut t);
    }
    let span = days_between(f, t);
    let age = days_between(f, today());
    let (interval, pad) = if span <= 7 && age <= 55 {
        ("15m", 2)
    } else if span <= 90 && age <= 700 {
        ("60m", 3)
    } else {
        ("1d", 10)
    };
    let p1 = day_start(f) - pad * 86_400;
    let p2 = (day_start(t) + (pad + 1) * 86_400).min(now());
    match yahoo::chart_period(&state.net, &symbol, p1, p2, interval).await {
        Ok(mut data) => {
            let ts = now();
            store_chart(&mut *lock(&state)?, &symbol, "custom", interval, &mut data, ts)?;
            Ok(History {
                symbol,
                range: "custom".into(),
                interval: interval.into(),
                candles: data.candles,
                meta: data.meta,
                stale: false,
                fetched_at: ts,
                error: None,
            })
        }
        Err(err) => {
            let db = lock(&state)?;
            let candles = db.candles(&symbol, interval, p1, p2)?;
            if candles.is_empty() {
                return Err(format!("{err}. No saved prices for this period."));
            }
            let (meta, fetched_at) = db
                .get_snapshot::<Meta>("meta", &symbol)?
                .unwrap_or_else(|| (Meta { symbol: symbol.clone(), ..Default::default() }, 0));
            Ok(History {
                symbol,
                range: "custom".into(),
                interval: interval.into(),
                candles,
                meta,
                stale: true,
                fetched_at,
                error: Some(err.to_string()),
            })
        }
    }
}

// ---------------------------------------------------------------- compare two dates

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CompareDay {
    date: String,
    close: f64,
    change_pct: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Comparison {
    symbol: String,
    currency: String,
    start_date: String,
    start_close: f64,
    end_date: String,
    end_close: f64,
    change: f64,
    change_pct: f64,
    high: f64,
    low: f64,
    days: Vec<CompareDay>,
    stale: bool,
    error: Option<String>,
}

fn compute_comparison(candles: &[Candle], gmtoffset: i64, from: Date, to: Date) -> Res<Comparison> {
    let dates: Vec<Date> = candles.iter().map(|c| local_date(c.t, gmtoffset)).collect();
    let end = dates.iter().rposition(|d| *d <= to).ok_or("No prices in that period")?;
    let mut start = dates.iter().rposition(|d| *d <= from).ok_or("No prices from before the start date")?;
    if start == end {
        start = start.checked_sub(1).ok_or("Trenger minst to handelsdager")?;
    }
    let (s, e) = (&candles[start], &candles[end]);
    let inner = &candles[start + 1..=end];
    let days = (start..=end)
        .map(|i| CompareDay {
            date: dates[i].to_string(),
            close: candles[i].c,
            change_pct: (i > start).then(|| (candles[i].c / candles[i - 1].c - 1.0) * 100.0),
        })
        .collect();
    Ok(Comparison {
        symbol: String::new(),
        currency: String::new(),
        start_date: dates[start].to_string(),
        start_close: s.c,
        end_date: dates[end].to_string(),
        end_close: e.c,
        change: e.c - s.c,
        change_pct: (e.c / s.c - 1.0) * 100.0,
        high: inner.iter().map(|c| c.h).fold(f64::MIN, f64::max),
        low: inner.iter().map(|c| c.l).fold(f64::MAX, f64::min),
        days,
        stale: false,
        error: None,
    })
}

#[tauri::command]
async fn compare(state: State<'_, AppState>, symbol: String, from: String, to: String) -> Res<Comparison> {
    let symbol = validate::symbol(&symbol)?;
    let (mut f, mut t) = (validate::date(&from)?, validate::date(&to)?);
    if t < f {
        std::mem::swap(&mut f, &mut t);
    }
    if f > today() {
        return Err("The start date is in the future".into());
    }
    let p1 = day_start(f) - 12 * 86_400;
    let p2 = (day_start(t) + 2 * 86_400).min(now());
    let fetched = yahoo::chart_period(&state.net, &symbol, p1, p2, "1d").await;
    let mut db = lock(&state)?;
    let (gmtoffset, currency, error) = match fetched {
        Ok(mut data) => {
            store_chart(&mut db, &symbol, "custom", "1d", &mut data, now())?;
            (data.meta.gmtoffset, data.meta.currency, None)
        }
        Err(err) => {
            let meta = db.get_snapshot::<Meta>("meta", &symbol)?.map(|(m, _)| m).unwrap_or_default();
            (meta.gmtoffset, meta.currency, Some(err.to_string()))
        }
    };
    let candles = db.candles(&symbol, "1d", p1, p2)?;
    let mut c = compute_comparison(&candles, gmtoffset, f, t).map_err(|e| match &error {
        Some(net) => format!("{net}. {e}"),
        None => e,
    })?;
    c.symbol = symbol;
    c.currency = currency;
    c.stale = error.is_some();
    c.error = error;
    Ok(c)
}

// ---------------------------------------------------------------- key figures, fx, search

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatsResult {
    stats: Option<Stats>,
    fetched_at: i64,
    stale: bool,
    error: Option<String>,
}

#[tauri::command]
async fn stats(state: State<'_, AppState>, symbol: String) -> Res<StatsResult> {
    let symbol = validate::symbol(&symbol)?;
    let res = yahoo::stats(&state.net, &symbol).await;
    let db = lock(&state)?;
    match res {
        Ok(s) => {
            let t = now();
            db.put_snapshot("stats", &symbol, &s, t)?;
            Ok(StatsResult { stats: Some(s), fetched_at: t, stale: false, error: None })
        }
        Err(err) => {
            let cached = db.get_snapshot::<Stats>("stats", &symbol)?;
            let fetched_at = cached.as_ref().map(|c| c.1).unwrap_or(0);
            Ok(StatsResult { stats: cached.map(|c| c.0), fetched_at, stale: true, error: Some(err.to_string()) })
        }
    }
}

/// Norwegian "about the company". Cached for 30 days, since it rarely changes.
#[tauri::command]
async fn company_nb(state: State<'_, AppState>, symbol: String, name: String) -> Res<company::CompanyNb> {
    let symbol = validate::symbol(&symbol)?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(120).collect();
    const MONTH: i64 = 30 * 24 * 3600;
    let (cached, stats) = {
        let db = lock(&state)?;
        (db.get_snapshot::<company::CompanyNb>("company_nb", &symbol)?, db.get_snapshot::<Stats>("stats", &symbol)?.map(|s| s.0))
    };
    if let Some((c, t)) = &cached {
        if now() - t < MONTH && !c.text.is_empty() {
            return Ok(c.clone());
        }
    }
    let mut out = company::CompanyNb::default();
    if let Some(s) = &stats {
        out.sector = company::sector_nb(&s.sector).map(String::from).unwrap_or_else(|| s.sector.clone());
        out.industry = s.industry.clone();
        out.country = company::country_nb(&s.country).map(String::from).unwrap_or_else(|| s.country.clone());
    }
    let is_company = stats.as_ref().is_some_and(|s| !s.sector.is_empty());
    if is_company && !name.trim().is_empty() {
        if let Ok(Some((text, url))) = company::wikipedia(&state.net, &name).await {
            out.text = text;
            out.source = "wikipedia".into();
            out.url = (!url.is_empty()).then_some(url);
        }
    }
    if out.text.is_empty() {
        if let Some(s) = stats.as_ref().filter(|s| !s.summary.is_empty()) {
            if let Ok(Some(t)) = company::translate(&state.net, &company::first_sentences(&s.summary, 900)).await {
                out.text = t;
                out.source = "translated".into();
            }
        }
    }
    if out.text.is_empty() {
        // Nothing new; an old cached text is still better than English.
        if let Some((c, _)) = cached {
            return Ok(c);
        }
        return Ok(out);
    }
    lock(&state)?.put_snapshot("company_nb", &symbol, &out, now())?;
    Ok(out)
}

/// How many NOK one unit of each currency is worth.
#[tauri::command]
async fn fx_rates(state: State<'_, AppState>, currencies: Vec<String>) -> Res<HashMap<String, f64>> {
    if currencies.len() > 30 {
        return Err("Too many currencies".into());
    }
    let mut out = HashMap::new();
    for cur in currencies {
        let cur = validate::currency(&cur)?;
        if let Some(r) = fx_rate(&state, &cur).await? {
            out.insert(cur, r);
        }
    }
    Ok(out)
}

/// Units of `base` per unit of `cur`, live. Goes through kroner, whose rates are cached.
async fn fx_to(state: &AppState, cur: &str, base: &str) -> Res<Option<f64>> {
    let a = fx_rate(state, cur).await?;
    let b = if base == "NOK" { Some(1.0) } else { fx_rate(state, base).await? };
    Ok(a.zip(b).filter(|(_, b)| *b > 0.0).map(|(a, b)| a / b))
}

/// Kroner per unit of a currency, live if possible, otherwise the last stored rate.
async fn fx_rate(state: &AppState, cur: &str) -> Res<Option<f64>> {
    // Some exchanges quote in minor units, e.g. GBp (pence) on London.
    let (base, divisor) = match cur {
        "GBp" | "GBX" => ("GBP".to_string(), 100.0),
        "ZAc" => ("ZAR".to_string(), 100.0),
        "ILA" => ("ILS".to_string(), 100.0),
        c => (c.to_ascii_uppercase(), 1.0),
    };
    if base == "NOK" {
        return Ok(Some(1.0 / divisor));
    }
    let pair = format!("{base}NOK=X");
    let rate = match yahoo::chart(&state.net, &pair, "1d", "1d", false).await.ok().and_then(|d| d.meta.price) {
        Some(r) => {
            lock(state)?.put_snapshot("fx", &base, &r, now())?;
            Some(r)
        }
        None => lock(state)?.get_snapshot::<f64>("fx", &base)?.map(|(r, _)| r),
    };
    Ok(rate.map(|r| r / divisor))
}

#[tauri::command]
async fn search(state: State<'_, AppState>, query: String) -> Res<Vec<SearchHit>> {
    let q = validate::search_query(&query)?;
    yahoo::search(&state.net, &q).await.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- news

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NewsResult {
    items: Vec<NewsItem>,
    stale: bool,
    error: Option<String>,
}

// ------------------------------------------------------------------ add-ons

#[tauri::command]
fn addons_list(state: State<'_, AppState>) -> Res<Vec<addons::Installed>> {
    addons::installed(lock(&state)?.conn())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    /// True when the online store answered.
    online: bool,
    /// Why the online store could not be reached, if it could not.
    error: Option<String>,
    items: Vec<addons::Listing>,
}

async fn store_index(state: &AppState) -> Res<addons::Index> {
    let url = reqwest::Url::parse(&format!("{}index.ptlindex", addons::STORE_BASE)).map_err(|_| "The store's address is not valid")?;
    let file = state.net.get(url).await.map_err(|e| format!("Could not reach the store: {e}"))?;
    let body = addons::open(&String::from_utf8_lossy(&file), addons::INDEX_CONTEXT, &addons::PUBLISHER_KEY)?;
    let ix = addons::check_index(&body)?;
    addons::accept_index_time(lock(state)?.conn(), ix.published)?;
    Ok(ix)
}

/// The store: the add-ons that come with the app, and the online store's when it answers.
/// Where both have an add-on, the newer version is listed.
#[tauri::command]
async fn addons_catalog(state: State<'_, AppState>) -> Res<Catalog> {
    let mut items = addons::built_in();
    let (mut online, mut error) = (false, None);
    if !addons::STORE_BASE.is_empty() {
        match store_index(&state).await {
            Ok(ix) => {
                online = true;
                for a in ix.addons {
                    match items.iter_mut().find(|x| x.info.id == a.info.id) {
                        Some(x) if addons::version(&x.info.version) >= addons::version(&a.info.version) => {}
                        Some(x) => *x = a,
                        None => items.push(a),
                    }
                }
            }
            Err(e) => error = Some(e),
        }
    }
    Ok(Catalog { online, error, items })
}

#[tauri::command]
async fn addon_install(state: State<'_, AppState>, id: String) -> Res<Vec<addons::Installed>> {
    let local = addons::built_in_file(&id);
    let local_version = local.as_ref().and_then(|(l, _)| addons::version(&l.info.version));
    let mut body = None;
    if !addons::STORE_BASE.is_empty() {
        if let Ok(ix) = store_index(&state).await {
            if let Some(item) = ix.addons.iter().find(|a| a.info.id == id && addons::version(&a.info.version) > local_version) {
                let url = reqwest::Url::parse(&format!("{}{}", addons::STORE_BASE, item.file)).map_err(|_| "The store's address is not valid")?;
                let file = state.net.get(url).await.map_err(|e| format!("Could not download the add-on: {e}"))?;
                if addons::sha256_hex(&file) != item.sha256.to_ascii_lowercase() {
                    return Err("The downloaded add-on does not match the store's list. It was not installed.".into());
                }
                let b = addons::open(&String::from_utf8_lossy(&file), addons::ADDON_CONTEXT, &addons::PUBLISHER_KEY)?;
                if addons::check(&b)?.id != id {
                    return Err("The downloaded add-on does not match the store's list. It was not installed.".into());
                }
                body = Some(b);
            }
        }
    }
    let body = match (body, local) {
        (Some(b), _) => b,
        (None, Some((_, file))) => addons::open(file, addons::ADDON_CONTEXT, &addons::PUBLISHER_KEY)?,
        (None, None) => return Err("That add-on is not in the store".into()),
    };
    let db = lock(&state)?;
    addons::store(db.conn(), &body, now())?;
    addons::installed(db.conn())
}

#[tauri::command]
fn addon_remove(state: State<'_, AppState>, id: String) -> Res<Vec<addons::Installed>> {
    let db = lock(&state)?;
    addons::remove(db.conn(), &id)?;
    addons::installed(db.conn())
}

#[tauri::command]
fn addon_enable(state: State<'_, AppState>, id: String, on: bool) -> Res<Vec<addons::Installed>> {
    let db = lock(&state)?;
    addons::set_enabled(db.conn(), &id, on)?;
    addons::installed(db.conn())
}

#[tauri::command]
async fn news(state: State<'_, AppState>, symbol: String, name: String, from: String, to: String, kinds: Vec<String>, edition: Option<String>) -> Res<NewsResult> {
    let symbol = validate::symbol(&symbol)?;
    let extra = match edition.as_deref() {
        None | Some("") => None,
        Some(s) => Some(news::edition(s).ok_or("Invalid news edition")?),
    };
    let name = validate::company_name(&name)?;
    let (mut f, mut t) = (validate::date(&from)?, validate::date(&to)?);
    if t < f {
        std::mem::swap(&mut f, &mut t);
    }
    let today = today();
    let mut error = None;
    for kind in kinds.iter().map(String::as_str) {
        if !matches!(kind, "media" | "company") {
            return Err("Unknown news type".into());
        }
        // Do not ask again for the same search within 15 minutes.
        let key = format!("{symbol}|{kind}|{f}|{t}|{}", edition.as_deref().unwrap_or(""));
        let recent = lock(&state)?
            .get_snapshot::<bool>("newsfetch", &key)?
            .is_some_and(|(_, at)| now() - at < 15 * 60);
        if recent {
            continue;
        }
        let before = (t < today).then(|| add_days(t, 2));
        let after = Some(add_days(f, -1));
        match news::fetch(&state.net, &name, kind, after, before, extra.as_ref()).await {
            Ok(items) => {
                let mut db = lock(&state)?;
                db.save_news(&symbol, &items)?;
                db.put_snapshot("newsfetch", &key, &true, now())?;
            }
            Err(e) => error = Some(e.to_string()),
        }
    }
    let items = lock(&state)?.news(&symbol, day_start(f) - 86_400, day_start(t) + 2 * 86_400)?;
    Ok(NewsResult { items, stale: error.is_some(), error })
}

// ---------------------------------------------------------------- lists and settings

#[tauri::command]
fn lists_get(state: State<'_, AppState>) -> Res<Vec<WatchList>> {
    lock(&state)?.lists()
}

#[tauri::command]
fn list_create(state: State<'_, AppState>, name: String) -> Res<i64> {
    lock(&state)?.list_create(&validate::list_name(&name)?)
}

#[tauri::command]
fn list_rename(state: State<'_, AppState>, id: i64, name: String) -> Res<()> {
    lock(&state)?.list_rename(id, &validate::list_name(&name)?)
}

#[tauri::command]
fn list_delete(state: State<'_, AppState>, id: i64) -> Res<()> {
    lock(&state)?.list_delete(id)
}

#[tauri::command]
fn list_add(state: State<'_, AppState>, id: i64, symbol: String) -> Res<()> {
    lock(&state)?.list_add(id, &validate::symbol(&symbol)?)
}

#[tauri::command]
fn list_remove(state: State<'_, AppState>, id: i64, symbol: String) -> Res<()> {
    lock(&state)?.list_remove(id, &validate::symbol(&symbol)?)
}

#[tauri::command]
fn list_reorder(state: State<'_, AppState>, id: i64, symbols: Vec<String>) -> Res<()> {
    lock(&state)?.list_reorder(id, &validate::symbols(&symbols)?)
}

#[tauri::command]
fn lists_reorder(state: State<'_, AppState>, ids: Vec<i64>) -> Res<()> {
    if ids.len() > 500 {
        return Err("For mange lister".into());
    }
    lock(&state)?.lists_reorder(&ids)
}

#[tauri::command]
fn setting_get(state: State<'_, AppState>, key: String) -> Res<Option<String>> {
    lock(&state)?.setting(&validate::setting_key(&key)?)
}

#[tauri::command]
fn setting_set(state: State<'_, AppState>, key: String, value: String) -> Res<()> {
    validate::setting_value(&value)?;
    lock(&state)?.set_setting(&validate::setting_key(&key)?, &value)
}

// ---------------------------------------------------------------- app

/// The window may only ever show the app itself, never an outside page.
fn navigation_allowed(url: &tauri::Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", _) => true,
        ("http" | "https", Some("tauri.localhost")) => true,
        ("http", Some("127.0.0.1")) => cfg!(debug_assertions) && url.port() == Some(1420),
        _ => false,
    }
}

/// Gives the Windows title bar the same color as the app's top bar (Windows 11).
#[cfg(windows)]
fn color_title_bar(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR};
    let Ok(hwnd) = window.hwnd() else { return };
    // COLORREF is 0x00BBGGRR.
    let set = |attr: i32, rgb: (u8, u8, u8)| {
        let colorref: u32 = (rgb.2 as u32) << 16 | (rgb.1 as u32) << 8 | rgb.0 as u32;
        // SAFETY: hwnd is this app's live window handle and the value is a 4-byte COLORREF.
        unsafe {
            DwmSetWindowAttribute(hwnd.0 as _, attr as _, &colorref as *const u32 as *const _, 4);
        }
    };
    set(DWMWA_CAPTION_COLOR, (0x11, 0x15, 0x1c));
    set(DWMWA_TEXT_COLOR, (0xe7, 0xea, 0xef));
    set(DWMWA_BORDER_COLOR, (0x23, 0x2b, 0x38));
}

/// The app was called Kursvakt before 0.5, with its data in another folder. The first time the
/// new version starts, it takes a consistent copy of that database (portfolio, keys, leagues,
/// lists). The old file is left alone, as a backup.
fn migrate_from_kursvakt(dir: &std::path::Path, new: &std::path::Path) {
    if new.exists() {
        return;
    }
    let Some(old) = dir.parent().map(|p| p.join("no.kursvakt.app").join("kursvakt.sqlite")) else { return };
    if !old.exists() {
        return;
    }
    let Some(target) = new.to_str() else { return };
    let copied = rusqlite::Connection::open_with_flags(&old, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.execute("VACUUM INTO ?1", [target]));
    if copied.is_err() {
        let _ = std::fs::remove_file(new);
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let path = dir.join("papertrade.sqlite");
            migrate_from_kursvakt(&dir, &path);
            let db = Db::open(&path)?;
            let has_leagues = !league::headers(db.conn())?.is_empty();
            app.manage(AppState { db: Mutex::new(db), net: Net::new()?, p2p: p2p::P2p::default() });
            // The league network only starts for players who are in a league.
            if has_leagues {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = handle.state::<AppState>().p2p.start_all(&handle).await;
                });
            }
            // Orders get their price when the exchange's data reaches their minute. This checks
            // every half minute; it only goes online when there are open orders.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let _ = run_orders(handle.state::<AppState>().inner()).await;
                    let _ = enforce_loan(handle.state::<AppState>().inner()).await;
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                }
            });
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("PaperTrade League")
                .theme(Some(tauri::Theme::Dark))
                .background_color(tauri::webview::Color(0x11, 0x15, 0x1c, 0xff))
                .inner_size(1440.0, 900.0)
                .min_inner_size(1040.0, 640.0)
                .on_navigation(navigation_allowed)
                .build()?;
            #[cfg(windows)]
            color_title_bar(&window);
            #[cfg(not(windows))]
            let _ = window;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            company_nb,
            quotes,
            movers,
            game_state,
            game_quote,
            game_order,
            game_cancel,
            game_rename,
            game_restart,
            game_borrow,
            addons_list,
            addons_catalog,
            addon_install,
            addon_remove,
            addon_enable,
            game_repay,
            league_list,
            league_create,
            league_peek,
            league_join,
            league_invite,
            league_leave,
            league_board,
            league_feed,
            history,
            history_custom,
            compare,
            stats,
            fx_rates,
            search,
            news,
            lists_get,
            list_create,
            list_rename,
            list_delete,
            list_add,
            list_remove,
            list_reorder,
            lists_reorder,
            setting_get,
            setting_set,
        ])
        .run(tauri::generate_context!())
        .expect("could not start PaperTrade League");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_from_kursvakt_is_copied_once() {
        let root = std::env::temp_dir().join(format!("ptl-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old_dir = root.join("no.kursvakt.app");
        let new_dir = root.join("no.papertradeleague.desktop");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();
        {
            let old = Db::open(&old_dir.join("kursvakt.sqlite")).unwrap();
            old.set_setting("ui.view", "\"game\"").unwrap();
        }
        let new = new_dir.join("papertrade.sqlite");
        migrate_from_kursvakt(&new_dir, &new);
        assert_eq!(Db::open(&new).unwrap().setting("ui.view").unwrap().as_deref(), Some("\"game\""));
        // A second start does not copy over what the new version has saved since.
        Db::open(&new).unwrap().set_setting("ui.view", "\"learn\"").unwrap();
        migrate_from_kursvakt(&new_dir, &new);
        assert_eq!(Db::open(&new).unwrap().setting("ui.view").unwrap().as_deref(), Some("\"learn\""));
        assert!(old_dir.join("kursvakt.sqlite").exists(), "the old file is kept as a backup");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn day(y: i16, m: i8, d: i8, close: f64) -> Candle {
        let t = day_start(time::ymd(y, m, d)) + 17 * 3600;
        Candle { t, o: close, h: close + 1.0, l: close - 1.0, c: close, v: 0.0 }
    }

    #[test]
    fn compares_friday_to_monday() {
        // Thu 4, Fri 5, Mon 8, Tue 9 May 2023
        let c = vec![day(2023, 5, 4, 100.0), day(2023, 5, 5, 105.0), day(2023, 5, 8, 108.0), day(2023, 5, 9, 90.0)];
        let from = time::ymd(2023, 5, 5);
        let to = time::ymd(2023, 5, 8);
        let r = compute_comparison(&c, -4 * 3600, from, to).unwrap();
        assert_eq!(r.start_date, "2023-05-05");
        assert_eq!(r.end_date, "2023-05-08");
        assert!((r.change - 3.0).abs() < 1e-9);
        assert!((r.change_pct - 3.0 / 105.0 * 100.0).abs() < 1e-9);
        assert_eq!(r.days.len(), 2);
        assert_eq!(r.high, 109.0);
    }

    #[test]
    fn weekend_dates_use_last_trading_day_and_same_day_uses_previous() {
        let c = vec![day(2023, 5, 4, 100.0), day(2023, 5, 5, 105.0), day(2023, 5, 8, 108.0)];
        let sat = time::ymd(2023, 5, 6);
        let r = compute_comparison(&c, 0, sat, sat).unwrap();
        assert_eq!((r.start_date.as_str(), r.end_date.as_str()), ("2023-05-04", "2023-05-05"));
    }

    #[test]
    fn daily_bars_get_one_time_per_date() {
        let mut c = vec![day(2023, 5, 5, 1.0), Candle { t: day(2023, 5, 5, 1.0).t + 3 * 3600, ..day(2023, 5, 5, 1.0) }];
        normalize_daily(&mut c, -4 * 3600);
        assert_eq!(c[0].t, c[1].t);
        assert_eq!(local_date(c[0].t, -5 * 3600), time::ymd(2023, 5, 5));
    }

    #[test]
    fn window_cannot_leave_the_app() {
        let ok = |s: &str| navigation_allowed(&tauri::Url::parse(s).unwrap());
        assert!(ok("http://tauri.localhost/index.html"));
        assert!(ok("tauri://localhost/index.html"));
        assert!(!ok("https://www.nytimes.com/"));
        assert!(!ok("http://127.0.0.1:9999/"));
        assert!(!ok("file:///C:/Windows/"));
    }
}

/// Live checks against the real sources. Run with: cargo test live -- --ignored --nocapture
#[cfg(test)]
mod live {
    use super::*;

    /// Practice orders against the exchange's real one-minute data.
    /// Run while Oslo Børs is open: cargo test live_orders -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_orders() {
        tauri::async_runtime::block_on(async {
            let state = AppState { db: Mutex::new(Db::memory()), net: Net::new().unwrap(), p2p: p2p::P2p::default() };
            let t = now();
            let pf = {
                let db = lock(&state).unwrap();
                game::identity(db.conn(), t).unwrap();
                game::active_portfolio(db.conn(), t).unwrap()
            };
            let q = game_price(&state, "EQNR.OL", None).await.unwrap();
            println!("EQNR.OL nå i dataene: {} NOK, åpen={}, forsinket ca. {:?} min", q.price, q.market_open, q.delay_min);
            // A market order placed 40 minutes ago (already in the delayed data), one placed now
            // (not yet in the data), and a limit buy far below the price.
            let mk = |otype: &str, limit: f64, qty: f64| orders::NewOrder {
                symbol: "EQNR.OL".into(),
                name: "Equinor".into(),
                side: "buy".into(),
                qty,
                otype: otype.into(),
                limit,
                valid_to: t + 86_400,
                currency: "NOK".into(),
            };
            {
                let db = lock(&state).unwrap();
                orders::add_practice(db.conn(), pf.id, &mk("market", 0.0, 10.0), t - 2400).unwrap();
                orders::add_practice(db.conn(), pf.id, &mk("market", 0.0, 5.0), t).unwrap();
                orders::add_practice(db.conn(), pf.id, &mk("limit", (q.price * 0.5).round(), 1.0), t - 2400).unwrap();
            }
            assert!(run_orders(&state).await.unwrap(), "noe skulle bli utført");
            let os = orders::practice_orders(lock(&state).unwrap().conn(), pf.id).unwrap();
            for o in &os {
                println!("ordre {} {} {}: {} pris {} kl {}", o.id, o.otype, o.qty, o.state, o.fill_price, o.done_at);
            }
            assert_eq!(os[0].state, "filled");
            assert_eq!(os[1].state, "open", "15 min forsinkelse: ordren fra nå kan ikke ha kurs ennå");
            assert_eq!(os[2].state, "open");
            // The price is the exchange's own for that minute.
            let (bars, _) = minute_bars(&state, "EQNR.OL", t - 2500).await.unwrap();
            let minute = (t - 2400) - (t - 2400).rem_euclid(60);
            let bar = bars.iter().find(|b| b.t == minute).expect("minuttet finnes");
            println!("minuttet {minute}: o={} h={} l={} c={}", bar.o, bar.h, bar.l, bar.c);
            assert!((os[0].fill_price - bar.c).abs() < 1e-3);
            let trades = game::trades(lock(&state).unwrap().conn(), pf.id).unwrap();
            assert_eq!(trades.len(), 1);
            assert_eq!(trades[0].ts, t - 2400);
            // A foreign stock uses yesterday's exchange rate, the same for everyone.
            println!("USD-kurs for handel nå: {:?}", fx_for_trade(&state, "USD", t).await);
        });
    }

    #[test]
    #[ignore]
    fn live_sources() {
        tauri::async_runtime::block_on(async {
            let net = Net::new().unwrap();
            for s in ["NVDA", "EQNR.OL", "005930.KS", "7974.T", "1070.HK", "^GSPC"] {
                match yahoo::chart(&net, s, "1d", "5m", false).await {
                    Ok(d) => println!("CHART {s}: {} {:?} {} candles={} state={}", d.meta.name, d.meta.price, d.meta.currency, d.candles.len(), d.meta.market_state(now())),
                    Err(e) => println!("CHART {s}: FEIL {e}"),
                }
            }
            match yahoo::chart_period(&net, "GOOGL", 1_683_000_000, 1_683_800_000, "1d").await {
                Ok(mut d) => {
                    normalize_daily(&mut d.candles, d.meta.gmtoffset);
                    let f = time::ymd(2023, 5, 5);
                    let t = time::ymd(2023, 5, 8);
                    let c = compute_comparison(&d.candles, d.meta.gmtoffset, f, t).unwrap();
                    println!("COMPARE GOOGL {} {:.2} -> {} {:.2} = {:+.2}%", c.start_date, c.start_close, c.end_date, c.end_close, c.change_pct);
                }
                Err(e) => println!("COMPARE: FEIL {e}"),
            }
            match yahoo::search(&net, "nintendo").await {
                Ok(h) => println!("SEARCH: {:?}", h.iter().take(3).map(|x| &x.symbol).collect::<Vec<_>>()),
                Err(e) => println!("SEARCH: FEIL {e}"),
            }
            match yahoo::stats(&net, "NVDA").await {
                Ok(s) => println!("STATS NVDA: cap={:?} pe={:?} eps={:?} sector={}", s.market_cap, s.pe, s.eps, s.sector),
                Err(e) => println!("STATS: FEIL {e}"),
            }
            for kind in ["media", "company"] {
                match news::fetch(&net, "NVIDIA Corporation", kind, None, None, None).await {
                    Ok(items) => println!("NEWS {kind}: {} saker, f.eks. {:?}", items.len(), items.first().map(|n| (&n.label, &n.title))),
                    Err(e) => println!("NEWS {kind}: FEIL {e}"),
                }
            }
            match news::fetch(&net, "Equinor ASA", "media", None, None, news::edition("no|NO|NO:no").as_ref()).await {
                Ok(items) => println!("NEWS Equinor: {} saker, kilder {:?}", items.len(), items.iter().map(|n| n.label.as_str()).collect::<std::collections::BTreeSet<_>>()),
                Err(e) => println!("NEWS Equinor: FEIL {e}"),
            }
        });
    }
}

#[cfg(test)]
mod probe {
    use super::*;
    use reqwest::Url;

    /// Checks every built-in symbol, the batch quote endpoint and the US screener.
    #[test]
    #[ignore]
    fn probe_universe() {
        tauri::async_runtime::block_on(async {
            let net = Net::new().unwrap();
            let crumb = net.crumb().await.unwrap();
            let mut all: Vec<&str> = [universe::OSLO, universe::USA, universe::ASIA, universe::CRYPTO, universe::EUROPE, universe::INDICES, universe::TECH, universe::SEMIS, universe::OIL_GAS, universe::RENEWABLE, universe::SHIPPING, universe::SEAFOOD, universe::FINANCE, universe::DEFENCE, universe::HEALTH, universe::GAMING, universe::CARS, universe::COMMODITIES, universe::FX].concat();
            all.sort(); all.dedup();
            let mut found = std::collections::HashSet::new();
            for chunk in all.chunks(50) {
                let mut u = Url::parse("https://query2.finance.yahoo.com/v7/finance/quote").unwrap();
                u.query_pairs_mut().append_pair("symbols", &chunk.join(",")).append_pair("crumb", &crumb);
                match net.get_json(u).await {
                    Ok(j) => {
                        for q in j["quoteResponse"]["result"].as_array().unwrap() {
                            if q["regularMarketPrice"].is_number() {
                                found.insert(q["symbol"].as_str().unwrap().to_string());
                            }
                        }
                    }
                    Err(e) => println!("BATCH FEIL {e}"),
                }
            }
            let missing: Vec<_> = all.iter().filter(|s| !found.contains(**s)).collect();
            println!("BATCH: {} av {} funnet. Mangler: {:?}", found.len(), all.len(), missing);
            let mut u = Url::parse("https://query2.finance.yahoo.com/v1/finance/screener/predefined/saved").unwrap();
            u.query_pairs_mut().append_pair("scrIds", "day_gainers").append_pair("count", "5").append_pair("crumb", &crumb);
            match net.get_json(u).await {
                Ok(j) => println!("SCREENER: {:?}", j.pointer("/finance/result/0/quotes").and_then(|q| q.as_array()).map(|a| a.iter().map(|x| x["symbol"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>())),
                Err(e) => println!("SCREENER FEIL {e}"),
            }
        });
    }
}
