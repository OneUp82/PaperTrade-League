<div align="center">

# PaperTrade League

**A free stock market simulator and paper trading game.**
Learn to invest with play money, real prices and real news, then challenge your friends in a stock trading league.

[![License: PolyForm Noncommercial](https://img.shields.io/badge/license-PolyForm%20Noncommercial-blue)](LICENSE)
![Platforms: Windows, Linux, macOS](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-0078D6)
![Built with Tauri](https://img.shields.io/badge/built%20with-Tauri%202-24C8DB)
![No account needed](https://img.shields.io/badge/account-not%20needed-2ea44f)

[Download](https://github.com/OneUp82/PaperTrade-League/releases) · [Features](#features) · [Screenshots](#screenshots) · [How leagues work](#how-leagues-work) · [Build it yourself](#build-it-yourself)

![PaperTrade League: stock chart with news pins, your own trades and a live news feed](docs/screenshots/market.png)

</div>

## Why PaperTrade League?

Most people learn about the stock market by losing real money. PaperTrade League lets you make those mistakes with play money instead. You trade real stocks at the exchange's real price, see the news that moved them, and get plain-language tips from a built-in teacher. When you are ready, start a league and see who among your friends is the best investor.

- **Free.** No subscription, no ads, no in-app purchases.
- **No account.** No sign-up, no email, no API key. Open the app and start.
- **Private.** Your portfolio, lists and settings stay on your own computer. There is no PaperTrade League server.
- **Fair leagues.** Every trade is signed and timestamped, so nobody can edit their history or cheat on prices.

> PaperTrade League is a learning tool. Nothing in it is investment advice. Prices come from a free source and are usually 15–20 minutes delayed.

## Features

### Real markets, real prices
Follow stocks, ETFs and indices on Oslo Børs, Stockholm, Copenhagen, Helsinki, London, Frankfurt, Paris, Amsterdam, New York (NYSE and Nasdaq), Tokyo, Hong Kong, Shanghai, Shenzhen, Seoul and Taipei, plus currencies and commodities. Charts from one day to all time, as line, area or candlesticks, with your own chart styles, pattern detection and date comparison.

### News in the chart
Headlines and company press releases appear as pins on the chart, together with how the price moved one hour later and by the close. You learn to see what really moves a stock.

### Stock heatmap
See at a glance what is up and down today. The size of each tile is the company's value, the colour is today's move.

### Paper trading with play money
Choose your start money (USD, EUR or NOK), then buy and sell at the exchange's real price. Market orders, limit orders, brokerage fees and currency exchange work like at a real broker. "Free to trade" always shows how much cash you can still use.

### Leverage and margin calls, safely
Borrow against your shares to try leverage. Interest is counted per day, the loan has a deadline, and if your shares fall too far the broker sells for you in a margin call. A safe way to learn why leverage is risky.

### Stock trading leagues with friends
Start a league, choose the start money and length, and share an invite. Everyone trades with the same rules and the leaderboard updates by itself. See [How leagues work](#how-leagues-work).

### Learn as you go
A built-in guide explains stocks, charts, candlestick patterns, key figures such as P/E and EPS, market slang and the psychology of investing, with a "try it" task for each topic. A teacher gives tips based on your own portfolio.

### Add-ons: languages and local news
The app is in English. Languages and news from other countries are add-ons from the built-in store. The first ones are **Norwegian** (the whole app, including the Learn guide) and **Norwegian news** (E24, DN, Finansavisen, NRK and more). Add-ons are text and settings only, never code, and every one is signed, so all players run the same app.

## Screenshots

| | |
|---|---|
| ![Stock heatmap showing today's winners and losers](docs/screenshots/heatmap.png) | ![Practice portfolio with free cash, holdings and a teacher](docs/screenshots/practice.png) |
| **Heatmap**: today's winners and losers at a glance | **Practice game**: your portfolio, free cash and tips |
| ![Borrowing play money with interest and margin call rules](docs/screenshots/loan.png) | ![Learn guide explaining stocks in plain words](docs/screenshots/learn.png) |
| **Loans**: learn leverage and margin calls safely | **Learn**: the basics in plain words |

![Add-on store with Norwegian language pack and Norwegian news](docs/screenshots/addons.png)

## How leagues work

There is no central server. The apps in a league talk directly to each other, end-to-end encrypted. Each player has a key that is created on their own computer, and every trade is signed with it and stamped by a public timestamp service. Every app checks every other player's trades against the real prices at that time, so a changed history, a made-up price or a trade "back in time" is caught by everyone.

## Install

Download the file for your system from [Releases](https://github.com/OneUp82/PaperTrade-League/releases):

| System | File | How to install |
|---|---|---|
| **Windows** 10 and 11 | `…_x64-setup.exe` | Run it. See Smart App Control below. |
| **Linux**, most distributions | `….AppImage` | Make it executable (`chmod +x PaperTrade*.AppImage`) and run it. |
| **Ubuntu, Debian, Mint** | `….deb` | `sudo apt install ./PaperTrade*.deb` |
| **macOS** (Apple Silicon and Intel) | `….dmg` | Open it and drag the app to Applications. See macOS below. |

### Windows Smart App Control

PaperTrade League is not signed with a paid code-signing certificate. If **Smart App Control** is on, Windows will block the installer, and there is no "run anyway" button.

You can check this in **Windows Security → App & browser control → Smart App Control**.

- If it is **off** or in **evaluation**, Windows may show "Windows protected your PC". Click **More info → Run anyway**.
- If it is **on**, the app cannot be installed while it stays on. You can turn it off on the same page. On some versions of Windows it cannot be turned back on without resetting Windows, so read what the page says and decide calmly whether that is right for you.

If you prefer, you can build the app yourself from the source code instead (see below).

### macOS

The app is not notarised by Apple, so macOS may say it "cannot be opened" or "is damaged". Right-click the app in Applications and choose **Open**, then **Open** again. If macOS still refuses, run this once in Terminal:

```sh
xattr -cr "/Applications/PaperTrade League.app"
```

### Linux

The app needs WebKitGTK, which most desktop distributions already have. If the AppImage does not start, install `libwebkit2gtk-4.1` from your package manager.

## Where your data is

| What | Where |
|---|---|
| Prices, news, lists, settings, your portfolio and leagues | Windows: `%APPDATA%\no.papertradeleague.desktop\papertrade.sqlite` |
| | Linux: `~/.local/share/no.papertradeleague.desktop/papertrade.sqlite` |
| | macOS: `~/Library/Application Support/no.papertradeleague.desktop/papertrade.sqlite` |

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

## Keywords

Paper trading · stock market simulator · stock trading game · virtual stock exchange · fantasy stock league · investing game · learn to invest · stock market for beginners · trading simulator · stock heatmap · candlestick patterns · Oslo Børs · Nasdaq · NYSE · open source style, noncommercial.

## License

PaperTrade League is free for any **noncommercial** use: personal use, learning, teaching, research, hobby projects and nonprofit organisations. You may read, change and share the code under the [PolyForm Noncommercial License 1.0.0](LICENSE).

**Commercial use needs a separate license.** If you want to use PaperTrade League, or code from it, in something that makes money, contact [OneUp82](https://github.com/OneUp82) first.

The add-ons in `addons/` are under the same license.
