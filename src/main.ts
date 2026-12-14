import { openUrl } from "@tauri-apps/plugin-opener";
import { EXCHANGES, exchangeOf, refreshExchanges, status as exchangeStatus } from "./markets";
import { api, getJson, setJson, type Candle, type Comparison, type GameState, type History, type ListGroup, type Movers, type MoversMarket, type NewsItem, type Quote, type RangeKey, type StatsResult, type CompanyNb, type WatchList } from "./api";
import { alertFor, alertForm, checkAlerts, loadAlerts } from "./alerts";
import { initGame, loadGame, openTrade, positionFor, renderGame, returnPct } from "./game";
import { initHeatmap, loadHeatmap, renderHeatmap } from "./heatmap";
import { renderLearn } from "./learn";
import { findPatterns, LOOK_AHEAD, PATTERNS } from "./patterns";
import { ChartView, reaction } from "./chart";
import { $, clear, h, sparkline } from "./dom";
import * as fmt from "./format";
import { lang, languages, locale, localizePage, pack, setLanguage, t, wantedLanguage } from "./i18n";
import { initStore, openStore, syncOnStart } from "./store";
import { GLOSSARY } from "./glossary";
import { PRESETS, allStyles, loadStyles, saveStyles, styleFor, type ChartStyle, type ChartType, type StyleState } from "./styles";

type Range = RangeKey | "custom";

const RANGES: [RangeKey, string][] = [
  ["1d", "1D"], ["5d", "5D"], ["1mo", "1M"], ["6mo", "6M"], ["ytd", t("YTD")], ["1y", t("1Y")], ["5y", t("5Y")], ["max", t("Max")],
];
const TYPES: [ChartType, string][] = [["line", t("Line")], ["area", t("Area")], ["candles", t("Candles")]];
/** Special tab id for today's winners and losers. */
const MOVERS = -1;
const MOVER_MARKETS: [MoversMarket, string][] = [["oslo", "Oslo"], ["usa", t("USA top 100")], ["usa_all", t("All of USA")], ["europe", t("Europe")], ["asia", t("Asia")], ["crypto", t("Crypto")]];
const GROUPS: [ListGroup, string][] = [["marked", t("Markets")], ["sektor", t("Sectors")], ["ravare", t("Commodities & currencies")], ["mine", t("My lists")]];
type View = "market" | "heatmap" | "game" | "learn";
const VIEWS: View[] = ["market", "heatmap", "game", "learn"];
/** Colors for stocks compared in the same chart. */
const OVERLAY_COLORS = ["#4fd1c5", "#b48cff", "#ff9f43", "#5aa9ff", "#f368e0"];

const MARKET_STATE: Record<Quote["marketState"], string> = {
  open: t("Market open"), pre: t("Pre-market"), post: t("After hours"), closed: t("Market closed"),
};

const state = {
  lists: [] as WatchList[],
  activeList: 0,
  quotes: new Map<string, Quote>(),
  selected: null as string | null,
  range: "1d" as Range,
  custom: null as { from: string; to: string } | null,
  history: null as History | null,
  stats: null as StatsResult | null,
  fx: {} as Record<string, number>,
  newsOn: { media: false, company: false },
  news: [] as NewsItem[],
  hiddenSources: new Set<string>(),
  compareMode: false,
  picks: [] as number[],
  comparison: null as Comparison | null,
  styles: null as unknown as StyleState,
  showNok: false,
  loadToken: 0,
  moversMarket: "oslo" as MoversMarket,
  movers: null as Movers | null,
  moversError: "",
  view: "market" as View,
  overlays: [] as { symbol: string; color: string; candles: Candle[] }[],
  patternsOn: false,
  aboutNb: null as { symbol: string; data: CompanyNb | null; loading: boolean } | null,
  aboutOriginal: false,
  sort: "manual" as SortKey,
};

type SortKey = "manual" | "name" | "up" | "down";
const SORTS: SortKey[] = ["manual", "name", "up", "down"];

function sortedSymbols(symbols: string[]): string[] {
  if (state.sort === "manual") return symbols;
  const name = (s: string) => (state.quotes.get(s)?.name || s).toLocaleLowerCase("nb");
  const pct = (s: string) => state.quotes.get(s)?.changePct ?? null;
  return [...symbols].sort((a, b) => {
    if (state.sort === "name") return name(a).localeCompare(name(b), "nb");
    const pa = pct(a), pb = pct(b);
    if (pa === null || pb === null) return pa === null ? (pb === null ? 0 : 1) : -1; // unknown last
    return state.sort === "up" ? pb - pa : pa - pb;
  });
}

let chart: ChartView;

// ------------------------------------------------------------------ helpers

function currentList(): WatchList | undefined {
  if (state.activeList === MOVERS) return undefined;
  return state.lists.find((l) => l.id === state.activeList) ?? state.lists[0];
}

function chartType(): ChartType {
  return state.styles.type ?? styleFor(state.styles, state.selected).type;
}

function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Noe gikk galt";
}

function showBanner() {
  const stale = [...state.quotes.values()].filter((q) => q.stale && q.fetchedAt);
  const historyStale = state.history?.stale;
  const banner = $("#banner");
  if (!stale.length && !historyStale) {
    banner.hidden = true;
    return;
  }
  const newest = Math.max(0, ...stale.map((q) => q.fetchedAt), state.history?.fetchedAt ?? 0);
  banner.textContent = t("No contact with the data source. Showing saved prices, last updated {ago}.", { ago: fmt.ago(newest) });
  banner.hidden = false;
}

async function openLink(url: string) {
  if (!url.startsWith("https://")) return;
  try {
    await openUrl(url);
  } catch {
    /* the opener scope only allows https; nothing else to do */
  }
}

function closeMenus(except?: HTMLElement) {
  for (const id of ["#style-menu", "#lists-menu", "#sources-menu", "#search-results", "#list-menu", "#tools-menu", "#overlay-results", "#markets-menu"]) {
    const el = $(id);
    if (el !== except) el.hidden = true;
  }
  if (!except || except.id !== "popover") $("#popover").hidden = true;
}

function toggleMenu(menu: HTMLElement, fill: () => void) {
  const open = menu.hidden;
  closeMenus();
  if (open) {
    fill();
    menu.hidden = false;
  }
}

function tip(label: string, key: keyof typeof GLOSSARY): HTMLElement {
  return h("span", { class: "tip", "data-tip": GLOSSARY[key], tabindex: 0 }, label);
}

// ------------------------------------------------------------------ open markets

/** Which exchanges each "Winners and losers" market covers. */
const MOVER_EXCHANGES: Record<MoversMarket, string[]> = {
  oslo: ["oslo"], usa: ["us"], usa_all: ["us"], europe: ["nordic", "london", "europe"],
  asia: ["tokyo", "hongkong", "china", "korea", "taiwan"], crypto: ["crypto"],
};

function exchangesOpen(ids: string[]): boolean {
  return EXCHANGES.some((e) => ids.includes(e.id) && exchangeStatus(e).open);
}

/** Open if at least one of the list's stocks can be traded right now. */
function listOpen(symbols: string[]): boolean {
  return exchangesOpen([...new Set(symbols.map((s) => exchangeOf(s).id))]);
}

function mdot(open: boolean, title = ""): HTMLElement {
  return h("span", { class: `mdot${open ? " open" : ""}`, title: title || (open ? t("The market is open now") : t("The market is closed now")), "aria-hidden": "true" });
}

function renderMarketsPill() {
  const stocks = EXCHANGES.filter((e) => !e.always && !e.weekdays24);
  const open = stocks.filter((e) => exchangeStatus(e).open).length;
  const pill = $("#markets-pill");
  clear(pill);
  pill.append(mdot(open > 0), h("span", {}, open === 1 ? t("1 market open") : open ? t("{n} markets open", { n: open }) : t("Markets are closed")));
  pill.setAttribute("aria-label", t("{n} of {total} markets are open. Show all.", { n: open, total: stocks.length }));
}

function renderMarketsMenu() {
  const menu = $("#markets-menu");
  clear(menu);
  menu.append(h("div", { class: "menu-label" }, t("Markets right now")));
  for (const e of EXCHANGES) {
    const st = exchangeStatus(e);
    menu.append(
      h("div", { class: "mk-row" },
        mdot(st.open),
        h("div", {}, h("b", {}, e.name), e.places !== e.name && !e.name.startsWith(e.places) ? h("span", { class: "menu-sub" }, e.places) : null),
        h("span", { class: `mk-when${st.open ? " open" : ""}` }, st.text)),
    );
  }
  menu.append(h("div", { class: "menu-note" }, t("A green dot means you can trade there now. Times are in your computer's time zone. Prices from most markets, Oslo included, are about 15 minutes delayed.")));
}

