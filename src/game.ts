import { AreaSeries, ColorType, createChart, type IChartApi, type UTCTimestamp } from "lightweight-charts";
import { api, getJson, setJson, type Board, type FeedItem, type GameQuote, type GameState, type LeagueInfo, type Leagues, type OrderView, type Quote, type Loan } from "./api";
import { $, clear, h, toast } from "./dom";
import type { Position } from "./chart";
import * as fmt from "./format";
import { exchangeOf, status as exchangeStatus, whenLabel } from "./markets";
import { locale, t } from "./i18n";

let game: GameState | null = null;
let error = "";
let valueChart: IChartApi | null = null;
let onOpenSymbol: (symbol: string) => void = () => {};
let onChanged: (g: GameState) => void = () => {};
let onPositions: () => void = () => {};

/** Which portfolio the game page shows: null = the private practice portfolio, else a league id. */
let scope: string | null = null;
let leagues: Leagues | null = null;
let board: Board | null = null;
let boardError = "";
/** Which part of a league page shows: the table, or the live log of everyone's trades. */
let leagueTab: "table" | "feed" = "table";
let feed: FeedItem[] = [];

export function initGame(open: (symbol: string) => void, changed: (g: GameState) => void, positions: () => void) {
  onOpenSymbol = open;
  onChanged = changed;
  onPositions = positions;
  // While the game page is open, keep the league table and the online count fresh, and pick up
  // orders that got their price in the background.
  window.setInterval(() => {
    if ($("#view-game").hidden) return;
    if (game?.orders.some((o) => o.state === "open")) void loadGame();
    else void refreshLeagues();
  }, 20_000);
  // The live trade log updates more often.
  window.setInterval(() => {
    if (!$("#view-game").hidden && scope && leagueTab === "feed") void refreshFeed();
  }, 5_000);
}

const leagueName = (id: string | null) => leagues?.leagues.find((l) => l.id === id)?.name ?? "";

async function refreshFeed() {
  if (!scope) return;
  try {
    feed = await api.leagueFeed(scope);
  } catch {
    return;
  }
  const host = document.querySelector<HTMLElement>("#league-feed");
  if (host) renderFeed(host);
}

async function refreshLeagues() {
  try {
    leagues = await api.leagueList();
    if (scope) {
      board = await api.leagueBoard(scope);
      boardError = "";
    }
  } catch (e) {
    boardError = String(e);
  }
  if (!$("#view-game").hidden) {
    renderTabs();
    renderLeagueArea();
  }
}

export async function loadGame(): Promise<GameState | null> {
  try {
    leagues = await api.leagueList().catch(() => leagues);
    if (scope === null && !game) scope = await getJson<string | null>("game.scope", null);
    if (scope && !leagues?.leagues.some((l) => l.id === scope)) scope = null;
    game = await api.gameState(scope);
    error = "";
    onPositions();
    await loadWatch();
    // The top bar always shows the practice portfolio.
    if (game.league === null) onChanged(game);
    else void api.gameState(null).then(onChanged, () => {});
    board = scope ? await api.leagueBoard(scope).catch((e) => ((boardError = String(e)), board)) : null;
    if (scope && leagueTab === "feed") feed = await api.leagueFeed(scope).catch(() => feed);
  } catch (e) {
    error = typeof e === "string" ? e : t("Could not load the game");
  }
  if (!$("#view-game").hidden) renderGame();
  return game;
}

async function switchScope(next: string | null) {
  if (next === scope) return;
  scope = next;
  board = null;
  feed = [];
  game = null;
  void setJson("game.scope", scope);
  renderGame();
  await loadGame();
}

/** The currency of the portfolio on screen: the practice one's or the league's. */
const cur = () => game?.portfolio.currency ?? "USD";
const kr = (v: number | null | undefined) => fmt.money(v, cur());
/** Signed amounts, e.g. "+$712". */
const krs = (v: number) => fmt.money(v, cur(), 0, true);

/** Smallest, largest and suggested start money for each currency; the app checks it again. */
const MONEY: Record<string, [number, number, number]> = { USD: [1_000, 100_000, 10_000], EUR: [1_000, 100_000, 10_000], NOK: [10_000, 1_000_000, 100_000] };

/** Pickers for the currency and amount the play money starts with. */
function moneyPicker(cur0 = "USD", amount0?: number) {
  const currency = h("select", { "aria-label": t("Currency") }, ...Object.keys(MONEY).map((c) => h("option", { value: c, selected: c === cur0 }, c))) as HTMLSelectElement;
  const amount = h("input", { type: "number", step: 1000, "aria-label": t("Start amount") }) as HTMLInputElement;
  const hint = h("p", { class: "sub fine" });
  const sync = (reset: boolean) => {
    const [min, max, def] = MONEY[currency.value];
    amount.min = String(min);
    amount.max = String(max);
    if (reset) amount.value = String(def);
    hint.textContent = t("Between {min} and {max}. It cannot be changed once the game has started.", { min: fmt.money(min, currency.value), max: fmt.money(max, currency.value) });
  };
  amount.value = String(amount0 ?? MONEY[cur0]?.[2] ?? 10_000);
  sync(false);
  currency.addEventListener("change", () => sync(true));
  const value = () => ({ currency: currency.value, cash: Math.round(Number(amount.value)) });
  const valid = () => {
    const [min, max] = MONEY[currency.value];
    const v = value().cash;
    return v >= min && v <= max;
  };
  const el = h("div", { class: "money-pick" }, h("div", { class: "trade-inputs" }, h("label", {}, t("Currency"), currency), h("label", {}, t("Start amount"), amount)), hint);
  return { el, currency, amount, value, valid, text: () => fmt.money(value().cash, value().currency) };
}

/** Your own trades in a stock and the average price of the shares you still hold, in the
 *  stock's currency, for the chart. Uses the portfolio chosen in the game. */
export function positionFor(symbol: string): Position | null {
  const trades = (game?.trades ?? []).filter((x) => x.symbol === symbol);
  if (!trades.length) return null;
  let qty = 0;
  let cost = 0;
  for (const x of trades) {
    if (x.side === "buy") {
      qty += x.qty;
      cost += x.qty * x.price;
    } else {
      const avg = qty > 0 ? cost / qty : 0;
      qty -= x.qty;
      cost -= avg * x.qty;
      if (qty < 1e-9) qty = cost = 0;
    }
  }
  return {
    avg: qty > 0 ? cost / qty : null,
    label: game?.league ? t("Your average price (league {name})", { name: leagueName(game.league) }) : t("Your average price (practice)"),
    trades: trades.map((x) => ({ t: x.ts, side: x.side, qty: x.qty })),
  };
}

/** What the shares are worth now (at cost where there is no price). */
function stocksValue(g: GameState): number {
  return g.holdings.reduce((a, x) => a + (x.valueNok ?? x.costNok), 0);
}

export function returnPct(g: GameState): number {
  return (g.value / g.portfolio.startCash - 1) * 100;
}

/** A few teacher's notes based on what the portfolio looks like right now. */
function coachNotes(g: GameState): string[] {
  const notes: string[] = [];
  const invested = stocksValue(g);
  const owed = g.loan?.owed ?? 0;
  if (owed > 0.005) {
    notes.push(t("You are trading with borrowed money. When your shares fall, you lose more than the fall, because the loan stays the same size."));
  }
  if (!g.trades.length) {
    notes.push(t("Start by finding a stock you understand, for example a company whose products you use. Press “Buy / sell” on the stock page."));
    notes.push(t("Tip: Write down why you are buying before you do it. That is what the pros do."));
    return notes;
  }
  const biggest = [...g.holdings].sort((a, b) => (b.valueNok ?? 0) - (a.valueNok ?? 0))[0];
  if (biggest && biggest.valueNok && biggest.valueNok / g.value > 0.4) {
    notes.push(t("{name} is over 40% of the portfolio. If one company goes wrong, it hits everything. Consider spreading more.", { name: biggest.name || biggest.symbol }));
  }
  if (g.holdings.length > 0 && g.holdings.length < 4 && invested / g.value > 0.5) {
    notes.push(t("You own fewer than four stocks. The pros often spread across 10–20 stocks in different industries."));
  }
  if (owed < 0.005 && g.cash / g.value > 0.8) {
    notes.push(t("Most of the money is in cash. That is safe, but then you do not follow the market. Maybe an index fund as a “base”?"));
  }
  if (g.fees > g.portfolio.startCash * 0.005) {
    notes.push(t("You have paid {fees} in brokerage. Many small trades eat into the return.", { fees: kr(g.fees) }));
  }
  const losers = g.holdings.filter((x) => x.valueNok !== null && x.valueNok < x.costNok * 0.85);
  if (losers.length) {
    notes.push(t("{list} is down more than 15%. Ask yourself: Is the reason you bought still right? Sell on plan, not on panic.", { list: losers.map((x) => x.symbol).join(", ") }));
  }
  if (!notes.length) notes.push(t("The portfolio looks balanced. Compare your return with an index such as the S&P 500 or OSEBX. Do you beat the index?"));
  return notes;
}

