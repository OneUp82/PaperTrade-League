//! The publisher's tool for add-ons. Run from src-tauri:
//!
//!   cargo run --example addon_tool -- keygen            make the publisher key (once)
//!   cargo run --example addon_tool -- pubkey            show the public key for addons.rs
//!   cargo run --example addon_tool -- build ../addons   check, sign and index every add-on
//!
//! `build` reads addons/src/*.json and writes addons/dist/<id>.ptladdon plus a signed
//! addons/dist/index.ptlindex. The private key lives outside the project, in
//! %USERPROFILE%\.papertrade-keys\addon-publisher.key, and must never be committed.

use ed25519_dalek::SigningKey;
use papertrade_league_lib::addons;
use std::path::{Path, PathBuf};

fn key_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).expect("no home folder");
    Path::new(&home).join(".papertrade-keys").join("addon-publisher.key")
}

fn load_key() -> SigningKey {
    let text = std::fs::read_to_string(key_path()).unwrap_or_else(|_| fail("No publisher key. Run `keygen` first."));
    let bytes = data_encoding::HEXLOWER.decode(text.trim().as_bytes()).unwrap_or_else(|_| fail("The key file is damaged"));
    SigningKey::from_bytes(&bytes.try_into().unwrap_or_else(|_| fail("The key file is damaged")))
}

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("keygen") => {
            let path = key_path();
            if path.exists() {
                fail("A key already exists. Making a new one would lock out every add-on signed with the old one.");
            }
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).expect("random");
            std::fs::create_dir_all(path.parent().unwrap()).expect("create key folder");
            std::fs::write(&path, data_encoding::HEXLOWER.encode(&seed)).expect("write key");
            println!("Key written to {}", path.display());
            println!("Public key: {:?}", SigningKey::from_bytes(&seed).verifying_key().to_bytes());
        }
        Some("pubkey") => println!("{:?}", load_key().verifying_key().to_bytes()),
        Some("build") => {
            let root = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("../addons"));
            let key = load_key();
            if key.verifying_key().to_bytes() != addons::PUBLISHER_KEY {
                fail("This key does not match PUBLISHER_KEY in src/addons.rs");
            }
            let dist = root.join("dist");
            std::fs::create_dir_all(&dist).expect("create dist");
            let mut srcs: Vec<PathBuf> = std::fs::read_dir(root.join("src"))
                .expect("read addons/src")
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            srcs.sort();
            let mut list = Vec::new();
            for p in srcs {
                let raw = std::fs::read_to_string(&p).expect("read add-on");
                // Stored compact, so the signed text has no stray whitespace or line endings.
                let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|e| fail(&format!("{}: {e}", p.display())));
                let body = serde_json::to_string(&v).unwrap();
                let info = addons::check(&body).unwrap_or_else(|e| fail(&format!("{}: {e}", p.display())));
                let file = format!("{}.ptladdon", info.id);
                let sealed = addons::seal(&body, addons::ADDON_CONTEXT, &key);
                std::fs::write(dist.join(&file), &sealed).expect("write add-on");
                println!("{} {} -> dist/{file}", info.id, info.version);
                list.push(serde_json::json!({
                    "id": info.id, "kind": info.kind, "name": info.name, "version": info.version,
                    "description": info.description, "author": info.author, "minApp": info.min_app,
                    "file": file, "sha256": addons::sha256_hex(sealed.as_bytes()), "size": sealed.len(),
                }));
            }
            let published = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
            let index = serde_json::json!({ "format": addons::INDEX_FORMAT, "published": published, "addons": list }).to_string();
            addons::check_index(&index).unwrap_or_else(|e| fail(&e));
            std::fs::write(dist.join("index.ptlindex"), addons::seal(&index, addons::INDEX_CONTEXT, &key)).expect("write index");
            println!("dist/index.ptlindex with {} add-ons", list.len());
        }
        _ => fail("Use: keygen | pubkey | build [addons folder]"),
    }
}
