// Which stock exchanges are open right now. Opening hours are known here; holidays are
// caught by checking whether the exchange's main index has traded since today's opening.

import { api, type Quote } from "./api";
import { locale, t } from "./i18n";

export interface Exchange {
  id: string;
  name: string;
  /** Short place names, for the tooltip. */
  places: string;
  tz: string;
  /** Trading sessions in local time, "HH:MM" pairs. Two sessions means a lunch break. */
  sessions: [string, string][];
  /** Main index, used to notice holidays. */
  rep?: string;
  /** Always open (crypto). */
  always?: boolean;
  /** Open Sunday evening to Friday evening, New York time (currency and commodities). */
  weekdays24?: boolean;
}

export const EXCHANGES: Exchange[] = [
  { id: "oslo", name: t("Oslo Børs"), places: "Oslo", tz: "Europe/Oslo", sessions: [["09:00", "16:20"]], rep: "OSEBX.OL" },
  { id: "nordic", name: t("Nordics"), places: t("Stockholm, Copenhagen, Helsinki"), tz: "Europe/Stockholm", sessions: [["09:00", "17:30"]], rep: "^OMX" },
  { id: "london", name: t("London"), places: t("London"), tz: "Europe/London", sessions: [["08:00", "16:30"]], rep: "^FTSE" },
  { id: "europe", name: t("Europe"), places: t("Frankfurt, Paris, Amsterdam, Milan, Madrid, Zurich, Warsaw"), tz: "Europe/Berlin", sessions: [["09:00", "17:30"]], rep: "^GDAXI" },
  { id: "us", name: t("USA"), places: t("New York (NYSE and Nasdaq)"), tz: "America/New_York", sessions: [["09:30", "16:00"]], rep: "^GSPC" },
  { id: "tokyo", name: "Tokyo", places: "Tokyo", tz: "Asia/Tokyo", sessions: [["09:00", "11:30"], ["12:30", "15:30"]], rep: "^N225" },
  { id: "hongkong", name: t("Hong Kong"), places: t("Hong Kong"), tz: "Asia/Hong_Kong", sessions: [["09:30", "12:00"], ["13:00", "16:00"]], rep: "^HSI" },
  { id: "china", name: t("China"), places: "Shanghai, Shenzhen", tz: "Asia/Shanghai", sessions: [["09:30", "11:30"], ["13:00", "15:00"]], rep: "000001.SS" },
  { id: "korea", name: t("South Korea"), places: "Seoul", tz: "Asia/Seoul", sessions: [["09:00", "15:30"]], rep: "^KS11" },
  { id: "taiwan", name: "Taiwan", places: "Taipei", tz: "Asia/Taipei", sessions: [["09:00", "13:30"]], rep: "^TWII" },
  { id: "fx", name: t("Currencies & commodities"), places: t("Traded almost around the clock on weekdays"), tz: "America/New_York", sessions: [], weekdays24: true },
  { id: "crypto", name: t("Crypto"), places: t("Traded around the clock, every day"), tz: "UTC", sessions: [], always: true },
];

const BY_ID = new Map(EXCHANGES.map((e) => [e.id, e]));

const SUFFIX: Record<string, string> = {
  OL: "oslo",
  ST: "nordic", CO: "nordic", HE: "nordic",
  L: "london",
  DE: "europe", F: "europe", PA: "europe", AS: "europe", BR: "europe", MI: "europe", MC: "europe", SW: "europe", WA: "europe", VI: "europe", LS: "europe", IR: "europe",
  T: "tokyo",
  HK: "hongkong",
  SS: "china", SZ: "china",
  KS: "korea", KQ: "korea",
  TW: "taiwan", TWO: "taiwan",
  NYB: "fx",
};

const INDEX: Record<string, string> = {
  "^GSPC": "us", "^IXIC": "us", "^DJI": "us", "^RUT": "us", "^VIX": "us", "^NDX": "us",
  "^OMX": "nordic", "^OMXC25": "nordic", "^OMXH25": "nordic",
  "^FTSE": "london",
  "^GDAXI": "europe", "^FCHI": "europe", "^STOXX50E": "europe", "^AEX": "europe", "^SSMI": "europe", "^IBEX": "europe",
  "^N225": "tokyo", "^HSI": "hongkong", "^KS11": "korea", "^TWII": "taiwan",
};

/** The exchange a Yahoo symbol trades on. */
export function exchangeOf(symbol: string): Exchange {
  const s = symbol.toUpperCase();
  let id = INDEX[s];
  if (!id) {
    if (/-(USD|EUR|NOK)$/.test(s)) id = "crypto";
    else if (s.endsWith("=X") || s.endsWith("=F")) id = "fx";
    else {
      const dot = s.lastIndexOf(".");
      id = dot > 0 ? SUFFIX[s.slice(dot + 1)] ?? "us" : "us";
    }
  }
  return BY_ID.get(id)!;
}

// ------------------------------------------------------------------ time zones

interface Local { y: number; mo: number; d: number; wd: number; min: number }