function renderMarketDots() {
  renderMarketsPill();
  if (!$("#markets-menu").hidden) renderMarketsMenu();
  renderListPicker();
  if (state.activeList === MOVERS) {
    document.querySelectorAll<HTMLElement>(".markets [data-market]").forEach((b) => {
      b.querySelector(".mdot")?.classList.toggle("open", exchangesOpen(MOVER_EXCHANGES[b.dataset.market as MoversMarket]));
    });
  }
}

// ------------------------------------------------------------------ lists (tabs)

function renderListPicker() {
  const moversOn = state.activeList === MOVERS;
  const l = currentList();
  $("#list-title").textContent = moversOn ? t("Winners and losers") : t(l?.name ?? "");
  const dot = $("#list-dot");
  const open = moversOn ? exchangesOpen(MOVER_EXCHANGES[state.moversMarket]) : !!l && listOpen(l.symbols);
  dot.classList.toggle("open", open);
  dot.hidden = !moversOn && !l?.symbols.length;
  dot.title = open ? t("At least one market in the list is open") : t("All markets in the list are closed");
  $("#list-count").textContent = moversOn ? t("Today's biggest moves") : l ? (l.symbols.length === 1 ? t("1 stock") : t("{n} stocks", { n: l.symbols.length })) : "";
  ($("#list-more") as HTMLButtonElement).hidden = moversOn || !l;
  ($("#list-sort") as HTMLSelectElement).hidden = moversOn;
}

function renderListMenu() {
  const menu = $("#list-menu");
  clear(menu);
  const item = (label: string, sub: string, active: boolean, onClick: () => void, cls = "", open: boolean | null = null) => {
    const b = h("button", { class: `menu-item${active ? " checked" : ""} ${cls}`, type: "button" }, h("span", { class: "mi-label" }, open === null ? null : mdot(open), label), sub ? h("span", { class: "menu-sub" }, sub) : null);
    b.addEventListener("click", () => {
      closeMenus();
      onClick();
    });
    return b;
  };
  menu.append(item(t("Winners and losers"), t("today"), state.activeList === MOVERS, () => void selectList(MOVERS), "accent"));
  for (const [g, label] of GROUPS) {
    const ls = state.lists.filter((l) => l.group === g);
    if (!ls.length && g !== "mine") continue;
    menu.append(h("div", { class: "menu-label" }, label));
    const grid = h("div", { class: "menu-grid" });
    for (const l of ls) grid.append(item(l.name, String(l.symbols.length), l.id === state.activeList, () => void selectList(l.id), "", l.symbols.length ? listOpen(l.symbols) : null));
    menu.append(grid);
  }
  menu.append(h("div", { class: "menu-sep" }), item(t("+ New list"), "", false, () => void newList()));
}

async function reloadLists() {
  state.lists = await api.lists();
  if (state.activeList !== MOVERS && !state.lists.some((l) => l.id === state.activeList)) state.activeList = state.lists[0]?.id ?? 0;
  renderListPicker();
  renderWatchlist();
}

async function selectList(id: number) {
  state.activeList = id;
  void setJson("ui.active_list", id);
  renderListPicker();
  renderWatchlist();
  if (id === MOVERS) {
    await loadMovers();
    const first = state.movers?.gainers[0] ?? state.movers?.losers[0];
    if (first && !state.selected) void selectSymbol(first.symbol);
    return;
  }
  await refreshQuotes();
  const l = currentList();
  if (l && l.symbols.length && (!state.selected || !l.symbols.includes(state.selected))) void selectSymbol(l.symbols[0]);
}

function askName(title: string, initial: string): Promise<string | null> {
  const dlg = $("#dlg-list") as HTMLDialogElement;
  const input = $("#dlg-list-name") as HTMLInputElement;
  const error = $("#dlg-list-error");
  $("#dlg-list-title").textContent = title;
  input.value = initial;
  error.textContent = "";
  dlg.showModal();
  input.select();
  return new Promise((resolve) => {
    const done = (v: string | null) => {
      dlg.close();
      ok.removeEventListener("click", onOk);
      cancel.removeEventListener("click", onCancel);
      input.removeEventListener("keydown", onKey);
      resolve(v);
    };
    const onOk = () => {
      const v = input.value.trim();
      if (!v) {
        error.textContent = t("Enter a name.");
        return;
      }
      done(v);
    };
    const onCancel = () => done(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Enter") onOk();
    };
    const ok = $("#dlg-list-ok"), cancel = $("#dlg-list-cancel");
    ok.addEventListener("click", onOk);
    cancel.addEventListener("click", onCancel);
    input.addEventListener("keydown", onKey);
    dlg.addEventListener("cancel", () => done(null), { once: true });
  });
}

function confirmDelete(text: string): Promise<boolean> {
  const dlg = $("#dlg-confirm") as HTMLDialogElement;
  $("#dlg-confirm-text").textContent = text;
  dlg.showModal();
  return new Promise((resolve) => {
    const done = (v: boolean) => {
      dlg.close();
      resolve(v);
    };
    $("#dlg-confirm-ok").onclick = () => done(true);
    $("#dlg-confirm-cancel").onclick = () => done(false);
    dlg.addEventListener("cancel", () => done(false), { once: true });
  });
}

async function newList() {
  const name = await askName(t("New list"), "");
  if (!name) return;
  const id = await api.listCreate(name);
  await reloadLists();
  await selectList(id);
}

async function renameList(l: WatchList) {
  closeMenus();
  const name = await askName(t("Rename the list"), l.name);
  if (!name) return;
  await api.listRename(l.id, name);
  await reloadLists();
}

async function deleteList(l: WatchList) {
  closeMenus();
  if (!(await confirmDelete(t("Delete the list “{name}”? The stocks and prices you have saved stay.", { name: t(l.name) })))) return;
  await api.listDelete(l.id);
  await reloadLists();
  await selectList(state.lists[0]?.id ?? 0);
}

// ------------------------------------------------------------------ watchlist

function displayPrice(q: Quote): { value: number | null; currency: string } {
  if (state.showNok && q.currency && q.currency !== "NOK" && state.fx[q.currency] && q.price !== null) {
    return { value: q.price * state.fx[q.currency], currency: "NOK" };
  }
  return { value: q.price, currency: q.currency };
}

let dragSymbol: string | null = null;

function quoteRow(sym: string, q: Quote | undefined, rank: number | null): HTMLLIElement {
  const dir = fmt.dirClass(q?.changePct);
  const p = q ? displayPrice(q) : { value: null, currency: "" };
  const li = h(
    "li",
    { class: `row${sym === state.selected ? " active" : ""}${q?.stale ? " stale" : ""}${rank !== null ? " ranked" : ""}`, tabindex: 0 },
    rank !== null ? h("span", { class: "rank" }, String(rank)) : h("span", { class: `dot ${q?.marketState ?? "closed"}`, title: q ? MARKET_STATE[q.marketState] : "" }),
    h("div", { class: "row-name" }, h("b", {}, sym), h("span", {}, q?.name || (q?.error ?? t("Loading …")))),
    q && q.spark.length ? sparkline(q.spark, (q.changePct ?? 0) >= 0, q.previousClose) : h("span", {}),
    h("div", { class: "row-price" }, h("b", {}, fmt.price(p.value)), h("span", { class: dir }, fmt.pct(q?.changePct))),
  );
  li.addEventListener("click", () => selectSymbol(sym));
  li.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void selectSymbol(sym);
  });
  return li;
}

