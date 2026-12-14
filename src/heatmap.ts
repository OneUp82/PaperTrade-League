import { api, setJson, type Quote, type WatchList } from "./api";
import { $, clear, h } from "./dom";
import * as fmt from "./format";
import { t } from "./i18n";

interface Tile {
  q: Quote;
  weight: number;
}

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Squarified treemap: lays tiles out so they stay close to square. Weights must be sorted, largest first. */
export function treemap(weights: number[], box: Rect): Rect[] {
  const out: Rect[] = new Array(weights.length);
  const total = weights.reduce((a, b) => a + b, 0);
  if (!total) return out;
  const scale = (box.w * box.h) / total;
  const areas = weights.map((w) => w * scale);
  let { x, y, w, h: hh } = box;
  let i = 0;
  const worst = (row: number[], side: number) => {
    const s = row.reduce((a, b) => a + b, 0);
    const max = Math.max(...row), min = Math.min(...row);
    return Math.max((side * side * max) / (s * s), (s * s) / (side * side * min));
  };
  while (i < areas.length) {
    const side = Math.min(w, hh);
    const row = [areas[i]];
    let j = i + 1;
    while (j < areas.length && worst([...row, areas[j]], side) <= worst(row, side)) row.push(areas[j++]);
    const sum = row.reduce((a, b) => a + b, 0);
    if (w >= hh) {
      const cw = sum / hh;
      let cy = y;
      row.forEach((a, k) => {
        out[i + k] = { x, y: cy, w: cw, h: a / cw };
        cy += a / cw;
      });
      x += cw;
      w -= cw;
    } else {
      const ch = sum / w;
      let cx = x;
      row.forEach((a, k) => {
        out[i + k] = { x: cx, y, w: a / ch, h: ch };
        cx += a / ch;
      });
      y += ch;
      hh -= ch;
    }
    i = j;
  }
  return out;
}

/** Green for up, red for down, stronger the bigger the move (full color at ±3 %). */
export function heatColor(pct: number | null): string {
  if (pct === null) return "#1c2230";
  const t = Math.min(1, Math.abs(pct) / 3);
  const [r, g, b] = pct >= 0 ? [33, 158, 101] : [214, 69, 69];
  const base = [28, 34, 48];
  const mix = (a: number, c: number) => Math.round(a + (c - a) * (0.25 + 0.75 * t));
  return `rgb(${mix(base[0], r)}, ${mix(base[1], g)}, ${mix(base[2], b)})`;
}

let listId: number | null = null;
let quotes: Quote[] = [];
/** Kroner per currency unit, so market values in yen and won are comparable to dollars. */
let fx: Record<string, number> = {};
let loading = false;
let lastError = "";
let openSymbol: (s: string) => void = () => {};
let getLists: () => WatchList[] = () => [];
let resizeObs: ResizeObserver | null = null;

export function initHeatmap(lists: () => WatchList[], open: (s: string) => void, initial: number | null) {
  getLists = lists;
  openSymbol = open;
  listId = initial;
}


export async function loadHeatmap() {
  const lists = getLists();
  const list = lists.find((l) => l.id === listId) ?? lists[0];
  if (!list) return;
  listId = list.id;
  loading = true;
  renderHeatmap();
  try {
    quotes = await api.quotes(list.symbols, false);
    const curs = [...new Set(quotes.map((q) => q.currency).filter((c) => c && !(c in fx)))];
    if (curs.length) Object.assign(fx, await api.fxRates(curs).catch(() => ({})));
    lastError = "";
  } catch (e) {
    lastError = String(e);
  }
  loading = false;
  renderHeatmap();
}

