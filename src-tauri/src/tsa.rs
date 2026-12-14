//! Public timestamps (RFC 3161), used when nobody else in a league is online to witness an order.
//!
//! A timestamp authority signs "this fingerprint existed at this time" with its own clock. Only
//! the fingerprint of the order is sent, never the order itself. Every app checks the signature
//! and that the signing certificate chains to one of two well-known roots, so a player cannot
//! make up a time. The answer is signed, so it is safe to fetch over plain HTTP too.

use std::time::Duration;

use rustls_pki_types::{CertificateDer, TrustAnchor, UnixTime};
use sha2::{Digest, Sha256};
use webpki::{EndEntityCert, KeyUsage};

/// Tried in this order. Both are free and need no account.
const SERVERS: &[(&str, &str)] = &[("Sectigo", "https://timestamp.sectigo.com"), ("DigiCert", "http://timestamp.digicert.com")];

/// Sectigo's timestamps chain to this root, which is in Mozilla's list.
const USERTRUST: &[u8] = b"USERTrust RSA Certification Authority";
/// DigiCert's timestamp root is not in Mozilla's list (it is not for websites), so it is built in.
/// Taken from the Windows root store; SHA-256 552F7BDC…0AC89988, as DigiCert publishes it.
const DIGICERT_G4: &[u8] = include_bytes!("digicert_trusted_root_g4.der");

/// Largest token we accept or send on. Real ones are about 6–7 KB.
pub const MAX_TOKEN: usize = 16 * 1024;

const OID_SIGNED_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02];
const OID_TST_INFO: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x10, 0x01, 0x04];
const OID_CONTENT_TYPE: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x03];
const OID_MESSAGE_DIGEST: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x04];
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
const OID_SHA384: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02];
const OID_SHA512: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03];
const OID_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
const OID_RSA_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B];
const OID_RSA_SHA384: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0C];
const OID_RSA_SHA512: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0D];
/// id-kp-timeStamping, 1.3.6.1.5.5.7.3.8.
const EKU_TIME_STAMPING: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x08];

// ------------------------------------------------------------------ a small, strict DER reader

struct Tlv<'a> {
    tag: u8,
    body: &'a [u8],
    /// Tag, length and body together.
    whole: &'a [u8],
}

struct Der<'a>(&'a [u8]);

impl<'a> Der<'a> {
    fn done(&self) -> bool {
        self.0.is_empty()
    }

    fn next(&mut self) -> Option<Tlv<'a>> {
        let b = self.0;
        let tag = *b.first()?;
        if tag & 0x1F == 0x1F {
            return None; // multi-byte tags are never used here
        }
        let first = *b.get(1)? as usize;
        let (len, head) = if first < 0x80 {
            (first, 2)
        } else {
            let n = first & 0x7F;
            if n == 0 || n > 3 {
                return None; // indefinite length, or absurdly long
            }
            let mut len = 0usize;
            for i in 0..n {
                len = (len << 8) | *b.get(2 + i)? as usize;
            }
            (len, 2 + n)
        };
        let end = head.checked_add(len)?;
        let whole = b.get(..end)?;
        self.0 = &b[end..];
        Some(Tlv { tag, body: &whole[head..], whole })
    }

    fn expect(&mut self, tag: u8) -> Option<Tlv<'a>> {
        self.next().filter(|t| t.tag == tag)
    }

    /// Skips an optional element with this tag.
    fn optional(&mut self, tag: u8) -> Option<Tlv<'a>> {
        if self.0.first() == Some(&tag) { self.next() } else { None }
    }
}

/// The OID of an AlgorithmIdentifier.
fn alg_oid<'a>(alg: &Tlv<'a>) -> Option<&'a [u8]> {
    Der(alg.body).expect(0x06).map(|o| o.body)
}

fn hash(oid: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use sha2::{Sha384, Sha512};
    Some(match oid {
        OID_SHA256 => Sha256::digest(data).to_vec(),
        OID_SHA384 => Sha384::digest(data).to_vec(),
        OID_SHA512 => Sha512::digest(data).to_vec(),
        _ => return None,
    })
}

