type Child = Node | string | number | null | undefined | false;
type Attrs = Record<string, string | number | boolean | null | undefined | EventListener>;

/** Builds elements. Text always goes in as text nodes, never as HTML. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Attrs = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v as EventListener);
    else if (k === "class") el.className = String(v);
    else if (v === true) el.setAttribute(k, "");
    else el.setAttribute(k, String(v));
  }
  append(el, ...children);
  return el;
}

export function append(el: Element, ...children: Child[]) {
  for (const c of children) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
}

/** A short message in the corner that disappears by itself. */
export function toast(text: string, ms = 6000) {
  const host = document.querySelector("#toasts");
  if (!host) return;
  const el = h("div", { class: "toast", role: "status" }, text);
  host.append(el);
  window.setTimeout(() => el.classList.add("out"), ms);
  window.setTimeout(() => el.remove(), ms + 400);
}

export function $(sel: string): HTMLElement {
  const el = document.querySelector<HTMLElement>(sel);
  if (!el) throw new Error(`Missing ${sel}`);
  return el;
}

export function clear(el: Element) {
  el.replaceChildren();
}

const SVG = "http://www.w3.org/2000/svg";

export function sparkline(values: number[], up: boolean, base: number | null): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 100 32");
  svg.setAttribute("preserveAspectRatio", "none");
  svg.setAttribute("class", `spark ${up ? "up" : "down"}`);
  if (values.length < 2) return svg;
  const all = base !== null ? [...values, base] : values;
  const min = Math.min(...all), max = Math.max(...all), span = max - min || 1;
  const y = (v: number) => (30 - ((v - min) / span) * 28).toFixed(2);
  const pts = values.map((v, i) => `${((i / (values.length - 1)) * 100).toFixed(2)},${y(v)}`).join(" ");
  if (base !== null) {
    const line = document.createElementNS(SVG, "line");
    line.setAttribute("x1", "0"); line.setAttribute("x2", "100");
    line.setAttribute("y1", y(base)); line.setAttribute("y2", y(base));
    line.setAttribute("class", "base");
    svg.append(line);
  }
  const poly = document.createElementNS(SVG, "polyline");
  poly.setAttribute("points", pts);
  svg.append(poly);
  return svg;
}
