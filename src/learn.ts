import { $, clear, h } from "./dom";
import { pack, t } from "./i18n";
import { EN, type LearnContent, type Lesson, type SectionId, type Term } from "./learn-content";
import { PATTERNS, type PatternId } from "./patterns";

// The pack's own Learn pages replace the English ones part by part.
const L: LearnContent = { ...EN, ...((pack?.learn as Partial<LearnContent> | undefined) ?? {}) };
const ORDER: SectionId[] = ["app", "start", "candles", "glossary", "slang", "risk", "norway"];
const SECTIONS = ORDER.flatMap((id) => {
  const s = L.sections[id];
  return s && (id !== "norway" || L.norway.length) ? [[id, s[0], s[1]] as const] : [];
});

// ------------------------------------------------------------------ candle drawings

const SVG = "http://www.w3.org/2000/svg";

interface Bar {
  o: number;
  h: number;
  l: number;
  c: number;
}

/** Draws simple candles. Prices are 0–100, higher is up. */
function drawCandles(bars: Bar[], highlightFrom: number): SVGSVGElement {
  const w = 22, gap = 10, pad = 8;
  const width = bars.length * (w + gap) - gap + pad * 2;
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", `0 0 ${width} 110`);
  svg.setAttribute("class", "candle-art");
  const y = (v: number) => 105 - v;
  bars.forEach((b, i) => {
    const x = pad + i * (w + gap);
    const cls = `${b.c >= b.o ? "up" : "down"}${i >= highlightFrom ? "" : " faded"}`;
    const wick = document.createElementNS(SVG, "line");
    wick.setAttribute("x1", String(x + w / 2));
    wick.setAttribute("x2", String(x + w / 2));
    wick.setAttribute("y1", String(y(b.h)));
    wick.setAttribute("y2", String(y(b.l)));
    wick.setAttribute("class", `wick ${cls}`);
    const rect = document.createElementNS(SVG, "rect");
    rect.setAttribute("x", String(x));
    rect.setAttribute("width", String(w));
    rect.setAttribute("y", String(y(Math.max(b.o, b.c))));
    rect.setAttribute("height", String(Math.max(1.5, Math.abs(b.c - b.o))));
    rect.setAttribute("rx", "2");
    rect.setAttribute("class", `body ${cls}`);
    svg.append(wick, rect);
  });
  return svg;
}

const DOWN: Bar[] = [
  { o: 88, h: 92, l: 78, c: 80 },
  { o: 80, h: 82, l: 66, c: 68 },
  { o: 68, h: 70, l: 55, c: 57 },
];
const UP: Bar[] = [
  { o: 20, h: 32, l: 17, c: 30 },
  { o: 30, h: 45, l: 28, c: 43 },
  { o: 43, h: 57, l: 41, c: 55 },
];

const ART: Record<PatternId, Bar[]> = {
  hammer: [...DOWN, { o: 50, h: 52, l: 18, c: 54 }],
  shootingStar: [...UP, { o: 58, h: 92, l: 56, c: 55 }],
  bullEngulfing: [...DOWN, { o: 56, h: 58, l: 44, c: 46 }, { o: 43, h: 64, l: 41, c: 62 }],
  bearEngulfing: [...UP, { o: 55, h: 66, l: 54, c: 64 }, { o: 67, h: 69, l: 48, c: 50 }],
  morningStar: [...DOWN, { o: 56, h: 57, l: 30, c: 32 }, { o: 29, h: 33, l: 22, c: 27 }, { o: 30, h: 52, l: 29, c: 50 }],
  eveningStar: [...UP, { o: 55, h: 82, l: 54, c: 80 }, { o: 83, h: 90, l: 81, c: 85 }, { o: 81, h: 82, l: 58, c: 60 }],
  doji: [...UP, { o: 62, h: 74, l: 50, c: 62.5 }],
};

// ------------------------------------------------------------------ rendering

let current: SectionId = "start";
const filters: Partial<Record<SectionId, string>> = {};

function lessonCard(l: Lesson): HTMLElement {
  return h(
    "article",
    { class: "lesson" },
    h("h3", {}, l.title),
    ...l.body.map((p) => h("p", {}, p)),
    l.example ? h("div", { class: "callout example" }, h("b", {}, t("Example")), h("p", {}, l.example)) : null,
    l.remember ? h("div", { class: "callout remember" }, h("b", {}, t("Remember")), h("p", {}, l.remember)) : null,
  );
}

