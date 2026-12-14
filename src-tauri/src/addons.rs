//! Add-ons: language packs and news sources that can be installed from the store.
//!
//! An add-on is data only: texts, number formats and news settings, never code. Every add-on
//! and the store's index are signed by the publisher. The app knows only the publisher's public
//! key, so a file that was changed on the way, or made by someone else, is refused.
//!
//! A signed file is JSON: {"format":"ptl-signed/1","body":"<the add-on as a JSON string>","sig":"<base64>"}.
//! The body is kept as a string, so the signature covers its exact bytes.

use ed25519_dalek::{Signature, VerifyingKey};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// The publisher's public key. Only add-ons signed with the matching private key are accepted.
pub const PUBLISHER_KEY: [u8; 32] = [
    158, 49, 209, 197, 170, 52, 177, 186, 136, 196, 125, 209, 199, 50, 167, 108, 38, 194, 167, 89, 54, 219, 34, 209, 28, 85, 135, 11, 18, 182, 175, 160,
];

/// Where the store's index and add-ons are: the addons/dist folder of the public repository.
pub const STORE_BASE: &str = "https://raw.githubusercontent.com/OneUp82/PaperTrade-League/main/addons/dist/";

pub const SIGNED_FORMAT: &str = "ptl-signed/1";
pub const ADDON_FORMAT: &str = "ptl-addon/1";
pub const INDEX_FORMAT: &str = "ptl-addons-index/1";
/// Signatures are made over this text plus the body, so an add-on can never pass as an index.
pub const ADDON_CONTEXT: &[u8] = b"PaperTrade League add-on v1\n";
pub const INDEX_CONTEXT: &[u8] = b"PaperTrade League add-on index v1\n";

/// Largest add-on file. The Norwegian language pack is about 200 kB.
pub const MAX_FILE: usize = 2 * 1024 * 1024;

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS addons (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  version TEXT NOT NULL,
  body TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  installed_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS addons_meta (
  key TEXT PRIMARY KEY,
  value INTEGER NOT NULL
);";

#[derive(Serialize, Deserialize)]
struct Signed {
    format: String,
    body: String,
    sig: String,
}

/// Checks a signed file and gives back its body.
pub fn open(file: &str, context: &[u8], key: &[u8; 32]) -> Result<String, String> {
    if file.len() > MAX_FILE {
        return Err("The add-on file is too large".into());
    }
    let s: Signed = serde_json::from_str(file).map_err(|_| "This is not a PaperTrade League add-on file".to_string())?;
    if s.format != SIGNED_FORMAT {
        return Err("This add-on is made for another version of the app".into());
    }
    let sig = data_encoding::BASE64.decode(s.sig.as_bytes()).map_err(|_| "The add-on's signature is damaged".to_string())?;
    let sig = Signature::from_slice(&sig).map_err(|_| "The add-on's signature is damaged".to_string())?;
    let vk = VerifyingKey::from_bytes(key).map_err(|_| "The app's publisher key is not set".to_string())?;
    let mut msg = context.to_vec();
    msg.extend_from_slice(s.body.as_bytes());
    vk.verify_strict(&msg, &sig).map_err(|_| "The add-on is not signed by the PaperTrade League publisher, or it has been changed. It was not installed.".to_string())?;
    Ok(s.body)
}

/// Makes a signed file. Used by the publisher's tool, and by the tests.
pub fn seal(body: &str, context: &[u8], key: &ed25519_dalek::SigningKey) -> String {
    use ed25519_dalek::Signer;
    let mut msg = context.to_vec();
    msg.extend_from_slice(body.as_bytes());
    let sig = key.sign(&msg);
    serde_json::to_string_pretty(&Signed { format: SIGNED_FORMAT.into(), body: body.into(), sig: data_encoding::BASE64.encode(&sig.to_bytes()) })
        .expect("plain strings serialize")
}

/// What the app needs to know about an add-on, without its content.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub min_app: String,
}

fn text(v: &Map<String, Value>, k: &str, max: usize) -> Result<String, String> {
    match v.get(k) {
        Some(Value::String(s)) if !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control) => Ok(s.clone()),
        _ => Err(format!("The add-on's {k} is missing or not valid")),
    }
}

