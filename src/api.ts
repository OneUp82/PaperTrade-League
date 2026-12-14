import { invoke as raw } from "@tauri-apps/api/core";
import { foreignSite, newsEdition, pack, tr, type InstalledAddon } from "./i18n";
import { money } from "./format";

/** Amounts in Rust messages ("NOK 13896", or "13896 NOK" after a reordering pattern)
 *  are shown the way the app shows money everywhere else. */
function moneyInText(s: string): string {
  return s.replace(/\b(NOK|USD|EUR) (\d+(?:\.\d+)?)\b|\b(\d+(?:\.\d+)?) (NOK|USD|EUR)\b/g, (all, c1, n1, n2, c2) => {
    const cur = c1 ?? c2, n = Number(n1 ?? n2);
    return Number.isFinite(n) ? money(n, cur, 0) : all;
  });
}

/** Texts the Rust side writes in English. With a language pack, they are translated here. */
const TEXT_FIELDS = new Set(["error", "reason", "issues", "note"]);
function localize<T>(v: T): T {
  if (!pack || v === null || typeof v !== "object") return v;
  if (Array.isArray(v)) {
    v.forEach((x, i) => ((v as unknown[])[i] = localize(x)));
    return v;
  }
  for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
    if (TEXT_FIELDS.has(k) && typeof x === "string") (v as Record<string, unknown>)[k] = tr(x);
    else if (TEXT_FIELDS.has(k) && Array.isArray(x)) (v as Record<string, unknown>)[k] = x.map((y) => (typeof y === "string" ? tr(y) : y));
    else if (x && typeof x === "object") localize(x);
  }
  return v;
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return localize(await raw<T>(cmd, args));
  } catch (e) {
    throw typeof e === "string" ? moneyInText(tr(e)) : e;
  }
}

export interface Candle { t: number; o: number; h: number; l: number; c: number; v: number }

export interface Meta {
  symbol: string; name: string; currency: string; exchange: string; instrumentType: string;
  timezone: string; gmtoffset: number; price: number | null; previousClose: number | null;
  rangeStartClose: number | null; marketTime: number | null; dayHigh: number | null; dayLow: number | null;
  volume: number | null; week52High: number | null; week52Low: number | null;
  preStart: number | null; regularStart: number | null; regularEnd: number | null; postEnd: number | null;
}

export interface Quote {
  symbol: string; name: string; exchange: string; currency: string;
  price: number | null; previousClose: number | null; change: number | null; changePct: number | null;
  spark: number[]; marketState: "open" | "pre" | "post" | "closed"; marketTime: number | null;
  fetchedAt: number; stale: boolean; error: string | null;
  /** "EQUITY", "ETF", "CRYPTOCURRENCY", "INDEX", "FUTURE", "CURRENCY", ... */
  quoteType: string; marketCap: number | null;
}

export interface History {
  symbol: string; range: string; interval: string; candles: Candle[]; meta: Meta;
  stale: boolean; fetchedAt: number; error: string | null;
}

export interface CompareDay { date: string; close: number; changePct: number | null }
export interface Comparison {
  symbol: string; currency: string; startDate: string; startClose: number; endDate: string; endClose: number;
  change: number; changePct: number; high: number; low: number; days: CompareDay[]; stale: boolean; error: string | null;
}

export interface Stats {
  marketCap: number | null; pe: number | null; forwardPe: number | null; eps: number | null;
  dividendYield: number | null; beta: number | null; avgVolume: number | null; open: number | null;
  sector: string; industry: string; country: string; employees: number | null; summary: string;
}
export interface CompanyNb { text: string; source: "wikipedia" | "translated" | ""; url: string | null; sector: string; industry: string; country: string }
export interface StatsResult { stats: Stats | null; fetchedAt: number; stale: boolean; error: string | null }

export interface SearchHit { symbol: string; name: string; exchange: string; kind: string }

export interface NewsItem {
  kind: "media" | "company"; title: string; url: string; source: string; label: string; domain: string; published: number;
}
/** Built-in lists made before 0.5 have Norwegian names; shown in the language in use. */
const OLD_LIST_NAMES: Record<string, string> = {"Norge": "Norway", "Europa": "Europe", "Indekser": "Indices", "Krypto": "Crypto", "Halvledere og AI": "Semiconductors & AI", "Olje og gass": "Oil & gas", "Fornybar energi": "Renewable energy", "Sjømat": "Seafood", "Bank og finans": "Banks & finance", "Forsvar": "Defence", "Helse og legemidler": "Health & pharma", "Gaming og underholdning": "Gaming & entertainment", "Bil og elbil": "Cars & EVs", "Råvarer": "Commodities", "Valuta": "Currencies"};