function candlesSection(): HTMLElement[] {
  const anatomy = h(
    "article",
    { class: "lesson" },
    h("h3", {}, t("How to read a candle")),
    h("div", { class: "anatomy" }, drawCandles([{ o: 30, h: 90, l: 12, c: 75 }, { o: 75, h: 85, l: 15, c: 30 }], 0)),
    h("p", {}, t("Each candle shows one period, for example one day. The body goes from the opening price to the closing price. The wicks (the lines) show the highest and lowest price.")),
    h("p", {}, t("Green body: the price ended higher than it opened. Red body: it ended lower. A long wick means the price was there, but was pushed back.")),
    h("div", { class: "callout remember" }, h("b", {}, t("Remember")), h("p", {}, t("Choose “Candles” above the chart to see the candles, and 6M or 1Y for daily candles."))),
  );
  const honest = h(
    "div",
    { class: "callout warn" },
    h("b", {}, t("Honestly")),
    h("p", {}, t("Patterns are popular, but research shows that on their own they rarely give lasting profit. Use them to understand what buyers and sellers did, not as a crystal ball. Turn on “Patterns” in the chart and see how often they came true.")),
  );
  const cards = (Object.keys(PATTERNS) as PatternId[]).map((id) => {
    const p = PATTERNS[id];
    return h(
      "article",
      { class: `lesson pattern ${p.kind}` },
      h("div", { class: "pattern-head" }, h("h3", {}, p.name), h("span", { class: `tag ${p.kind}` }, p.kind === "bull" ? t("Positive signal") : p.kind === "bear" ? t("Negative signal") : t("Uncertainty"))),
      drawCandles(ART[id], 3),
      h("p", {}, p.short),
      h("p", { class: "sub" }, L.patternDetail[id]),
    );
  });
  return [anatomy, honest, h("div", { class: "pattern-grid" }, ...cards)];
}

function termsSection(id: SectionId, terms: Term[], placeholder: string): HTMLElement[] {
  const input = h("input", { type: "search", class: "learn-search", placeholder, value: filters[id] ?? "", "aria-label": placeholder }) as HTMLInputElement;
  const list = h("dl", { class: "glossary" });
  const fill = () => {
    clear(list);
    const q = (filters[id] ?? "").trim().toLowerCase();
    const hits = terms.filter((x) => !q || x.term.toLowerCase().includes(q) || x.text.toLowerCase().includes(q));
    for (const x of hits) {
      list.append(
        h("div", { class: "term" },
          h("dt", {}, x.term),
          h("dd", {}, x.text),
          x.example ? h("dd", { class: "term-example" }, x.example) : null,
          x.warn ? h("dd", { class: "term-warn" }, h("b", {}, t("Teacher's warning: ")), x.warn) : null),
      );
    }
    if (!hits.length) list.append(h("p", { class: "sub" }, t("No matches. Try another word.")));
  };
  input.addEventListener("input", () => {
    filters[id] = input.value;
    fill();
  });
  fill();
  return [input, list];
}

function guideSection(): HTMLElement[] {
  const intro = h("div", { class: "callout remember" }, h("b", {}, t("How this page works")),
    h("p", {}, t("Each part of the app has a short explanation, where you find it, and a small exercise. Do the exercises, and you will have learned the whole app in an evening.")));
  const toc = h("nav", { class: "guide-toc", "aria-label": t("Contents") });
  const out: HTMLElement[] = [intro, toc];
  L.guide.forEach(([group, items], gi) => {
    const anchor = `guide-${gi}`;
    const jump = h("button", { type: "button", class: "chip" }, group);
    jump.addEventListener("click", () => document.getElementById(anchor)?.scrollIntoView({ behavior: "smooth", block: "start" }));
    toc.append(jump);
    out.push(h("h2", { class: "guide-group", id: anchor }, group));
    for (const g of items) {
      out.push(
        h("article", { class: "lesson guide" },
          h("h3", {}, g.title),
          g.where ? h("p", { class: "guide-where" }, h("span", { "aria-hidden": "true" }, "📍 "), g.where) : null,
          ...g.body.map((p) => h("p", {}, p)),
          g.tryIt ? h("div", { class: "callout example" }, h("b", {}, t("Try it")), h("p", {}, g.tryIt)) : null),
      );
    }
  });
  return out;
}

function sectionBody(id: SectionId): HTMLElement[] {
  switch (id) {
    case "start":
      return L.start.map(lessonCard);
    case "candles":
      return candlesSection();
    case "glossary":
      return termsSection("glossary", L.glossary, t("Search the glossary, e.g. short or dividend"));
    case "slang":
      return [
        h("div", { class: "callout remember" }, h("b", {}, t("Why learn slang?")),
          h("p", {}, t("When you read financial news, listen to podcasts or talk with others who trade stocks, these expressions come up all the time. Many of them also describe traps that are worth knowing about."))),
        ...termsSection("slang", L.slang, t("Search the slang, e.g. FOMO or short")),
      ];
    case "risk":
      return L.risk.map(lessonCard);
    case "norway":
      return L.norway.map(lessonCard);
    case "app":
      return guideSection();
  }
}

export function renderLearn(section?: SectionId) {
  if (section) current = section;
  const root = $("#view-learn");
  clear(root);
  const nav = h("nav", { class: "learn-nav", "aria-label": t("Topics") });
  for (const [id, title, sub] of SECTIONS) {
    const b = h("button", { type: "button", class: `learn-link${id === current ? " active" : ""}`, "aria-label": `${title}: ${sub}`, "aria-current": id === current ? "page" : null }, h("b", { "aria-hidden": "true" }, title), h("span", { "aria-hidden": "true" }, sub));
    b.addEventListener("click", () => renderLearn(id));
    nav.append(b);
  }
  if (!SECTIONS.some(([id]) => id === current)) current = "start";
  const [, title, sub] = SECTIONS.find(([id]) => id === current)!;
  const content = h("div", { class: "learn-content" }, h("header", { class: "learn-head" }, h("h1", {}, title), h("p", { class: "sub" }, sub)), ...sectionBody(current));
  root.append(nav, content);
  content.scrollTop = 0;
}
