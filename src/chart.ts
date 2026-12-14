import {
  AreaSeries,
  CandlestickSeries,
  ColorType,
  CrosshairMode,
  HistogramSeries,
  LineSeries,
  LineStyle,
  PriceScaleMode,
  createChart,
  createSeriesMarkers,
  type IPriceLine,
  type ISeriesMarkersPluginApi,
  type SeriesMarker,
  type IChartApi,
  type ISeriesApi,
  type MouseEventParams,
  type SeriesType,
  type Time,
  type UTCTimestamp,
} from "lightweight-charts";
import type { Candle, NewsItem } from "./api";
import { clear, h } from "./dom";
import * as fmt from "./format";
import { locale, t } from "./i18n";
import { hexToRgba, type ChartStyle, type ChartType } from "./styles";

export interface ChartInput {
  candles: Candle[];
  /** Seconds to add so the axis shows the exchange's local time. */
  gmtoffset: number;
  /** Line drawn across the chart: yesterday's close for 1D, otherwise the close before the period. */
  baseline: number | null;
  baselineLabel: string;
  intraday: boolean;
  shadeSession: boolean;
  regularStart: number | null;
  regularEnd: number | null;
}

export interface Reaction {
  base: number;
  after1h: number | null;
  dayEnd: number | null;
  /** True when the day's last loaded bar is also the newest bar, so the day may not be over. */
  dayOpen: boolean;
  next: number | null;
}