/// "YYYYMMDDHHMMSS[.fff]Z" to unix seconds.
fn gen_time(s: &[u8]) -> Option<i64> {
    let s = std::str::from_utf8(s).ok()?;
    let rest = s.strip_suffix('Z')?;
    let (main, frac) = rest.split_once('.').unwrap_or((rest, ""));
    if main.len() != 14 || !main.bytes().all(|c| c.is_ascii_digit()) || !frac.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n = |a: usize, b: usize| main[a..b].parse::<i16>().ok();
    let dt = jiff::civil::DateTime::new(n(0, 4)?, n(4, 6)? as i8, n(6, 8)? as i8, n(8, 10)? as i8, n(10, 12)? as i8, n(12, 14)? as i8, 0).ok()?;
    Some(jiff::tz::TimeZone::UTC.to_timestamp(dt).ok()?.as_second())
}

fn anchors() -> Vec<TrustAnchor<'static>> {
    static G4: std::sync::OnceLock<Option<TrustAnchor<'static>>> = std::sync::OnceLock::new();
    let g4 = G4.get_or_init(|| {
        static DER: std::sync::OnceLock<CertificateDer<'static>> = std::sync::OnceLock::new();
        let der = DER.get_or_init(|| CertificateDer::from(DIGICERT_G4));
        webpki::anchor_from_trusted_cert(der).ok().map(|a| a.to_owned())
    });
    webpki_roots::TLS_SERVER_ROOTS
        .iter()
        .filter(|a| a.subject.as_ref().windows(USERTRUST.len()).any(|w| w == USERTRUST))
        .cloned()
        .chain(g4.clone())
        .collect()
}

static CHAIN_ALGS: &[&dyn rustls_pki_types::SignatureVerificationAlgorithm] = &[
    webpki::ring::RSA_PKCS1_2048_8192_SHA256,
    webpki::ring::RSA_PKCS1_2048_8192_SHA384,
    webpki::ring::RSA_PKCS1_2048_8192_SHA512,
    webpki::ring::ECDSA_P256_SHA256,
    webpki::ring::ECDSA_P384_SHA384,
];

/// Checks a timestamp token (a CMS ContentInfo) for this fingerprint. Returns the authority's
/// time in unix seconds.
pub fn verify(token: &[u8], imprint: &[u8; 32]) -> Result<i64, &'static str> {
    verify_inner(token, imprint).ok_or("The timestamp is not valid")
}

/// Test builds only: a stand-in token, so league rules can be tested without the network.
#[cfg(test)]
pub fn fake_token(imprint: &[u8; 32], at: i64) -> Vec<u8> {
    [b"KVTEST".as_slice(), &at.to_be_bytes(), imprint].concat()
}