export interface NewsResult { items: NewsItem[]; stale: boolean; error: string | null }

export type ListGroup = "marked" | "sektor" | "ravare" | "mine";
export interface WatchList { id: number; name: string; group: ListGroup; symbols: string[] }

export interface Trade {
  seq: number; ts: number; symbol: string; name: string; side: "buy" | "sell"; qty: number; price: number;
  currency: string; fx: number; fee: number; prev: string; hash: string; sig: string;
}
export interface GameHolding {
  symbol: string; name: string; qty: number; costNok: number; currency: string; price: number | null;
  fx: number | null; valueNok: number | null; dayChangePct: number | null; stale: boolean;
}
export interface OrderView {
  /** Row id (practice) or the order's place in the league log. */
  id: number; ts: number; symbol: string; name: string; side: "buy" | "sell"; qty: number;
  otype: "market" | "limit"; limit: number; validTo: number; currency: string;
  state: "open" | "filled" | "expired" | "cancelled"; doneAt: number; fillQty: number; fillPrice: number; note: string;
  /** League orders made alone: the public clock that timed them ("Sectigo", "DigiCert"). */
  clock: string;
}
export interface GameState {
  playerId: string; nickname: string;
  portfolio: { id: number; name: string; startCash: number; createdAt: number; currency: string };
  /** The league this portfolio belongs to; null for the private practice portfolio. */
  league: string | null;
  cash: number; freeCash: number; reserved: number; holdings: GameHolding[]; realized: number; fees: number; value: number; trades: Trade[];
  orders: OrderView[];
  history: [string, number][]; chainOk: boolean; feeRate: number; feeMin: number;
  /** The practice portfolio's loan; null in leagues. */
  loan: Loan | null;
}
export interface CatalogItem {
  id: string; kind: "language" | "news"; name: string; version: string; description: string; author: string;
  minApp: string; file: string; sha256: string; size: number;
}
export interface Catalog { online: boolean; error: string | null; items: CatalogItem[] }
export interface Loan {
  owed: number; principal: number; interest: number; interestPaid: number; rate: number; due: number;
  canBorrow: number; share: number; callShare: number; safeShare: number; termDays: number;
  status: "ok" | "warning" | "call" | "overdue"; forcedRepaid: number;
}
export interface GameQuote {
  symbol: string; name: string; price: number; currency: string; fx: number; base: string; marketState: string;
  marketOpen: boolean; delayMin: number | null;
  tradable: boolean; reason: string | null; owned: number; cash: number; wholeShares: boolean;
}

export interface LeagueInfo { id: string; name: string; start: number; end: number; ended: boolean; members: number; online: number; mine: boolean; cash: number; currency: string }
export interface Leagues { leagues: LeagueInfo[]; online: number; network: boolean }
export interface BoardRow {
  player: string; nickname: string; me: boolean; online: boolean; lastSeen: number; joined: number;
  value: number; returnPct: number; trades: number; holdings: number; best: [string, number] | null;
  issues: string[]; unchecked: number; openOrders: number;
  /** Orders made alone, and how many of those reached this app more than 15 min late. */
  soloOrders: number; sharedLate: number;
}
export interface Board { league: LeagueInfo; rows: BoardRow[]; neighbors: number; network: boolean }
export interface FeedItem {
  ts: number; seen: number; nickname: string; me: boolean;
  kind: "order" | "fill" | "cancel" | "nocash"; side: "buy" | "sell"; qty: number; symbol: string; name: string;
  otype: string; limit: number; price: number; currency: string; amountNok: number;
  /** Made with nobody else online, timed by a public clock. */
  solo: boolean; clock: string;
}
export interface InvitePreview { name: string; start: number; end: number; cash: number; currency: string }

export interface Movers { gainers: Quote[]; losers: Quote[]; fetchedAt: number; stale: boolean; error: string | null }
export type MoversMarket = "oslo" | "usa" | "usa_all" | "europe" | "asia" | "crypto";

export type RangeKey = "1d" | "5d" | "1mo" | "6mo" | "ytd" | "1y" | "5y" | "max";