function drawValueChart(host: HTMLElement, g: GameState) {
  valueChart?.remove();
  valueChart = null;
  if (g.history.length < 2) {
    host.append(h("div", { class: "chart-empty show" }, t("The history shows here after you have played for a few days.")));
    return;
  }
  const up = returnPct(g) >= 0;
  const color = up ? "#3fcf8e" : "#ff6b6b";
  valueChart = createChart(host, {
    autoSize: true,
    layout: { background: { type: ColorType.Solid, color: "transparent" }, textColor: "#8d97a5", fontSize: 11, attributionLogo: false },
    grid: { vertLines: { visible: false }, horzLines: { color: "#1c2230" } },
    rightPriceScale: { borderVisible: false },
    timeScale: { borderVisible: false },
    handleScroll: false,
    handleScale: false,
    localization: { locale, priceFormatter: (p: number) => fmt.num(p, 0) },
  });
  const s = valueChart.addSeries(AreaSeries, { lineColor: color, topColor: `${color}55`, bottomColor: `${color}00`, lineWidth: 2 });
  s.setData(g.history.map(([day, v]) => ({ time: (Date.parse(`${day}T12:00:00Z`) / 1000) as UTCTimestamp, value: v })));
  s.createPriceLine({ price: g.portfolio.startCash, color: "#5f6876", lineWidth: 1, lineStyle: 2, axisLabelVisible: false, title: "Start" });
  valueChart.timeScale().fitContent();
}

export function renderGame() {
  const root = $("#view-game");
  clear(root);
  valueChart?.remove();
  valueChart = null;
  if (!game) {
    root.append(h("div", { class: "page-inner" }, h("p", { class: "sub" }, error || t("Loading the game …"))));
    return;
  }
  const g = game;
  const ret = returnPct(g);
  const invested = stocksValue(g);
  const loan = g.loan && g.loan.owed > 0.005 ? g.loan : null;
  const unrealized = g.holdings.reduce((a, x) => a + ((x.valueNok ?? x.costNok) - x.costNok), 0);

  const nick = h("button", { class: "nick", type: "button", title: t("Change your nickname") }, g.nickname, h("span", { class: "edit" }, t("Edit")));
  nick.addEventListener("click", () => renameDialog(g.nickname));

  const head = h(
    "header",
    { class: "game-head" },
    h(
      "div",
      {},
      h("h1", {}, g.league ? t("League: {name}", { name: g.portfolio.name }) : t(g.portfolio.name === "Øvingsportefølje" ? "Practice portfolio" : g.portfolio.name)),
      h(
        "div",
        { class: "sub player" },
        nick,
        h("span", { class: "tip", tabindex: 0, "data-tip": t("Your player ID: {id}. It is the public half of a digital key that only this computer has. It proves the trades are yours, and nobody else can trade in your name.", { id: g.playerId }) }, `ID ${g.playerId.slice(0, 8)}`),
        g.chainOk
          ? h("span", { class: "badge ok", title: t("All trades are signed with your key and none have been changed or removed.") }, t("All trades signed and untouched"))
          : h("span", { class: "badge bad" }, t("The trade log does not add up")),
      ),
    ),
    h("span", { class: "spacer" }),
    g.league ? null : h("button", { class: "chip", type: "button", title: t("Borrow play money to buy more, or pay back"), onclick: () => loanDialog() }, loan ? t("Loan") : t("Borrow")),
    g.league ? null : h("button", { class: "chip", type: "button", onclick: () => restartDialog() }, t("Start over")),
  );

  const card = (label: string, value: string, sub: string, cls = "", tip = "") =>
    h("div", { class: `kpi ${cls}` }, h("span", { class: tip ? "tip" : "", "data-tip": tip || null, tabindex: tip ? 0 : null }, label), h("b", {}, value), h("span", { class: "sub" }, sub));

  const kpis = h(
    "div",
    { class: `kpis${loan ? " six" : ""}` },
    card(t("Total value"), kr(g.value), t("Started with {v}", { v: kr(g.portfolio.startCash) })),
    card(t("Return"), fmt.pct(ret), krs(g.value - g.portfolio.startCash), fmt.dirClass(ret)),
    card(
      t("Free to trade"),
      kr(g.freeCash),
      g.reserved > 0.005
        ? t("{v} held for open buy orders", { v: kr(g.reserved) })
        : t("{pct}% of the portfolio", { pct: fmt.num((g.cash / (g.cash + invested || 1)) * 100, 0) }),
      "free",
      t("Cash you can buy for now. Money in shares is only free again when you sell them, and money held for open buy orders when they are filled or cancelled."),
    ),
    card(t("In stocks"), kr(invested), t("Unrealised {v}", { v: krs(unrealized) }), "", t("Unrealised gain: what you would gain or lose on the stocks you still own if you sold now.")),
    card(t("Realised"), krs(g.realized), t("Brokerage paid {v}", { v: kr(g.fees) }), fmt.dirClass(g.realized), t("Realised gain: what you have actually gained or lost on stocks you have sold, after brokerage.")),
  );

  if (loan) {
    kpis.append(
      card(
        t("Loan"),
        kr(loan.owed),
        `${t("Due {date}", { date: fmt.dateTime(loan.due).slice(0, 10) })} · ${t("{p}% of what you have", { p: fmt.num(loan.share * 100, 0) })}`,
        loan.status === "ok" ? "" : "down",
        t("What you owe: what you borrowed plus interest so far. The total value above is what you own after the loan is paid back."),
      ),
    );
  }
  const loanAlert = loan && loan.status !== "ok" ? loanCallout(loan) : null;

  const chartHost = h("div", { class: "value-chart" });
  const coach = h(
    "aside",
    { class: "coach" },
    h("h3", {}, t("The teacher says")),
    ...coachNotes(g).map((n) => h("p", {}, n)),
  );

  const holdings = h("table", { class: "table" });
  holdings.append(
    h(
      "thead",
      {},
      h(
        "tr",
        {},
        h("th", {}, t("Stock")),
        h("th", { class: "num" }, t("Qty")),
        h("th", { class: "num", title: t("What you paid per share on average, brokerage included") }, t("Paid")),
        h("th", { class: "num" }, t("Price now")),
        h("th", { class: "num" }, t("Value now")),
        h("th", { class: "num", title: t("How much the stock has gone up or down since you bought, after brokerage") }, t("Since purchase")),
        h("th", { class: "num" }, t("Today")),
        h("th", {}, ""),
      ),
    ),
  );
  const tb = h("tbody");
  let sumValue = 0;
  let sumCost = 0;
  let sumDay = 0;
  for (const x of g.holdings) {
    const value = x.valueNok ?? x.costNok;
    const gain = value - x.costNok;
    const gainPct = x.costNok ? (gain / x.costNok) * 100 : null;
    sumValue += value;
    sumCost += x.costNok;
    if (x.dayChangePct !== null) sumDay += value - value / (1 + x.dayChangePct / 100);
    const since = boughtSince(g, x.symbol);
    const row = h(
      "tr",
      { class: "clickable", title: t("Open the chart. Your purchases and average price show in it.") },
      h("td", {}, h("b", {}, x.symbol), h("div", { class: "sub" }, x.name), since ? h("div", { class: "sub" }, t("Bought {when}", { when: when(since) })) : null),
      h("td", { class: "num" }, fmt.num(x.qty, x.qty % 1 ? 4 : 0)),
      h("td", { class: "num" }, kr(x.costNok / x.qty)),
      h("td", { class: "num" }, `${fmt.price(x.price)} ${x.currency}`),
      h("td", { class: "num" }, kr(value)),
      h("td", { class: `num ${fmt.dirClass(gain)}` }, krs(gain), h("div", { class: "sub" }, fmt.pct(gainPct))),
      h("td", { class: `num ${fmt.dirClass(x.dayChangePct)}` }, fmt.pct(x.dayChangePct)),
      h("td", { class: "actions-cell" }, h("button", { class: "chip small", type: "button", onclick: (e: Event) => { e.stopPropagation(); void openTrade(x.symbol, "sell"); } }, t("Sell"))),
    );
    row.addEventListener("click", () => onOpenSymbol(x.symbol));
    tb.append(row);
  }
  holdings.append(tb);
  if (g.holdings.length > 1) {
    const gain = sumValue - sumCost;
    const dayPct = sumValue - sumDay > 0 ? (sumDay / (sumValue - sumDay)) * 100 : null;
    holdings.append(
      h(
        "tfoot",
        {},
        h(
          "tr",
          {},
          h("td", {}, h("b", {}, t("Total stocks"))),
          h("td", {}),
          h("td", { class: "num" }, kr(sumCost)),
          h("td", {}),
          h("td", { class: "num" }, h("b", {}, kr(sumValue))),
          h("td", { class: `num ${fmt.dirClass(gain)}` }, h("b", {}, krs(gain)), h("div", { class: "sub" }, fmt.pct(sumCost ? (gain / sumCost) * 100 : null))),
          h("td", { class: `num ${fmt.dirClass(sumDay)}` }, krs(sumDay), h("div", { class: "sub" }, fmt.pct(dayPct))),
          h("td", {}),
        ),
      ),
    );
  }

  const trades = h("table", { class: "table compact" });
  trades.append(h("thead", {}, h("tr", {}, h("th", {}, t("Time")), h("th", {}, t("Trade")), h("th", { class: "num" }, t("Qty")), h("th", { class: "num" }, t("Price")), h("th", { class: "num" }, t("Amount")), h("th", { class: "num" }, t("Brokerage")))));
  const tt = h("tbody");
  for (const x of [...g.trades].reverse()) {
    tt.append(
      h(
        "tr",
        {},
        h("td", {}, fmt.dateTime(x.ts)),
        h("td", {}, h("span", { class: `side ${x.side}` }, x.side === "buy" ? t("Buy") : t("Sell")), " ", h("b", {}, x.symbol)),
        h("td", { class: "num" }, fmt.num(x.qty, x.qty % 1 ? 4 : 0)),
        h("td", { class: "num" }, `${fmt.price(x.price)} ${x.currency}`),
        h("td", { class: "num" }, kr(x.qty * x.price * x.fx)),
        h("td", { class: "num" }, kr(x.fee)),
      ),
    );
  }
  trades.append(tt);

  // Before the first trade the start money can still be chosen; after that it is fixed.
  const fresh =
    !g.league && !g.trades.length && !g.orders.length
      ? h(
          "div",
          { class: "callout example start-money" },
          h("b", {}, t("Your start money")),
          h("p", {}, t("You start with {v}. You can choose another amount or currency now, before your first trade.", { v: kr(g.portfolio.startCash) })),
          h("button", { class: "primary small", type: "button", onclick: () => restartDialog(true) }, t("Choose start money")),
        )
      : null;
  root.append(
    h(
      "div",
      { class: "page-inner" },
      h("div", { id: "scope-tabs" }),
      head,
      h("div", { id: "league-area" }),
      fresh,
      loanAlert,
      kpis,
      h("div", { class: "game-grid" }, h("section", { class: "panel" }, h("h2", {}, t("History")), chartHost), coach),
      h(
        "section",
        { class: "panel" },
        h("h2", {}, t("Holdings")),
        g.holdings.length ? holdings : h("p", { class: "sub" }, t("You do not own any stocks yet. Go to a stock in “Market” and press “Buy / sell”.")),
      ),
      ordersPanel(g),
      watchPanel(),
      g.trades.length ? h("section", { class: "panel" }, h("h2", {}, t("Trades")), trades) : null,
      h(
        "p",
        { class: "sub fine" },
        `${g.league ? t("Play money in the league: everyone started with {v}.", { v: kr(g.portfolio.startCash) }) : t("Play money.")} ${t("Orders get the exchange's own price for the minute you place them. Prices from many exchanges come about 15 minutes delayed, so the trade completes when the price for that minute is ready. Brokerage {rate}%, at least {min}.", { rate: fmt.num(g.feeRate * 100, 2), min: kr(g.feeMin) })}`,
      ),
    ),
  );
  drawValueChart(chartHost, g);
  renderTabs();
  renderLeagueArea();
}