fn verify_inner(token: &[u8], imprint: &[u8; 32]) -> Option<i64> {
    if token.len() > MAX_TOKEN {
        return None;
    }
    #[cfg(test)]
    if let Some(rest) = token.strip_prefix(b"KVTEST") {
        let at = i64::from_be_bytes(rest.get(..8)?.try_into().ok()?);
        return (rest.get(8..)? == imprint).then_some(at);
    }
    // ContentInfo
    let mut top = Der(token);
    let ci = top.expect(0x30)?;
    if !top.done() {
        return None;
    }
    let mut ci = Der(ci.body);
    if ci.expect(0x06)?.body != OID_SIGNED_DATA {
        return None;
    }
    let explicit = ci.expect(0xA0)?;
    let sd = Der(explicit.body).expect(0x30)?;
    // SignedData
    let mut sd = Der(sd.body);
    sd.expect(0x02)?; // version
    sd.expect(0x31)?; // digestAlgorithms
    let encap = sd.expect(0x30)?;
    let certs = sd.optional(0xA0);
    sd.optional(0xA1); // crls
    let signers = sd.expect(0x31)?;
    // encapContentInfo: the TSTInfo
    let mut encap = Der(encap.body);
    if encap.expect(0x06)?.body != OID_TST_INFO {
        return None;
    }
    let econtent = Der(encap.expect(0xA0)?.body).expect(0x04)?;
    let tst_bytes = econtent.body;
    // TSTInfo: version, policy, messageImprint, serialNumber, genTime, ...
    let mut tst = Der(Der(tst_bytes).expect(0x30)?.body);
    tst.expect(0x02)?;
    tst.expect(0x06)?;
    let mi = tst.expect(0x30)?;
    let mut mi = Der(mi.body);
    if alg_oid(&mi.expect(0x30)?)? != OID_SHA256 || mi.expect(0x04)?.body != imprint {
        return None;
    }
    tst.expect(0x02)?;
    let at = gen_time(tst.expect(0x18)?.body)?;
    // The first signer
    let si = Der(signers.body).expect(0x30)?;
    let mut si = Der(si.body);
    si.expect(0x02)?;
    si.next()?; // sid: issuerAndSerialNumber or subjectKeyIdentifier
    let digest_oid = alg_oid(&si.expect(0x30)?)?;
    let attrs = si.expect(0xA0)?;
    let sig_oid = alg_oid(&si.expect(0x30)?)?;
    let signature = si.expect(0x04)?.body;
    // The signed attributes must name the TSTInfo and carry its digest.
    let (mut typed, mut digested) = (false, false);
    let want = hash(digest_oid, tst_bytes)?;
    let mut a = Der(attrs.body);
    while !a.done() {
        let attr = a.expect(0x30)?;
        let mut attr = Der(attr.body);
        let oid = attr.expect(0x06)?.body;
        let mut vals = Der(attr.expect(0x31)?.body);
        match oid {
            OID_CONTENT_TYPE => typed = vals.expect(0x06)?.body == OID_TST_INFO,
            OID_MESSAGE_DIGEST => digested = vals.expect(0x04)?.body == want.as_slice(),
            _ => {}
        }
    }
    if !typed || !digested {
        return None;
    }
    let alg = match (sig_oid, digest_oid) {
        (OID_RSA | OID_RSA_SHA256, OID_SHA256) => webpki::ring::RSA_PKCS1_2048_8192_SHA256,
        (OID_RSA | OID_RSA_SHA384, OID_SHA384) => webpki::ring::RSA_PKCS1_2048_8192_SHA384,
        (OID_RSA | OID_RSA_SHA512, OID_SHA512) => webpki::ring::RSA_PKCS1_2048_8192_SHA512,
        _ => return None,
    };
    // What was signed is the attributes re-tagged as a SET.
    let mut signed = attrs.whole.to_vec();
    signed[0] = 0x31;
    // The certificates that came with the token. One must be a timestamping certificate that
    // chains to our roots, valid at the stamped time, and must have made the signature.
    let mut list = Vec::new();
    let mut c = Der(certs?.body);
    while !c.done() {
        let t = c.next()?;
        if t.tag == 0x30 {
            list.push(CertificateDer::from(t.whole));
        }
    }
    let anchors = anchors();
    let time = UnixTime::since_unix_epoch(Duration::from_secs(u64::try_from(at).ok()?));
    list.iter().enumerate().find_map(|(i, cert)| {
        let ee = EndEntityCert::try_from(cert).ok()?;
        let others: Vec<CertificateDer> = list.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, c)| c.clone()).collect();
        ee.verify_for_usage(CHAIN_ALGS, &anchors, &others, time, KeyUsage::required(EKU_TIME_STAMPING), None, None).ok()?;
        ee.verify_signature(alg, &signed, signature).ok()?;
        Some(at)
    })
}

/// A request for a timestamp of this fingerprint, with the certificates included.
fn request_der(imprint: &[u8; 32]) -> Vec<u8> {
    let mut alg = vec![0x30, 0x0D, 0x06, 0x09];
    alg.extend_from_slice(OID_SHA256);
    alg.extend_from_slice(&[0x05, 0x00]);
    let mut mi = alg;
    mi.extend_from_slice(&[0x04, 0x20]);
    mi.extend_from_slice(imprint);
    let mut body = vec![0x02, 0x01, 0x01, 0x30, mi.len() as u8];
    body.extend_from_slice(&mi);
    body.extend_from_slice(&[0x01, 0x01, 0xFF]);
    let mut out = vec![0x30, body.len() as u8];
    out.extend_from_slice(&body);
    out
}

/// The token inside a TimeStampResp, if it was granted.
fn token_of(resp: &[u8]) -> Option<&[u8]> {
    let mut top = Der(resp);
    let r = top.expect(0x30)?;
    let mut r = Der(r.body);
    let status = r.expect(0x30)?;
    let code = Der(status.body).expect(0x02)?.body;
    if code != [0] && code != [1] {
        return None;
    }
    Some(r.expect(0x30)?.whole)
}

fn client() -> Result<&'static reqwest::Client, String> {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(c) = C.get() {
        return Ok(c);
    }
    let c = reqwest::Client::builder()
        .user_agent("PaperTradeLeague")
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    Ok(C.get_or_init(|| c))
}

