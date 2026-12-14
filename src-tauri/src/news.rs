//! News from Google News RSS, limited to a list of serious media and press-release services.

use crate::net::{Net, NetError};
use jiff::civil::Date;
use reqwest::Url;
use serde::Serialize;

/// (domain, short label shown on the chart, language)
pub const MEDIA: &[(&str, &str)] = &[
    ("reuters.com", "Reuters"),
    ("bloomberg.com", "Bloomberg"),
    ("ft.com", "FT"),
    ("wsj.com", "WSJ"),
    ("nytimes.com", "NYT"),
    ("cnbc.com", "CNBC"),
    ("apnews.com", "AP"),
    ("bbc.com", "BBC"),
    ("bbc.co.uk", "BBC"),
    ("theguardian.com", "Guardian"),
    ("economist.com", "Economist"),
    ("barrons.com", "Barron's"),
    ("marketwatch.com", "MarketWatch"),
    ("washingtonpost.com", "WaPo"),
    ("fortune.com", "Fortune"),
    ("forbes.com", "Forbes"),
    ("axios.com", "Axios"),
    ("techcrunch.com", "TechCrunch"),
    ("theverge.com", "Verge"),
    ("morningstar.com", "Morningstar"),
    ("e24.no", "E24"),
    ("dn.no", "DN"),
    ("finansavisen.no", "Finansavisen"),
    ("nrk.no", "NRK"),
    ("aftenposten.no", "Aftenposten"),
    ("tu.no", "TU"),
    ("vg.no", "VG"),
];

/// Press-release services where companies publish their own announcements.
pub const COMPANY: &[(&str, &str)] = &[
    ("prnewswire.com", "PR Newswire"),
    ("businesswire.com", "Business Wire"),
    ("globenewswire.com", "GlobeNewswire"),
    ("newsweb.oslobors.no", "NewsWeb"),
    ("cision.com", "Cision"),
    ("mfn.se", "MFN"),
];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewsItem {
    pub kind: String,
    pub title: String,
    pub url: String,
    pub source: String,
    pub label: String,
    pub domain: String,
    pub published: i64,
}

fn host_of(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    let h = u.host_str()?.to_ascii_lowercase();
    Some(h.strip_prefix("www.").unwrap_or(&h).to_string())
}

fn lookup(list: &'static [(&'static str, &'static str)], host: &str) -> Option<(&'static str, &'static str)> {
    list.iter()
        .copied()
        .find(|(d, _)| host == *d || host.ends_with(&format!(".{d}")))
}

/// Removes legal suffixes so "NVIDIA Corporation" searches as "NVIDIA".
pub fn short_company_name(name: &str) -> String {
    const SUFFIXES: &[&str] = &[
        " Corporation", " Corp.", " Corp", " Incorporated", " Inc.", " Inc", " ASA", " AS", " AB", " plc", " PLC",
        " Co., Ltd.", " Co.,Ltd.", " Co., Ltd", " Ltd.", " Ltd", " Limited", " Holdings", " Group", " S.A.", " SE", " N.V.", " AG", ",",
    ];
    let mut n = name.trim().to_string();
    loop {
        let before = n.len();
        for s in SUFFIXES {
            if let Some(stripped) = n.strip_suffix(s) {
                n = stripped.trim_end().to_string();
            }
        }
        if n.len() == before {
            break;
        }
    }
    if n.is_empty() { name.trim().to_string() } else { n }
}

pub fn parse_rss(xml: &str, kind: &str) -> Vec<NewsItem> {
    // roxmltree rejects DTDs by default, so entity tricks in the feed cannot expand.
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let list = if kind == "company" { COMPANY } else { MEDIA };
    let mut out = Vec::new();
    for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
        let child = |name: &str| item.children().find(|c| c.has_tag_name(name));
        let text = |name: &str| child(name).and_then(|c| c.text()).unwrap_or_default().trim().to_string();
        let link = text("link");
        let Ok(parsed) = Url::parse(&link) else { continue };
        if parsed.scheme() != "https" {
            continue;
        }
        let source_node = child("source");
        let source = source_node.and_then(|c| c.text()).unwrap_or_default().trim().to_string();
        let Some(domain) = source_node.and_then(|c| c.attribute("url")).and_then(host_of) else { continue };
        let Some((_, label)) = lookup(list, &domain) else { continue };
        let Some(published) = crate::time::rfc2822(&text("pubDate")) else { continue };
        let mut title = text("title");
        if let Some(t) = title.strip_suffix(&format!(" - {source}")) {
            title = t.to_string();
        }
        if title.is_empty() {
            continue;
        }
        out.push(NewsItem {
            kind: kind.to_string(),
            title: title.chars().take(400).collect(),
            url: link,
            source: source.chars().take(80).collect(),
            label: label.to_string(),
            domain,
            published,
        });
    }
    out
}

fn query(name: &str, kind: &str, from: Option<Date>, to: Option<Date>) -> String {
    let mut q = format!("\"{name}\"");
    if kind == "company" {
        let sites: Vec<String> = COMPANY.iter().map(|(d, _)| format!("site:{d}")).collect();
        q.push_str(&format!(" ({})", sites.join(" OR ")));
    }
    if let Some(f) = from {
        q.push_str(&format!(" after:{f}"));
    }
    if let Some(t) = to {
        q.push_str(&format!(" before:{t}"));
    }
    q
}

