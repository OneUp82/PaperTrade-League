import { locale, t } from "./i18n";

const nf = (min: number, max: number) => new Intl.NumberFormat(locale, { minimumFractionDigits: min, maximumFractionDigits: max });
const f0 = nf(0, 0), f2 = nf(2, 2), f4 = nf(2, 4);

export function price(v: number | null | undefined): string {
  if (v === null || v === undefined || !isFinite(v)) return "–";
  const a = Math.abs(v);
  return a >= 10000 ? f0.format(v) : a < 1 ? f4.format(v) : f2.format(v);
}

export function signed(v: number | null | undefined, digits?: number): string {
  if (v === null || v === undefined || !isFinite(v)) return "–";
  const body = digits === undefined ? price(Math.abs(v)) : nf(digits, digits).format(Math.abs(v));
  return (v > 0 ? "+" : v < 0 ? "−" : "") + body;
}

/** "12,5 %" in Norwegian, "12.5%" in English. */
const PCT = t("{v}%", { v: "" }).replace("{v}", "");

export function pct(v: number | null | undefined): string {
  if (v === null || v === undefined || !isFinite(v)) return "–";
  return (v > 0 ? "+" : v < 0 ? "−" : "") + f2.format(Math.abs(v)) + PCT;
}

export function plainPct(v: number | null | undefined, digits = 2): string {
  if (v === null || v === undefined || !isFinite(v)) return "–";
  return nf(digits, digits).format(v) + PCT;
}

export function num(v: number | null | undefined, digits = 2): string {
  if (v === null || v === undefined || !isFinite(v)) return "–";
  return nf(digits, digits).format(v);
}

export function big(v: number | null | undefined): string {
  if (v === null || v === undefined || !isFinite(v)) return "–";
  const a = Math.abs(v);
  if (a >= 1e12) return t("{v} tn", { v: f2.format(v / 1e12) });
  if (a >= 1e9) return t("{v} bn", { v: f2.format(v / 1e9) });
  if (a >= 1e6) return t("{v} m", { v: f2.format(v / 1e6) });
  return f0.format(v);
}

export function dirClass(v: number | null | undefined): string {
  return v === null || v === undefined || v === 0 ? "flat" : v > 0 ? "up" : "down";
}

const dtf = new Intl.DateTimeFormat(locale, { day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit" });
const df = new Intl.DateTimeFormat(locale, { weekday: "short", day: "2-digit", month: "2-digit", year: "numeric" });
const tf = new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" });

export const dateTime = (unix: number) => dtf.format(new Date(unix * 1000));
export const time = (unix: number) => tf.format(new Date(unix * 1000));

/** "2023-05-05" -> "Fri, 05/05/2023" or "fre. 05.05.2023" */
export function isoDay(iso: string): string {
  const [y, m, d] = iso.split("-").map(Number);
  return df.format(new Date(Date.UTC(y, m - 1, d, 12)));
}

export function isoDate(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export function ago(unix: number): string {
  if (!unix) return t("never");
  const s = Math.max(0, Date.now() / 1000 - unix);
  if (s < 90) return t("just now");
  if (s < 3600) return t("{n} min ago", { n: Math.round(s / 60) });
  if (s < 86400) return t("{n} h ago", { n: Math.round(s / 3600) });
  return dateTime(unix);
}

/** An amount of play money: "$10,000", "€500", "NOK 1,000" ("10 000 $" … in Norwegian). */
export function money(v: number | null | undefined, currency: string, digits = 0, sign = false): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "–";
  return new Intl.NumberFormat(locale, {
    style: "currency",
    currency,
    // "kr" alone is unclear in English, so kroner are written NOK there.
    currencyDisplay: currency === "NOK" ? "symbol" : "narrowSymbol",
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
    signDisplay: sign ? "exceptZero" : "auto",
  }).format(v);
}