// ------------------------------------------------------------------ watching

/** A stock followed in the game, with the price when you started following it. */
interface Watched {
  symbol: string;
  name: string;
  currency: string;
  since: number;
  price: number;
}

const WATCH_KEY = "game.watch";
const WATCH_MAX = 40;
let watch: Watched[] = [];
const watchQuotes = new Map<string, Quote>();
let watchLoaded = false;

async function loadWatch() {
  if (!watchLoaded) {
    watch = (await getJson<Watched[]>(WATCH_KEY, [])).filter((w) => w && typeof w.symbol === "string" && Number.isFinite(w.price)).slice(0, WATCH_MAX);
    watchLoaded = true;
  }
  if (!watch.length) return;
  try {
    for (const q of await api.quotes(watch.map((w) => w.symbol), false)) watchQuotes.set(q.symbol, q);
  } catch {
    /* shown with the old prices */
  }
}

export function isWatched(symbol: string): boolean {
  return watch.some((w) => w.symbol === symbol);
}

/** Starts or stops following a stock in the game. */
export async function toggleWatch(symbol: string): Promise<boolean> {
  if (!watchLoaded) await loadWatch();
  if (isWatched(symbol)) {
    watch = watch.filter((w) => w.symbol !== symbol);
  } else {
    if (watch.length >= WATCH_MAX) {
      toast(t("You can follow up to {n} stocks.", { n: WATCH_MAX }));
      return false;
    }
    const q = (await api.quotes([symbol], false))[0];
    if (!q || q.price === null) {
      toast(t("Found no price for this stock right now."));
      return false;
    }
    watchQuotes.set(q.symbol, q);
    watch.push({ symbol: q.symbol, name: q.name, currency: q.currency, since: Math.floor(Date.now() / 1000), price: q.price });
  }
  await setJson(WATCH_KEY, watch);
  const host = document.querySelector<HTMLElement>("#game-watch");
  if (host) host.replaceWith(watchPanel());
  return isWatched(symbol);
}

function watchSearch(): HTMLElement {
  const input = h("input", { type: "search", placeholder: t("Add: search for a stock …"), "aria-label": t("Search for a stock to follow"), autocomplete: "off" }) as HTMLInputElement;
  const list = h("div", { class: "watch-hits", role: "listbox" });
  let timer = 0;
  let token = 0;
  input.addEventListener("input", () => {
    window.clearTimeout(timer);
    const q = input.value.trim();
    if (q.length < 2) {
      clear(list);
      return;
    }
    timer = window.setTimeout(async () => {
      const mine = ++token;
      const hits = await api.search(q).catch(() => []);
      if (mine !== token) return;
      clear(list);
      for (const hit of hits.slice(0, 6)) {
        const b = h("button", { type: "button", role: "option", class: "watch-hit" }, h("b", {}, hit.symbol), " ", h("span", { class: "sub" }, `${hit.name} · ${hit.exchange}`));
        b.addEventListener("click", async () => {
          clear(list);
          input.value = "";
          if (!isWatched(hit.symbol)) await toggleWatch(hit.symbol);
        });
        list.append(b);
      }
    }, 250);
  });
  return h("div", { class: "watch-search" }, input, list);
}