/// A press release is treated as the company's own when its title leads with the company's name,
/// e.g. "NVIDIA Announces ..." or "Equinor ASA: Mandatory notification of trade".
pub fn is_own_release(title: &str, short_name: &str) -> bool {
    let t = title.to_lowercase();
    let n = short_name.to_lowercase();
    if t.starts_with(&n) {
        return true;
    }
    const VERBS: &[&str] = &["announces", "reports", "declares", "completes", "launches", "unveils", "introduces", "to present", "to host", "publishes"];
    VERBS.iter().any(|v| t.contains(&format!("{n} {v}")))
}

/// Google News edition for a language pack's extra news, e.g. ("no", "NO", "NO:no").
pub type Edition = (String, String, String);

/// Checks an edition before it goes into a URL: short letter codes only.
pub fn edition(s: &str) -> Option<Edition> {
    let mut p = s.split('|');
    let (hl, gl, ceid) = (p.next()?, p.next()?, p.next()?);
    let code = |x: &str, max: usize| !x.is_empty() && x.len() <= max && x.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    let (cg, cl) = ceid.split_once(':')?;
    (p.next().is_none() && code(hl, 8) && code(gl, 2) && code(cg, 2) && code(cl, 8)).then(|| (hl.into(), gl.into(), ceid.into()))
}

/// Fetches English results for one kind ("media" or "company"), and the language pack's
/// edition too when there is one.
pub async fn fetch(net: &Net, name: &str, kind: &str, from: Option<Date>, to: Option<Date>, extra: Option<&Edition>) -> Result<Vec<NewsItem>, NetError> {
    let short = short_company_name(name);
    let q = query(&short, kind, from, to);
    let mut all = Vec::new();
    let mut last_err = None;
    let mut editions: Vec<(&str, &str, &str)> = vec![("en-US", "US", "US:en")];
    if let Some((hl, gl, ceid)) = extra {
        editions.push((hl, gl, ceid));
    }
    for (hl, gl, ceid) in editions {
        let mut u = Url::parse("https://news.google.com/rss/search").expect("static url");
        u.query_pairs_mut()
            .append_pair("q", &q)
            .append_pair("hl", hl)
            .append_pair("gl", gl)
            .append_pair("ceid", ceid);
        match net.get(u).await {
            Ok(body) => all.extend(
                parse_rss(&String::from_utf8_lossy(&body), kind)
                    .into_iter()
                    .filter(|n| kind != "company" || is_own_release(&n.title, &short)),
            ),
            Err(e) => last_err = Some(e),
        }
    }
    match (all.is_empty(), last_err) {
        (true, Some(e)) => Err(e),
        _ => Ok(all),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editions_are_checked() {
        assert_eq!(edition("no|NO|NO:no"), Some(("no".into(), "NO".into(), "NO:no".into())));
        assert_eq!(edition("sv|SE|SE:sv").map(|e| e.2), Some("SE:sv".into()));
        for bad in ["", "no|NO", "no|NO|NO:no|x", "no&x=1|NO|NO:no", "no|NOR|NO:no", "no|NO|NOno", "no|NO|N/:no"] {
            assert!(edition(bad).is_none(), "{bad}");
        }
    }

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel>
<item><title>Nvidia shares slide after report - The New York Times</title>
<link>https://news.google.com/rss/articles/abc</link>
<pubDate>Thu, 10 Dec 2026 14:50:00 GMT</pubDate>
<source url="https://www.nytimes.com">The New York Times</source></item>
<item><title>Random blog take - Some Blog</title>
<link>https://news.google.com/rss/articles/def</link>
<pubDate>Thu, 10 Dec 2026 15:00:00 GMT</pubDate>
<source url="https://someblog.example">Some Blog</source></item>
<item><title>Bad link</title><link>javascript:alert(1)</link>
<pubDate>Thu, 10 Dec 2026 15:00:00 GMT</pubDate>
<source url="https://www.reuters.com">Reuters</source></item>
</channel></rss>"#;

    #[test]
    fn keeps_only_listed_media_and_https_links() {
        let items = parse_rss(FEED, "media");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Nvidia shares slide after report");
        assert_eq!(items[0].label, "NYT");
        assert_eq!(items[0].domain, "nytimes.com");
        assert_eq!(items[0].published, 1_796_914_200);
    }

    #[test]
    fn rejects_dtd_entities() {
        let evil = r#"<?xml version="1.0"?><!DOCTYPE r [<!ENTITY a "aaaa">]><rss><channel><item><title>&a;</title></item></channel></rss>"#;
        assert!(parse_rss(evil, "media").is_empty());
    }

    #[test]
    fn shortens_company_names() {
        assert_eq!(short_company_name("NVIDIA Corporation"), "NVIDIA");
        assert_eq!(short_company_name("Equinor ASA"), "Equinor");
        assert_eq!(short_company_name("Nintendo Co., Ltd."), "Nintendo");
        assert_eq!(short_company_name("Apple Inc."), "Apple");
    }

    #[test]
    fn own_releases_only() {
        assert!(is_own_release("NVIDIA Announces Financial Results for Third Quarter", "NVIDIA"));
        assert!(is_own_release("Equinor ASA: Mandatory notification of trade", "Equinor"));
        assert!(is_own_release("Today NVIDIA reports record revenue", "NVIDIA"));
        assert!(!is_own_release("Rockwell Automation Demonstrates Offline AI with NVIDIA", "NVIDIA"));
    }

    #[test]
    fn company_query_limits_sites() {
        let q = query("Equinor", "company", Some(crate::time::ymd(2023, 5, 1)), None);
        assert!(q.starts_with("\"Equinor\" (site:prnewswire.com OR"));
        assert!(q.ends_with("after:2023-05-01"));
    }
}