function renderMovers() {
  const ul = $("#watchlist");
  clear(ul);
  const seg = h("div", { class: "seg small markets" });
  for (const [key, label] of MOVER_MARKETS) {
    const b = h("button", { class: state.moversMarket === key ? "on" : "", type: "button", "data-market": key }, mdot(exchangesOpen(MOVER_EXCHANGES[key])), label);
    b.addEventListener("click", () => {
      state.moversMarket = key;
      renderListPicker();
      void setJson("ui.movers_market", key);
      state.movers = null;
      renderMovers();
      void loadMovers();
    });
    seg.append(b);
  }
  ul.append(h("li", { class: "movers-head" }, seg));
  const m = state.movers;
  if (!m) {
    ul.append(h("li", { class: "empty" }, h("span", {}, state.moversError || t("Fetching prices …"))));
    return;
  }
  const scope = state.moversMarket === "usa_all" ? t("The whole US market, according to Yahoo.") : t("Among the stocks in the built-in list for the market.");
  ul.append(h("li", { class: "movers-note" }, scope, m.stale ? ` ${t("Offline: showing the list from {ago}.", { ago: fmt.ago(m.fetchedAt) })}` : ""));
  const section = (title: string, items: Quote[], cls: string) => {
    ul.append(h("li", { class: `section-title ${cls}` }, title));
    if (!items.length) ul.append(h("li", { class: "empty" }, h("span", {}, t("None today."))));
    items.forEach((q, i) => {
      state.quotes.set(q.symbol, { ...(state.quotes.get(q.symbol) ?? {}), ...q, spark: q.spark.length ? q.spark : (state.quotes.get(q.symbol)?.spark ?? []) });
      ul.append(quoteRow(q.symbol, state.quotes.get(q.symbol), i + 1));
    });
  };
  section(t("Today's winners"), m.gainers, "up");
  section(t("Today's losers"), m.losers, "down");
}

async function loadMovers() {
  const market = state.moversMarket;
  state.moversError = "";
  try {
    const m = await api.movers(market);
    if (market !== state.moversMarket) return;
    state.movers = m;
    const missing = [...new Set([...m.gainers, ...m.losers].map((q) => q.currency).filter((c) => c && c !== "NOK" && !(c in state.fx)))];
    if (missing.length) Object.assign(state.fx, await api.fxRates(missing));
  } catch (e) {
    state.moversError = errText(e);
  }
  if (state.activeList === MOVERS) renderMovers();
}

function renderWatchlist() {
  if (state.activeList === MOVERS) {
    renderMovers();
    return;
  }
  const ul = $("#watchlist");
  clear(ul);
  const list = currentList();
  if (!list) return;
  if (!list.symbols.length) {
    ul.append(h("li", { class: "empty" }, h("b", {}, t("The list is empty")), h("span", {}, t("Search for a stock at the top to add it."))));
    return;
  }
  const manual = state.sort === "manual";
  for (const sym of sortedSymbols(list.symbols)) {
    const q = state.quotes.get(sym);
    const remove = h("button", { class: "row-remove", type: "button", title: t("Remove from the list"), "aria-label": t("Remove {symbol}", { symbol: sym }) }, "×");
    remove.addEventListener("click", async (e) => {
      e.stopPropagation();
      await api.listRemove(list.id, sym);
      await reloadLists();
    });
    const li = quoteRow(sym, q, null);
    li.draggable = manual;
    li.append(remove);
    li.addEventListener("dragstart", () => {
      dragSymbol = sym;
      li.classList.add("dragging");
    });
    li.addEventListener("dragend", () => li.classList.remove("dragging"));
    li.addEventListener("dragover", (e) => e.preventDefault());
    li.addEventListener("drop", async (e) => {
      e.preventDefault();
      if (!dragSymbol || dragSymbol === sym) return;
      const order = list.symbols.filter((s) => s !== dragSymbol);
      order.splice(order.indexOf(sym), 0, dragSymbol);
      list.symbols = order;
      renderWatchlist();
      await api.listReorder(list.id, order);
    });
    ul.append(li);
  }
}

async function refreshQuotes() {
  const list = currentList();
  const symbols = new Set(list?.symbols ?? []);
  if (state.selected) symbols.add(state.selected);
  if (!symbols.size) return;
  try {
    const quotes = await api.quotes([...symbols]);
    for (const q of quotes) state.quotes.set(q.symbol, q);
    const missing = [...new Set(quotes.map((q) => q.currency).filter((c) => c && c !== "NOK" && !(c in state.fx)))];
    if (missing.length) Object.assign(state.fx, await api.fxRates(missing));
  } catch (e) {
    console.error(e);
  }
  renderWatchlist();
  renderHeader();
  showBanner();
}

// ------------------------------------------------------------------ search

let searchTimer = 0;
let searchSeq = 0;

function setupSearch() {
  const input = $("#search") as HTMLInputElement;
  const box = $("#search-results");
  input.addEventListener("input", () => {
    clearTimeout(searchTimer);
    const q = input.value.trim();
    if (!q) {
      box.hidden = true;
      return;
    }
    searchTimer = window.setTimeout(async () => {
      const seq = ++searchSeq;
      clear(box);
      box.append(h("div", { class: "menu-note" }, t("Searching …")));
      box.hidden = false;
      try {
        const hits = await api.search(q);
        if (seq !== searchSeq) return;
        clear(box);
        if (!hits.length) box.append(h("div", { class: "menu-note" }, t("No results. Try the ticker, e.g. EQNR.OL or 7974.T.")));
        for (const hit of hits) {
          const add = h("button", { class: "add-btn", type: "button", title: t("Add to {list}", { list: t(currentList()?.name ?? "the list") }) }, t("+ Add"));
          add.addEventListener("click", async (e) => {
            e.stopPropagation();
            await addToList(hit.symbol);
          });
          const row = h(
            "div",
            { class: "result", tabindex: 0 },
            h("div", {}, h("b", {}, hit.symbol), h("span", {}, hit.name)),
            h("span", { class: "sub" }, [hit.exchange, hit.kind].filter(Boolean).join(" · ")),
            add,
          );
          row.addEventListener("click", () => {
            box.hidden = true;
            input.value = "";
            void selectSymbol(hit.symbol);
          });
          box.append(row);
        }
      } catch (e) {
        if (seq !== searchSeq) return;
        clear(box);
        box.append(h("div", { class: "menu-note error" }, errText(e)));
      }
    }, 250);
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      box.hidden = true;
      input.blur();
    }
    if (e.key === "Enter") (box.querySelector(".result") as HTMLElement | null)?.click();
  });
}

async function addToList(symbol: string, listId = currentList()?.id) {
  if (!listId) return;
  await api.listAdd(listId, symbol);
  ($("#search") as HTMLInputElement).value = "";
  $("#search-results").hidden = true;
  await reloadLists();
  await refreshQuotes();
  void selectSymbol(symbol);
}

// ------------------------------------------------------------------ detail view

function renderHeader() {
  const sym = state.selected;
  const q = sym ? state.quotes.get(sym) : undefined;
  const meta = state.history?.symbol === sym ? state.history?.meta : undefined;
  $("#q-name").textContent = q?.name || meta?.name || sym || t("Choose a stock");
  const sub = $("#q-sub");
  clear(sub);
  if (sym) {
    sub.append([sym, q?.exchange || meta?.exchange].filter(Boolean).join(" · "));
    if (q) {
      // Stocks: the exchange's opening hours by the real clock, which also catch holidays. The
      // feed's own state is kept for pre and after hours, which only US stocks have.
      const ex = exchangeOf(q.symbol);
      const st = exchangeStatus(ex);
      const ms: Quote["marketState"] = ex.always || ex.weekdays24 || q.marketState === "pre" || q.marketState === "post" ? q.marketState : st.open ? "open" : "closed";
      sub.append(h("span", { class: `state ${ms}`, title: `${ex.name}: ${st.text}` }, MARKET_STATE[ms]));
    }
  }
  $("#q-price").textContent = fmt.price(q?.price ?? meta?.price);
  $("#q-cur").textContent = q?.currency || meta?.currency || "";
  const ch = $("#q-change");
  clear(ch);
  if (q && q.change !== null) {
    ch.className = fmt.dirClass(q.change);
    ch.append(t("{change} ({pct}) today", { change: fmt.signed(q.change), pct: fmt.pct(q.changePct) }));
  }
  const rate = q?.currency ? state.fx[q.currency] : undefined;
  $("#q-nok").textContent = q && q.price !== null && q.currency !== "NOK" && rate ? `≈ ${fmt.price(q.price * rate)} NOK` : "";
  const tradable = !q || ["EQUITY", "ETF", "CRYPTOCURRENCY", ""].includes(q.quoteType ?? "");
  ($("#btn-trade") as HTMLButtonElement).hidden = !sym || !tradable;
  ($("#btn-alert") as HTMLButtonElement).hidden = !sym;
  renderAlertBadge();
}

async function selectSymbol(sym: string) {
  state.selected = sym;
  state.comparison = null;
  state.picks = [];
  chart.setSelection(null);
  $("#compare-result").hidden = true;
  void setJson("ui.selected", sym);
  if (state.range === "custom" && !state.custom) state.range = "1d";
  renderWatchlist();
  renderHeader();
  renderRanges();
  applyStyle();
  if (!state.quotes.has(sym)) void refreshQuotes();
  await Promise.all([loadHistory(true), loadStats()]);
}