fn code(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !s.starts_with('-') && !s.ends_with('-')
}

pub fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.split('.');
    let v = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    (p.next().is_none() && s.len() <= 20).then_some(v)
}

fn domain(s: &str) -> bool {
    s.len() <= 64
        && s.contains('.')
        && s.split('.').all(|l| !l.is_empty() && l.len() <= 40 && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

fn locale(s: &str) -> bool {
    let mut p = s.split('-');
    let lang = p.next().unwrap_or("");
    let region = p.next();
    p.next().is_none()
        && (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_lowercase())
        && region.is_none_or(|r| r.len() == 2 && r.bytes().all(|b| b.is_ascii_uppercase()))
}

/// Every text inside a JSON value: no control characters except new lines, and not too long.
fn plain_texts(v: &Value, depth: usize) -> Result<usize, String> {
    if depth > 12 {
        return Err("The add-on is nested too deeply".into());
    }
    let ok = |s: &str| s.chars().count() <= 4000 && !s.chars().any(|c| c.is_control() && c != '\n');
    match v {
        Value::String(s) if ok(s) => Ok(1),
        Value::String(_) => Err("The add-on has a text that is too long or has hidden characters".into()),
        Value::Array(a) => a.iter().map(|x| plain_texts(x, depth + 1)).sum(),
        Value::Object(o) => {
            let mut n = 0;
            for (k, x) in o {
                if !ok(k) {
                    return Err("The add-on has a text that is too long or has hidden characters".into());
                }
                n += 1 + plain_texts(x, depth + 1)?;
            }
            Ok(n)
        }
        _ => Ok(1),
    }
}

fn string_map(v: Option<&Value>, what: &str) -> Result<(), String> {
    match v {
        None => Ok(()),
        Some(Value::Object(o)) if o.values().all(Value::is_string) => Ok(()),
        _ => Err(format!("The language pack's {what} must be texts")),
    }
}

/// Checks an add-on's body: its description, and that its content is what its kind allows.
pub fn check(body: &str) -> Result<Info, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "The add-on's content is not valid".to_string())?;
    let o = v.as_object().ok_or("The add-on's content is not valid")?;
    if o.get("format").and_then(Value::as_str) != Some(ADDON_FORMAT) {
        return Err("This add-on is made for another version of the app".into());
    }
    let info = Info {
        id: text(o, "id", 32)?,
        kind: text(o, "kind", 16)?,
        name: text(o, "name", 40)?,
        version: text(o, "version", 20)?,
        description: text(o, "description", 300)?,
        author: text(o, "author", 60)?,
        min_app: text(o, "minApp", 20)?,
    };
    if !code(&info.id, 32) {
        return Err("The add-on's id is not valid".into());
    }
    if version(&info.version).is_none() || version(&info.min_app).is_none() {
        return Err("The add-on's version is not valid".into());
    }
    if version(&info.min_app) > version(env!("CARGO_PKG_VERSION")) {
        return Err(format!("This add-on needs PaperTrade League {} or newer", info.min_app));
    }
    if plain_texts(&v, 0)? > 50_000 {
        return Err("The add-on has too many texts".into());
    }
    let allowed: &[&str] = match info.kind.as_str() {
        "language" => {
            let l = o.get("language").and_then(Value::as_object).ok_or("The language pack has no texts")?;
            let lc = l.get("code").and_then(Value::as_str).unwrap_or("");
            if !code(lc, 3) || lc.len() < 2 || lc == "en" {
                return Err("The language pack's language code is not valid".into());
            }
            if !l.get("locale").and_then(Value::as_str).is_some_and(locale) {
                return Err("The language pack's number format is not valid".into());
            }
            if !l.get("strings").is_some_and(Value::is_object) {
                return Err("The language pack has no texts".into());
            }
            string_map(l.get("strings"), "texts")?;
            string_map(l.get("patterns"), "patterns")?;
            if l.get("companyText").is_some_and(|x| !x.is_boolean()) {
                return Err("The language pack's company text setting is not valid".into());
            }
            if l.get("learn").is_some_and(|x| !x.is_object()) {
                return Err("The language pack's Learn pages are not valid".into());
            }
            if let Some(k) = l.keys().find(|k| !matches!(k.as_str(), "code" | "locale" | "strings" | "patterns" | "companyText" | "learn")) {
                return Err(format!("The language pack has an unknown part: {k}"));
            }
            &["language"]
        }
        "news" => {
            let n = o.get("news").and_then(Value::as_object).ok_or("The news add-on has no settings")?;
            let ed = ["hl", "gl", "ceid"].map(|k| n.get(k).and_then(Value::as_str).unwrap_or(""));
            if crate::news::edition(&ed.join("|")).is_none() {
                return Err("The news add-on's edition is not valid".into());
            }
            let sites = n.get("sites").and_then(Value::as_array).ok_or("The news add-on has no list of sites")?;
            if sites.len() > 60 || !sites.iter().all(|s| s.as_str().is_some_and(domain)) {
                return Err("The news add-on's sites are not valid".into());
            }
            if let Some(k) = n.keys().find(|k| !matches!(k.as_str(), "hl" | "gl" | "ceid" | "sites")) {
                return Err(format!("The news add-on has an unknown part: {k}"));
            }
            &["news"]
        }
        _ => return Err("This kind of add-on is not supported by this version of the app".into()),
    };
    let base = ["format", "id", "kind", "name", "version", "description", "author", "minApp"];
    if let Some(k) = o.keys().find(|k| !base.contains(&k.as_str()) && !allowed.contains(&k.as_str())) {
        return Err(format!("The add-on has an unknown part: {k}"));
    }
    Ok(info)
}