function watchPanel(): HTMLElement {
  const body = h("div", {});
  if (!watch.length) {
    body.append(h("p", { class: "sub" }, t("Follow stocks you are thinking of buying. You see how much they have moved since you started following them, so you can practise without buying.")));
  } else {
    const table = h("table", { class: "table compact" });
    table.append(
      h(
        "thead",
        {},
        h("tr", {}, h("th", {}, t("Stock")), h("th", { class: "num" }, t("Price now")), h("th", { class: "num" }, t("Today")), h("th", { class: "num", title: t("Change since you started following the stock") }, t("Since you started following")), h("th", {}, "")),
      ),
    );
    const tb = h("tbody");
    for (const w of watch) {
      const q = watchQuotes.get(w.symbol);
      const now = q?.price ?? null;
      const since = now !== null && w.price > 0 ? (now / w.price - 1) * 100 : null;
      const buy = h("button", { class: "chip small", type: "button" }, t("Buy"));
      buy.addEventListener("click", (e) => {
        e.stopPropagation();
        void openTrade(w.symbol, "buy");
      });
      const drop = h("button", { class: "chip small icon", type: "button", title: t("Stop following {symbol}", { symbol: w.symbol }), "aria-label": t("Stop following {symbol}", { symbol: w.symbol }) }, "✕");
      drop.addEventListener("click", (e) => {
        e.stopPropagation();
        void toggleWatch(w.symbol);
      });
      const row = h(
        "tr",
        { class: "clickable", title: t("Open the chart") },
        h("td", {}, h("b", {}, w.symbol), h("div", { class: "sub" }, w.name)),
        h("td", { class: "num" }, now === null ? "–" : `${fmt.price(now)} ${w.currency}`),
        h("td", { class: `num ${fmt.dirClass(q?.changePct ?? null)}` }, fmt.pct(q?.changePct ?? null)),
        h("td", { class: `num ${fmt.dirClass(since)}` }, h("b", {}, fmt.pct(since)), h("div", { class: "sub" }, t("from {price} {when}", { price: fmt.price(w.price), when: when(w.since) }))),
        h("td", { class: "actions-cell" }, buy, drop),
      );
      row.addEventListener("click", () => onOpenSymbol(w.symbol));
      tb.append(row);
    }
    table.append(tb);
    body.append(table);
  }
  return h("section", { class: "panel", id: "game-watch" }, h("h2", {}, t("Following")), watchSearch(), body);
}

// ------------------------------------------------------------------ orders

const qtyText = (q: number) => fmt.num(q, q % 1 ? 4 : 0);

/** When the shares you hold now were first bought: after the last time you had none. */
function boughtSince(g: GameState, symbol: string): number | null {
  let qty = 0;
  let since: number | null = null;
  for (const t of g.trades) {
    if (t.symbol !== symbol) continue;
    if (t.side === "buy") {
      if (qty < 1e-9) since = t.ts;
      qty += t.qty;
    } else {
      qty -= t.qty;
      if (qty < 1e-9) since = null;
    }
  }
  return since;
}

/** «today 13:52», «tomorrow 13:52» or «15/12/2026, 13:52». */
function when(ts: number): string {
  const day = (x: number) => fmt.dateTime(x).slice(0, 10);
  const now = Date.now() / 1000;
  if (day(ts) === day(now)) return t("today {time}", { time: fmt.time(ts) });
  if (day(ts) === day(now + 86400)) return t("tomorrow {time}", { time: fmt.time(ts) });
  if (day(ts) === day(now - 86400)) return t("yesterday {time}", { time: fmt.time(ts) });
  return fmt.dateTime(ts);
}

function orderWhat(o: OrderView): string {
  const n = qtyText(o.qty);
  const limit = `${fmt.price(o.limit)} ${o.currency}`;
  if (o.otype === "market") return o.side === "buy" ? t("Buy {n} at market price", { n }) : t("Sell {n} at market price", { n });
  return o.side === "buy" ? t("Buy {n} if the price falls to {limit}", { n, limit }) : t("Sell {n} if the price rises to {limit}", { n, limit });
}

function orderStatus(o: OrderView): HTMLElement {
  switch (o.state) {
    case "open":
      return o.otype === "market"
        ? exchangeStatus(exchangeOf(o.symbol), o.ts * 1000).open
          ? h("span", { class: "badge warn", title: t("The order has its time. The price is the exchange's price for that minute, and arrives when the delayed price is ready.") }, t("Waiting for the exchange price"))
          : h("span", { class: "badge warn", title: t("The order came while the market was closed. It will be filled at the opening price.") }, t("Waiting for the opening price"))
        : h("span", { class: "badge warn", title: t("Fills the first time the price reaches the limit.") }, t("Waiting · valid until {when}", { when: when(o.validTo) }));
    case "filled":
      return h("span", { class: "badge ok" }, t("Filled {n} at {price}", { n: qtyText(o.fillQty), price: fmt.price(o.fillPrice) }));
    case "expired":
      return h("span", { class: "sub" }, t("Expired – the price did not reach the limit"));
    default:
      return h("span", { class: "sub" }, o.note || t("Cancelled"));
  }
}

function ordersPanel(g: GameState): HTMLElement | null {
  const open = g.orders.filter((o) => o.state === "open");
  const recent = g.orders.filter((o) => o.state !== "open").slice(-8).reverse();
  if (!open.length && !recent.length) return null;
  const table = h("table", { class: "table compact orders-table" });
  table.append(h("thead", {}, h("tr", {}, h("th", {}, t("Placed")), h("th", {}, t("Stock")), h("th", {}, t("Order")), h("th", {}, "Status"), h("th", {}, ""))));
  const tb = h("tbody");
  for (const o of [...open.reverse(), ...recent]) {
    const cancel =
      o.state === "open" && o.otype === "limit"
        ? h("button", { class: "chip small", type: "button", onclick: () => void cancelOrder(o) }, t("Cancel order"))
        : null;
    tb.append(
      h(
        "tr",
        { class: o.state === "open" ? "" : "done" },
        h("td", {}, when(o.ts)),
        h("td", {}, h("b", {}, o.symbol), h("div", { class: "sub" }, o.name)),
        h(
          "td",
          {},
          orderWhat(o),
          o.note && o.state === "filled" ? h("div", { class: "sub" }, o.note) : null,
          o.clock ? h("div", { class: "sub", title: t("Nobody else in the league was online. The time was confirmed by a public internet clock, and the order is shared with the others as soon as someone is online.") }, t("Made alone · timestamp from {clock}", { clock: o.clock })) : null,
        ),
        h("td", {}, orderStatus(o)),
        h("td", { class: "actions-cell" }, cancel),
      ),
    );
  }
  table.append(tb);
  return h(
    "section",
    { class: "panel" },
    h("h2", {}, open.length ? t("Orders ({n} waiting)", { n: open.length }) : t("Orders")),
    table,
  );
}

async function cancelOrder(o: OrderView) {
  try {
    game = await api.gameCancel(o.id, scope);
    toast(scope ? t("The order is cancelled. Another player in the league confirmed the time.") : t("The order is cancelled."));
    renderGame();
  } catch (e) {
    toast(String(e));
    void loadGame();
  }
}

// ------------------------------------------------------------------ leagues

function renderTabs() {
  const host = document.querySelector<HTMLElement>("#scope-tabs");
  if (!host) return;
  clear(host);
  const online = leagues?.online ?? 0;
  const tabs = h("div", { class: "seg scope-seg", role: "tablist", "aria-label": t("Choose portfolio") });
  const tab = (id: string | null, label: string, info?: LeagueInfo) => {
    const b = h(
      "button",
      { type: "button", role: "tab", "aria-selected": String(scope === id), class: scope === id ? "on" : "" },
      info ? h("span", { class: `mdot${info.online ? " open" : ""}`, title: t("{n} others online", { n: info.online }) }) : null,
      label,
    );
    b.addEventListener("click", () => void switchScope(id));
    tabs.append(b);
  };
  tab(null, t("Practice portfolio"));
  for (const l of leagues?.leagues ?? []) tab(l.id, l.name, l);
  host.append(
    h(
      "div",
      { class: "scope-row" },
      tabs,
      h("button", { class: "chip", type: "button", onclick: () => leagueDialog() }, t("+ New league / join")),
      h("span", { class: "spacer" }),
      leagues && leagues.leagues.length
        ? h(
            "span",
            { class: "online-pill", title: t("Players in your leagues who have the app open right now. Each player is counted once.") },
            h("span", { class: `mdot${online ? " open" : ""}` }),
            online === 0 ? t("No other players online") : online === 1 ? t("1 player online") : t("{n} players online", { n: online }),
          )
        : null,
    ),
  );
}

function daysLeft(end: number): string {
  const d = Math.ceil((end - Date.now() / 1000) / 86400);
  return d <= 0 ? t("ends today") : d === 1 ? t("1 day left") : t("{n} days left", { n: d });
}