async function loadHistory(fit: boolean) {
  const sym = state.selected;
  if (!sym) return;
  const token = ++state.loadToken;
  if (fit) chart.setMessage(t("Fetching prices …"));
  try {
    const hist =
      state.range === "custom" && state.custom
        ? await api.historyCustom(sym, state.custom.from, state.custom.to)
        : await api.history(sym, state.range as RangeKey);
    if (token !== state.loadToken) return;
    state.history = hist;
    if (!hist.candles.length) {
      chart.setMessage(t("No prices for this period."));
    } else {
      chart.setMessage(null);
    }
    const m = hist.meta;
    const oneDay = state.range === "1d";
    const daily = ["1d", "1wk", "1mo"].includes(hist.interval);
    const q = state.quotes.get(sym);
    chart.setData({
      candles: hist.candles,
      gmtoffset: m.gmtoffset,
      baseline: oneDay ? (q?.previousClose ?? m.previousClose) : state.range === "custom" ? null : (m.rangeStartClose ?? hist.candles[0]?.o ?? null),
      baselineLabel: oneDay ? t("Previous close") : t("Period start"),
      intraday: !daily,
      shadeSession: oneDay,
      regularStart: m.regularStart,
      regularEnd: m.regularEnd,
    }, fit);
    chart.setPosition(positionFor(sym));
    if (state.comparison) markComparison(state.comparison);
    renderPatterns();
    if (state.overlays.length) void loadOverlays();
    renderHeader();
    renderStats();
    renderSource();
    showBanner();
    void loadNews();
  } catch (e) {
    if (token !== state.loadToken) return;
    state.history = null;
    chart.setMessage(errText(e));
    renderSource();
  }
}

async function loadStats() {
  const sym = state.selected;
  if (!sym) return;
  try {
    const s = await api.stats(sym);
    if (sym !== state.selected) return;
    state.stats = s;
  } catch {
    state.stats = null;
  }
  renderStats();
  void loadAboutNb(sym);
}

async function loadAboutNb(sym: string) {
  // Text about the company in the user's language: only language packs that ask for it.
  if (!pack?.companyText) return;
  const s = state.stats?.stats;
  if (!s || !(s.sector || s.summary)) return;
  if (state.aboutNb?.symbol === sym && state.aboutNb.data?.text) return;
  state.aboutNb = { symbol: sym, data: null, loading: true };
  renderAbout();
  let data: CompanyNb | null = null;
  try {
    data = await api.companyNb(sym, state.quotes.get(sym)?.name ?? state.history?.meta?.name ?? sym);
  } catch {
    data = null;
  }
  if (sym !== state.selected) return;
  state.aboutNb = { symbol: sym, data, loading: false };
  renderAbout();
}

function renderStats() {
  const box = $("#stats");
  clear(box);
  const sym = state.selected;
  if (!sym) return;
  const q = state.quotes.get(sym);
  const m = state.history?.symbol === sym ? state.history.meta : undefined;
  const s = state.stats?.stats;
  const cur = q?.currency || m?.currency || "";
  const cells: [HTMLElement, string][] = [
    [tip(t("Open"), "open"), fmt.price(s?.open)],
    [tip(t("Day high"), "high"), fmt.price(m?.dayHigh)],
    [tip(t("Day low"), "low"), fmt.price(m?.dayLow)],
    [tip(t("Previous close"), "prevClose"), fmt.price(q?.previousClose)],
    [tip(t("Volume"), "volume"), fmt.big(m?.volume)],
    [tip(t("Avg. volume"), "avgVolume"), fmt.big(s?.avgVolume)],
    [tip(t("Market cap"), "marketCap"), s?.marketCap ? `${fmt.big(s.marketCap)} ${cur}` : "–"],
    [tip("P/E", "pe"), fmt.num(s?.pe)],
    [tip("Forward P/E", "forwardPe"), fmt.num(s?.forwardPe)],
    [tip("EPS", "eps"), fmt.num(s?.eps)],
    [tip(t("Dividend"), "dividendYield"), s?.dividendYield ? fmt.plainPct(s.dividendYield * 100) : "–"],
    [tip("Beta", "beta"), fmt.num(s?.beta)],
    [tip(t("52-week high"), "week52High"), fmt.price(m?.week52High)],
    [tip(t("52-week low"), "week52Low"), fmt.price(m?.week52Low)],
  ];
  for (const [label, value] of cells) box.append(h("div", { class: "stat" }, label, h("b", {}, value)));

  renderAbout();
}

function renderAbout() {
  const about = $("#about");
  const wasOpen = about.querySelector("details")?.open ?? false;
  clear(about);
  const sym = state.selected;
  const s = state.stats?.stats;
  if (!sym || !s || !(s.sector || s.summary)) return;
  const nb = state.aboutNb?.symbol === sym ? state.aboutNb : null;
  const d = nb?.data;
  const facts = [d?.sector || s.sector, s.industry, d?.country || s.country, s.employees ? t("{n} employees", { n: fmt.num(s.employees, 0) }) : ""]
    .filter(Boolean)
    .join(" · ");
  const hasNb = !!d?.text;
  const showOriginal = state.aboutOriginal || !hasNb;
  const body: (HTMLElement | string)[] = [];
  body.push(h("p", {}, showOriginal ? s.summary || t("No description.") : d!.text));
  const note = h("p", { class: "about-note" });
  if (nb?.loading) note.append(t("Fetching text in your language …"));
  else if (hasNb && !showOriginal) {
    if (d!.source === "wikipedia") {
      note.append(t("From Wikipedia. "));
      if (d!.url) note.append(h("button", { class: "linkish", onclick: () => void openLink(d!.url!) }, t("Read the whole article")), " · ");
    } else note.append(t("Machine translated from English, so the wording may be a little odd. "));
    note.append(h("button", { class: "linkish", onclick: () => { state.aboutOriginal = true; renderAbout(); } }, t("Show the original (English)")));
  } else if (hasNb) {
    note.append(t("Original from Yahoo Finance. "), h("button", { class: "linkish", onclick: () => { state.aboutOriginal = false; renderAbout(); } }, t("Show translated")));
  } else if (nb && !nb.loading) note.append(t("Found no translated text right now, so you see the original from Yahoo Finance. The app tries again next time."));
  body.push(note);
  const det = h("details", {}, h("summary", {}, t("About the company"), facts ? h("span", { class: "sub" }, facts) : null), ...body) as HTMLDetailsElement;
  det.open = wasOpen;
  about.append(det);
}

function renderSource() {
  const foot = $("#source");
  const hist = state.history;
  const parts = [t("Source: Yahoo Finance")];
  if (hist) {
    parts.push(hist.stale ? t("saved {ago} (offline)", { ago: fmt.ago(hist.fetchedAt) }) : t("updated {time}", { time: fmt.time(hist.fetchedAt) }));
    if (hist.meta.timezone) parts.push(t("times in the exchange's local time ({tz})", { tz: hist.meta.timezone }));
  }
  parts.push(t("prices may be delayed 15–20 min"));
  foot.textContent = parts.join(" · ");
}

// ------------------------------------------------------------------ ranges, types, styles

function renderRanges() {
  const box = $("#ranges");
  clear(box);
  for (const [key, label] of RANGES) {
    const b = h("button", { class: state.range === key ? "on" : "", type: "button", role: "tab" }, label);
    b.addEventListener("click", () => {
      state.range = key;
      state.custom = null;
      void setJson("ui.range", key);
      renderRanges();
      void loadHistory(true);
    });
    box.append(b);
  }
  if (state.range === "custom" && state.custom) {
    box.append(h("button", { class: "on", type: "button" }, `${fmt.isoDay(state.custom.from)} – ${fmt.isoDay(state.custom.to)}`));
  }
}

function renderTypes() {
  const box = $("#types");
  clear(box);
  for (const [key, label] of TYPES) {
    const b = h("button", { class: chartType() === key ? "on" : "", type: "button", title: key === "candles" ? GLOSSARY.candles : null }, label);
    b.addEventListener("click", () => {
      state.styles.type = key;
      void saveStyles(state.styles);
      applyStyle();
    });
    box.append(b);
  }
}

function applyStyle() {
  const style = styleFor(state.styles, state.selected);
  chart.setStyle(style, chartType());
  renderTypes();
}

