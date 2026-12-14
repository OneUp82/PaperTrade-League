// The add-on store: language packs and news sources.
//
// Add-ons are text and settings only, never programs. The Rust side checks that each one is
// signed by the PaperTrade League publisher before it is stored; this file only shows them.
// Add-ons only come from the store, never from a file, so every player has the same ones.

import { api, type CatalogItem } from "./api";
import { clear, h, toast } from "./dom";
import { lang, setLanguage, syncAddons, t, type InstalledAddon } from "./i18n";

let onNewsChanged: () => void = () => {};

export function initStore(newsChanged: () => void) {
  onNewsChanged = newsChanged;
}

/** Checks the copy of the add-ons against what is installed. Called once at start. */
export async function syncOnStart() {
  try {
    if (syncAddons(await api.addonsList())) location.reload();
  } catch {
    /* the add-ons stay as they were */
  }
}

function dialog(): HTMLDialogElement {
  let dlg = document.getElementById("dlg-store") as HTMLDialogElement | null;
  if (!dlg) {
    dlg = h("dialog", { id: "dlg-store", class: "wide store" }) as HTMLDialogElement;
    document.body.append(dlg);
  }
  return dlg;
}

/** After an install, removal or switch: keep the copy up to date and show the change. */
function applied(list: InstalledAddon[], note: string) {
  const reload = syncAddons(list);
  onNewsChanged();
  if (reload) {
    location.reload();
    return;
  }
  toast(note);
  void openStore();
}

function size(n: number): string {
  return n < 1024 * 1024 ? `${Math.max(1, Math.round(n / 1024))} kB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
}

function newer(a: string, b: string): boolean {
  const p = (v: string) => v.split(".").map(Number);
  const [x, y] = [p(a), p(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

export async function openStore() {
  const dlg = dialog();
  clear(dlg);
  const err = h("div", { class: "error" });
  const body = h("div", { class: "store-body" }, h("p", { class: "sub" }, t("Loading …")));
  dlg.append(
    h("h2", {}, t("Add-ons")),
    h(
      "p",
      { class: "sub" },
      t("Add-ons give the app more languages and news sources. Everyone gets them from the same store, so all players have the same app. They contain only text and settings, never programs, and the app checks that each one is signed by PaperTrade League and has not been changed."),
    ),
    body,
    err,
    h("div", { class: "dlg-buttons" }, h("button", { type: "button", class: "primary", onclick: () => dlg.close() }, t("Close"))),
  );
  if (!dlg.open) dlg.showModal();

  let installed: InstalledAddon[] = [];
  let items: CatalogItem[] = [];
  let note: string | null = null;
  try {
    const [inst, cat] = await Promise.all([api.addonsList(), api.addonsCatalog()]);
    installed = inst;
    items = cat.items;
    if (cat.error) note = t("The online store could not be reached, so only the add-ons that come with the app are shown.");
  } catch (e) {
    clear(body);
    body.append(h("p", { class: "error" }, String(e)));
    return;
  }
  // Installed add-ons that are no longer in the store are listed too, so they can be removed.
  const all = new Map<string, { item: CatalogItem | null; have: InstalledAddon | null }>();
  for (const i of items) all.set(i.id, { item: i, have: null });
  for (const a of installed) all.set(a.id, { item: all.get(a.id)?.item ?? null, have: a });

  clear(body);
  if (note) body.append(h("p", { class: "sub fine" }, note));
  for (const [kind, title] of [["language", t("Languages")], ["news", t("News")]] as const) {
    const rows = [...all.values()].filter((x) => (x.item?.kind ?? x.have?.kind) === kind);
    body.append(h("h3", {}, title));
    if (!rows.length) {
      body.append(h("p", { class: "sub fine" }, t("None yet.")));
      continue;
    }
    for (const r of rows) body.append(card(r.item, r.have, err));
  }
}

function card(item: CatalogItem | null, have: InstalledAddon | null, err: HTMLElement): HTMLElement {
  const a = (have ?? item)!;
  const busy = (b: HTMLButtonElement, run: () => Promise<void>) => {
    b.addEventListener("click", async () => {
      err.textContent = "";
      const label = b.textContent;
      b.disabled = true;
      b.textContent = t("Working …");
      try {
        await run();
      } catch (e) {
        err.textContent = String(e);
        b.disabled = false;
        b.textContent = label;
      }
    });
    return b;
  };
  const buttons: HTMLElement[] = [];
  const update = have && item && newer(item.version, have.version);
  if (!have || update) {
    buttons.push(
      busy(h("button", { type: "button", class: "primary small" }, update ? t("Update to {v}", { v: item!.version }) : t("Install")), async () =>
        applied(await api.addonInstall(a.id), t("{name} is installed.", { name: a.name })),
      ),
    );
  }
  if (have?.kind === "language") {
    const code = String(have.content.code);
    if (code === lang) buttons.push(h("span", { class: "badge ok" }, t("In use")));
    else buttons.push(h("button", { type: "button", class: "small", onclick: () => setLanguage(code) }, t("Use {name}", { name: have.name })));
  }
  if (have?.kind === "news") {
    const on = have.enabled;
    buttons.push(
      busy(h("button", { type: "button", class: "small" }, on ? t("Turn off") : t("Turn on")), async () =>
        applied(await api.addonEnable(have.id, !on), on ? t("{name} is turned off.", { name: have.name }) : t("{name} is turned on.", { name: have.name })),
      ),
    );
  }
  if (have) {
    buttons.push(
      busy(h("button", { type: "button", class: "small" }, t("Remove")), async () => {
        if (have.kind === "language" && String(have.content.code) === lang) setLanguageLater();
        applied(await api.addonRemove(have.id), t("{name} is removed.", { name: have.name }));
      }),
    );
  }
  const state = !have
    ? null
    : have.kind === "news"
      ? h("span", { class: `badge ${have.enabled ? "ok" : ""}` }, have.enabled ? t("On") : t("Off"))
      : h("span", { class: "badge" }, t("Installed"));
  return h(
    "div",
    { class: "store-card" },
    h(
      "div",
      { class: "store-text" },
      h("div", { class: "store-title" }, h("b", {}, a.name), h("span", { class: "sub" }, `${a.version}${item && !have ? ` · ${size(item.size)}` : ""}`), state),
      h("p", {}, a.description),
      h("span", { class: "sub fine" }, t("By {author} · signed and checked", { author: a.author })),
    ),
    h("div", { class: "store-actions" }, ...buttons),
  );
}

/** Removing the language in use: go back to English when the window is drawn again. */
function setLanguageLater() {
  try {
    localStorage.setItem("ptl.lang", "en");
  } catch {
    /* private mode */
  }
}