function drawTiles(host: HTMLElement) {
  clear(host);
  const box = { x: 0, y: 0, w: host.clientWidth, h: host.clientHeight };
  if (!box.w || !box.h) return;
  const withCap = quotes.filter((q) => q.price !== null);
  const anyCap = withCap.some((q) => q.marketCap);
  const tiles: Tile[] = withCap
    .map((q) => ({ q, weight: anyCap ? Math.max((q.marketCap ?? 0) * (fx[q.currency] ?? 0), 1) : 1 }))
    // Very small companies would be unreadable slivers; give everyone a minimum size.
    .sort((a, b) => b.weight - a.weight);
  if (anyCap && tiles.length) {
    const floor = tiles[0].weight * 0.012;
    for (const t of tiles) t.weight = Math.max(t.weight, floor);
  }
  const rects = treemap(tiles.map((t) => t.weight), box);
  tiles.forEach((t, i) => {
    const r = rects[i];
    if (!r) return;
    const small = r.w < 64 || r.h < 40;
    const el = h(
      "button",
      { class: `tile${small ? " small" : ""}`, type: "button", title: `${t.q.name || t.q.symbol}\n${fmt.price(t.q.price)} ${t.q.currency} · ${fmt.pct(t.q.changePct)}${t.q.marketCap ? `\nMarkedsverdi ${fmt.big(t.q.marketCap)} ${t.q.currency}` : ""}` },
      h("b", {}, t.q.symbol.replace(/\.(OL|ST|CO|HE|DE|PA|AS|L|SW|MI|MC|T|KS|HK|TW|WA)$/, "")),
      small ? null : h("span", {}, fmt.pct(t.q.changePct)),
    );
    el.style.left = `${r.x}px`;
    el.style.top = `${r.y}px`;
    el.style.width = `${r.w}px`;
    el.style.height = `${r.h}px`;
    el.style.background = heatColor(t.q.changePct);
    const big = Math.min(r.w / 5, r.h / 3);
    el.style.fontSize = `${Math.max(10, Math.min(22, big))}px`;
    el.addEventListener("click", () => openSymbol(t.q.symbol));
    host.append(el);
  });
}

export function renderHeatmap() {
  const root = $("#view-heatmap");
  clear(root);
  resizeObs?.disconnect();
  const lists = getLists();
  const select = h("select", { class: "select", "aria-label": t("Choose list") }) as HTMLSelectElement;
  const groups: [string, string][] = [["marked", t("Markets")], ["sektor", t("Sectors")], ["ravare", t("Commodities & currencies")], ["mine", t("My lists")]];
  for (const [g, label] of groups) {
    const ls = lists.filter((l) => l.group === g);
    if (!ls.length) continue;
    const og = h("optgroup", { label });
    for (const l of ls) og.append(h("option", { value: l.id, selected: l.id === listId }, `${t(l.name)} (${l.symbols.length})`));
    select.append(og);
  }
  select.addEventListener("change", () => {
    listId = Number(select.value);
    void setJson("ui.heatmap_list", listId);
    quotes = [];
    void loadHeatmap();
  });
  const up = quotes.filter((q) => (q.changePct ?? 0) > 0).length;
  const down = quotes.filter((q) => (q.changePct ?? 0) < 0).length;
  const avg = quotes.length ? quotes.reduce((a, q) => a + (q.changePct ?? 0), 0) / quotes.length : null;
  const legend = h("div", { class: "heat-legend" }, ...[-3, -2, -1, 0, 1, 2, 3].map((p) => {
    const s = h("span", {}, p > 0 ? `+${p}` : String(p));
    s.style.background = heatColor(p === 0 ? 0.0001 : p);
    return s;
  }), h("span", { class: "unit" }, "%"));
  const host = h("div", { class: "heatmap" });
  root.append(
    h(
      "div",
      { class: "page-inner wide" },
      h(
        "header",
        { class: "page-head" },
        h("div", {}, h("h1", {}, t("Heatmap")), h("p", { class: "sub" }, t("The size shows how big the company is, the colour how much it has risen or fallen today. Click a tile to see the stock."))),
        h("span", { class: "spacer" }),
        select,
      ),
      h(
        "div",
        { class: "heat-summary" },
        loading ? h("span", { class: "sub" }, t("Fetching prices …")) : lastError ? h("span", { class: "error" }, lastError) : h("span", {}, h("b", { class: "up" }, t("{n} up", { n: up })), " · ", h("b", { class: "down" }, t("{n} down", { n: down })), ` · ${t("average")} `, h("b", { class: fmt.dirClass(avg) }, fmt.pct(avg))),
        h("span", { class: "spacer" }),
        legend,
      ),
      host,
    ),
  );
  resizeObs = new ResizeObserver(() => drawTiles(host));
  resizeObs.observe(host);
}