function renderStyleMenu() {
  const menu = $("#style-menu");
  clear(menu);
  const current = styleFor(state.styles, state.selected);
  const sym = state.selected;
  menu.append(h("div", { class: "menu-label" }, t("Choose style")));
  for (const s of allStyles(state.styles)) {
    const swatch = h("span", { class: "swatch" });
    swatch.style.background = s.background;
    swatch.style.borderColor = s.up;
    const b = h("button", { class: `menu-item${s.id === current.id ? " checked" : ""}`, type: "button" }, swatch, s.name);
    b.addEventListener("click", () => {
      state.styles.active = s.id;
      if (sym) delete state.styles.bySymbol[sym];
      state.styles.type = null;
      void saveStyles(state.styles);
      applyStyle();
      closeMenus();
    });
    menu.append(b);
  }
  menu.append(h("div", { class: "menu-sep" }));
  if (sym) {
    const own = !!state.styles.bySymbol[sym];
    const b = h("button", { class: `menu-item${own ? " checked" : ""}`, type: "button" }, `Bruk «${current.name}» bare for ${sym}`);
    b.addEventListener("click", () => {
      if (own) delete state.styles.bySymbol[sym];
      else state.styles.bySymbol[sym] = current.id;
      void saveStyles(state.styles);
      applyStyle();
      closeMenus();
    });
    menu.append(b);
  }
  menu.append(
    h("button", { class: "menu-item", type: "button", onclick: () => openStyleEditor(current, false) }, t("Edit this style …")),
    h("button", { class: "menu-item", type: "button", onclick: () => openStyleEditor(current, true) }, t("New style based on this …")),
  );
}

function openStyleEditor(base: ChartStyle, asNew: boolean) {
  closeMenus();
  const isPreset = PRESETS.some((p) => p.id === base.id);
  const creating = asNew || isPreset;
  const draft: ChartStyle = { ...base, id: creating ? `egen-${Date.now().toString(36)}` : base.id, name: creating ? `${base.name} (min)` : base.name };
  const form = $("#style-form");
  clear(form);
  const preview = () => chart.setStyle(draft, draft.type);

  const field = (label: string, input: HTMLElement) => h("label", { class: "field" }, h("span", {}, label), input);
  const color = (key: "background" | "text" | "grid" | "line" | "up" | "down", label: string) => {
    const i = h("input", { type: "color", value: draft[key] }) as HTMLInputElement;
    i.addEventListener("input", () => {
      draft[key] = i.value;
      preview();
    });
    return field(label, i);
  };
  const check = (key: "showGrid" | "colorByDirection" | "prevCloseLine" | "sessionShade" | "volume", label: string) => {
    const i = h("input", { type: "checkbox" }) as HTMLInputElement;
    i.checked = draft[key];
    i.addEventListener("change", () => {
      draft[key] = i.checked;
      preview();
    });
    return h("label", { class: "check" }, i, label);
  };
  const name = h("input", { value: draft.name, maxlength: 40 }) as HTMLInputElement;
  name.addEventListener("input", () => (draft.name = name.value.trim().slice(0, 40) || "Min stil"));
  const type = h("select", {}, ...TYPES.map(([k, l]) => h("option", { value: k, selected: k === draft.type }, l))) as HTMLSelectElement;
  type.addEventListener("change", () => {
    draft.type = type.value as ChartType;
    preview();
  });
  const width = h("select", {}, ...[1, 2, 3, 4].map((n) => h("option", { value: n, selected: n === draft.lineWidth }, `${n} px`))) as HTMLSelectElement;
  width.addEventListener("change", () => {
    draft.lineWidth = Number(width.value) as 1 | 2 | 3 | 4;
    preview();
  });
  const opacity = h("input", { type: "range", min: 0, max: 60, step: 1, value: Math.round(draft.areaOpacity * 100) }) as HTMLInputElement;
  opacity.addEventListener("input", () => {
    draft.areaOpacity = Number(opacity.value) / 100;
    preview();
  });

  form.append(
    field(t("Name"), name),
    field(t("Chart type"), type),
    field(t("Line width"), width),
    field(t("Fill under the line"), opacity),
    color("background", t("Background")),
    color("text", t("Text")),
    color("grid", t("Grid")),
    color("line", t("Line")),
    color("up", t("Up")),
    color("down", t("Down")),
    h(
      "div",
      { class: "checks" },
      check("colorByDirection", t("Colour the line green/red by the day's direction")),
      check("prevCloseLine", t("Show a dotted line for the previous close")),
      check("sessionShade", t("Shade trading before and after market hours")),
      check("volume", t("Show volume at the bottom")),
      check("showGrid", t("Show grid")),
    ),
  );

  const dlg = $("#dlg-style") as HTMLDialogElement;
  const del = $("#style-delete");
  del.hidden = creating;
  const restore = () => applyStyle();
  $("#style-cancel").onclick = () => {
    dlg.close();
    restore();
  };
  dlg.oncancel = restore;
  del.onclick = async () => {
    state.styles.custom = state.styles.custom.filter((s) => s.id !== draft.id);
    if (state.styles.active === draft.id) state.styles.active = PRESETS[0].id;
    for (const [k, v] of Object.entries(state.styles.bySymbol)) if (v === draft.id) delete state.styles.bySymbol[k];
    await saveStyles(state.styles);
    dlg.close();
    restore();
  };
  $("#style-save").onclick = async () => {
    const i = state.styles.custom.findIndex((s) => s.id === draft.id);
    if (i >= 0) state.styles.custom[i] = draft;
    else state.styles.custom.push(draft);
    state.styles.active = draft.id;
    state.styles.type = null;
    if (state.selected) delete state.styles.bySymbol[state.selected];
    await saveStyles(state.styles);
    dlg.close();
    restore();
  };
  dlg.showModal();
  preview();
}

function renderListsMenu() {
  const menu = $("#lists-menu");
  clear(menu);
  const sym = state.selected;
  if (!sym) {
    menu.append(h("div", { class: "menu-note" }, t("Choose a stock first.")));
    return;
  }
  menu.append(h("div", { class: "menu-label" }, `${sym} ligger i`));
  for (const l of state.lists) {
    const has = l.symbols.includes(sym);
    const b = h("button", { class: `menu-item${has ? " checked" : ""}`, type: "button" }, l.name);
    b.addEventListener("click", async () => {
      if (has) await api.listRemove(l.id, sym);
      else await api.listAdd(l.id, sym);
      await reloadLists();
      renderListsMenu();
    });
    menu.append(b);
  }
  menu.append(h("div", { class: "menu-sep" }), h("button", { class: "menu-item", type: "button", onclick: () => newListWith(sym) }, t("+ New list with this one")));
}

async function newListWith(sym: string) {
  closeMenus();
  const name = await askName(t("New list"), "");
  if (!name) return;
  const id = await api.listCreate(name);
  await api.listAdd(id, sym);
  await reloadLists();
}

// ------------------------------------------------------------------ views

function showView(v: View) {
  state.view = v;
  void setJson("ui.view", v);
  for (const el of document.querySelectorAll<HTMLElement>(".view")) el.hidden = el.dataset.view !== v;
  for (const b of document.querySelectorAll<HTMLElement>(".view-btn")) b.classList.toggle("active", b.dataset.view === v);
  closeMenus();
  if (v === "heatmap") {
    renderHeatmap();
    void loadHeatmap();
  } else if (v === "game") {
    renderGame();
    void loadGame();
  } else if (v === "learn") renderLearn();
}

function openInMarket(sym: string) {
  showView("market");
  void selectSymbol(sym);
}

function renderGamePill(g: GameState | null) {
  const pill = $("#game-pill") as HTMLButtonElement;
  if (!g) {
    pill.hidden = true;
    return;
  }
  const r = returnPct(g);
  clear(pill);
  const cur = g.portfolio.currency;
  pill.setAttribute("aria-label", t("Practice game: {free} free to trade. Worth {v} in all, {pct}.", { free: fmt.money(g.freeCash, cur), v: fmt.money(g.value, cur), pct: fmt.pct(r) }));
  pill.title = t("Free to trade: cash not tied up in shares or open orders. Worth in all: cash and shares together.");
  pill.append(
    h("span", { class: "sub", "aria-hidden": "true" }, t("Free to trade")),
    h("b", { "aria-hidden": "true" }, fmt.money(g.freeCash, cur)),
    h("span", { class: "pill-sep", "aria-hidden": "true" }),
    h("span", { class: "sub", "aria-hidden": "true" }, t("Worth")),
    h("b", { "aria-hidden": "true" }, fmt.money(g.value, cur)),
    h("span", { class: fmt.dirClass(r), "aria-hidden": "true" }, fmt.pct(r)),
  );
  pill.hidden = false;
}