/// One add-on in the store's index.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    #[serde(flatten)]
    pub info: Info,
    pub file: String,
    pub sha256: String,
    pub size: usize,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Index {
    pub format: String,
    /// When the index was made. An older index than one seen before is refused.
    pub published: i64,
    pub addons: Vec<Listing>,
}

pub fn check_index(body: &str) -> Result<Index, String> {
    let ix: Index = serde_json::from_str(body).map_err(|_| "The store's list is not valid".to_string())?;
    if ix.format != INDEX_FORMAT {
        return Err("The store is made for another version of the app. Update the app to see it.".into());
    }
    if ix.addons.len() > 500 {
        return Err("The store's list is too long".into());
    }
    for a in &ix.addons {
        let file_ok = a.file.len() <= 64
            && a.file.ends_with(".ptladdon")
            && a.file.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
            && !a.file.contains("..");
        let hash_ok = a.sha256.len() == 64 && a.sha256.bytes().all(|b| b.is_ascii_hexdigit());
        if !file_ok || !hash_ok || a.size > MAX_FILE || !code(&a.info.id, 32) || version(&a.info.version).is_none() {
            return Err("The store's list is not valid".into());
        }
    }
    Ok(ix)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

// ---------------------------------------------------------------- add-ons that come with the app

/// Signed copies of the publisher's add-ons, so the store works before it is online and
/// without a connection. They are checked like any download before they are installed.
const BUILT_IN: &[&str] = &[include_str!("../../addons/dist/lang-no.ptladdon"), include_str!("../../addons/dist/news-no.ptladdon")];

/// The add-ons that come with the app and pass the signature check, with their files.
fn built_in_files() -> Vec<(Listing, &'static str)> {
    BUILT_IN
        .iter()
        .filter_map(|file| {
            let body = open(file, ADDON_CONTEXT, &PUBLISHER_KEY).ok()?;
            let info = check(&body).ok()?;
            Some((Listing { info, file: String::new(), sha256: sha256_hex(file.as_bytes()), size: file.len() }, *file))
        })
        .collect()
}

pub fn built_in() -> Vec<Listing> {
    built_in_files().into_iter().map(|(l, _)| l).collect()
}

pub fn built_in_file(id: &str) -> Option<(Listing, &'static str)> {
    built_in_files().into_iter().find(|(l, _)| l.info.id == id)
}

// ---------------------------------------------------------------- stored add-ons

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    #[serde(flatten)]
    pub info: Info,
    pub enabled: bool,
    pub installed_at: i64,
    /// The add-on's content: the "language" or "news" part.
    pub content: Value,
}

