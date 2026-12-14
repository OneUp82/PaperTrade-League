//! Norwegian text about a company. First choice is the intro of the company's article on
//! Norwegian Wikipedia (written by people, in Norwegian). If there is none, the start of
//! Yahoo's English description is machine translated by MyMemory. Only the company's name
//! and description are sent; nothing about the user.

use crate::net::{Net, NetError};
use crate::news::short_company_name;
use reqwest::Url;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompanyNb {
    /// Norwegian text, or empty when nothing could be found or translated.
    pub text: String,
    /// "wikipedia", "translated" or "" (none).
    pub source: String,
    /// Link to the Wikipedia article, when that is the source.
    pub url: Option<String>,
    pub sector: String,
    pub industry: String,
    pub country: String,
}

/// Words that show an article is about a business, not a place or a person.
const BUSINESS_WORDS: &[&str] = &[
    "selskap", "konsern", "virksomhet", "produsent", "bank", "rederi", "firma", "foretak", "bedrift",
    "børs", "holding", "leverandør", "konglomerat", "forsikring", "operatør", "utvikler", "produserer",
];

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect()
}

/// True when a Wikipedia hit plausibly is the company: the title shares the name's first
/// word and the text talks about a business.
pub fn plausible(company: &str, title: &str, text: &str) -> bool {
    let short = norm(&short_company_name(company));
    let Some(first) = short.split_whitespace().find(|w| w.chars().count() >= 3) else { return false };
    let title = norm(title);
    let text = text.to_lowercase();
    title.split_whitespace().any(|w| w == first) && BUSINESS_WORDS.iter().any(|b| text.contains(b))
}

pub async fn wikipedia(net: &Net, company: &str) -> Result<Option<(String, String)>, NetError> {
    let query = short_company_name(company);
    let mut u = Url::parse("https://no.wikipedia.org/w/api.php").expect("static url");
    u.query_pairs_mut()
        .append_pair("action", "query")
        .append_pair("list", "search")
        .append_pair("srsearch", &query)
        .append_pair("srlimit", "3")
        .append_pair("format", "json");
    let search = net.get_json(u).await?;
    let titles: Vec<String> = search
        .pointer("/query/search")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x["title"].as_str().map(String::from)).collect())
        .unwrap_or_default();
    for title in titles {
        let mut u = Url::parse("https://no.wikipedia.org/api/rest_v1/page/summary/").expect("static url");
        u.path_segments_mut().expect("base url").pop_if_empty().push(&title.replace(' ', "_"));
        let page = net.get_json(u).await?;
        if page["type"].as_str() != Some("standard") {
            continue;
        }
        let text = page["extract"].as_str().unwrap_or("").trim().to_string();
        let desc = page["description"].as_str().unwrap_or("");
        if text.len() < 60 || !plausible(company, &title, &format!("{desc} {text}")) {
            continue;
        }
        let url = page.pointer("/content_urls/desktop/page").and_then(|v| v.as_str()).unwrap_or("");
        let url = if url.starts_with("https://no.wikipedia.org/") { url.to_string() } else { String::new() };
        return Ok(Some((text, url)));
    }
    Ok(None)
}

/// The first sentences of a text, at most about `max` characters, cut at a sentence end.
pub fn first_sentences(text: &str, max: usize) -> String {
    let mut out = String::new();
    for part in text.split_inclusive(". ") {
        if !out.is_empty() && out.len() + part.len() > max {
            break;
        }
        out.push_str(part);
    }
    if out.len() > max + 200 {
        out = out.chars().take(max).collect();
    }
    out.trim().to_string()
}