// ------------------------------------------------------------------ patterns

function renderPatterns() {
  const panel = $("#patterns-panel");
  const hist = state.history;
  if (!state.patternsOn || !hist || !hist.candles.length) {
    chart.setMarks([]);
    panel.hidden = true;
    return;
  }
  const found = findPatterns(hist.candles);
  // Names only on the three newest, so the chart stays readable. The list below names them all.
  chart.setMarks(found.map((f, i) => ({ t: f.t, kind: PATTERNS[f.id].kind, text: i >= found.length - 3 ? PATTERNS[f.id].name : "" })));
  clear(panel);
  panel.hidden = false;
  const judged = found.filter((f) => f.worked !== null);
  const hits = judged.filter((f) => f.worked).length;
  const intraday = !["1d", "1wk", "1mo"].includes(hist.interval);
  const unit = hist.interval === "1d" && !intraday ? t("trading days") : t("periods");
  panel.append(
    h(
      "div",
      { class: "patterns-head" },
      h("b", {}, t("{n} patterns in the chart", { n: found.length })),
      judged.length
        ? h("span", { class: "sub" }, t("{hits} of {n} came true (the price moved the expected way over the next {k} {unit}).", { hits, n: judged.length, k: LOOK_AHEAD, unit }))
        : h("span", { class: "sub" }, found.length ? t("Too recent to judge yet.") : t("Try “Candles” and 6M or 1Y for more patterns.")),
      h("button", { class: "chip small", type: "button", onclick: () => { showView("learn"); renderLearn("candles"); } }, t("Learn about patterns")),
    ),
  );
  const list = h("div", { class: "pattern-list" });
  for (const f of [...found].reverse().slice(0, 12)) {
    const p = PATTERNS[f.id];
    const when = hist.candles[f.i].t;
    const res =
      f.after === null
        ? h("span", { class: "sub" }, t("too recent"))
        : h("span", { class: f.worked === null ? fmt.dirClass(f.after) : f.worked ? "up" : "down" }, `${t("{pct} after {k}", { pct: fmt.pct(f.after), k: LOOK_AHEAD })} ${f.worked === null ? "" : f.worked ? t("· came true") : t("· failed")}`);
    list.append(
      h(
        "div",
        { class: `pattern-row ${p.kind}`, title: p.short },
        h("i", { class: `pdot ${p.kind}` }),
        h("b", {}, p.name),
        h("span", { class: "sub" }, intraday ? fmt.dateTime(when) : new Date((when + hist.meta.gmtoffset) * 1000).toLocaleDateString("nb-NO", { timeZone: "UTC" })),
        res,
      ),
    );
  }
  panel.append(list);
}

// ------------------------------------------------------------------ compare with other stocks

async function loadOverlays() {
  const range = state.range === "custom" ? null : (state.range as RangeKey);
  const results = await Promise.all(
    state.overlays.map(async (o) => {
      try {
        const hist = state.range === "custom" && state.custom ? await api.historyCustom(o.symbol, state.custom.from, state.custom.to) : await api.history(o.symbol, range ?? "1y");
        return { ...o, candles: hist.candles };
      } catch {
        return o;
      }
    }),
  );
  state.overlays = results.filter((o) => state.overlays.some((x) => x.symbol === o.symbol));
  chart.setOverlays(state.overlays);
  renderOverlayBar();
}

function renderOverlayBar() {
  const bar = $("#overlay-bar");
  bar.hidden = !state.overlays.length && !bar.classList.contains("open");
  const chips = $("#overlay-chips");
  clear(chips);
  for (const o of state.overlays) {
    const sw = h("i", { class: "sw" });
    sw.style.background = o.color;
    const x = h("button", { class: "x", type: "button", "aria-label": `Fjern ${o.symbol}` }, "✕");
    x.addEventListener("click", () => {
      state.overlays = state.overlays.filter((k) => k.symbol !== o.symbol);
      chart.setOverlays(state.overlays);
      renderOverlayBar();
    });
    chips.append(h("span", { class: "ochip" }, sw, o.symbol, x));
  }
}

function addOverlay(sym: string) {
  if (sym === state.selected || state.overlays.some((o) => o.symbol === sym) || state.overlays.length >= OVERLAY_COLORS.length) return;
  const used = new Set(state.overlays.map((o) => o.color));
  const color = OVERLAY_COLORS.find((c) => !used.has(c)) ?? OVERLAY_COLORS[0];
  state.overlays.push({ symbol: sym, color, candles: [] });
  renderOverlayBar();
  void loadOverlays();
}

function openOverlayBar() {
  const bar = $("#overlay-bar");
  bar.classList.add("open");
  bar.hidden = false;
  ($("#overlay-search") as HTMLInputElement).focus();
}

function closeOverlayBar() {
  const bar = $("#overlay-bar");
  bar.classList.remove("open");
  state.overlays = [];
  chart.setOverlays([]);
  bar.hidden = true;
}

let overlayTimer = 0;
function setupOverlaySearch() {
  const input = $("#overlay-search") as HTMLInputElement;
  const box = $("#overlay-results");
  input.addEventListener("input", () => {
    window.clearTimeout(overlayTimer);
    const q = input.value.trim();
    if (q.length < 1) {
      box.hidden = true;
      return;
    }
    overlayTimer = window.setTimeout(async () => {
      let hits: { symbol: string; name: string; exchange: string }[] = [];
      try {
        hits = await api.search(q);
      } catch {
        /* nothing */
      }
      clear(box);
      // Suggest stocks from the current list first, then search hits.
      const local = (currentList()?.symbols ?? []).filter((s) => s.toLowerCase().includes(q.toLowerCase())).slice(0, 4);
      const seen = new Set<string>();
      const all = [...local.map((x) => ({ symbol: x, name: state.quotes.get(x)?.name ?? "", exchange: "" })), ...hits].filter((x) => !seen.has(x.symbol) && !!seen.add(x.symbol));
      for (const s of all.slice(0, 8)) {
        const b = h("button", { class: "result", type: "button" }, h("b", {}, s.symbol), h("span", {}, s.name), h("span", { class: "sub" }, s.exchange));
        b.addEventListener("click", () => {
          box.hidden = true;
          input.value = "";
          addOverlay(s.symbol);
        });
        box.append(b);
      }
      box.hidden = !box.children.length;
    }, 220);
  });
}

function renderToolsMenu() {
  const menu = $("#tools-menu");
  clear(menu);
  const item = (label: string, sub: string, fn: () => void) => {
    const b = h("button", { class: "menu-item two", type: "button" }, h("b", {}, label), h("span", { class: "menu-sub" }, sub));
    b.addEventListener("click", () => {
      closeMenus();
      fn();
    });
    return b;
  };
  menu.append(
    item(t("Two dates"), t("How much did the stock rise or fall between two dates?"), () => toggleCompare(true)),
    item(t("With other stocks"), t("Put more stocks in the same chart, in percent"), () => openOverlayBar()),
  );
}

// ------------------------------------------------------------------ compare two dates

function toggleCompare(on = !state.compareMode) {
  state.compareMode = on;
  $("#compare-bar").hidden = !on;
  $("#btn-tools").classList.toggle("on", on);
  $("#chart").classList.toggle("picking", on);
  if (!on) {
    state.picks = [];
    state.comparison = null;
    $("#compare-result").hidden = true;
    chart.setSelection(null);
  } else {
    const to = ($("#cmp-to") as HTMLInputElement);
    const from = ($("#cmp-from") as HTMLInputElement);
    const today = fmt.isoDate(new Date());
    to.max = from.max = today;
    if (!to.value) to.value = today;
    if (!from.value) {
      const d = new Date();
      d.setDate(d.getDate() - 7);
      from.value = fmt.isoDate(d);
    }
  }
}

