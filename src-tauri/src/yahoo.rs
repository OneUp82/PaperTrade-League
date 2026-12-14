//! Reading prices, history, search results and key figures from Yahoo Finance.

use crate::net::{Net, NetError};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Candle {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub symbol: String,
    pub name: String,
    pub currency: String,
    pub exchange: String,
    pub instrument_type: String,
    pub timezone: String,
    pub gmtoffset: i64,
    pub price: Option<f64>,
    pub previous_close: Option<f64>,
    /// Close just before the first candle of the requested range.
    pub range_start_close: Option<f64>,
    pub market_time: Option<i64>,
    pub day_high: Option<f64>,
    pub day_low: Option<f64>,
    pub volume: Option<f64>,
    pub week52_high: Option<f64>,
    pub week52_low: Option<f64>,
    pub pre_start: Option<i64>,
    pub regular_start: Option<i64>,
    pub regular_end: Option<i64>,
    pub post_end: Option<i64>,
}

impl Meta {
    pub fn market_state(&self, now: i64) -> &'static str {
        match (self.pre_start, self.regular_start, self.regular_end, self.post_end) {
            (_, Some(rs), Some(re), _) if now >= rs && now < re => "open",
            (Some(ps), Some(rs), _, _) if now >= ps && now < rs => "pre",
            (_, _, Some(re), Some(pe)) if now >= re && now < pe => "post",
            _ => "closed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChartData {
    pub meta: Meta,
    pub candles: Vec<Candle>,
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn int(v: &Value) -> Option<i64> {
    v.as_i64()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn bad() -> NetError {
    NetError::Other("Unexpected answer from the data source".into())
}

pub fn parse_chart(json: &Value) -> Result<ChartData, NetError> {
    let res = json.pointer("/chart/result/0").ok_or_else(|| {
        let msg = json
            .pointer("/chart/error/description")
            .and_then(|v| v.as_str())
            .unwrap_or("No data found for this ticker");
        NetError::Other(msg.chars().take(200).collect())
    })?;
    let m = &res["meta"];
    let period = |p: &str, k: &str| int(&m["currentTradingPeriod"][p][k]);
    let name = {
        let long = s(&m["longName"]);
        if long.is_empty() { s(&m["shortName"]) } else { long }
    };
    let meta = Meta {
        symbol: s(&m["symbol"]),
        name,
        currency: s(&m["currency"]),
        exchange: {
            let full = s(&m["fullExchangeName"]);
            if full.is_empty() { s(&m["exchangeName"]) } else { full }
        },
        instrument_type: s(&m["instrumentType"]),
        timezone: s(&m["exchangeTimezoneName"]),
        gmtoffset: int(&m["gmtoffset"]).unwrap_or(0),
        price: num(&m["regularMarketPrice"]),
        previous_close: num(&m["previousClose"]).or_else(|| num(&m["chartPreviousClose"])),
        range_start_close: num(&m["chartPreviousClose"]),
        market_time: int(&m["regularMarketTime"]),
        day_high: num(&m["regularMarketDayHigh"]),
        day_low: num(&m["regularMarketDayLow"]),
        volume: num(&m["regularMarketVolume"]),
        week52_high: num(&m["fiftyTwoWeekHigh"]),
        week52_low: num(&m["fiftyTwoWeekLow"]),
        pre_start: period("pre", "start"),
        regular_start: period("regular", "start"),
        regular_end: period("regular", "end"),
        post_end: period("post", "end"),
    };

    let empty = Vec::new();
    let ts = res["timestamp"].as_array().unwrap_or(&empty);
    let q = &res["indicators"]["quote"][0];
    let col = |k: &str| q[k].as_array().cloned().unwrap_or_default();
    let (o, h, l, c, v) = (col("open"), col("high"), col("low"), col("close"), col("volume"));
    let mut candles = Vec::with_capacity(ts.len());
    for (i, t) in ts.iter().enumerate() {
        let (Some(t), Some(close)) = (int(t), c.get(i).and_then(num)) else { continue };
        let open = o.get(i).and_then(num).unwrap_or(close);
        candles.push(Candle {
            t,
            o: open,
            h: h.get(i).and_then(num).unwrap_or(open.max(close)),
            l: l.get(i).and_then(num).unwrap_or(open.min(close)),
            c: close,
            v: v.get(i).and_then(num).unwrap_or(0.0),
        });
    }
    candles.sort_by_key(|c| c.t);
    candles.dedup_by_key(|c| c.t);
    Ok(ChartData { meta, candles })
}

fn chart_url(symbol: &str) -> Url {
    let mut u = Url::parse("https://query2.finance.yahoo.com/v8/finance/chart/").expect("static url");
    u.path_segments_mut().expect("https url").pop_if_empty().push(symbol);
    u
}

pub async fn chart(net: &Net, symbol: &str, range: &str, interval: &str, prepost: bool) -> Result<ChartData, NetError> {
    let mut u = chart_url(symbol);
    u.query_pairs_mut()
        .append_pair("range", range)
        .append_pair("interval", interval)
        .append_pair("includePrePost", if prepost { "true" } else { "false" })
        .append_pair("events", "div,split");
    parse_chart(&net.get_json(u).await?)
}

pub async fn chart_period(net: &Net, symbol: &str, from: i64, to: i64, interval: &str) -> Result<ChartData, NetError> {
    let mut u = chart_url(symbol);
    u.query_pairs_mut()
        .append_pair("period1", &from.to_string())
        .append_pair("period2", &to.to_string())
        .append_pair("interval", interval)
        .append_pair("includePrePost", "false")
        .append_pair("events", "div,split");
    parse_chart(&net.get_json(u).await?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub kind: String,
}

pub fn parse_search(json: &Value) -> Vec<SearchHit> {
    json["quotes"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|q| {
                    let symbol = crate::validate::symbol(q["symbol"].as_str()?).ok()?;
                    let name = [s(&q["longname"]), s(&q["shortname"])].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
                    Some(SearchHit {
                        symbol,
                        name,
                        exchange: { let d = s(&q["exchDisp"]); if d.is_empty() { s(&q["exchange"]) } else { d } },
                        kind: s(&q["typeDisp"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub async fn search(net: &Net, query: &str) -> Result<Vec<SearchHit>, NetError> {
    let mut u = Url::parse("https://query2.finance.yahoo.com/v1/finance/search").expect("static url");
    u.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("quotesCount", "10")
        .append_pair("newsCount", "0")
        .append_pair("listsCount", "0");
    Ok(parse_search(&net.get_json(u).await?))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub market_cap: Option<f64>,
    pub pe: Option<f64>,
    pub forward_pe: Option<f64>,
    pub eps: Option<f64>,
    pub dividend_yield: Option<f64>,
    pub beta: Option<f64>,
    pub avg_volume: Option<f64>,
    pub open: Option<f64>,
    pub sector: String,
    pub industry: String,
    pub country: String,
    pub employees: Option<i64>,
    pub summary: String,
}

pub fn parse_stats(json: &Value) -> Result<Stats, NetError> {
    let r = json.pointer("/quoteSummary/result/0").ok_or_else(bad)?;
    let raw = |module: &str, key: &str| {
        let v = &r[module][key];
        v.get("raw").and_then(num).or_else(|| num(v))
    };
    let p = &r["assetProfile"];
    Ok(Stats {
        market_cap: raw("price", "marketCap").or_else(|| raw("summaryDetail", "marketCap")),
        pe: raw("summaryDetail", "trailingPE"),
        forward_pe: raw("summaryDetail", "forwardPE"),
        eps: raw("defaultKeyStatistics", "trailingEps"),
        dividend_yield: raw("summaryDetail", "dividendYield"),
        beta: raw("summaryDetail", "beta"),
        avg_volume: raw("summaryDetail", "averageVolume"),
        open: raw("summaryDetail", "open").or_else(|| raw("price", "regularMarketOpen")),
        sector: s(&p["sector"]),
        industry: s(&p["industry"]),
        country: s(&p["country"]),
        employees: int(&p["fullTimeEmployees"]),
        summary: s(&p["longBusinessSummary"]).chars().take(2000).collect(),
    })
}

pub async fn stats(net: &Net, symbol: &str) -> Result<Stats, NetError> {
    for attempt in 0..2 {
        let crumb = net.crumb().await?;
        let mut u = Url::parse("https://query2.finance.yahoo.com/v10/finance/quoteSummary/").expect("static url");
        u.path_segments_mut().expect("https url").pop_if_empty().push(symbol);
        u.query_pairs_mut()
            .append_pair("modules", "price,summaryDetail,defaultKeyStatistics,assetProfile")
            .append_pair("crumb", &crumb);
        match net.get_json(u).await {
            Ok(json) => return parse_stats(&json),
            Err(NetError::Status(401 | 403)) if attempt == 0 => net.reset_crumb().await,
            Err(e) => return Err(e),
        }
    }
    Err(NetError::Other("Could not get access to key figures".into()))
}

/// One row from the batch quote endpoint or a screener.
#[derive(Debug, Clone, Default)]
pub struct BatchQuote {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub currency: String,
    pub price: Option<f64>,
    pub previous_close: Option<f64>,
    pub change: Option<f64>,
    pub change_pct: Option<f64>,
    pub market_state: &'static str,
    pub market_time: Option<i64>,
    /// "EQUITY", "ETF", "CRYPTOCURRENCY", "INDEX", "FUTURE", "CURRENCY", ...
    pub quote_type: String,
    pub market_cap: Option<f64>,
}

fn parse_quote_row(q: &Value) -> Option<BatchQuote> {
    let symbol = crate::validate::symbol(q["symbol"].as_str()?).ok()?;
    let price = num(&q["regularMarketPrice"]);
    price?;
    let name = [s(&q["longName"]), s(&q["shortName"])].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
    let market_state = match q["marketState"].as_str().unwrap_or("") {
        "REGULAR" => "open",
        "PRE" | "PREPRE" => "pre",
        "POST" | "POSTPOST" => "post",
        _ => "closed",
    };
    Some(BatchQuote {
        symbol,
        name,
        exchange: { let f = s(&q["fullExchangeName"]); if f.is_empty() { s(&q["exchange"]) } else { f } },
        currency: s(&q["currency"]),
        price,
        previous_close: num(&q["regularMarketPreviousClose"]),
        change: num(&q["regularMarketChange"]),
        change_pct: num(&q["regularMarketChangePercent"]),
        market_state,
        market_time: int(&q["regularMarketTime"]),
        quote_type: s(&q["quoteType"]),
        market_cap: num(&q["marketCap"]),
    })
}

pub fn parse_batch(json: &Value) -> Vec<BatchQuote> {
    json["quoteResponse"]["result"].as_array().map(|a| a.iter().filter_map(parse_quote_row).collect()).unwrap_or_default()
}

pub fn parse_screener(json: &Value) -> Vec<BatchQuote> {
    json.pointer("/finance/result/0/quotes")
        .and_then(|q| q.as_array())
        .map(|a| a.iter().filter_map(parse_quote_row).collect())
        .unwrap_or_default()
}

/// Many quotes in few requests (50 symbols each). Symbols Yahoo does not return are simply missing.
pub async fn quote_batch(net: &Net, symbols: &[String]) -> Result<Vec<BatchQuote>, NetError> {
    let mut out = Vec::new();
    for chunk in symbols.chunks(50) {
        let mut done = false;
        for attempt in 0..2 {
            let crumb = net.crumb().await?;
            let mut u = Url::parse("https://query2.finance.yahoo.com/v7/finance/quote").expect("static url");
            u.query_pairs_mut().append_pair("symbols", &chunk.join(",")).append_pair("crumb", &crumb);
            match net.get_json(u).await {
                Ok(json) => {
                    out.extend(parse_batch(&json));
                    done = true;
                    break;
                }
                Err(NetError::Status(401 | 403)) if attempt == 0 => net.reset_crumb().await,
                Err(e) => return Err(e),
            }
        }
        if !done {
            return Err(NetError::Other("Could not fetch prices".into()));
        }
    }
    Ok(out)
}

/// Yahoo's own lists for the whole US market: "day_gainers" or "day_losers".
pub async fn screener(net: &Net, id: &str, count: u32) -> Result<Vec<BatchQuote>, NetError> {
    let crumb = net.crumb().await?;
    let mut u = Url::parse("https://query2.finance.yahoo.com/v1/finance/screener/predefined/saved").expect("static url");
    u.query_pairs_mut()
        .append_pair("scrIds", id)
        .append_pair("count", &count.to_string())
        .append_pair("crumb", &crumb);
    Ok(parse_screener(&net.get_json(u).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_batch_quotes() {
        let j = json!({"quoteResponse":{"result":[
            {"symbol":"BTC-USD","shortName":"Bitcoin USD","regularMarketPrice":95000.5,"regularMarketChangePercent":-1.2,
             "regularMarketChange":-1150.0,"regularMarketPreviousClose":96150.5,"marketState":"REGULAR","currency":"USD","fullExchangeName":"CCC"},
            {"symbol":"NOPRICE","shortName":"x"},
            {"symbol":"bad symbol","regularMarketPrice":1.0}
        ]}});
        let b = parse_batch(&j);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].symbol, "BTC-USD");
        assert_eq!(b[0].market_state, "open");
        assert_eq!(b[0].change_pct, Some(-1.2));
    }

    #[test]
    fn parses_chart_and_skips_gaps() {
        let j = json!({"chart":{"result":[{
            "meta":{"symbol":"NVDA","longName":"NVIDIA Corporation","currency":"USD","fullExchangeName":"NasdaqGS",
                    "gmtoffset":-18000,"regularMarketPrice":125.58,"chartPreviousClose":132.82,
                    "currentTradingPeriod":{"pre":{"start":100,"end":200},"regular":{"start":200,"end":300},"post":{"start":300,"end":400}}},
            "timestamp":[3,1,2],
            "indicators":{"quote":[{"open":[3.0,1.0,null],"high":[3.5,1.5,null],"low":[2.5,0.5,null],
                                     "close":[3.2,1.2,null],"volume":[30,10,null]}]}
        }],"error":null}});
        let d = parse_chart(&j).unwrap();
        assert_eq!(d.meta.name, "NVIDIA Corporation");
        assert_eq!(d.meta.previous_close, Some(132.82));
        assert_eq!(d.candles.len(), 2);
        assert_eq!(d.candles[0].t, 1);
        assert_eq!(d.meta.market_state(250), "open");
        assert_eq!(d.meta.market_state(150), "pre");
        assert_eq!(d.meta.market_state(350), "post");
        assert_eq!(d.meta.market_state(50), "closed");
    }

    #[test]
    fn chart_error_is_reported() {
        let j = json!({"chart":{"result":null,"error":{"code":"Not Found","description":"No data found"}}});
        assert!(parse_chart(&j).unwrap_err().to_string().contains("No data found"));
    }

    #[test]
    fn chart_url_escapes_symbol() {
        assert_eq!(chart_url("^GSPC").path(), "/v8/finance/chart/%5EGSPC");
    }

    #[test]
    fn parses_stats_raw_values() {
        let j = json!({"quoteSummary":{"result":[{
            "price":{"marketCap":{"raw":3.03e12,"fmt":"3.03T"}},
            "summaryDetail":{"trailingPE":{"raw":13.19},"dividendYield":{"raw":0.0077}},
            "defaultKeyStatistics":{"trailingEps":{"raw":9.52}},
            "assetProfile":{"sector":"Technology","fullTimeEmployees":36000}
        }]}});
        let st = parse_stats(&j).unwrap();
        assert_eq!(st.market_cap, Some(3.03e12));
        assert_eq!(st.pe, Some(13.19));
        assert_eq!(st.eps, Some(9.52));
        assert_eq!(st.sector, "Technology");
        assert_eq!(st.employees, Some(36000));
    }

    #[test]
    fn search_drops_invalid_symbols() {
        let j = json!({"quotes":[{"symbol":"EQNR.OL","longname":"Equinor ASA","exchDisp":"Oslo","typeDisp":"Equity"},
                                  {"symbol":"bad symbol!","shortname":"x"}]});
        let hits = parse_search(&j);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Equinor ASA");
    }
}