function renderLeagueArea() {
  const host = document.querySelector<HTMLElement>("#league-area");
  if (!host) return;
  clear(host);
  if (!scope) return;
  const b = board;
  if (!b) {
    host.append(h("section", { class: "panel" }, h("p", { class: "sub" }, boardError || t("Loading the league table …"))));
    return;
  }
  const L = b.league;
  const period = L.end
    ? `${fmt.dateTime(L.start).slice(0, 10)} – ${fmt.dateTime(L.end).slice(0, 10)} · ${L.ended ? t("ended") : daysLeft(L.end)}`
    : t("Started {date} · no end date", { date: fmt.dateTime(L.start).slice(0, 10) });
  const others = b.rows.filter((r) => !r.me).length;
  const net = !b.network
    ? t("Connecting to the network …")
    : b.neighbors > 0
      ? b.neighbors === 1 ? t("Connected to 1 other app. Trades are shared right away.") : t("Connected to {n} other apps. Trades are shared right away.", { n: b.neighbors })
      : others
        ? t("Nobody else is online now. Your trades are shared when someone opens the app.")
        : t("Nobody else has joined yet. Press “Invite friends”.");

  const table = h("table", { class: "table league-table" });
  table.append(
    h(
      "thead",
      {},
      h(
        "tr",
        {},
        h("th", { class: "num" }, "#"),
        h("th", {}, t("Player")),
        h("th", { class: "num" }, t("Return")),
        h("th", { class: "num" }, t("Value")),
        h("th", { class: "num" }, t("Trades")),
        h("th", {}, t("Best stock")),
        h("th", {}, ""),
      ),
    ),
  );
  const tb = h("tbody");
  let place = 0;
  for (const r of b.rows) {
    if (!r.issues.length) place++;
    const status = r.issues.length
      ? h("span", { class: "badge bad", title: r.issues.join("\n") }, t("Rule break – not ranked"))
      : r.unchecked
        ? h("span", { class: "sub", title: t("Prices are checked against the exchange's own prices for the minute the order was placed.") }, t("Checking prices …"))
        : r.me
          ? null
          : h("span", { class: "badge ok", title: t("All orders have a confirmed time (by another player or an internet clock), and all trades match the exchange's price for the minute they were placed.") }, t("Checked"));
    const solo = r.soloOrders
      ? h(
          "div",
          {
            class: `sub solo-note${r.sharedLate ? " late" : ""}`,
            title:
              t("Orders made while nobody else was online. The time is confirmed by a public internet clock, so they cannot be backdated.") +
              (r.sharedLate ? "\n" + t("Some of them reached you more than 15 minutes after they were made. That happens when the player is alone for a long time, but can also mean the player only shows the orders that went well.") : ""),
          },
          `${r.soloOrders === 1 ? t("1 order made alone") : t("{n} orders made alone", { n: r.soloOrders })}${r.sharedLate ? ` · ${t("{n} shared late", { n: r.sharedLate })}` : ""}`,
        )
      : null;
    tb.append(
      h(
        "tr",
        { class: r.me ? "me" : "" },
        h("td", { class: "num rank" }, r.issues.length ? "–" : place === 1 ? "🏆" : String(place)),
        h(
          "td",
          {},
          h("span", { class: `mdot${r.online ? " open" : ""}`, title: r.online ? t("Online now") : t("Last seen {ago}", { ago: fmt.ago(r.lastSeen) }) }),
          h("b", {}, r.nickname),
          r.me ? h("span", { class: "sub" }, t(" (you)")) : null,
          h("div", { class: "sub" }, r.online ? t("Online now") : t("Last seen {ago}", { ago: fmt.ago(r.lastSeen) })),
        ),
        h("td", { class: `num ${fmt.dirClass(r.returnPct)}` }, h("b", {}, fmt.pct(r.returnPct))),
        h("td", { class: "num" }, kr(r.value)),
        h("td", { class: "num" }, String(r.trades)),
        h("td", {}, r.best ? h("span", {}, r.best[0], " ", h("span", { class: fmt.dirClass(r.best[1]) }, fmt.pct(r.best[1]))) : h("span", { class: "sub" }, "–")),
        h("td", {}, status, solo),
      ),
    );
  }
  table.append(tb);

  const tabs = h("div", { class: "seg league-tabs", role: "tablist", "aria-label": t("Show") });
  for (const [k, label] of [["table", t("Table")], ["feed", t("Trade log")]] as const) {
    const btn = h("button", { type: "button", role: "tab", "aria-selected": String(leagueTab === k), class: leagueTab === k ? "on" : "" }, label);
    btn.addEventListener("click", () => {
      leagueTab = k;
      renderLeagueArea();
      if (k === "feed") void refreshFeed();
    });
    tabs.append(btn);
  }
  const feedHost = h("div", { id: "league-feed", class: "feed", role: "log", "aria-live": "polite", "aria-label": t("All buys and sells in the league") });
  if (leagueTab === "feed") renderFeed(feedHost);
  host.append(
    h(
      "section",
      { class: "panel league-panel" },
      h(
        "div",
        { class: "league-head" },
        h("div", {}, h("h2", {}, t("League")), h("div", { class: "sub" }, `${period} · ${L.members === 1 ? t("1 player") : t("{n} players", { n: L.members })}`)),
        h("span", { class: "spacer" }),
        tabs,
        L.ended ? null : h("button", { class: "primary", type: "button", onclick: () => void inviteDialog(L) }, t("Invite friends")),
        h("button", { class: "chip", type: "button", onclick: () => leaveDialog(L) }, t("Leave")),
      ),
      leagueTab === "table" ? table : feedHost,
      h("p", { class: "sub fine net-line" }, h("span", { class: `mdot${b.neighbors > 0 ? " open" : ""}` }), net),
    ),
  );
}

/** One line of the live log, in plain words: «SharpBull75 bought 36 shares of Telenor for $340.27». */
function feedLine(f: FeedItem): (string | HTMLElement)[] {
  const who = h("b", { class: f.me ? "me" : "" }, f.nickname);
  const name = f.name || f.symbol;
  const n = qtyText(f.qty);
  const what = f.qty % 1 ? `${n} ${name}` : f.qty === 1 ? t("1 share of {name}", { name }) : t("{n} shares of {name}", { n, name });
  const nok = (v: number) => fmt.money(v, cur(), 2);
  const limit = `${fmt.price(f.limit)} ${f.currency}`;
  switch (f.kind) {
    case "fill":
      return [who, " " + (f.side === "buy" ? t("bought {what} for", { what }) : t("sold {what} for", { what })) + " ", h("b", { class: f.side === "buy" ? "up" : "down" }, nok(f.amountNok)), h("span", { class: "sub" }, ` (${t("{price} per share", { price: `${fmt.price(f.price)} ${f.currency}` })})`)];
    case "order":
      return f.otype === "limit"
        ? [who, " " + (f.side === "buy" ? t("wants to buy {what} if the price falls to {limit}", { what, limit }) : t("wants to sell {what} if the price rises to {limit}", { what, limit }))]
        : [who, " " + (f.side === "buy" ? t("placed a buy order: {what} at market price", { what }) : t("placed a sell order: {what} at market price", { what }))];
    case "cancel":
      return [who, " " + t("cancelled the order for {name}", { name })];
    default:
      return [who, " " + t("could not buy {name}: the price rose above what the money allowed", { name })];
  }
}

/** «3 min», «2 h 5 min». */
function span(sec: number): string {
  const m = Math.round(sec / 60);
  return m < 60 ? t("{m} min", { m }) : m % 60 ? t("{h} h {m} min", { h: Math.floor(m / 60), m: m % 60 }) : t("{h} h", { h: Math.floor(m / 60) });
}

/** The small «alone» tag on lines whose order was made with nobody else online. */
function soloTag(f: FeedItem): HTMLElement | null {
  if (!f.solo) return null;
  const late = f.kind !== "fill" && !f.me && f.seen - f.ts > 15 * 60;
  return h(
    "span",
    {
      class: `solo-tag${late ? " late" : ""}`,
      tabindex: 0,
      title: t("Nobody else was online. The time is confirmed by the internet clock of {clock}, so it cannot be moved.", { clock: f.clock || t("a timestamp service") }) + (late ? " " + t("The order arrived here long after it was made.") : ""),
    },
    late ? t("alone · shared {span} later", { span: span(f.seen - f.ts) }) : t("alone"),
  );
}

function renderFeed(host: HTMLElement) {
  clear(host);
  if (!feed.length) {
    host.append(h("p", { class: "sub" }, t("No trades yet. Every buy and sell in the league shows here as soon as it happens.")));
    return;
  }
  for (const f of feed) {
    host.append(h("div", { class: `feed-line ${f.kind}` }, h("time", { datetime: new Date(f.ts * 1000).toISOString() }, when(f.ts)), h("span", {}, ...feedLine(f), soloTag(f))));
  }
}

