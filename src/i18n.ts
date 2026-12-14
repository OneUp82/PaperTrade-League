// Languages. The app is written in English; a language pack maps each English text to its
// translation. Packs are add-ons from the store: plain data, never code, and signed by the
// publisher. The Rust side checks them; here they are only read.
//
// t("Sold {n} shares", { n: 5 }) -> "Sold 5 shares", or "Solgt 5 aksjer" with the Norwegian pack.
// Texts that come from the Rust side (errors and notes) go through tr(), which also knows
// patterns such as "You only have {0} available to sell."

export interface LearnPack {
  [key: string]: unknown;
}

export interface Pack {
  id: string;
  /** The language's own name, e.g. "Norsk". */
  name: string;
  /** For numbers and dates, e.g. "nb-NO". */
  locale: string;
  strings: Record<string, string>;
  /** Texts with {0}, {1} … in them, as the Rust side writes them. */
  patterns?: Record<string, string>;
  /** Fetch a text about each company in this language (Wikipedia, else machine translated). */
  companyText?: boolean;
  /** The Learn pages, in the same shape as the English ones in learn.ts. */
  learn?: LearnPack;
}

/** An installed add-on, as the Rust side gives it. */
export interface InstalledAddon {
  id: string; kind: "language" | "news"; name: string; version: string; description: string; author: string;
  minApp: string; enabled: boolean; installedAt: number;
  content: Record<string, unknown>;
}

/** What is kept between starts, so the language is ready before anything is drawn. It is a
 *  copy of what the Rust side checked, and is compared with it again on every start. */
interface Cache {
  stamp: string;
  packs: Record<string, Pack>;
  /** The news add-on that is on: its Google News edition and its sites. */
  news: { id: string; edition: string; sites: string[] } | null;
  /** Sites of news add-ons that are installed but turned off: their news is hidden. */
  hidden: string[];
}

const KEY = "ptl.lang";
const CACHE = "ptl.addons";

function readCache(): Cache {
  try {
    const c = JSON.parse(localStorage.getItem(CACHE) ?? "null") as Cache | null;
    if (c && typeof c === "object" && c.packs) return c;
  } catch {
    /* damaged or private mode: start without add-ons */
  }
  return { stamp: "", packs: {}, news: null, hidden: [] };
}

const cache = readCache();
const PACKS: Record<string, Pack> = cache.packs;

function saved(): string {
  try {
    return localStorage.getItem(KEY) ?? "en";
  } catch {
    return "en";
  }
}

export const lang: string = PACKS[saved()] ? saved() : "en";
/** The language the user chose, even when its pack is not installed. */
export function wantedLanguage(): string {
  return saved();
}
export const pack: Pack | null = PACKS[lang] ?? null;
/** English uses British order (day before month) and a 24-hour clock. */
export const locale: string = pack?.locale ?? "en-GB";

/** Languages the user can pick. English is always there. */
export function languages(): { id: string; name: string }[] {
  return [{ id: "en", name: "English" }, ...Object.values(cache.packs).map((p) => ({ id: p.id, name: p.name }))];
}

/** The Google News edition of the news add-on that is on, e.g. "no|NO|NO:no". */
export function newsEdition(): string | null {
  return cache.news?.edition ?? null;
}

/** True for a site whose news add-on is installed but turned off. */
export function foreignSite(domain: string): boolean {
  return cache.hidden.includes(domain);
}

function stampOf(list: InstalledAddon[]): string {
  return list.map((a) => `${a.id}@${a.version}:${a.enabled ? 1 : 0}`).sort().join(",");
}

/** Brings the copy up to date with the installed add-ons. True when the language in use
 *  changed, so the window has to be drawn again. News changes apply at once. */
export function syncAddons(list: InstalledAddon[]): boolean {
  const stamp = stampOf(list);
  if (stamp === cache.stamp) return false;
  const next: Cache = { stamp, packs: {}, news: null, hidden: [] };
  for (const a of list) {
    const c = a.content;
    if (a.kind === "language") {
      const code = String(c.code);
      next.packs[code] = {
        id: code, name: a.name, locale: String(c.locale),
        strings: (c.strings as Record<string, string>) ?? {},
        patterns: (c.patterns as Record<string, string>) ?? {},
        companyText: c.companyText === true,
        learn: (c.learn as LearnPack) ?? undefined,
      };
    } else if (a.kind === "news") {
      const sites = (c.sites as string[]) ?? [];
      if (a.enabled && !next.news) next.news = { id: a.id, edition: `${String(c.hl)}|${String(c.gl)}|${String(c.ceid)}`, sites };
      else next.hidden.push(...sites);
    }
  }
  if (next.news) next.hidden = next.hidden.filter((d) => !next.news!.sites.includes(d));
  try {
    localStorage.setItem(CACHE, JSON.stringify(next));
  } catch {
    /* private mode: the add-ons apply from the next start */
  }
  // Only a change to what is shown now needs a new drawing.
  const was = JSON.stringify(cache.packs[lang] ?? null);
  const now = JSON.stringify(next.packs[lang] ?? null);
  Object.assign(cache, next);
  return was !== now;
}

/** Changes the language. The window reloads, so every text is drawn again. */
export function setLanguage(id: string): void {
  try {
    localStorage.setItem(KEY, id);
  } catch {
    /* private mode: stays as it is */
  }
  location.reload();
}

function fill(s: string, vars?: Record<string, string | number>): string {
  if (!vars) return s;
  return s.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m));
}

export function t(en: string, vars?: Record<string, string | number>): string {
  return fill(pack?.strings[en] ?? en, vars);
}

let compiled: [RegExp, string][] | null = null;
function patterns(): [RegExp, string][] {
  if (!compiled) {
    compiled = Object.entries(pack?.patterns ?? {}).map(([en, local]) => {
      // Braces are not escaped, so {0} is still there to turn into a group.
      const rx = "^" + en.replace(/[.*+?^$()|[\]\\]/g, "\\$&").replace(/\{(\d+)\}/g, "(.+?)") + "$";
      return [new RegExp(rx, "s"), local];
    });
  }
  return compiled;
}

/** Translates a text from the Rust side: an exact text, a pattern, or "first part. second part". */
export function tr(msg: string): string {
  if (!pack || !msg) return msg;
  const exact = pack.strings[msg];
  if (exact) return exact;
  for (const [rx, local] of patterns()) {
    const m = rx.exec(msg);
    if (m) return local.replace(/\{(\d+)\}/g, (_, i: string) => tr(m[Number(i) + 1] ?? ""));
  }
  return msg;
}

/** Translates the fixed texts in index.html: text, titles, placeholders and labels. */
export function localizePage(root: ParentNode = document): void {
  document.documentElement.lang = pack ? pack.locale.slice(0, 2) : "en";
  if (!pack) return;
  const walker = document.createTreeWalker(root as Node, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const raw = n.nodeValue ?? "";
    const key = raw.trim();
    if (key && pack.strings[key]) n.nodeValue = raw.replace(key, pack.strings[key]);
  }
  for (const el of Array.from((root as Element | Document).querySelectorAll("[title],[placeholder],[aria-label]"))) {
    for (const a of ["title", "placeholder", "aria-label"]) {
      const v = el.getAttribute(a);
      if (v && pack.strings[v]) el.setAttribute(a, pack.strings[v]);
    }
  }
  if (pack.strings[document.title]) document.title = pack.strings[document.title];
}
