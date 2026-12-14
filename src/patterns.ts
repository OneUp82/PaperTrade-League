import type { Candle } from "./api";
import { t } from "./i18n";

export type PatternId = "hammer" | "shootingStar" | "bullEngulfing" | "bearEngulfing" | "morningStar" | "eveningStar" | "doji";

export interface PatternInfo {
  name: string;
  /** What the pattern usually signals. */
  kind: "bull" | "bear" | "neutral";
  short: string;
}

export const PATTERNS: Record<PatternId, PatternInfo> = {
  hammer: { name: "Hammer", kind: "bull", short: t("Sellers pushed the price down, but buyers took it back. Can signal that a fall is turning.") },
  shootingStar: { name: "Shooting star", kind: "bear", short: t("Buyers pushed the price up, but sellers took it back down. Can signal that a rise is turning.") },
  bullEngulfing: { name: "Bullish engulfing", kind: "bull", short: t("A green body that swallows the whole previous red one. Buyers have taken over.") },
  bearEngulfing: { name: "Bearish engulfing", kind: "bear", short: t("A red body that swallows the whole previous green one. Sellers have taken over.") },
  morningStar: { name: "Morning star", kind: "bull", short: t("Three candles: a big fall, a small hesitant candle, then a strong rise. A classic bottom signal.") },
  eveningStar: { name: "Evening star", kind: "bear", short: t("Three candles: a big rise, a small hesitant candle, then a sharp fall. A classic top signal.") },
  doji: { name: "Doji", kind: "neutral", short: t("Open and close almost the same. The market is unsure, often after a strong trend.") },
};

export interface Found {
  id: PatternId;
  /** Index of the bar the pattern ends on. */
  i: number;
  t: number;
  /** Change from that bar's close to the close `after` bars later, or null if too recent. */
  after: number | null;
  /** Did the price move the way the pattern suggests? null for doji and recent ones. */
  worked: boolean | null;
}

/** How many bars after a pattern we look to judge it. */
export const LOOK_AHEAD = 5;

const body = (c: Candle) => Math.abs(c.c - c.o);
const range = (c: Candle) => c.h - c.l;
const upper = (c: Candle) => c.h - Math.max(c.o, c.c);
const lower = (c: Candle) => Math.min(c.o, c.c) - c.l;
const green = (c: Candle) => c.c > c.o;
const red = (c: Candle) => c.c < c.o;

/** Percent move over the `n` bars before index i (exclusive). */
function trend(cs: Candle[], i: number, n = 5): number {
  if (i - n < 0) return 0;
  return (cs[i - 1].c / cs[i - n].c - 1) * 100;
}

/**
 * Finds classic candlestick patterns. A pattern only counts when the trend before it fits,
 * because a hammer means little in the middle of a rise.
 */
export function findPatterns(cs: Candle[]): Found[] {
  const out: Found[] = [];
  // Average bar size, so "small" and "big" mean the same for cheap and expensive stocks.
  const avg = cs.length ? cs.reduce((a, c) => a + range(c), 0) / cs.length : 0;
  if (!avg) return out;
  const minTrend = 1.5;
  for (let i = 1; i < cs.length; i++) {
    const c = cs[i], p = cs[i - 1];
    const r = range(c);
    if (r <= 0 || r < avg * 0.3) continue;
    const down = trend(cs, i) < -minTrend;
    const up = trend(cs, i) > minTrend;
    const b = body(c);
    let id: PatternId | null = null;

    if (i >= 2) {
      const a = cs[i - 2];
      if (down && red(a) && body(a) > avg * 0.6 && body(p) < body(a) * 0.35 && green(c) && c.c > (a.o + a.c) / 2) id = "morningStar";
      else if (up && green(a) && body(a) > avg * 0.6 && body(p) < body(a) * 0.35 && red(c) && c.c < (a.o + a.c) / 2) id = "eveningStar";
    }
    if (!id && down && red(p) && green(c) && c.o <= p.c && c.c >= p.o && b > body(p)) id = "bullEngulfing";
    if (!id && up && green(p) && red(c) && c.o >= p.c && c.c <= p.o && b > body(p)) id = "bearEngulfing";
    if (!id && down && lower(c) >= 2 * Math.max(b, r * 0.05) && upper(c) <= r * 0.15) id = "hammer";
    if (!id && up && upper(c) >= 2 * Math.max(b, r * 0.05) && lower(c) <= r * 0.15) id = "shootingStar";
    if (!id && b <= r * 0.08 && Math.abs(trend(cs, i)) > minTrend * 2) id = "doji";
    if (!id) continue;

    const j = i + LOOK_AHEAD;
    const after = j < cs.length ? (cs[j].c / c.c - 1) * 100 : null;
    const kind = PATTERNS[id].kind;
    const worked = after === null || kind === "neutral" ? null : kind === "bull" ? after > 0 : after < 0;
    out.push({ id, i, t: c.t, after, worked });
  }
  return out;
}