/// Stores a checked add-on. An older version than the one installed is refused.
pub fn store(conn: &Connection, body: &str, now: i64) -> Result<Info, String> {
    let info = check(body)?;
    let have: Option<String> = conn
        .query_row("SELECT version FROM addons WHERE id = ?1", [&info.id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if have.as_deref().and_then(version) > version(&info.version) {
        return Err(format!("A newer version of {} is already installed", info.name));
    }
    if info.kind == "news" {
        conn.execute("UPDATE addons SET enabled = 0 WHERE kind = 'news' AND id != ?1", [&info.id]).map_err(|e| e.to_string())?;
    }
    conn.execute(
        "INSERT INTO addons(id, kind, version, body, enabled, installed_at) VALUES (?1, ?2, ?3, ?4, 1, ?5)
         ON CONFLICT(id) DO UPDATE SET kind = ?2, version = ?3, body = ?4",
        params![info.id, info.kind, info.version, body, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(info)
}

pub fn installed(conn: &Connection) -> Result<Vec<Installed>, String> {
    let mut st = conn.prepare("SELECT body, enabled, installed_at FROM addons ORDER BY kind, id").map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, i64>(2)?)))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (body, enabled, installed_at) = row.map_err(|e| e.to_string())?;
        // Checked again on every start, so a damaged row is skipped instead of used.
        let Ok(info) = check(&body) else { continue };
        let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let content = v.get(info.kind.as_str()).cloned().unwrap_or(Value::Null);
        out.push(Installed { info, enabled, installed_at, content });
    }
    Ok(out)
}

pub fn remove(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM addons WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Turns a news add-on on or off. Only one news add-on is on at a time.
pub fn set_enabled(conn: &Connection, id: &str, on: bool) -> Result<(), String> {
    if on {
        conn.execute("UPDATE addons SET enabled = 0 WHERE kind = 'news' AND id != ?1", [id]).map_err(|e| e.to_string())?;
    }
    let n = conn.execute("UPDATE addons SET enabled = ?2 WHERE id = ?1", params![id, on]).map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("That add-on is not installed".into());
    }
    Ok(())
}