/// Gets a checked timestamp for this fingerprint. Returns the token, the time and who signed it.
pub async fn stamp(imprint: &[u8; 32]) -> Result<(Vec<u8>, i64, &'static str), String> {
    let client = client()?;
    let req = request_der(imprint);
    for (who, url) in SERVERS {
        let Ok(resp) = client.post(*url).header("Content-Type", "application/timestamp-query").body(req.clone()).send().await else {
            continue;
        };
        if !resp.status().is_success() || resp.content_length().is_some_and(|n| n as usize > 4 * MAX_TOKEN) {
            continue;
        }
        let Ok(body) = resp.bytes().await else { continue };
        if let Some(tok) = token_of(&body) {
            if let Ok(at) = verify(tok, imprint) {
                return Ok((tok.to_vec(), at, who));
            }
        }
    }
    Err("Fikk ikke kontakt med noen andre i ligaen eller med en nettklokke. Sjekk at du er på nett, og prøv igjen.".into())
}

/// Which authority signed a token, for showing in the app.
pub fn signer(token: &[u8]) -> &'static str {
    if token.windows(7).any(|w| w == b"Sectigo") {
        "Sectigo"
    } else if token.windows(8).any(|w| w == b"DigiCert") {
        "DigiCert"
    } else {
        "nettklokke"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tsa").join(name);
        let resp = std::fs::read(p).unwrap();
        token_of(&resp).unwrap().to_vec()
    }

    fn imprint() -> [u8; 32] {
        Sha256::digest(b"kursvakt test").into()
    }

    #[test]
    fn real_tokens_from_both_authorities_check_out() {
        for (name, who) in [("sectigo.tsr", "Sectigo"), ("digicert.tsr", "DigiCert")] {
            let tok = fixture(name);
            let at = verify(&tok, &imprint()).unwrap_or_else(|_| panic!("{name}"));
            assert!((at - 1_797_257_599).abs() < 10, "{name}: {at}");
            assert_eq!(signer(&tok), who);
        }
    }

    #[test]
    fn wrong_fingerprint_or_changed_bytes_are_refused() {
        let tok = fixture("sectigo.tsr");
        let mut other = imprint();
        other[0] ^= 1;
        assert!(verify(&tok, &other).is_err());
        // Change the signed content (fingerprint, serial, time) or the signature: refused.
        let at = tok.windows(32).position(|w| w == imprint()).unwrap();
        for i in (at - 20..at + 80).chain(tok.len() - 64..tok.len()) {
            let mut bad = tok.clone();
            bad[i] ^= 0x01;
            assert!(verify(&bad, &imprint()).is_err(), "byte {i} changed and still accepted");
        }
        assert!(verify(&tok[..tok.len() - 1], &imprint()).is_err());
        assert!(verify(&[], &imprint()).is_err());
    }

    #[test]
    fn only_the_two_roots_are_trusted() {
        assert_eq!(anchors().len(), 2);
        let fp: [u8; 32] = Sha256::digest(DIGICERT_G4).into();
        assert_eq!(crate::game::hex(&fp), "552f7bdcf1a7af9e6ce672017f4f12abf77240c78e761ac203d1d9d20ac89988");
    }

    #[test]
    fn request_is_well_formed() {
        let r = request_der(&imprint());
        let mut d = Der(&r);
        let s = d.expect(0x30).unwrap();
        assert!(d.done());
        assert_eq!(s.whole.len(), r.len());
    }

    #[test]
    fn times_parse() {
        assert_eq!(gen_time(b"20261214141319Z"), Some(1_797_257_599));
        assert_eq!(gen_time(b"20261214141319.123Z"), Some(1_797_257_599));
        assert_eq!(gen_time(b"2026121414131Z"), None);
        assert_eq!(gen_time(b"20261214141319"), None);
    }

    /// Asks the real authorities. Run with: cargo test live_stamp -- --ignored
    #[test]
    #[ignore]
    fn live_stamp() {
        let im: [u8; 32] = Sha256::digest(b"kursvakt live").into();
        let (tok, at, who) = tauri::async_runtime::block_on(stamp(&im)).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        println!("{who}: {} bytes, {}s off", tok.len(), at - now);
        assert!((at - now).abs() < 120);
        assert_eq!(verify(&tok, &im).unwrap(), at);
    }
}