async function inviteDialog(L: LeagueInfo) {
  let code = "";
  try {
    code = await api.leagueInvite(L.id);
  } catch (e) {
    toast(String(e));
    return;
  }
  const area = h("textarea", { class: "invite-code", readonly: true, rows: 4, "aria-label": t("Invite code") }, code) as HTMLTextAreaElement;
  const copy = h("button", { class: "primary", type: "button" }, t("Copy the code"));
  const dlg = dialogShell([
    h("h2", {}, t("Invite to “{name}”", { name: L.name })),
    h("p", {}, t("Send this code to a friend, for example by message or e-mail. The friend opens PaperTrade League, goes to Practice game and presses “+ New league / join”.")),
    area,
    h("p", { class: "sub" }, t("Everyone in the league can invite more, so your friends can bring their friends. The code holds no names, e-mail or IP address, only the league and your app's address.")),
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Close")), copy),
  ]);
  area.addEventListener("focus", () => area.select());
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(code);
      copy.textContent = t("Copied ✓");
    } catch {
      area.select();
      copy.textContent = t("Press Ctrl+C");
    }
  });
}

function leaveDialog(L: LeagueInfo) {
  const ok = h("button", { class: "danger", type: "button" }, t("Leave the league"));
  const dlg = dialogShell([
    h("h2", {}, t("Leave “{name}”?", { name: L.name })),
    h("p", {}, t("The league and your trades in it are deleted from this computer. The others still see what you have done so far. You can join again with a new invite, but then you start over.")),
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Cancel")), ok),
  ]);
  ok.addEventListener("click", async () => {
    await api.leagueLeave(L.id);
    dlg.close();
    scope = null;
    void setJson("game.scope", null);
    await loadGame();
  });
}

const PRIVACY = t("In a league, the others see your nickname and the trades you make in the league. The apps connect directly to each other, so they can see your IP address, as in online games. Your practice portfolio is never shared.");
const FIREWALL = t("The first time, your firewall may ask whether the app may use the network. It is fine to say no: then the traffic goes through a relay server, just a little slower.");

function leagueDialog(tab: "create" | "join" = "create") {
  const seg = h("div", { class: "seg trade-side" });
  const body = h("div");
  const dlg = dialogShell([h("h2", {}, t("Leagues")), seg, body]);
  for (const [k, label] of [["create", t("Create a league")], ["join", t("Join a league")]] as const) {
    const b = h("button", { type: "button", class: k === tab ? "on" : "" }, label);
    b.addEventListener("click", () => leagueDialog(k));
    seg.append(b);
  }
  const err = h("div", { class: "error" });
  const done = async (id: string, money: string) => {
    dlg.close();
    toast(t("You are in the league. Everyone starts with {v} in play money.", { v: money }));
    scope = id;
    void setJson("game.scope", id);
    game = null;
    await loadGame();
  };
  if (tab === "create") {
    const name = h("input", { maxlength: 40, placeholder: t("E.g. The Friends"), "aria-label": t("League name") }) as HTMLInputElement;
    const days = h(
      "select",
      { "aria-label": t("How long the league lasts") },
      h("option", { value: "14" }, t("2 weeks")),
      h("option", { value: "30", selected: true }, t("1 month")),
      h("option", { value: "91" }, t("3 months")),
      h("option", { value: "365" }, t("1 year")),
      h("option", { value: "0" }, t("No end date")),
    ) as HTMLSelectElement;
    const go: HTMLButtonElement = h("button", { class: "primary", type: "button" }, t("Create the league"));
    const money = moneyPicker();
    const check = () => ((go as HTMLButtonElement).disabled = !money.valid());
    money.amount.addEventListener("input", check);
    money.currency.addEventListener("change", check);
    body.append(
      h("p", { class: "sub" }, t("Everyone gets the same play money when they join, and you choose how much. The highest return when the league ends wins. The time of each order is confirmed by another player or a public internet clock, and the price is always the exchange's own.")),
      h("label", { class: "field" }, t("Name"), name),
      h("label", { class: "field" }, t("Duration"), days),
      money.el,
      h("p", { class: "sub fine" }, PRIVACY),
      h("p", { class: "sub fine" }, FIREWALL),
      err,
      h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Cancel")), go),
    );
    name.focus();
    go.addEventListener("click", async () => {
      (go as HTMLButtonElement).disabled = true;
      try {
        const m = money.value();
        await done(await api.leagueCreate(name.value, Number(days.value), m.currency, m.cash), money.text());
      } catch (e) {
        err.textContent = String(e);
        (go as HTMLButtonElement).disabled = false;
      }
    });
  } else {
    const code = h("textarea", { rows: 4, class: "invite-code", placeholder: t("Paste the code you got (starts with ptl-league:)"), "aria-label": t("Invite code") }) as HTMLTextAreaElement;
    const preview = h("div", { class: "invite-preview" });
    const go = h("button", { class: "primary", type: "button", disabled: true }, t("Join"));
    let startMoney = "";
    code.addEventListener("input", async () => {
      clear(preview);
      err.textContent = "";
      (go as HTMLButtonElement).disabled = true;
      if (!code.value.trim()) return;
      try {
        const p = await api.leaguePeek(code.value);
        startMoney = fmt.money(p.cash, p.currency);
        preview.append(
          h("b", {}, p.name),
          h("div", { class: "sub" }, t("Everyone starts with {v}", { v: startMoney })),
          h("div", { class: "sub" }, p.end ? t("Runs until {date} ({left})", { date: fmt.dateTime(p.end).slice(0, 10), left: daysLeft(p.end) }) : t("No end date")),
        );
        (go as HTMLButtonElement).disabled = false;
      } catch (e) {
        err.textContent = String(e);
      }
    });
    body.append(
      h("p", { class: "sub" }, t("Paste the invite code you got from someone in the league.")),
      code,
      preview,
      h("p", { class: "sub fine" }, PRIVACY),
      h("p", { class: "sub fine" }, FIREWALL),
      err,
      h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Cancel")), go),
    );
    code.focus();
    go.addEventListener("click", async () => {
      (go as HTMLButtonElement).disabled = true;
      try {
        await done(await api.leagueJoin(code.value), startMoney);
      } catch (e) {
        err.textContent = String(e);
        (go as HTMLButtonElement).disabled = false;
      }
    });
  }
}

// ------------------------------------------------------------------ dialogs

function dialogShell(content: (HTMLElement | null)[]) {
  const dlg = $("#dlg-trade") as HTMLDialogElement;
  const body = $("#trade-body");
  clear(body);
  for (const c of content) if (c) body.append(c);
  if (!dlg.open) dlg.showModal();
  return dlg;
}

function renameDialog(current: string) {
  const input = h("input", { maxlength: 24, value: current, "aria-label": t("Nickname") }) as HTMLInputElement;
  const err = h("div", { class: "error" });
  const save = h("button", { class: "primary", type: "button" }, t("Save"));
  const dlg = dialogShell([
    h("h2", {}, t("Nickname")),
    h("p", { class: "sub" }, t("This is the name the others see in your leagues. You can change it whenever you like, and the new name is sent to the leagues the next time your app says hello (within a minute).")),
    input,
    err,
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Cancel")), save),
  ]);
  input.select();
  const go = async () => {
    try {
      await api.gameRename(input.value);
      dlg.close();
      await loadGame();
    } catch (e) {
      err.textContent = String(e);
    }
  };
  save.addEventListener("click", go);
  input.addEventListener("keydown", (e) => e.key === "Enter" && void go());
}

/** The warning shown when a loan is close to, or in, a margin call, or overdue. */
function loanCallout(l: Loan): HTMLElement {
  const p = fmt.num(l.share * 100, 0), call = fmt.num(l.callShare * 100, 0);
  const [title, text] =
    l.status === "warning"
      ? [t("Close to a margin call"), t("What you owe is {p}% of everything you have. At {call}% the broker starts selling your shares. Pay back some of the loan, or sell shares yourself so you choose what goes.", { p, call })]
      : l.status === "call"
        ? [t("Margin call"), t("What you owe has grown to {p}% of everything you have. The broker uses your cash and sells shares to pay back part of the loan. You cannot buy until it is done.", { p })]
        : [t("The loan is overdue"), t("It had to be paid back by {date}. The broker uses your cash and sells shares to pay it back. You cannot buy until it is done.", { date: fmt.dateTime(l.due).slice(0, 10) })];
  return h("div", { class: "callout warn loan-alert" }, h("b", {}, title), h("p", {}, text), h("button", { class: "chip small", type: "button", onclick: () => loanDialog() }, t("Pay back")));
}

