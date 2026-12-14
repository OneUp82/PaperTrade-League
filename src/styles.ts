import { getJson, setJson } from "./api";
import { t } from "./i18n";

export type ChartType = "line" | "area" | "candles";

export interface ChartStyle {
  id: string;
  name: string;
  type: ChartType;
  background: string;
  text: string;
  grid: string;
  showGrid: boolean;
  line: string;
  up: string;
  down: string;
  areaOpacity: number;
  lineWidth: 1 | 2 | 3 | 4;
  colorByDirection: boolean;
  prevCloseLine: boolean;
  sessionShade: boolean;
  volume: boolean;
}

export const PRESETS: ChartStyle[] = [
  {
    id: "natt", name: t("Night"), type: "area",
    background: "#11151c", text: "#9aa3ae", grid: "#1c222c", showGrid: true,
    line: "#e8b84a", up: "#3fcf8e", down: "#ff6b6b", areaOpacity: 0.22, lineWidth: 2,
    colorByDirection: true, prevCloseLine: true, sessionShade: true, volume: false,
  },
  {
    id: "havbla", name: t("Ocean blue (calm line)"), type: "area",
    background: "#1a3352", text: "#c9d6e6", grid: "#24426a", showGrid: true,
    line: "#ffffff", up: "#ffffff", down: "#ff8a8a", areaOpacity: 0.16, lineWidth: 2,
    colorByDirection: true, prevCloseLine: true, sessionShade: true, volume: false,
  },
  {
    id: "candles", name: t("Candles with volume"), type: "candles",
    background: "#0e1116", text: "#9aa3ae", grid: "#1a1f27", showGrid: true,
    line: "#4f9dff", up: "#26a69a", down: "#ef5350", areaOpacity: 0.2, lineWidth: 1,
    colorByDirection: false, prevCloseLine: true, sessionShade: false, volume: true,
  },
  {
    id: "papir", name: t("Paper (light)"), type: "line",
    background: "#fbfaf7", text: "#5b6470", grid: "#eceae4", showGrid: true,
    line: "#1d4ed8", up: "#15803d", down: "#b91c1c", areaOpacity: 0.12, lineWidth: 2,
    colorByDirection: false, prevCloseLine: true, sessionShade: true, volume: false,
  },
];

export interface StyleState {
  custom: ChartStyle[];
  active: string;
  bySymbol: Record<string, string>;
  type: ChartType | null;
}

const HEX = /^#[0-9a-fA-F]{6}$/;

/** Saved styles come from disk: keep only well-formed values. */
function sanitize(s: Partial<ChartStyle>): ChartStyle | null {
  const base = PRESETS[0];
  if (typeof s.id !== "string" || !/^[a-z0-9-]{1,40}$/.test(s.id)) return null;
  const color = (v: unknown, d: string) => (typeof v === "string" && HEX.test(v) ? v : d);
  const bool = (v: unknown, d: boolean) => (typeof v === "boolean" ? v : d);
  return {
    id: s.id,
    name: typeof s.name === "string" ? s.name.slice(0, 40) : t("My style"),
    type: s.type === "line" || s.type === "area" || s.type === "candles" ? s.type : base.type,
    background: color(s.background, base.background),
    text: color(s.text, base.text),
    grid: color(s.grid, base.grid),
    showGrid: bool(s.showGrid, true),
    line: color(s.line, base.line),
    up: color(s.up, base.up),
    down: color(s.down, base.down),
    areaOpacity: typeof s.areaOpacity === "number" ? Math.min(0.6, Math.max(0, s.areaOpacity)) : base.areaOpacity,
    lineWidth: ([1, 2, 3, 4] as const).includes(s.lineWidth as 1) ? (s.lineWidth as 1) : 2,
    colorByDirection: bool(s.colorByDirection, true),
    prevCloseLine: bool(s.prevCloseLine, true),
    sessionShade: bool(s.sessionShade, true),
    volume: bool(s.volume, false),
  };
}

export async function loadStyles(): Promise<StyleState> {
  const custom = (await getJson<Partial<ChartStyle>[]>("chart.styles", []))
    .map(sanitize)
    .filter((s): s is ChartStyle => s !== null);
  const active = await getJson<string>("chart.style", PRESETS[0].id);
  const bySymbol = await getJson<Record<string, string>>("chart.style.by_symbol", {});
  const type = await getJson<ChartType | null>("chart.type", null);
  return { custom, active, bySymbol, type };
}

export async function saveStyles(st: StyleState) {
  await setJson("chart.styles", st.custom);
  await setJson("chart.style", st.active);
  await setJson("chart.style.by_symbol", st.bySymbol);
  await setJson("chart.type", st.type);
}

export function allStyles(st: StyleState): ChartStyle[] {
  return [...PRESETS, ...st.custom];
}

export function styleFor(st: StyleState, symbol: string | null): ChartStyle {
  const all = allStyles(st);
  const id = (symbol && st.bySymbol[symbol]) || st.active;
  return all.find((s) => s.id === id) ?? PRESETS[0];
}

export function hexToRgba(hex: string, alpha: number): string {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}
