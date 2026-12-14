# PaperTrade League

Learn the stock market with play money, on your own or against friends.

PaperTrade League is a small desktop app for Windows. It shows real prices from markets around the world, lets you practise trading with play money, and lets you start a league where friends compete on the same terms. There is no account, no server of ours and no API key. Everything stays on your computer.

> Nothing in the app is investment advice. Prices come from a free, unofficial source and are usually 15–20 minutes delayed.

## What you can do

- **Follow markets.** Oslo, the Nordics, London, continental Europe, the US, Japan, China, Hong Kong, Korea and Taiwan, plus currencies and commodities. Charts from one day to all time, as line, area or candles, with your own chart styles.
- **Heatmap.** See at a glance what is up and down today, by list or sector.
- **News.** Headlines and company announcements, shown as pins in the chart together with how the price moved afterwards.
- **Practise with play money.** Choose your start money (USD, EUR or NOK) and buy and sell at the exchange's real price. Orders, limit orders and brokerage work like at a real broker.
- **Borrow.** Try leverage safely: borrow against your shares, pay interest per day, and see what a margin call feels like.
- **Leagues.** Start a league, share an invite, and compete with friends. Every trade is signed and timestamped, so nobody can change their history afterwards. The apps talk directly to each other; there is no central server.
- **Learn.** A built-in guide and glossary that explain the basics in plain words, with a "try it" task for each topic.
- **Languages.** English, with a Norwegian language pack. More languages can be added as packs.

## Install

Download the installer from [Releases](https://github.com/OneUp82/PaperTrade-League/releases) and run it.

### Windows Smart App Control

PaperTrade League is not signed with a paid code-signing certificate. If **Smart App Control** is on, Windows will block the installer, and there is no "run anyway" button.

You can check this in **Windows Security → App & browser control → Smart App Control**.

- If it is **off** or in **evaluation**, Windows may show "Windows protected your PC". Click **More info → Run anyway**.
- If it is **on**, the app cannot be installed while it stays on. You can turn it off on the same page. On some versions of Windows it cannot be turned back on without resetting Windows, so read what the page says and decide calmly whether that is right for you.

If you prefer, you can build the app yourself from the source code instead (see below).

## Where your data is

| What | Where |
|---|---|
| Prices, news, lists, settings, your portfolio and leagues | `%APPDATA%\no.papertradeleague.desktop\papertrade.sqlite` |

Uninstalling the app keeps this file. Delete the folder if you want to remove everything.

## Build it yourself

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the Microsoft C++ Build Tools (see the [Tauri prerequisites](https://tauri.app/start/prerequisites/)).

```powershell
npm install
npm run tauri build
```

The installer ends up in `src-tauri\target\release\bundle\nsis\`.

For development, `npm run tauri dev` starts the app with live reload.

Tests:

```powershell
cd src-tauri
cargo test
```

Tests against the real data sources are skipped by default. Run them with `cargo test live -- --ignored --nocapture`.

## Security and privacy

- **Few, fixed destinations.** The app only fetches data over https from Yahoo Finance, Google News, Wikipedia and a translation service. Every other address is blocked, also after redirects.
- **Leagues** connect the apps with [iroh](https://iroh.computer), end-to-end encrypted. When two computers cannot reach each other directly, traffic goes through iroh's public relays, which cannot read it. Trade timestamps come from public RFC 3161 timestamp servers (Sectigo and DigiCert).
- **No outside code in the window.** A strict content security policy allows no remote scripts and no inline code. The window never shows outside web pages; links open in your normal browser, and only https links.
- **Checked input.** Everything the window sends is validated before use, and the database only uses parameterised queries. News feeds are read without DTD support, so XML attacks do not work.
- **Your identity is a key on your computer.** Your player ID is an Ed25519 key created on first start. It never leaves your machine; only the public part is shared with leagues you join.
- **Dependencies.** `npm audit` and `cargo audit` report no known vulnerabilities (December 2026). `cargo audit` lists a few dependencies as unmaintained, but none with a known vulnerability.

Found a security problem? Please open an issue without details, or contact the maintainer, before you publish it.

## Data sources

Prices and company data come from Yahoo Finance's unofficial interface. It can change without notice, and its terms apply to the data. News comes from Google News and the sources it links to.

## License

PaperTrade League is free for any **noncommercial** use: personal use, learning, teaching, research, hobby projects and nonprofit organisations. You may read, change and share the code under the [PolyForm Noncommercial License 1.0.0](LICENSE).

**Commercial use needs a separate license.** If you want to use PaperTrade League, or code from it, in something that makes money, contact [OneUp82](https://github.com/OneUp82) first.

The add-ons in `addons/` are under the same license.