/** Borrowing and paying back, with the rules in plain words. */
function loanDialog(tab: "borrow" | "repay" | null = null) {
  const g = game;
  if (!g?.loan) return;
  const l = g.loan;
  const owes = l.owed > 0.005;
  const mode = tab ?? (owes && l.status !== "ok" ? "repay" : "borrow");
  const seg = h("div", { class: "seg trade-side" });
  for (const [k, label] of [["borrow", t("Borrow")], ["repay", t("Pay back")]] as const) {
    const b = h("button", { type: "button", class: k === mode ? "on" : "", disabled: k === "repay" && !owes }, label);
    b.addEventListener("click", () => loanDialog(k));
    seg.append(b);
  }
  const pct = (x: number) => fmt.num(x * 100, 0);
  const rules = h(
    "ul",
    { class: "loan-rules" },
    h("li", {}, t("Interest: {rate}% a year, counted per day. Paying back early costs less.", { rate: pct(l.rate) })),
    h("li", {}, t("You can borrow up to as much as your own money, so you can buy for twice as much.")),
    h("li", {}, t("Pay back within {days} days. If not, the broker pays it back from your cash and sells shares.", { days: l.termDays })),
    h("li", {}, t("Margin call: if what you owe grows to more than {call}% of everything you have, the broker sells shares until it is {safe}%.", { call: pct(l.callShare), safe: pct(l.safeShare) })),
  );
  const status = owes
    ? h(
        "div",
        { class: "trade-sum" },
        h("div", {}, h("span", {}, t("Borrowed")), h("b", {}, kr(l.principal))),
        h("div", {}, h("span", {}, t("Interest so far")), h("b", {}, kr(l.interest))),
        h("div", { class: "total" }, h("span", {}, t("You owe")), h("b", {}, kr(l.owed))),
        h("div", { class: "sub" }, t("Due {date} · interest now about {v} a day", { date: fmt.dateTime(l.due).slice(0, 10), v: fmt.money((l.principal * l.rate) / 365, cur(), 2) })),
      )
    : null;
  const amount = h("input", { type: "number", min: 0, step: 100, "aria-label": t("Amount") }) as HTMLInputElement;
  const err = h("div", { class: "error" });
  const go: HTMLButtonElement = h("button", { class: "primary", type: "button" }, mode === "borrow" ? t("Borrow") : t("Pay back"));
  const all: HTMLButtonElement | null = mode === "repay" ? h("button", { type: "button" }, t("Pay back everything")) : null;
  const limit = mode === "borrow"
    ? t("You can borrow up to {v} right now.", { v: kr(l.canBorrow) })
    : t("You have {v} in cash to pay back with.", { v: kr(g.freeCash) });
  amount.value = mode === "borrow" ? "" : String(Math.min(l.owed, Math.max(g.freeCash, 0)).toFixed(2));
  const done = (after: GameState) => {
    dlg.close();
    game = after;
    onChanged(after);
    renderGame();
  };
  const run = async (b: HTMLButtonElement, call: () => Promise<GameState>) => {
    err.textContent = "";
    const label = b.textContent;
    for (const x of [go, all]) if (x) x.disabled = true;
    b.textContent = t("Working …");
    try {
      done(await call());
    } catch (e) {
      err.textContent = String(e);
    } finally {
      b.textContent = label;
      for (const x of [go, all]) if (x) x.disabled = false;
    }
  };
  go.addEventListener("click", () => void run(go, () => (mode === "borrow" ? api.gameBorrow(Number(amount.value)) : api.gameRepay(Number(amount.value)))));
  all?.addEventListener("click", () => void run(all, () => api.gameRepay(null)));
  const dlg = dialogShell([
    h("h2", {}, t("Loan")),
    h("p", {}, t("Like at a real broker, you can borrow against your shares. You can buy more, but losses grow just as fast as gains.")),
    rules,
    status,
    seg,
    h("label", { class: "field" }, t("Amount"), amount),
    h("p", { class: "sub fine" }, limit),
    err,
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Close")), all, go),
  ]);
  amount.focus();
}

/** Starting over, or (before the first trade) just choosing the start money. */
function restartDialog(fresh = false) {
  const p = game?.portfolio;
  const money = moneyPicker(fresh ? p?.currency : "USD", fresh ? p?.startCash : undefined);
  const ok = h("button", { class: fresh ? "primary" : "danger", type: "button" }, fresh ? t("Save") : t("Start over"));
  const err = h("div", { class: "error" });
  const check = () => ((ok as HTMLButtonElement).disabled = !money.valid());
  money.amount.addEventListener("input", check);
  money.currency.addEventListener("change", check);
  const dlg = dialogShell([
    h("h2", {}, fresh ? t("Choose your start money") : t("Start over?")),
    h("p", {}, fresh
      ? t("Choose the currency and how much play money you start with. Stocks in other currencies are converted at the exchange rate of the day.")
      : t("You get a new, empty portfolio with the play money you choose here. The old one stays saved, but is no longer active.")),
    money.el,
    err,
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Cancel")), ok),
  ]);
  ok.addEventListener("click", async () => {
    try {
      const m = money.value();
      await api.gameRestart(m.currency, m.cash);
      dlg.close();
      game = null;
      await loadGame();
    } catch (e) {
      err.textContent = String(e);
    }
  });
}