export const api = {
  quotes: (symbols: string[], spark = true) => invoke<Quote[]>("quotes", { symbols, spark }),
  movers: (market: MoversMarket) => invoke<Movers>("movers", { market }),
  history: (symbol: string, range: RangeKey) => invoke<History>("history", { symbol, range }),
  historyCustom: (symbol: string, from: string, to: string) => invoke<History>("history_custom", { symbol, from, to }),
  compare: (symbol: string, from: string, to: string) => invoke<Comparison>("compare", { symbol, from, to }),
  stats: (symbol: string) => invoke<StatsResult>("stats", { symbol }),
  companyNb: (symbol: string, name: string) => invoke<CompanyNb>("company_nb", { symbol, name }),
  fxRates: (currencies: string[]) => invoke<Record<string, number>>("fx_rates", { currencies }),
  search: (query: string) => invoke<SearchHit[]>("search", { query }),
  news: async (symbol: string, name: string, from: string, to: string, kinds: string[]) => {
    const r = await invoke<NewsResult>("news", { symbol, name, from, to, kinds, edition: newsEdition() });
    // News from a news add-on that is turned off is not shown.
    r.items = r.items.filter((n) => n.kind !== "media" || !foreignSite(n.domain));
    return r;
  },
  lists: async () => (await invoke<WatchList[]>("lists_get")).map((l) => ({ ...l, name: OLD_LIST_NAMES[l.name] ?? l.name })),
  listCreate: (name: string) => invoke<number>("list_create", { name }),
  listRename: (id: number, name: string) => invoke<void>("list_rename", { id, name }),
  listDelete: (id: number) => invoke<void>("list_delete", { id }),
  listAdd: (id: number, symbol: string) => invoke<void>("list_add", { id, symbol }),
  listRemove: (id: number, symbol: string) => invoke<void>("list_remove", { id, symbol }),
  listReorder: (id: number, symbols: string[]) => invoke<void>("list_reorder", { id, symbols }),
  listsReorder: (ids: number[]) => invoke<void>("lists_reorder", { ids }),
  gameState: (league: string | null = null) => invoke<GameState>("game_state", { league }),
  gameQuote: (symbol: string, league: string | null = null) => invoke<GameQuote>("game_quote", { symbol, league }),
  gameOrder: (symbol: string, side: "buy" | "sell", qty: number, otype: "market" | "limit", limit: number | null, days: number, league: string | null = null) =>
    invoke<GameState>("game_order", { symbol, side, qty, otype, limit, days, league }),
  gameCancel: (id: number, league: string | null = null) => invoke<GameState>("game_cancel", { id, league }),
  leagueFeed: (id: string) => invoke<FeedItem[]>("league_feed", { id }),
  leagueList: () => invoke<Leagues>("league_list"),
  leagueCreate: (name: string, days: number, currency: string, cash: number) => invoke<string>("league_create", { name, days, currency, cash }),
  leaguePeek: (code: string) => invoke<InvitePreview>("league_peek", { code }),
  leagueJoin: (code: string) => invoke<string>("league_join", { code }),
  leagueInvite: (id: string) => invoke<string>("league_invite", { id }),
  leagueLeave: (id: string) => invoke<void>("league_leave", { id }),
  leagueBoard: (id: string) => invoke<Board>("league_board", { id }),
  gameRename: (nickname: string) => invoke<void>("game_rename", { nickname }),
  gameRestart: (currency: string, cash: number) => invoke<void>("game_restart", { currency, cash }),
  addonsList: () => invoke<InstalledAddon[]>("addons_list"),
  addonsCatalog: () => invoke<Catalog>("addons_catalog"),
  addonInstall: (id: string) => invoke<InstalledAddon[]>("addon_install", { id }),
  addonRemove: (id: string) => invoke<InstalledAddon[]>("addon_remove", { id }),
  addonEnable: (id: string, on: boolean) => invoke<InstalledAddon[]>("addon_enable", { id, on }),
  gameBorrow: (amount: number) => invoke<GameState>("game_borrow", { amount }),
  gameRepay: (amount: number | null) => invoke<GameState>("game_repay", { amount }),
  settingGet: (key: string) => invoke<string | null>("setting_get", { key }),
  settingSet: (key: string, value: string) => invoke<void>("setting_set", { key, value }),
};

export async function getJson<T>(key: string, fallback: T): Promise<T> {
  try {
    const raw = await api.settingGet(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

export function setJson(key: string, value: unknown): Promise<void> {
  return api.settingSet(key, JSON.stringify(value));
}
