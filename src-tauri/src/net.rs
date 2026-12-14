//! All outgoing HTTP goes through here. Only https to a short list of hosts is allowed,
//! redirects are checked against the same list, and response bodies are size-capped.

use reqwest::{redirect, Client, Url};
use std::sync::Arc;
use std::time::Duration;
use tauri::async_runtime::Mutex;

const MAX_BODY: usize = 8 * 1024 * 1024;

/// A generic desktop browser string. Contains nothing about the user or this machine.
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

const ALLOWED_HOSTS: &[&str] = &[
    "query1.finance.yahoo.com",
    "query2.finance.yahoo.com",
    "fc.yahoo.com",
    "news.google.com",
    "no.wikipedia.org",
    "api.mymemory.translated.net",
    // The add-on store. Everything from it is checked against the publisher's signature.
    "raw.githubusercontent.com",
];

pub fn host_allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h))
}

#[derive(Debug)]
pub enum NetError {
    /// Could not reach the server at all (offline, DNS, timeout).
    Offline,
    /// The server answered with an error status.
    Status(u16),
    /// Anything else: blocked host, oversize body, bad data.
    Other(String),
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Offline => write!(f, "No contact with the data source"),
            NetError::Status(404) => write!(f, "No data found for this ticker"),
            NetError::Status(429) => write!(f, "The data source asks us to wait a little (too many requests)"),
            NetError::Status(s) => write!(f, "The data source answered with error {s}"),
            NetError::Other(m) => write!(f, "{m}"),
        }
    }
}

fn map_reqwest(e: reqwest::Error) -> NetError {
    if e.is_connect() || e.is_timeout() || e.is_request() {
        NetError::Offline
    } else {
        NetError::Other(format!("Nettverksfeil: {e}"))
    }
}

#[derive(Clone)]
pub struct Net {
    client: Client,
    crumb: Arc<Mutex<Option<String>>>,
}

impl Net {
    pub fn new() -> Result<Self, String> {
        let policy = redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("for mange omdirigeringer")
            } else if host_allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        });
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            .redirect(policy)
            .cookie_store(true)
            .https_only(true)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { client, crumb: Arc::new(Mutex::new(None)) })
    }

    pub async fn get(&self, url: Url) -> Result<Vec<u8>, NetError> {
        if !host_allowed(&url) {
            return Err(NetError::Other("Blokkert adresse".into()));
        }
        let mut req = self.client.get(url.clone());
        // Wikimedia refuses browser-like agents from programs. It gets an honest, anonymous name.
        if url.host_str() == Some("no.wikipedia.org") {
            req = req.header(reqwest::header::USER_AGENT, "PaperTradeLeague/0.5 (learning app)");
        }
        let mut resp = req.send().await.map_err(map_reqwest)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(NetError::Status(status.as_u16()));
        }
        let mut buf = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(map_reqwest)? {
            if buf.len() + chunk.len() > MAX_BODY {
                return Err(NetError::Other("The answer from the data source was too large".into()));
            }
            buf.extend_from_slice(&chunk);
        }
        Ok(buf)
    }

    pub async fn get_json(&self, url: Url) -> Result<serde_json::Value, NetError> {
        let body = self.get(url).await?;
        serde_json::from_slice(&body).map_err(|_| NetError::Other("Unexpected answer from the data source".into()))
    }

    /// Yahoo needs a cookie plus a "crumb" token for the key-figures endpoint.
    pub async fn crumb(&self) -> Result<String, NetError> {
        let mut guard = self.crumb.lock().await;
        if let Some(c) = guard.as_ref() {
            return Ok(c.clone());
        }
        // This request only sets a cookie; its status (often 404) does not matter.
        let _ = self.client.get("https://fc.yahoo.com/").send().await;
        let url = Url::parse("https://query2.finance.yahoo.com/v1/test/getcrumb").expect("static url");
        let body = self.get(url).await?;
        let crumb = String::from_utf8_lossy(&body).trim().to_string();
        let valid = !crumb.is_empty()
            && crumb.len() <= 64
            && crumb.chars().all(|c| c.is_ascii_graphic() && c != '<' && c != '>');
        if !valid {
            return Err(NetError::Other("Could not get access to key figures".into()));
        }
        *guard = Some(crumb.clone());
        Ok(crumb)
    }

    pub async fn reset_crumb(&self) {
        *self.crumb.lock().await = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowlisted_https_hosts() {
        let ok = |s: &str| host_allowed(&Url::parse(s).unwrap());
        assert!(ok("https://query2.finance.yahoo.com/v8/finance/chart/AAPL"));
        assert!(ok("https://news.google.com/rss/search?q=x"));
        assert!(!ok("http://query2.finance.yahoo.com/"));
        assert!(!ok("https://evil.example.com/"));
        assert!(!ok("https://query2.finance.yahoo.com.evil.com/"));
        assert!(!ok("https://user:pw@news.google.com/"));
        assert!(!ok("https://news.google.com:8443/"));
    }
}