/** Index of the last candle at or before t, or -1. */
export function indexAtOrBefore(candles: Candle[], t: number): number {
  let lo = 0, hi = candles.length - 1, ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (candles[mid].t <= t) { ans = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return ans;
}

/** How the price moved after a news item, using the bars that are loaded. */
export function reaction(candles: Candle[], published: number, intraday: boolean, gmtoffset: number): Reaction | null {
  const i = indexAtOrBefore(candles, published);
  if (i < 0 || i >= candles.length - 1) return null;
  const base = candles[i].c;
  const pct = (c: Candle | undefined) => (c ? (c.c / base - 1) * 100 : null);
  if (!intraday) return { base, after1h: null, dayEnd: null, dayOpen: false, next: pct(candles[i + 1]) };
  const j = candles.findIndex((c) => c.t >= published + 3600);
  const day = Math.floor((published + gmtoffset) / 86400);
  let k = i;
  while (k + 1 < candles.length && Math.floor((candles[k + 1].t + gmtoffset) / 86400) === day) k++;
  return { base, after1h: j > i ? pct(candles[j]) : null, dayEnd: k > i ? pct(candles[k]) : null, dayOpen: k === candles.length - 1, next: null };
}

/** Another stock drawn on top, for comparison in percent. */
export interface Overlay {
  symbol: string;
  color: string;
  candles: Candle[];
}

/** A marker under or over one bar, e.g. a candlestick pattern. */
/** The player's own position in a stock, from the practice game. */
export interface Position {
  /** Average price paid for the shares still held, in the stock's currency. Null when none are held. */
  avg: number | null;
  label: string;
  trades: { t: number; side: "buy" | "sell"; qty: number }[];
}

export interface Mark {
  t: number;
  kind: "bull" | "bear" | "neutral";
  text: string;
}

export class ChartView {
  private chart: IChartApi;
  private main: ISeriesApi<SeriesType> | null = null;
  private volume: ISeriesApi<"Histogram"> | null = null;
  private overlay: HTMLDivElement;
  private legend: HTMLDivElement;
  private empty: HTMLDivElement;
  private input: ChartInput | null = null;
  private style: ChartStyle;
  private type: ChartType;
  private news: NewsItem[] = [];
  private selection: [number, number | null] | null = null;
  private pending = 0;
  private overlays: Overlay[] = [];
  private overlaySeries: ISeriesApi<"Line">[] = [];
  private marks: Mark[] = [];
  private markers: ISeriesMarkersPluginApi<Time> | null = null;
  private position: Position | null = null;
  private posLine: IPriceLine | null = null;

  onPinClick: (items: NewsItem[], anchor: HTMLElement) => void = () => {};
  onPick: (unix: number) => void = () => {};

  constructor(host: HTMLElement, style: ChartStyle, type: ChartType) {
    this.style = style;
    this.type = type;
    this.chart = createChart(host, {
      autoSize: true,
      layout: { background: { type: ColorType.Solid, color: style.background }, textColor: style.text, fontFamily: "Segoe UI Variable Text, Segoe UI, system-ui, sans-serif", fontSize: 12, attributionLogo: true },
      rightPriceScale: { borderVisible: false, scaleMargins: { top: 0.2, bottom: 0.08 } },
      timeScale: { borderVisible: false, timeVisible: true, secondsVisible: false, rightOffset: 2 },
      crosshair: { mode: CrosshairMode.Magnet },
      localization: { locale: "nb-NO", priceFormatter: (p: number) => fmt.price(p) },
      handleScale: { axisPressedMouseMove: { time: true, price: false } },
    });
    this.overlay = h("div", { class: "chart-overlay" });
    this.legend = h("div", { class: "chart-legend" });
    this.empty = h("div", { class: "chart-empty" });
    host.append(this.overlay, this.legend, this.empty);
    this.chart.timeScale().subscribeVisibleLogicalRangeChange(() => this.schedule());
    this.chart.subscribeCrosshairMove((p) => this.showLegend(p));
    this.chart.subscribeClick((p) => {
      if (p.time !== undefined && this.input) this.onPick((p.time as number) - this.input.gmtoffset);
    });
    new ResizeObserver(() => this.schedule()).observe(host);
  }

  /** fit = zoom to show everything; false keeps the user's zoom (used on refresh). */
  setData(input: ChartInput, fit = true) {
    this.input = input;
    const view = fit ? null : this.chart.timeScale().getVisibleLogicalRange();
    this.rebuild();
    if (view) this.chart.timeScale().setVisibleLogicalRange(view);
    else this.chart.timeScale().fitContent();
    this.schedule();
  }

  setStyle(style: ChartStyle, type: ChartType) {
    this.style = style;
    this.type = type;
    this.rebuild();
    this.schedule();
  }

  setNews(items: NewsItem[]) {
    this.news = items;
    this.schedule();
  }

  /** Other stocks to compare with. With any, the price axis shows percent from the first visible bar. */
  setOverlays(list: Overlay[]) {
    this.overlays = list;
    this.rebuild();
    this.schedule();
  }

  setMarks(list: Mark[]) {
    this.marks = list;
    this.applyMarks();
  }

  /** Shows the player's average price as a line, and their buys and sells as markers. */
  setPosition(pos: Position | null) {
    this.position = pos;
    this.applyPosition();
    this.applyMarks();
  }

  private applyPosition() {
    if (this.posLine && this.main) this.main.removePriceLine(this.posLine);
    this.posLine = null;
    const p = this.position;
    if (!this.main || !p || p.avg === null || this.overlays.length) return;
    this.posLine = this.main.createPriceLine({
      price: p.avg, color: "#5aa9ff", lineWidth: 1, lineStyle: LineStyle.Dotted, axisLabelVisible: true, title: p.label,
    });
  }

  private applyMarks() {
    if (!this.main || !this.input) return;
    const off = this.input.gmtoffset;
    const s = this.style;
    const list: SeriesMarker<Time>[] = this.marks.map((m) => ({
      time: (m.t + off) as UTCTimestamp,
      position: m.kind === "bear" ? "aboveBar" : "belowBar",
      shape: m.kind === "bull" ? "arrowUp" : m.kind === "bear" ? "arrowDown" : "circle",
      color: m.kind === "bull" ? s.up : m.kind === "bear" ? s.down : "#e8b84a",
      text: m.text,
      size: 1,
    }));
    // Own trades sit on the bar they happened in.
    const candles = this.input.candles;
    for (const tr of this.position?.trades ?? []) {
      if (!candles.length || tr.t < candles[0].t) continue;
      let lo = 0, hi = candles.length - 1;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if (candles[mid].t <= tr.t) lo = mid;
        else hi = mid - 1;
      }
      const qty = Number.isInteger(tr.qty) ? String(tr.qty) : tr.qty.toFixed(2);
      list.push({
        time: (candles[lo].t + off) as UTCTimestamp,
        position: tr.side === "buy" ? "belowBar" : "aboveBar",
        shape: tr.side === "buy" ? "arrowUp" : "arrowDown",
        color: "#5aa9ff",
        text: tr.side === "buy" ? t("Bought {n}", { n: qty }) : t("Sold {n}", { n: qty }),
        size: 1,
      });
    }
    list.sort((a, b) => (a.time as number) - (b.time as number));
    if (this.markers) this.markers.setMarkers(list);
    else this.markers = createSeriesMarkers(this.main, list);
  }

  setSelection(sel: [number, number | null] | null) {
    this.selection = sel;
    this.schedule();
  }

  /** Shows a message instead of the chart, e.g. while loading. */
  setMessage(text: string | null) {
    this.empty.textContent = text ?? "";
    this.empty.classList.toggle("show", !!text);
  }

  private direction(): "up" | "down" {
    const c = this.input?.candles ?? [];
    if (!c.length) return "up";
    const ref = this.input?.baseline ?? c[0].c;
    return c[c.length - 1].c >= ref ? "up" : "down";
  }

  private rebuild() {
    const s = this.style;
    this.chart.applyOptions({
      layout: { background: { type: ColorType.Solid, color: s.background }, textColor: s.text },
      grid: { vertLines: { color: s.grid, visible: s.showGrid }, horzLines: { color: s.grid, visible: s.showGrid } },
      timeScale: { timeVisible: this.input?.intraday ?? true },
      crosshair: {
        vertLine: { color: hexToRgba(s.text, 0.5), labelBackgroundColor: s.grid },
        horzLine: { color: hexToRgba(s.text, 0.5), labelBackgroundColor: s.grid },
      },
    });
    this.markers?.detach();
    this.markers = null;
    for (const o of this.overlaySeries) this.chart.removeSeries(o);
    this.overlaySeries = [];
    if (this.main) this.chart.removeSeries(this.main);
    if (this.volume) this.chart.removeSeries(this.volume);
    this.main = this.volume = null;
    const comparing = this.overlays.length > 0;
    this.chart.priceScale("right").applyOptions({ mode: comparing ? PriceScaleMode.Percentage : PriceScaleMode.Normal });
    const input = this.input;
    if (!input) return;

    const off = input.gmtoffset;
    const T = (t: number) => (t + off) as UTCTimestamp;
    const color = s.colorByDirection ? (this.direction() === "up" ? s.up : s.down) : s.line;
    const sample = input.candles[input.candles.length - 1]?.c ?? 1;
    const precision = Math.abs(sample) >= 10000 ? 0 : Math.abs(sample) < 1 ? 4 : 2;
    const priceFormat = { type: "price" as const, precision, minMove: 1 / 10 ** precision };

    if (this.type === "candles") {
      const series = this.chart.addSeries(CandlestickSeries, {
        upColor: s.up, downColor: s.down, borderUpColor: s.up, borderDownColor: s.down,
        wickUpColor: s.up, wickDownColor: s.down, priceFormat,
      });
      series.setData(input.candles.map((c) => ({ time: T(c.t), open: c.o, high: c.h, low: c.l, close: c.c })));
      this.main = series;
    } else if (this.type === "area") {
      const series = this.chart.addSeries(AreaSeries, {
        lineColor: color, topColor: hexToRgba(color, s.areaOpacity), bottomColor: hexToRgba(color, 0),
        lineWidth: s.lineWidth, priceFormat, crosshairMarkerBackgroundColor: color,
      });
      series.setData(input.candles.map((c) => ({ time: T(c.t), value: c.c })));
      this.main = series;
    } else {
      const series = this.chart.addSeries(LineSeries, { color, lineWidth: s.lineWidth, priceFormat });
      series.setData(input.candles.map((c) => ({ time: T(c.t), value: c.c })));
      this.main = series;
    }

    for (const o of this.overlays) {
      const series = this.chart.addSeries(LineSeries, { color: o.color, lineWidth: 2, priceLineVisible: false, title: o.symbol });
      series.setData(o.candles.map((c) => ({ time: T(c.t), value: c.c })));
      this.overlaySeries.push(series);
    }

    if (s.prevCloseLine && input.baseline !== null && !comparing) {
      this.main.createPriceLine({
        price: input.baseline, color: hexToRgba(s.text, 0.7), lineWidth: 1, lineStyle: LineStyle.Dashed,
        axisLabelVisible: true, title: input.baselineLabel,
      });
    }

    if (s.volume) {
      this.volume = this.chart.addSeries(HistogramSeries, { priceFormat: { type: "volume" }, priceScaleId: "vol", lastValueVisible: false, priceLineVisible: false });
      this.volume.priceScale().applyOptions({ scaleMargins: { top: 0.82, bottom: 0 } });
      this.volume.setData(input.candles.map((c) => ({ time: T(c.t), value: c.v, color: hexToRgba(c.c >= c.o ? s.up : s.down, 0.45) })));
    }
    this.posLine = null;
    this.applyPosition();
    this.applyMarks();
    this.showLegend(null);
  }

  private schedule() {
    cancelAnimationFrame(this.pending);
    this.pending = requestAnimationFrame(() => this.drawOverlay());
  }

  /** x position for a real unix time, snapped to the bar at or before it. */
  private x(t: number): number | null {
    const input = this.input;
    if (!input || !input.candles.length) return null;
    const i = indexAtOrBefore(input.candles, t);
    if (i < 0) return null;
    return this.chart.timeScale().timeToCoordinate((input.candles[i].t + input.gmtoffset) as Time);
  }

  private drawOverlay() {
    clear(this.overlay);
    const input = this.input;
    if (!input || !input.candles.length) return;
    const width = this.chart.timeScale().width();
    const c = input.candles;

    // Shade trading before and after the regular session.
    if (this.style.sessionShade && input.shadeSession && input.regularStart && input.regularEnd) {
      const shade = (a: number | null, b: number | null) => {
        if (a === null || b === null || b - a < 1) return;
        const el = h("div", { class: "shade" });
        el.style.left = `${Math.max(0, a)}px`;
        el.style.width = `${Math.min(width, b) - Math.max(0, a)}px`;
        this.overlay.append(el);
      };
      const firstRegular = c.find((k) => k.t >= input.regularStart!);
      const firstPost = c.find((k) => k.t >= input.regularEnd!);
      if (c[0].t < input.regularStart && firstRegular) shade(this.x(c[0].t), this.x(firstRegular.t));
      if (firstPost) shade(this.x(firstPost.t), (this.x(c[c.length - 1].t) ?? width) + 4);
    }

    // Two chosen dates.
    if (this.selection) {
      const [a, b] = this.selection;
      const xa = this.x(a);
      const xb = b === null ? null : this.x(b);
      if (xa !== null) {
        const el = h("div", { class: "selection" });
        const left = xb === null ? xa : Math.min(xa, xb);
        el.style.left = `${left}px`;
        el.style.width = `${xb === null ? 2 : Math.max(2, Math.abs(xb - xa))}px`;
        this.overlay.append(el);
      }
    }

    // News pins, grouped when they would overlap.
    const first = c[0].t, last = c[c.length - 1].t;
    const placed = this.news
      .filter((n) => n.published >= first - 3600 && n.published <= last + 86400 * 3)
      .map((n) => ({ n, x: this.x(Math.min(n.published, last)) }))
      .filter((p): p is { n: NewsItem; x: number } => p.x !== null && p.x >= 0 && p.x <= width)
      .sort((a, b) => a.x - b.x);
    const groups: { x: number; items: NewsItem[] }[] = [];
    for (const p of placed) {
      const g = groups[groups.length - 1];
      // Room for a label like "Bloomberg" before the next pin starts.
      if (g && p.x - g.x < (g.items.length === 1 ? Math.max(34, g.items[0].label.length * 7 + 14) : 30)) g.items.push(p.n);
      else groups.push({ x: p.x, items: [p.n] });
    }
    for (const g of groups) {
      const kinds = new Set(g.items.map((i) => i.kind));
      const kind = kinds.size > 1 ? "mixed" : [...kinds][0];
      const label = g.items.length === 1 ? g.items[0].label : String(g.items.length);
      const pin = h("button", { class: `pin ${kind}`, type: "button", title: g.items.map((i) => `${i.label}: ${i.title}`).join("\n") }, label);
      const stem = h("div", { class: `stem ${kind}` });
      pin.style.left = `${g.x}px`;
      stem.style.left = `${g.x}px`;
      pin.addEventListener("click", (e) => {
        e.stopPropagation();
        this.onPinClick(g.items, pin);
      });
      this.overlay.append(stem, pin);
    }
  }

  private showLegend(p: MouseEventParams | null) {
    const input = this.input;
    clear(this.legend);
    if (!input || !input.candles.length) return;
    let candle = input.candles[input.candles.length - 1];
    if (p?.time !== undefined) {
      const i = indexAtOrBefore(input.candles, (p.time as number) - input.gmtoffset);
      if (i >= 0) candle = input.candles[i];
    }
    const local = new Date((candle.t + input.gmtoffset) * 1000);
    const when = input.intraday
      ? local.toLocaleString(locale, { timeZone: "UTC", weekday: "short", day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" })
      : local.toLocaleDateString(locale, { timeZone: "UTC", weekday: "short", day: "2-digit", month: "2-digit", year: "numeric" });
    const ref = input.baseline;
    const ch = ref ? (candle.c / ref - 1) * 100 : null;
    this.legend.append(h("span", { class: "when" }, when));
    if (this.type === "candles") {
      this.legend.append(
        h("span", {}, t("O") + " ", h("b", {}, fmt.price(candle.o))),
        h("span", {}, "H ", h("b", {}, fmt.price(candle.h))),
        h("span", {}, "L ", h("b", {}, fmt.price(candle.l))),
        h("span", {}, t("C") + " ", h("b", {}, fmt.price(candle.c))),
      );
    } else {
      this.legend.append(h("b", {}, fmt.price(candle.c)));
    }
    if (ch !== null) this.legend.append(h("span", { class: fmt.dirClass(ch) }, fmt.pct(ch)));
    if (candle.v && this.style.volume) this.legend.append(h("span", {}, "Vol ", h("b", {}, fmt.big(candle.v))));
    // In comparison mode: each stock's change since the first visible bar.
    if (this.overlays.length) {
      const range = this.chart.timeScale().getVisibleRange();
      const from = range ? (range.from as number) - input.gmtoffset : input.candles[0].t;
      const at = candle.t;
      const change = (cs: Candle[]) => {
        const a = cs[Math.max(0, cs.findIndex((k) => k.t >= from))];
        const b = cs[indexAtOrBefore(cs, at)];
        return a && b ? (b.c / a.c - 1) * 100 : null;
      };
      const mine = change(input.candles);
      this.legend.append(h("span", { class: "cmp-item" }, h("i", { class: "sw main" }), "Denne ", h("b", { class: fmt.dirClass(mine) }, fmt.pct(mine))));
      for (const o of this.overlays) {
        const sw = h("i", { class: "sw" });
        sw.style.background = o.color;
        const v = change(o.candles);
        this.legend.append(h("span", { class: "cmp-item" }, sw, o.symbol, " ", h("b", { class: fmt.dirClass(v) }, fmt.pct(v))));
      }
    }
  }

  destroy() {
    this.chart.remove();
  }
}
