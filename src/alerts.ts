import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { api, getJson, setJson, type Quote } from "./api";
import { h, toast } from "./dom";
import * as fmt from "./format";
import { t } from "./i18n";

export interface Alert {
  symbol: string;
  above: number | null;
  below: number | null;
  /** Notify once a day if the day's change is at least this many percent, up or down. */
  movePct: number | null;
  /** Day (YYYY-MM-DD) the move alert last fired. */
  movedOn: string | null;
}

let alerts: Alert[] = [];

export async function loadAlerts() {
  const raw = await getJson<Alert[]>("alerts", []);
  alerts = Array.isArray(raw) ? raw.filter((a) => a && typeof a.symbol === "string").slice(0, 200) : [];
}

function save() {
  return setJson("alerts", alerts);
}

export function alertFor(symbol: string): Alert | undefined {
  return alerts.find((a) => a.symbol === symbol);
}


async function notify(title: string, body: string) {
  toast(`${title}: ${body}`);
  try {
    let ok = await isPermissionGranted();
    if (!ok) ok = (await requestPermission()) === "granted";
    if (ok) sendNotification({ title, body });
  } catch {
    /* the in-app message is enough */
  }
}

/** Checks the alerts against fresh prices. Price alerts fire once and are then removed. */
export async function checkAlerts(known?: Map<string, Quote>) {
  if (!alerts.length) return;
  let quotes: Quote[];
  try {
    quotes = await api.quotes(alerts.map((a) => a.symbol), false);
  } catch {
    return;
  }
  const today = fmt.isoDate(new Date());
  let changed = false;
  for (const q of quotes) {
    known?.set(q.symbol, { ...(known.get(q.symbol) ?? q), ...q, spark: known.get(q.symbol)?.spark ?? q.spark });
    const a = alertFor(q.symbol);
    if (!a || q.price === null || q.stale) continue;
    const name = q.name || q.symbol;
    if (a.above !== null && q.price >= a.above) {
      await notify(t("{name} above {price}", { name, price: fmt.price(a.above) }), t("The price is now {price} {cur} ({pct} today).", { price: fmt.price(q.price), cur: q.currency, pct: fmt.pct(q.changePct) }));
      a.above = null;
      changed = true;
    }
    if (a.below !== null && q.price <= a.below) {
      await notify(t("{name} below {price}", { name, price: fmt.price(a.below) }), t("The price is now {price} {cur} ({pct} today).", { price: fmt.price(q.price), cur: q.currency, pct: fmt.pct(q.changePct) }));
      a.below = null;
      changed = true;
    }
    if (a.movePct !== null && q.changePct !== null && Math.abs(q.changePct) >= a.movePct && a.movedOn !== today) {
      await notify(q.changePct > 0 ? t("{name} is rising sharply", { name }) : t("{name} is falling sharply", { name }), t("{pct} today, the price is {price} {cur}.", { pct: fmt.pct(q.changePct), price: fmt.price(q.price), cur: q.currency }));
      a.movedOn = today;
      changed = true;
    }
  }
  if (changed) {
    alerts = alerts.filter((a) => a.above !== null || a.below !== null || a.movePct !== null);
    await save();
  }
}

/** The small form under the "Alert" button. */
export function alertForm(q: Quote | undefined, symbol: string, done: () => void): HTMLElement {
  const a = alertFor(symbol);
  const price = q?.price ?? null;
  // Text fields, so both "49 072,50" and "49072.5" work.
  const num = (v: number | null, ph: string, label: string) =>
    h("input", { type: "text", inputmode: "decimal", autocomplete: "off", value: v === null ? "" : String(v).replace(".", ","), placeholder: ph, "aria-label": label }) as HTMLInputElement;
  const above = num(a?.above ?? null, price ? fmt.num(price * 1.05, 2) : "", t("Alert when the price goes above"));
  const below = num(a?.below ?? null, price ? fmt.num(price * 0.95, 2) : "", t("Alert when the price goes below"));
  const move = num(a?.movePct ?? null, "5", t("Alert when the day's change is at least this many percent"));
  const err = h("div", { class: "error" });
  const parse = (el: HTMLInputElement) => {
    const v = el.value.trim();
    if (!v) return null;
    const n = Number(v.replace(/[\s\u00a0\u202f]/g, "").replace(",", "."));
    return isFinite(n) && n > 0 ? n : NaN;
  };
  const saveBtn = h("button", { class: "primary small", type: "button" }, t("Save alert"));
  saveBtn.addEventListener("click", async () => {
    const vals = [parse(above), parse(below), parse(move)];
    if (vals.some((v) => Number.isNaN(v))) {
      err.textContent = t("Enter positive numbers, or leave the field empty.");
      return;
    }
    const [ab, be, mv] = vals as (number | null)[];
    alerts = alerts.filter((x) => x.symbol !== symbol);
    if (ab !== null || be !== null || mv !== null) alerts.push({ symbol, above: ab, below: be, movePct: mv, movedOn: null });
    await save();
    toast(ab === null && be === null && mv === null ? t("The alert for {symbol} was removed.", { symbol }) : t("Alert saved for {symbol}. The app checks every minute while it is open.", { symbol }));
    done();
  });
  const box = h(
    "div",
    { class: "alert-form" },
    h("b", {}, t("Alert for {symbol}", { symbol })),
    price !== null ? h("div", { class: "sub" }, t("Now: {price} {cur}", { price: fmt.price(price), cur: q?.currency ?? "" })) : null,
    h("label", {}, t("When the price goes above"), above),
    h("label", {}, t("When the price goes below"), below),
    h("label", {}, t("When the day's change is at least (%)"), move),
    err,
    h("div", { class: "row-end" }, a ? h("button", { class: "chip small", type: "button", onclick: async () => { alerts = alerts.filter((x) => x.symbol !== symbol); await save(); done(); } }, t("Remove")) : null, saveBtn),
  );
  return box;
}