function unixToIsoLocal(unix: number): string {
  const off = state.history?.meta.gmtoffset ?? 0;
  const d = new Date((unix + off) * 1000);
  return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, "0")}-${String(d.getUTCDate()).padStart(2, "0")}`;
}

function isoToUnixNoon(iso: string): number {
  const [y, m, d] = iso.split("-").map(Number);
  const off = state.history?.meta.gmtoffset ?? 0;
  return Date.UTC(y, m - 1, d, 20) / 1000 - off;
}

function onChartPick(unix: number) {
  if (!state.compareMode) return;
  state.picks = state.picks.length === 1 ? [state.picks[0], unix] : [unix];
  chart.setSelection(state.picks.length === 2 ? [state.picks[0], state.picks[1]] : [state.picks[0], null]);
  if (state.picks.length === 2) {
    const [a, b] = [...state.picks].sort((x, y) => x - y);
    ($("#cmp-from") as HTMLInputElement).value = unixToIsoLocal(a);
    ($("#cmp-to") as HTMLInputElement).value = unixToIsoLocal(b);
    void runCompare();
  }
}

async function runCompare() {
  const sym = state.selected;
  const from = ($("#cmp-from") as HTMLInputElement).value;
  const to = ($("#cmp-to") as HTMLInputElement).value;
  const error = $("#cmp-error");
  error.textContent = "";
  if (!sym) return;
  if (!from || !to) {
    error.textContent = t("Choose both dates.");
    return;
  }
  try {
    const c = await api.compare(sym, from, to);
    state.comparison = c;
    renderComparison(c);
    markComparison(c);
  } catch (e) {
    error.textContent = errText(e);
  }
}

function markComparison(c: Comparison) {
  chart.setSelection([isoToUnixNoon(c.startDate), isoToUnixNoon(c.endDate)]);
}

function renderComparison(c: Comparison) {
  const box = $("#compare-result");
  clear(box);
  const dir = fmt.dirClass(c.change);
  box.append(
    h(
      "div",
      { class: "cmp-head" },
      h("div", {}, h("span", { class: "sub" }, t("Change")), h("b", { class: `cmp-big ${dir}` }, fmt.pct(c.changePct))),
      h("div", {}, h("span", { class: "sub" }, t("From {date}", { date: fmt.isoDay(c.startDate) })), h("b", {}, `${fmt.price(c.startClose)} ${c.currency}`)),
      h("div", {}, h("span", { class: "sub" }, t("To {date}", { date: fmt.isoDay(c.endDate) })), h("b", {}, `${fmt.price(c.endClose)} ${c.currency}`)),
      h("div", {}, h("span", { class: "sub" }, t("Change per share")), h("b", { class: dir }, `${fmt.signed(c.change)} ${c.currency}`)),
      h("div", {}, h("span", { class: "sub" }, t("Highest / lowest")), h("b", {}, `${fmt.price(c.high)} / ${fmt.price(c.low)}`)),
    ),
    h("p", { class: "sub" }, t("Counted from close to close. If a date is a weekend or holiday, the last trading day before it is used."), c.stale ? t(" Offline: worked out from saved prices.") : ""),
  );
  const table = h("table", {}, h("thead", {}, h("tr", {}, h("th", {}, t("Day")), h("th", {}, t("Closing price")), h("th", {}, t("Change")))));
  const body = h("tbody");
  for (const d of c.days) {
    body.append(h("tr", {}, h("td", {}, fmt.isoDay(d.date)), h("td", {}, fmt.price(d.close)), h("td", { class: fmt.dirClass(d.changePct) }, d.changePct === null ? "start" : fmt.pct(d.changePct))));
  }
  table.append(body);
  box.append(table);
  box.hidden = false;
}

function showCompareInChart() {
  const from = ($("#cmp-from") as HTMLInputElement).value;
  const to = ($("#cmp-to") as HTMLInputElement).value;
  if (!from || !to) {
    $("#cmp-error").textContent = t("Choose both dates.");
    return;
  }
  state.range = "custom";
  state.custom = from <= to ? { from, to } : { from: to, to: from };
  renderRanges();
  void loadHistory(true).then(() => runCompare());
}

// ------------------------------------------------------------------ news

function setToggle(el: HTMLElement, on: boolean) {
  el.classList.toggle("on", on);
  el.setAttribute("aria-checked", String(on));
}

function newsVisible(): NewsItem[] {
  return state.news.filter((n) => state.newsOn[n.kind] && !state.hiddenSources.has(n.label));
}

async function loadNews() {
  const sym = state.selected;
  const hist = state.history;
  const kinds = (["media", "company"] as const).filter((k) => state.newsOn[k]);
  $("#layout").classList.toggle("with-news", kinds.length > 0);
  if (!sym || !hist || !kinds.length || !hist.candles.length) {
    state.news = [];
    chart.setNews([]);
    renderNews();
    return;
  }
  const off = hist.meta.gmtoffset;
  const first = hist.candles[0].t, last = hist.candles[hist.candles.length - 1].t;
  const from = unixToIsoLocal(first - (hist.range === "1d" ? 86400 : 0));
  const to = unixToIsoLocal(Math.max(last, Date.now() / 1000 - off));
  const name = state.quotes.get(sym)?.name || hist.meta.name || sym;
  $("#news-status").textContent = t("Fetching news …");
  try {
    const res = await api.news(sym, name, from, to.slice(0, 10), kinds);
    if (sym !== state.selected) return;
    state.news = res.items;
    $("#news-status").textContent = res.error ? `Viser lagrede nyheter. ${res.error}` : "";
  } catch (e) {
    $("#news-status").textContent = errText(e);
  }
  chart.setNews(newsVisible());
  renderNews();
}

/** News times are shown in the exchange's time zone, like the chart axis. */
function newsTime(unix: number): string {
  const tz = state.history?.meta.timezone;
  try {
    return new Date(unix * 1000).toLocaleString(locale, { timeZone: tz || undefined, day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit", timeZoneName: "short" });
  } catch {
    return fmt.dateTime(unix);
  }
}

function reactionLine(n: NewsItem): HTMLElement | null {
  const hist = state.history;
  if (!hist) return null;
  const intraday = !["1d", "1wk", "1mo"].includes(hist.interval);
  const r = reaction(hist.candles, n.published, intraday, hist.meta.gmtoffset);
  if (!r) return null;
  const parts: HTMLElement[] = [];
  const add = (label: string, v: number | null) => {
    if (v !== null) parts.push(h("span", {}, `${label} `, h("b", { class: fmt.dirClass(v) }, fmt.pct(v))));
  };
  add(t("1 h after:"), r.after1h);
  add(r.dayOpen ? t("So far:") : t("At the day's close:"), r.dayEnd);
  add(intraday ? t("Next:") : t("Next close:"), r.next);
  return parts.length ? h("div", { class: "reaction" }, ...parts) : null;
}

function newsCard(n: NewsItem): HTMLElement {
  const title = h("button", { class: "news-title", type: "button", title: t("Open in the browser") }, n.title);
  title.addEventListener("click", () => openLink(n.url));
  return h(
    "article",
    { class: `news ${n.kind}` },
    h("div", { class: "news-meta" }, h("span", { class: `badge ${n.kind}` }, n.label), h("span", {}, newsTime(n.published))),
    title,
    reactionLine(n),
  );
}

function renderNews() {
  const list = $("#news-list");
  clear(list);
  const items = newsVisible();
  if (!items.length && (state.newsOn.media || state.newsOn.company)) {
    list.append(h("div", { class: "empty" }, h("b", {}, t("No news in the period")), h("span", {}, t("Try a longer period, or turn on more sources."))));
  }
  for (const n of items.slice(0, 120)) list.append(newsCard(n));
}

function renderSourcesMenu() {
  const menu = $("#sources-menu");
  clear(menu);
  const labels = [...new Set(state.news.map((n) => n.label))].sort();
  if (!labels.length) {
    menu.append(h("div", { class: "menu-note" }, t("The sources show here once news has been fetched.")));
    return;
  }
  menu.append(h("div", { class: "menu-label" }, t("Show news from")));
  for (const l of labels) {
    const on = !state.hiddenSources.has(l);
    const b = h("button", { class: `menu-item${on ? " checked" : ""}`, type: "button" }, l);
    b.addEventListener("click", () => {
      if (on) state.hiddenSources.add(l);
      else state.hiddenSources.delete(l);
      void setJson("news.hidden", [...state.hiddenSources]);
      chart.setNews(newsVisible());
      renderNews();
      renderSourcesMenu();
    });
    menu.append(b);
  }
}

function showPopover(anchor: HTMLElement, content: HTMLElement[]) {
  const pop = $("#popover");
  clear(pop);
  pop.append(...content);
  pop.hidden = false;
  const r = anchor.getBoundingClientRect();
  const w = pop.offsetWidth;
  pop.style.left = `${Math.max(8, Math.min(window.innerWidth - w - 8, r.left + r.width / 2 - w / 2))}px`;
  pop.style.top = `${r.bottom + 8}px`;
}

// ------------------------------------------------------------------ start

function intercepts() {
  // Links never navigate the app window; https links open in the normal browser.
  document.addEventListener(
    "click",
    (e) => {
      const a = (e.target as Element | null)?.closest?.("a");
      if (a) {
        e.preventDefault();
        void openLink(a.href);
      }
      const t = e.target as Element;
      if (!t.closest(".menu-wrap, .search, .popover, .pin, .tab-more, dialog")) closeMenus();
    },
    true,
  );
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey && e.key.toLowerCase() === "f") || e.key === "/") {
      if (document.activeElement?.tagName !== "INPUT") {
        e.preventDefault();
        ($("#search") as HTMLInputElement).focus();
      }
    }
    if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) {
      e.preventDefault();
      void refreshAll();
    }
    if (e.key === "Escape") closeMenus();
  });
  document.addEventListener("contextmenu", (e) => {
    if (!(e.target as Element).closest("input, textarea")) e.preventDefault();
  });
}

async function refreshAll() {
  if (state.activeList === MOVERS) {
    await loadMovers();
    if (state.selected) await api.quotes([state.selected]).then((qs) => qs.forEach((q) => state.quotes.set(q.symbol, q))).catch(() => {});
    renderHeader();
  } else await refreshQuotes();
  if (state.range === "1d" || state.range === "5d") await loadHistory(false);
  await checkAlerts(state.quotes);
  renderAlertBadge();
  if (state.view === "heatmap") void loadHeatmap();
}

function renderAlertBadge() {
  const on = !!state.selected && !!alertFor(state.selected);
  const b = $("#btn-alert");
  b.classList.toggle("on", on);
  b.textContent = on ? t("Alert on") : t("Alert");
}

function wireToolbar() {
  $("#btn-style").addEventListener("click", () => toggleMenu($("#style-menu"), renderStyleMenu));
  $("#btn-lists").addEventListener("click", () => toggleMenu($("#lists-menu"), renderListsMenu));
  $("#btn-sources").addEventListener("click", () => toggleMenu($("#sources-menu"), renderSourcesMenu));
  $("#btn-tools").addEventListener("click", () => toggleMenu($("#tools-menu"), renderToolsMenu));
  $("#cmp-close").addEventListener("click", () => toggleCompare(false));
  $("#overlay-close").addEventListener("click", () => closeOverlayBar());
  const sortSel = $("#list-sort") as HTMLSelectElement;
  sortSel.value = state.sort;
  sortSel.addEventListener("change", () => {
    state.sort = SORTS.includes(sortSel.value as SortKey) ? (sortSel.value as SortKey) : "manual";
    void setJson("ui.sort", state.sort);
    renderWatchlist();
  });
  $("#list-picker").addEventListener("click", () => toggleMenu($("#list-menu"), renderListMenu));
  $("#list-more").addEventListener("click", (e) => {
    e.stopPropagation();
    const l = currentList();
    if (!l) return;
    showPopover($("#list-more"), [
      h("button", { class: "menu-item", type: "button", onclick: () => renameList(l) }, t("Rename")),
      h("button", { class: "menu-item danger", type: "button", onclick: () => deleteList(l) }, t("Delete the list")),
    ]);
  });
  $("#btn-trade").addEventListener("click", () => state.selected && void openTrade(state.selected));
  $("#btn-alert").addEventListener("click", (e) => {
    e.stopPropagation();
    const sym = state.selected;
    if (!sym) return;
    showPopover($("#btn-alert"), [alertForm(state.quotes.get(sym), sym, () => { $("#popover").hidden = true; renderAlertBadge(); })]);
  });
  $("#game-pill").addEventListener("click", () => showView("game"));
  for (const b of document.querySelectorAll<HTMLElement>(".view-btn")) b.addEventListener("click", () => showView(b.dataset.view as View));
  const pat = $("#tg-patterns");
  setToggle(pat, state.patternsOn);
  pat.addEventListener("click", () => {
    state.patternsOn = !state.patternsOn;
    setToggle(pat, state.patternsOn);
    void setJson("chart.patterns", state.patternsOn);
    renderPatterns();
  });
  $("#cmp-run").addEventListener("click", () => runCompare());
  $("#cmp-show").addEventListener("click", () => showCompareInChart());
  for (const kind of ["media", "company"] as const) {
    const el = $(kind === "media" ? "#tg-media" : "#tg-company");
    setToggle(el, state.newsOn[kind]);
    el.addEventListener("click", () => {
      state.newsOn[kind] = !state.newsOn[kind];
      setToggle(el, state.newsOn[kind]);
      void setJson(`news.${kind}`, state.newsOn[kind]);
      void loadNews();
    });
  }
  const nok = $("#nok-toggle") as HTMLInputElement;
  nok.checked = state.showNok;
  nok.addEventListener("change", () => {
    state.showNok = nok.checked;
    void setJson("watch.nok", state.showNok);
    renderWatchlist();
  });
}

function languagePicker() {
  const pick = $("#lang-pick") as HTMLSelectElement;
  for (const l of languages()) pick.append(h("option", { value: l.id, selected: l.id === lang }, l.name));
  pick.append(h("option", { value: "__store" }, t("More languages …")));
  pick.addEventListener("change", () => {
    if (pick.value === "__store") {
      pick.value = lang;
      void openStore();
    } else setLanguage(pick.value);
  });
  $("#store-btn").addEventListener("click", () => void openStore());
}

async function start() {
  localizePage();
  languagePicker();
  initStore(() => void loadNews());
  void syncOnStart().then(() => {
    // A language was chosen whose pack is not installed (it is an add-on now): show the store.
    if (wantedLanguage() !== lang) void openStore();
  });
  intercepts();
  state.styles = await loadStyles();
  state.newsOn.media = await getJson("news.media", false);
  state.newsOn.company = await getJson("news.company", false);
  state.hiddenSources = new Set(await getJson<string[]>("news.hidden", []));
  state.showNok = await getJson("watch.nok", false);
  const savedRange = await getJson<string>("ui.range", "1d");
  state.range = RANGES.some(([k]) => k === savedRange) ? (savedRange as RangeKey) : "1d";
  state.activeList = await getJson("ui.active_list", 0);
  const savedMarket = await getJson<string>("ui.movers_market", "oslo");
  state.moversMarket = MOVER_MARKETS.some(([k]) => k === savedMarket) ? (savedMarket as MoversMarket) : "oslo";
  const savedSymbol = await getJson<string | null>("ui.selected", null);
  state.patternsOn = await getJson("chart.patterns", false);
  const savedSort = await getJson<string>("ui.sort", "manual");
  state.sort = SORTS.includes(savedSort as SortKey) ? (savedSort as SortKey) : "manual";
  const savedView = await getJson<string>("ui.view", "market");
  await loadAlerts();

  chart = new ChartView($("#chart"), styleFor(state.styles, savedSymbol), state.styles.type ?? styleFor(state.styles, savedSymbol).type);
  chart.onPick = onChartPick;
  chart.onPinClick = (items, anchor) => showPopover(anchor, items.map(newsCard));

  initGame(openInMarket, renderGamePill, () => {
    if (state.selected && state.history) chart.setPosition(positionFor(state.selected));
  });
  initHeatmap(() => state.lists, openInMarket, await getJson<number | null>("ui.heatmap_list", null));
  wireToolbar();
  setupSearch();
  setupOverlaySearch();
  renderRanges();
  await reloadLists();
  if (state.activeList === MOVERS) void loadMovers();
  else await refreshQuotes();
  showView(VIEWS.includes(savedView as View) ? (savedView as View) : "market");
  const first = savedSymbol ?? currentList()?.symbols[0];
  if (first) await selectSymbol(first);
  void loadGame();
  void checkAlerts(state.quotes).then(renderAlertBadge);

  // Open and closed markets: hours are known locally; the main indices catch holidays.
  renderMarketDots();
  void refreshExchanges().then(renderMarketDots);
  $("#markets-pill").addEventListener("click", () => toggleMenu($("#markets-menu"), renderMarketsMenu));

  // Refresh every minute while the window is visible.
  let ticks = 0;
  window.setInterval(() => {
    renderMarketDots();
    if (document.hidden) return;
    void refreshAll();
    if (++ticks % 10 === 0) void refreshExchanges().then(renderMarketDots);
  }, 60_000);
}

void start();