/// Refuses an index older than the newest one seen, so an old list cannot be played back.
pub fn accept_index_time(conn: &Connection, published: i64) -> Result<(), String> {
    let seen: Option<i64> = conn
        .query_row("SELECT value FROM addons_meta WHERE key = 'index_published'", [], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if seen.is_some_and(|s| published < s) {
        return Err("The store sent an older list than before. Try again later.".into());
    }
    conn.execute("INSERT INTO addons_meta(key, value) VALUES ('index_published', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1", [published])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn news_body(version: &str) -> String {
        serde_json::json!({
            "format": ADDON_FORMAT, "id": "news-no", "kind": "news", "name": "Norske nyheter", "version": version,
            "description": "News from Norway", "author": "PaperTrade League", "minApp": "0.5.0",
            "news": { "hl": "no", "gl": "NO", "ceid": "NO:no", "sites": ["e24.no", "dn.no"] }
        })
        .to_string()
    }

    fn lang_body() -> String {
        serde_json::json!({
            "format": ADDON_FORMAT, "id": "lang-no", "kind": "language", "name": "Norsk", "version": "1.0.0",
            "description": "Norwegian", "author": "PaperTrade League", "minApp": "0.5.0",
            "language": { "code": "no", "locale": "nb-NO", "strings": { "Buy": "Kjøp" }, "patterns": {}, "companyText": true, "learn": { "glossary": [] } }
        })
        .to_string()
    }

    #[test]
    fn only_the_publishers_signature_is_accepted() {
        let k = key();
        let pk = k.verifying_key().to_bytes();
        let file = seal(&news_body("1.0.0"), ADDON_CONTEXT, &k);
        assert_eq!(open(&file, ADDON_CONTEXT, &pk).unwrap(), news_body("1.0.0"));
        // Another key, a changed body, or an add-on passed off as an index: all refused.
        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(open(&seal(&news_body("1.0.0"), ADDON_CONTEXT, &other), ADDON_CONTEXT, &pk).is_err());
        let changed = file.replace("e24.no", "evil.no");
        assert!(open(&changed, ADDON_CONTEXT, &pk).is_err());
        assert!(open(&file, INDEX_CONTEXT, &pk).is_err());
        assert!(open("not json", ADDON_CONTEXT, &pk).is_err());
    }

    #[test]
    fn content_is_checked() {
        assert_eq!(check(&news_body("1.0.0")).unwrap().kind, "news");
        assert_eq!(check(&lang_body()).unwrap().id, "lang-no");
        let bad = |f: &dyn Fn(&mut Value)| {
            let mut v: Value = serde_json::from_str(&lang_body()).unwrap();
            f(&mut v);
            check(&v.to_string()).is_err()
        };
        assert!(bad(&|v| v["id"] = "Bad Id!".into()));
        assert!(bad(&|v| v["kind"] = "script".into()));
        assert!(bad(&|v| v["script"] = "alert(1)".into()));
        assert!(bad(&|v| v["language"]["code"] = "en".into()));
        assert!(bad(&|v| v["language"]["locale"] = "nb_NO;x".into()));
        assert!(bad(&|v| v["language"]["strings"]["Buy"] = 5.into()));
        assert!(bad(&|v| v["language"]["onload"] = "x".into()));
        assert!(bad(&|v| v["minApp"] = "99.0.0".into()));
        assert!(bad(&|v| v["name"] = "a\u{0007}b".into()));
        let mut n: Value = serde_json::from_str(&news_body("1.0.0")).unwrap();
        n["news"]["sites"] = serde_json::json!(["https://evil.example/x"]);
        assert!(check(&n.to_string()).is_err());
        n["news"]["sites"] = serde_json::json!(["e24.no"]);
        n["news"]["ceid"] = "NO:no&x=1".into();
        assert!(check(&n.to_string()).is_err());
    }

    #[test]
    fn install_update_and_no_downgrade() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        store(&conn, &news_body("1.0.0"), 10).unwrap();
        store(&conn, &news_body("1.1.0"), 20).unwrap();
        assert!(store(&conn, &news_body("1.0.5"), 30).is_err());
        store(&conn, &lang_body(), 40).unwrap();
        let all = installed(&conn).unwrap();
        assert_eq!(all.len(), 2);
        let news = all.iter().find(|a| a.info.kind == "news").unwrap();
        assert_eq!(news.info.version, "1.1.0");
        assert_eq!(news.content["hl"], "no");
        set_enabled(&conn, "news-no", false).unwrap();
        assert!(!installed(&conn).unwrap().iter().find(|a| a.info.id == "news-no").unwrap().enabled);
        remove(&conn, "news-no").unwrap();
        assert_eq!(installed(&conn).unwrap().len(), 1);
        assert!(set_enabled(&conn, "news-no", true).is_err());
    }

    #[test]
    fn the_add_ons_that_come_with_the_app_are_signed() {
        let ids: Vec<String> = built_in().into_iter().map(|l| l.info.id).collect();
        assert_eq!(ids, ["lang-no", "news-no"]);
    }

    #[test]
    fn index_is_checked_and_cannot_go_back_in_time() {
        let body = news_body("1.0.0");
        let ix = serde_json::json!({
            "format": INDEX_FORMAT, "published": 100,
            "addons": [{ "id": "news-no", "kind": "news", "name": "Norske nyheter", "version": "1.0.0",
              "description": "d", "author": "a", "minApp": "0.5.0", "file": "news-no.ptladdon",
              "sha256": sha256_hex(body.as_bytes()), "size": 10 }]
        });
        assert_eq!(check_index(&ix.to_string()).unwrap().addons.len(), 1);
        let mut bad = ix.clone();
        bad["addons"][0]["file"] = "../../etc/passwd".into();
        assert!(check_index(&bad.to_string()).is_err());
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        accept_index_time(&conn, 100).unwrap();
        accept_index_time(&conn, 100).unwrap();
        assert!(accept_index_time(&conn, 99).is_err());
    }
}