const fmtCache = new Map<string, Intl.DateTimeFormat>();
function parts(tz: string, t: number): Local {
  let f = fmtCache.get(tz);
  if (!f) {
    f = new Intl.DateTimeFormat("en-US", { timeZone: tz, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", weekday: "short" });
    fmtCache.set(tz, f);
  }
  const p: Record<string, string> = {};
  for (const x of f.formatToParts(new Date(t))) p[x.type] = x.value;
  const wd = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].indexOf(p.weekday);
  return { y: +p.year, mo: +p.month, d: +p.day, wd, min: (+p.hour % 24) * 60 + +p.minute };
}

const hm = (s: string) => +s.slice(0, 2) * 60 + +s.slice(3);

/** The instant (ms) of a local wall-clock time on the local date of `t`. */
function instantAt(tz: string, t: number, minute: number): number {
  const l = parts(tz, t);
  let guess = Date.UTC(l.y, l.mo - 1, l.d, 0, minute);
  for (let i = 0; i < 2; i++) {
    const g = parts(tz, guess);
    const diff = (Date.UTC(g.y, g.mo - 1, g.d, 0, g.min) - Date.UTC(l.y, l.mo - 1, l.d, 0, minute)) / 60000;
    guess -= diff * 60000;
  }
  return guess;
}

// ------------------------------------------------------------------ status

export interface Status {
  open: boolean;
  /** One short line: "Open until 16:20" or "Opens Mon 09:00". */
  text: string;
  /** Closed for a holiday although it would normally be open. */
  holiday?: boolean;
  /** When an open exchange closes (ms), and when a closed one opens next. */
  closesAt?: number;
  opensAt?: number;
}

const reps = new Map<string, Quote>();

const clock = (t: number) => new Date(t).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].map((d) => t(d));

function nextOpen(ex: Exchange, now: number): number | null {
  for (let day = 0; day < 8; day++) {
    const t = now + day * 86400000;
    const l = parts(ex.tz, t);
    if (l.wd === 0 || l.wd === 6) continue;
    for (const [a] of ex.sessions) {
      const at = instantAt(ex.tz, t, hm(a));
      if (at > now) return at;
    }
  }
  return null;
}

function whenText(at: number, now: number): string {
  const same = new Date(at).toDateString() === new Date(now).toDateString();
  const tomorrow = new Date(now + 86400000).toDateString() === new Date(at).toDateString();
  const day = same ? "" : tomorrow ? `${t("tomorrow")} ` : `${DAYS[new Date(at).getDay()]} `;
  return `${day}${clock(at)}`;
}

/** Times are shown in this computer's time zone, so a Norwegian user sees Norwegian time. */
export function status(ex: Exchange, now = Date.now()): Status {
  if (ex.always) return { open: true, text: t("Open around the clock") };
  if (ex.weekdays24) {
    const l = parts(ex.tz, now);
    const closedWeekend = l.wd === 6 || (l.wd === 5 && l.min >= 17 * 60) || (l.wd === 0 && l.min < 18 * 60);
    if (!closedWeekend) return { open: true, text: t("Open until Friday evening") };
    const sunday = now + ((7 - l.wd) % 7) * 86400000;
    return { open: false, text: t("Opens {when}", { when: whenText(instantAt(ex.tz, sunday, 18 * 60), now) }) };
  }
  const l = parts(ex.tz, now);
  const weekday = l.wd >= 1 && l.wd <= 5;
  if (weekday) {
    const first = hm(ex.sessions[0][0]);
    const last = hm(ex.sessions[ex.sessions.length - 1][1]);
    // Holiday: 30 minutes after opening, the main index should have a price from today.
    const q = ex.rep ? reps.get(ex.rep) : undefined;
    const opened = instantAt(ex.tz, now, first);
    if (l.min >= first && l.min < last && q && !q.stale && q.marketTime && now - opened > 30 * 60000 && q.marketTime * 1000 < opened) {
      const n = nextOpen(ex, instantAt(ex.tz, now, last));
      return { open: false, holiday: true, text: n ? t("Closed today (holiday), opens {when}", { when: whenText(n, now) }) : t("Closed today (holiday)"), opensAt: n ?? undefined };
    }
    for (const [a, b] of ex.sessions) {
      if (l.min >= hm(a) && l.min < hm(b)) {
        const closesAt = instantAt(ex.tz, now, hm(b));
        return { open: true, text: t("Open until {time}", { time: clock(closesAt) }), closesAt };
      }
    }
    if (ex.sessions.length > 1 && l.min >= hm(ex.sessions[0][1]) && l.min < hm(ex.sessions[1][0])) {
      const opensAt = instantAt(ex.tz, now, hm(ex.sessions[1][0]));
      return { open: false, text: t("Lunch break, opens again {time}", { time: clock(opensAt) }), opensAt };
    }
  }
  const n = nextOpen(ex, now);
  return { open: false, text: n ? t("Closed, opens {when}", { when: whenText(n, now) }) : t("Closed"), opensAt: n ?? undefined };
}

/** «i morgen 09:00», «man. 09:00» or «15:30». */
export function whenLabel(at: number, now = Date.now()): string {
  return whenText(at, now);
}

export function symbolOpen(symbol: string): boolean {
  return status(exchangeOf(symbol)).open;
}

/** Fetch the main indices once, so holidays can be noticed. Cheap: one batch request. */
export async function refreshExchanges(): Promise<void> {
  const symbols = EXCHANGES.map((e) => e.rep).filter((s): s is string => !!s);
  try {
    for (const q of await api.quotes(symbols, false)) reps.set(q.symbol, q);
  } catch {
    /* offline: opening hours alone still work */
  }
}