/** The buy/sell window. The order gets the exchange's own price afterwards, not the one shown. */
export async function openTrade(symbol: string, side: "buy" | "sell" = "buy", target: string | null = scope) {
  if (!leagues) leagues = await api.leagueList().catch(() => null);
  if (target && !leagues?.leagues.some((l) => l.id === target)) target = null;
  dialogShell([h("h2", {}, symbol), h("p", { class: "sub" }, t("Fetching price …"))]);
  let q: GameQuote;
  try {
    q = await api.gameQuote(symbol, target);
  } catch (e) {
    dialogShell([h("h2", {}, symbol), h("p", { class: "error" }, String(e)), h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => ($("#dlg-trade") as HTMLDialogElement).close() }, t("Close")))]);
    return;
  }
  const g = game;
  const feeRate = g?.feeRate ?? 0.0005, feeMin = q.base === "NOK" ? 29 : 3;
  // Amounts here are in the currency of the portfolio the trade is for.
  const kr = (v: number | null | undefined) => fmt.money(v, q.base);
  let mode: "buy" | "sell" = q.owned > 0 ? side : "buy";
  let otype: "market" | "limit" = "market";

  const seg = h("div", { class: "seg trade-side" });
  const typeSeg = h("div", { class: "seg order-type", role: "radiogroup", "aria-label": t("Order type") });
  const qty = h("input", { type: "number", min: q.wholeShares ? 1 : 0.0001, step: q.wholeShares ? 1 : "any", value: q.wholeShares ? 1 : 0.01, "aria-label": t("Quantity") }) as HTMLInputElement;
  const amount = h("input", { type: "number", min: 0, step: 100, placeholder: t("or an amount in {cur}", { cur: q.base }), "aria-label": t("Amount in {cur}", { cur: q.base }) }) as HTMLInputElement;
  const limit = h("input", { type: "number", min: 0, step: "any", value: String(q.price), "aria-label": t("Limit price") }) as HTMLInputElement;
  const days = h(
    "select",
    { "aria-label": t("How long the order is valid") },
    h("option", { value: "1", selected: true }, t("1 day")),
    h("option", { value: "3" }, t("3 days")),
    h("option", { value: "7" }, t("1 week")),
  ) as HTMLSelectElement;
  const limitLabel = h("span", {});
  const limitRow = h("div", { class: "trade-inputs" }, h("label", {}, limitLabel, limit), h("label", {}, t("Valid for"), days));
  const howto = h("p", { class: "sub fine how" });
  const summary = h("div", { class: "trade-sum" });
  const err = h("div", { class: "error" });
  const confirm = h("button", { class: "primary", type: "button" });

  const unit = () => (otype === "limit" ? (Number(limit.value) || 0) : q.price);
  const update = () => {
    for (const b of seg.children) b.classList.toggle("on", (b as HTMLElement).dataset.side === mode);
    for (const b of typeSeg.children) {
      const on = (b as HTMLElement).dataset.type === otype;
      b.classList.toggle("on", on);
      b.setAttribute("aria-checked", String(on));
    }
    limitRow.hidden = otype !== "limit";
    limitLabel.textContent = `${mode === "buy" ? t("Highest price") : t("Lowest price")} (${q.currency})`;
    const delay = q.delayMin && q.delayMin >= 2 ? t("Prices here come about {n} min delayed, so you see the price when it is ready.", { n: q.delayMin }) : "";
    // Opening hours by the real clock, not by the delayed prices.
    const st = exchangeStatus(exchangeOf(q.symbol));
    const mins = st.closesAt ? Math.round((st.closesAt - Date.now()) / 60000) : null;
    const closing = st.open && mins !== null && mins <= 15 ? " " + t("The market closes in {n} min.", { n: mins }) : "";
    const nextOpen = st.opensAt ? whenLabel(st.opensAt) : t("the next time the market opens");
    howto.textContent =
      otype === "market"
        ? st.open
          ? `${t("You get the exchange's price for the minute you place the order.")}${closing} ${delay}`
          : (st.holiday ? t("The market is closed now (holiday).") : t("The market is closed now.")) + " " + t("The order fills at the opening price {when}.", { when: nextOpen })
        : `${mode === "buy" ? t("The order fills the first time the price falls to the limit or lower, at the limit price or better.") : t("The order fills the first time the price rises to the limit or higher, at the limit price or better.")}${st.open ? closing : " " + t("The market is closed now, so this can happen {when} at the earliest.", { when: nextOpen })} ${delay}`;
    howto.classList.toggle("warn-text", !!closing || !st.open);
    const n = Number(qty.value) || 0;
    const p = unit();
    const sum = n * p * q.fx;
    const fee = n > 0 ? Math.max(sum * feeRate, feeMin) : 0;
    const total = mode === "buy" ? sum + fee : sum - fee;
    const approx = otype === "market" ? t("about") : mode === "buy" ? t("at most") : t("at least");
    clear(summary);
    summary.append(
      h("div", {}, h("span", {}, `${fmt.num(n, q.wholeShares ? 0 : 4)} × ${approx} ${fmt.price(p)} ${q.currency}`), h("b", {}, kr(sum))),
      h("div", {}, h("span", { class: "tip", tabindex: 0, "data-tip": t("The fee the broker takes for each trade.") }, t("Brokerage")), h("b", {}, kr(fee))),
      h("div", { class: "total" }, h("span", {}, mode === "buy" ? t("You pay {approx}", { approx }) : t("You get {approx}", { approx })), h("b", {}, kr(total))),
      h("div", { class: "sub" }, mode === "buy" ? t("Free cash: {v}", { v: kr(q.cash) }) : t("You have {n} available to sell", { n: fmt.num(q.owned, q.wholeShares ? 0 : 4) })),
    );
    confirm.textContent = mode === "buy" ? t("Place buy order") : t("Place sell order");
    confirm.className = mode === "buy" ? "primary" : "danger";
    const badLimit = otype === "limit" && !(Number(limit.value) > 0);
    const bad = !q.tradable || n <= 0 || badLimit || (mode === "buy" && total > q.cash) || (mode === "sell" && n > q.owned + 1e-9) || (q.wholeShares && n % 1 !== 0);
    (confirm as HTMLButtonElement).disabled = bad;
    err.textContent = badLimit
      ? t("Enter the limit price.")
      : mode === "buy" && total > q.cash
        ? t("You do not have enough free cash for this.")
        : mode === "sell" && n > q.owned + 1e-9
          ? t("You cannot sell more than you have available.")
          : q.wholeShares && n % 1 !== 0
            ? t("Shares are bought in whole numbers.")
            : "";
  };
  for (const [k, label] of [["buy", t("Buy")], ["sell", t("Sell")]] as const) {
    const b = h("button", { type: "button", "data-side": k, disabled: k === "sell" && q.owned <= 0 }, label);
    b.addEventListener("click", () => {
      mode = k;
      if (k === "sell") qty.value = String(q.owned);
      update();
    });
    seg.append(b);
  }
  for (const [k, label, tip] of [
    ["market", t("Market order"), t("Buy or sell right away, at the exchange price.")],
    ["limit", t("Limit order"), t("Buy or sell only if the price reaches a price you choose.")],
  ] as const) {
    const b = h("button", { type: "button", role: "radio", "data-type": k, title: tip }, label);
    b.addEventListener("click", () => {
      otype = k;
      update();
    });
    typeSeg.append(b);
  }
  qty.addEventListener("input", () => {
    amount.value = "";
    update();
  });
  limit.addEventListener("input", update);
  amount.addEventListener("input", () => {
    const a = Number(amount.value) || 0;
    const per = unit() * q.fx;
    const n = per > 0 ? a / per : 0;
    qty.value = String(q.wholeShares ? Math.floor(n) : Math.floor(n * 1e4) / 1e4);
    update();
  });
  confirm.addEventListener("click", async () => {
    (confirm as HTMLButtonElement).disabled = true;
    err.textContent = "";
    if (target) confirm.textContent = t("Confirming the time …");
    try {
      const after = await api.gameOrder(q.symbol, mode, Number(qty.value), otype, otype === "limit" ? Number(limit.value) : null, Number(days.value), target);
      if (after.league === null) onChanged(after);
      ($("#dlg-trade") as HTMLDialogElement).close();
      if (target === scope) game = after;
      const newest = after.orders.reduce<OrderView | null>((a, o) => (!a || o.id > a.id ? o : a), null);
      toast(
        newest?.state === "filled"
          ? t("The order is filled.")
          : target && newest?.clock
            ? t("Nobody else in the league was online, so the time was confirmed by the internet clock of {clock}. The order is shared with the others as soon as someone is online.", { clock: newest.clock })
            : target
              ? t("The order was confirmed by another player and sent to the league “{name}”. You see it under “Orders”.", { name: leagueName(target) })
              : t("The order is placed. You see it under “Orders” in Practice game."),
      );
      if (!$("#view-game").hidden) {
        renderGame();
        void refreshLeagues();
      }
    } catch (e) {
      update();
      err.textContent = String(e);
    }
  });

  const live = (leagues?.leagues ?? []).filter((l) => !l.ended || l.id === target);
  const picker = live.length
    ? (h(
        "select",
        { class: "portfolio-pick", "aria-label": t("Which portfolio") },
        h("option", { value: "", selected: target === null }, t("The practice portfolio")),
        ...live.map((l) => h("option", { value: l.id, selected: target === l.id }, t("League: {name}", { name: l.name }))),
      ) as HTMLSelectElement)
    : null;
  picker?.addEventListener("change", () => void openTrade(symbol, mode, picker.value || null));
  const priceNok = q.price * q.fx;
  const follow = h("button", { class: "chip small follow", type: "button", "aria-pressed": "false" });
  const showFollow = () => {
    const on = isWatched(q.symbol);
    follow.textContent = on ? t("★ Following in the game") : t("☆ Follow in the game");
    follow.setAttribute("aria-pressed", String(on));
    follow.title = on ? t("Stop following this stock under “Following” in Practice game") : t("Follow this stock under “Following” in Practice game, and see how much it moves from now");
  };
  follow.addEventListener("click", async () => {
    await toggleWatch(q.symbol);
    showFollow();
  });
  if (!watchLoaded) await loadWatch();
  showFollow();
  const dlg = dialogShell([
    picker ? h("label", { class: "field pick-row" }, t("Trade in"), picker) : null,
    h(
      "div",
      { class: "trade-head" },
      h("div", {}, h("h2", {}, q.name || q.symbol), h("div", { class: "sub" }, `${q.symbol} · ${t("play money")}${target ? ` · ${t("league “{name}”", { name: leagueName(target) })}` : ""}`)),
      h(
        "div",
        { class: "trade-price" },
        h("b", {}, `${fmt.price(q.price)} ${q.currency}`),
        h("div", { class: "sub" }, [q.currency !== q.base ? `≈ ${fmt.money(priceNok, q.base, 2)}` : "", q.delayMin && q.delayMin >= 2 ? t("{n} min delayed", { n: q.delayMin }) : ""].filter(Boolean).join(" · ")),
        h(
          "div",
          { class: "sub hours" },
          h("span", { class: `mdot${exchangeStatus(exchangeOf(q.symbol)).open ? " open" : ""}`, "aria-hidden": "true" }),
          `${exchangeOf(q.symbol).name}: ${exchangeStatus(exchangeOf(q.symbol)).text}`,
        ),
      ),
    ),
    q.tradable ? null : h("div", { class: "callout warn" }, h("b", {}, t("Cannot be traded")), h("p", {}, q.reason ?? "")),
    follow,
    seg,
    typeSeg,
    limitRow,
    h("div", { class: "trade-inputs" }, h("label", {}, t("Quantity"), qty), h("label", {}, t("Amount"), amount)),
    howto,
    summary,
    err,
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", onclick: () => dlg.close() }, t("Cancel")), confirm),
  ]);
  update();
  qty.focus();
}