/// Machine translation, English to Norwegian, in pieces small enough for the free service.
pub async fn translate(net: &Net, text: &str) -> Result<Option<String>, NetError> {
    let mut pieces: Vec<String> = Vec::new();
    let mut cur = String::new();
    for s in text.split_inclusive(". ") {
        if cur.len() + s.len() > 450 && !cur.is_empty() {
            pieces.push(std::mem::take(&mut cur));
        }
        cur.push_str(s);
    }
    if !cur.trim().is_empty() {
        pieces.push(cur);
    }
    let mut out = Vec::new();
    for p in pieces {
        let p: String = p.chars().take(480).collect();
        let mut u = Url::parse("https://api.mymemory.translated.net/get").expect("static url");
        u.query_pairs_mut().append_pair("q", p.trim()).append_pair("langpair", "en|no");
        let json = net.get_json(u).await?;
        let done = json["responseStatus"].as_i64() == Some(200) || json["responseStatus"].as_str() == Some("200");
        let t = json.pointer("/responseData/translatedText").and_then(|v| v.as_str()).unwrap_or("");
        if !done || json["quotaFinished"].as_bool() == Some(true) || t.is_empty() || t.to_uppercase().contains("MYMEMORY WARNING") {
            return Ok(None);
        }
        out.push(t.trim().to_string());
    }
    Ok(Some(out.join(" ")))
}

pub fn sector_nb(s: &str) -> Option<&'static str> {
    Some(match s {
        "Technology" => "Teknologi",
        "Energy" => "Energi",
        "Financial Services" => "Finans",
        "Healthcare" => "Helse",
        "Industrials" => "Industri",
        "Consumer Cyclical" => "Forbruksvarer (sykliske)",
        "Consumer Defensive" => "Forbruksvarer (defensive)",
        "Communication Services" => "Kommunikasjon og media",
        "Basic Materials" => "Råvarer og materialer",
        "Real Estate" => "Eiendom",
        "Utilities" => "Kraft og forsyning",
        _ => return None,
    })
}

pub fn country_nb(s: &str) -> Option<&'static str> {
    Some(match s {
        "Norway" => "Norge",
        "United States" => "USA",
        "Sweden" => "Sverige",
        "Denmark" => "Danmark",
        "Finland" => "Finland",
        "Germany" => "Tyskland",
        "France" => "Frankrike",
        "Netherlands" => "Nederland",
        "United Kingdom" => "Storbritannia",
        "Switzerland" => "Sveits",
        "Italy" => "Italia",
        "Spain" => "Spania",
        "Japan" => "Japan",
        "South Korea" => "Sør-Korea",
        "China" => "Kina",
        "Hong Kong" => "Hongkong",
        "Taiwan" => "Taiwan",
        "Bermuda" => "Bermuda",
        "Cyprus" => "Kypros",
        "Ireland" => "Irland",
        "Canada" => "Canada",
        "Brazil" => "Brasil",
        "Israel" => "Israel",
        "Poland" => "Polen",
        "Luxembourg" => "Luxembourg",
        "Belgium" => "Belgia",
        "Faroe Islands" => "Færøyene",
        "Iceland" => "Island",
        "Singapore" => "Singapore",
        "Australia" => "Australia",
        "India" => "India",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plausible_matches() {
        assert!(plausible("Equinor ASA", "Equinor", "Equinor er et norsk børsnotert energiselskap."));
        assert!(plausible("Alphabet Inc.", "Alphabet", "Alphabet Inc. er et selskap dannet av Google"));
        assert!(!plausible("Hafnia Limited", "Vår Energi", "Vår Energi ASA er et norsk olje- og gasselskap"));
        assert!(!plausible("Aker ASA", "Aker (bydel)", "Aker er en bydel i Oslo."));
    }

    #[test]
    fn cuts_at_sentences() {
        let t = "One. Two two. Three three three. Four.";
        assert_eq!(first_sentences(t, 14), "One. Two two.");
        assert_eq!(first_sentences(t, 1000), t);
    }

    #[test]
    #[ignore]
    fn live_lookup() {
        let net = Net::new().unwrap();
        tauri::async_runtime::block_on(async {
            for n in ["Equinor ASA", "Kongsberg Gruppen ASA", "Hafnia Limited", "Nordic Semiconductor ASA", "NVIDIA Corporation", "Samsung Electronics Co., Ltd."] {
                let w = wikipedia(&net, n).await.ok().flatten();
                println!("{n}: {:?}", w.map(|x| x.0.chars().take(90).collect::<String>()));
            }
            let t = translate(&net, "Hafnia Limited owns and operates product and chemical tankers. The company was founded in 2010 and is based in Singapore.").await.unwrap();
            println!("oversatt: {t:?}");
        });
    }
}
