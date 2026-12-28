import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyTheme } from "./theme.ts";
import {
  buildRows,
  formatAge,
  formatCountdown,
  formatFull,
  formatPercent,
  formatReset,
  headerCells,
  hintText,
  liveOutlook,
  outlookCell,
  outlookNote,
  pillRows,
  shownPercent,
  text,
  untilNextMinute,
  wantsHover,
  type Config,
  type DataRow,
  type Key,
  type Lang,
  type Level,
  type NoteRow,
  type Side,
  type Snapshot,
} from "./view.ts";

interface HudState {
  lang: Lang;
  material: "frosted" | "native";
  platform: "windows" | "macos";
  providers: string[];
  snapshots: Snapshot[];
  config: Config;
}

const HUD_WIDTH = 252;
const PILL_WIDTH = 142;
const PILL_HEIGHT = 26;
const DRAG_THRESHOLD = 4;
const LEAVE_DELAY = 150;

const ICONS: Record<Level | "note" | "stale", string[]> = {
  normal: [],
  warn: ["M5 1.4 9 8.6H1z", "M5 4.2v1.9", "M5 7.3v.05"],
  danger: ["M5 1a4 4 0 1 1 0 8 4 4 0 1 1 0-8", "M5 3v2.4", "M5 7v.05"],
  blocked: ["M2.25 4.75h5.5v4.25h-5.5z", "M3.5 4.75V3.4a1.5 1.5 0 0 1 3 0v1.35"],
  note: ["M5 1a4 4 0 1 1 0 8 4 4 0 1 1 0-8", "M3.6 3.6l2.8 2.8", "M6.4 3.6 3.6 6.4"],
  stale: ["M5 1a4 4 0 1 1 0 8 4 4 0 1 1 0-8", "M5 2.9V5l1.4 1"],
};

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) throw new Error(`missing #${id}`);
  return el as T;
}

const root = byId<HTMLDivElement>("app");
const rowsEl = byId<HTMLDivElement>("rows");
const pillEl = byId<HTMLButtonElement>("pill");
const panelEl = byId<HTMLDivElement>("panel");
const statusEl = byId<HTMLSpanElement>("status");
const pinBtn = byId<HTMLButtonElement>("b-pin");

const snaps = new Map<string, Snapshot>();
let hud: HudState | null = null;
let order: string[] | null = null;
let band: Side | null = null;
let sentSize = "";
let resized: Promise<unknown> = Promise.resolve();
let minuteTimer: number | undefined;
let leaveTimer: number | undefined;
let inside = false;

function lang(): Lang {
  return hud?.lang ?? "en";
}

function t(key: Key, ...values: string[]): string {
  return text(lang(), key, ...values);
}

function pill(): boolean {
  return hud?.config.pill ?? false;
}

const iconCache = new Map<string, HTMLTemplateElement>();

function icon(kind: keyof typeof ICONS): Node {
  let tpl = iconCache.get(kind);
  if (!tpl) {
    tpl = document.createElement("template");
    const paths = ICONS[kind].map((d) => `<path d="${d}"/>`).join("");
    tpl.innerHTML = `<svg viewBox="0 0 10 10" aria-hidden="true">${paths}</svg>`;
    iconCache.set(kind, tpl);
  }
  return tpl.content.cloneNode(true);
}

function span(cls: string, content = ""): HTMLSpanElement {
  const el = document.createElement("span");
  el.className = cls;
  el.textContent = content;
  return el;
}

function cell(cls: string, content = ""): HTMLSpanElement {
  const el = span(cls, content);
  el.setAttribute("role", "cell");
  return el;
}

function levelWord(level: Level): string {
  return level === "normal" ? "" : t(`level.${level}` as Key);
}

function headRow(): HTMLElement {
  const el = document.createElement("div");
  el.className = "row head";
  el.setAttribute("role", "row");
  const display = hud?.config.display ?? "used";
  const names = headerCells(lang(), display);
  const cells = [span("mark"), ...["name", "label", "pct", "time", "out"].map((cls, i) => span(cls, names[i]))];
  cells[0].setAttribute("aria-label", t("ui.col.status"));
  for (const c of cells) c.setAttribute("role", "columnheader");
  el.append(...cells);
  return el;
}

function dataRow(row: DataRow, now: number): HTMLElement {
  const config = hud?.config;
  const display = config?.display ?? "used";
  const format = config?.resetFormat ?? "countdown";
  const el = document.createElement("div");
  const outlook = liveOutlook(row.outlook, row.runsOutAt, now);
  el.className = `row data level-${row.level}${row.stale ? " stale" : ""}${row.cont ? " cont" : ""} outlook-${outlook}`;
  el.setAttribute("role", "row");
  const mark = cell("mark");
  if (row.level !== "normal") mark.append(icon(row.level));
  else if (row.stale && !row.cont) mark.append(icon("stale"));
  const future = row.resetsAt !== null && row.resetsAt > now ? row.resetsAt : null;
  const age = row.observedAt !== null ? formatAge(now - row.observedAt) : "";
  const time = row.stale && !row.cont ? t("ui.ago", age) : future !== null ? formatReset(lang(), future, now, format) : "—";
  const shown = shownPercent(row.percent, display);
  const bar = span("bar");
  bar.setAttribute("aria-hidden", "true");
  const fill = span("fill");
  fill.style.setProperty("--fill", `${shown}%`);
  bar.append(fill);
  el.append(
    mark,
    cell("name", row.cont ? "" : row.name),
    cell("label", row.label),
    cell("pct", formatPercent(shown)),
    cell("time", time),
    cell("out", outlookCell(lang(), row.outlook, row.runsOutAt, now)),
    bar,
  );
  const amount = t(display === "remaining" ? "ui.left" : "ui.used", formatPercent(shown));
  const reset =
    future === null
      ? ""
      : format === "datetime"
        ? t("ui.resetsAt", formatFull(lang(), future))
        : t("ui.resets", formatCountdown(future - now));
  const parts = [
    `${row.name} ${row.label} ${amount}`,
    levelWord(row.level),
    row.instead ? t("ui.instead", row.instead, row.label) : "",
    reset,
    outlookNote(lang(), row.outlook, row.runsOutAt, row.resetsAt, now),
    row.stale ? t("ui.updated", age) : "",
    row.stale && row.trouble ? row.trouble : "",
    row.stale ? hintText(lang(), row.hint) : "",
  ].filter(Boolean);
  el.title = parts.join(" · ");
  el.setAttribute("aria-label", el.title);
  return el;
}

function noteRow(row: NoteRow): HTMLElement {
  const el = document.createElement("div");
  el.className = "row note";
  el.setAttribute("role", "row");
  const mark = cell("mark");
  mark.append(icon("note"));
  el.append(mark, cell("name", row.name), cell("reason", t(row.reason)));
  el.title = [row.name, t(row.reason), hintText(lang(), row.hint), row.trouble ?? ""]
    .filter(Boolean)
    .join(" · ");
  el.setAttribute("aria-label", el.title);
  return el;
}

function hintRow(key: Key): HTMLElement {
  const el = document.createElement("div");
  el.className = "row hint";
  el.setAttribute("role", "row");
  el.append(cell("reason", t(key)));
  return el;
}

function render(): void {
  const now = Date.now();
  const config = hud?.config;
  const isPill = pill();
  root.classList.toggle("is-pill", isPill);
  panelEl.hidden = isPill;
  pillEl.hidden = !isPill;
  if (isPill) {
    const top = pillRows(buildRows([...snaps.values()], order ?? [], "headline"));
    const display = config?.display ?? "used";
    pillEl.replaceChildren();
    if (top.length === 0) pillEl.append(span("pill-item", "—"));
    top.forEach((r, i) => {
      if (i > 0) pillEl.append(span("pill-sep", "·"));
      const item = span(`pill-item level-${r.level}${r.stale ? " stale" : ""}`);
      if (r.level !== "normal") item.append(icon(r.level));
      item.append(document.createTextNode(`${r.short} ${formatPercent(shownPercent(r.percent, display))}`));
      pillEl.append(item);
    });
    const summary = top
      .map((r) => `${r.name} ${r.label} ${formatPercent(shownPercent(r.percent, display))}`)
      .join(" · ");
    pillEl.title = [t("ui.expand"), summary].filter(Boolean).join(" · ");
    pillEl.setAttribute("aria-label", pillEl.title);
  } else {
    const rows = buildRows([...snaps.values()], order ?? [], config?.layout);
    const children: HTMLElement[] = rows.map((r) => (r.kind === "data" ? dataRow(r, now) : noteRow(r)));
    if (rows.some((r) => r.kind === "data")) children.unshift(headRow());
    if (children.length === 0) {
      const reported = (order ?? []).every((p) => snaps.has(p));
      children.push(hintRow(reported ? "ui.none" : "ui.loading"));
    }
    rowsEl.replaceChildren(...children);
  }
  const latest = Math.max(0, ...[...snaps.values()].map((s) => s.observedAt ?? 0));
  statusEl.textContent = latest > 0 ? t("ui.updated", formatAge(now - latest)) : "";
  syncSize();
}

function syncSize(force = false): void {
  const isPill = pill();
  const width = isPill ? PILL_WIDTH : HUD_WIDTH;
  const height = isPill ? PILL_HEIGHT : Math.ceil(panelEl.getBoundingClientRect().height);
  const key = `${width}x${height}:${band ?? ""}`;
  if ((!force && key === sentSize) || height <= 0) return;
  sentSize = key;
  resized = invoke("resize_hud", { width, height });
}

function setBand(side: Side | null): void {
  band = side;
  if (side) root.dataset.band = side;
  root.classList.toggle("expanded", side !== null);
  syncSize(true);
}

async function hover(now: boolean): Promise<void> {
  const side = await invoke<Side | null>("hover_hud", { inside: now });
  setBand(side);
  if (!now && side !== null && !inside) {
    window.clearTimeout(leaveTimer);
    leaveTimer = window.setTimeout(() => void hover(false), LEAVE_DELAY);
  }
}

function scheduleMinute(): void {
  window.clearTimeout(minuteTimer);
  minuteTimer = window.setTimeout(() => {
    render();
    scheduleMinute();
  }, untilNextMinute(Date.now()) + 25);
}

function labelButtons(platform: HudState["platform"]): void {
  const labels: [string, Key][] = [
    ["b-pin", "ui.pin"],
    ["b-pill", "ui.pill"],
    ["b-hide", platform === "macos" ? "ui.hide.menubar" : "ui.hide.tray"],
    ["b-refresh", "ui.refresh"],
    ["b-settings", "ui.settings"],
  ];
  for (const [id, key] of labels) {
    const btn = byId<HTMLButtonElement>(id);
    btn.title = t(key);
    btn.setAttribute("aria-label", t(key));
  }
  rowsEl.setAttribute("aria-label", t("ui.table"));
}

function applyConfig(next: Config, nextLang: Lang): void {
  if (!hud) return;
  const wasPill = hud.config.pill;
  hud.config = next;
  hud.lang = nextLang;
  applyTheme(next.appearance, next.highContrast, hud.platform, nextLang);
  labelButtons(hud.platform);
  pinBtn.setAttribute("aria-pressed", String(next.pinned));
  pinBtn.classList.toggle("on", next.pinned);
  if (next.pill !== wasPill && next.pill) {
    band = null;
    root.classList.remove("expanded");
  }
  render();
  if (wasPill && !next.pill) {
    void resized.then(() => {
      if (wantsHover(inside, band, dragging, pill())) void hover(true);
    });
  }
}

let press: { x: number; y: number; clientX: number; clientY: number; id: number } | null = null;
let dragging = false;
let frame = 0;
let suppressClick = false;

function onPointerDown(e: PointerEvent): void {
  if (e.button !== 0) return;
  press = { x: e.screenX, y: e.screenY, clientX: e.clientX, clientY: e.clientY, id: e.pointerId };
  dragging = false;
  suppressClick = false;
}

function onPointerMove(e: PointerEvent): void {
  if (!press || e.pointerId !== press.id) return;
  if (!dragging) {
    if (Math.hypot(e.screenX - press.x, e.screenY - press.y) < DRAG_THRESHOLD) return;
    dragging = true;
    root.setPointerCapture(e.pointerId);
    root.classList.add("dragging");
    void invoke("drag_start", { x: press.clientX, y: press.clientY });
  }
  if (frame === 0) {
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (dragging) void invoke("drag_move");
    });
  }
}

function onPointerUp(e: PointerEvent): void {
  if (!press || e.pointerId !== press.id) return;
  press = null;
  if (!dragging) return;
  dragging = false;
  suppressClick = true;
  if (frame !== 0) {
    cancelAnimationFrame(frame);
    frame = 0;
  }
  root.classList.remove("dragging");
  if (root.hasPointerCapture(e.pointerId)) root.releasePointerCapture(e.pointerId);
  void invoke("drag_move")
    .then(() => invoke<Side | null>("drag_end"))
    .then((side) => setBand(side));
}

function wire(): void {
  root.addEventListener("pointerdown", onPointerDown);
  root.addEventListener("pointermove", onPointerMove);
  root.addEventListener("pointerup", onPointerUp);
  root.addEventListener("pointercancel", onPointerUp);
  document.documentElement.addEventListener("pointerenter", () => {
    inside = true;
    window.clearTimeout(leaveTimer);
    if (wantsHover(inside, band, dragging, pill())) void hover(true);
  });
  document.documentElement.addEventListener("pointerleave", () => {
    inside = false;
    window.clearTimeout(leaveTimer);
    leaveTimer = window.setTimeout(() => void hover(false), LEAVE_DELAY);
  });
  root.addEventListener(
    "click",
    (e) => {
      if (suppressClick) {
        suppressClick = false;
        e.stopPropagation();
        e.preventDefault();
      }
    },
    true,
  );
  pinBtn.addEventListener("click", () => void invoke("set_pinned", { pinned: !(hud?.config.pinned ?? true) }));
  byId("b-pill").addEventListener("click", () => void invoke("set_pill", { pill: true }));
  byId("b-hide").addEventListener("click", () => void invoke("hide_hud"));
  byId("b-refresh").addEventListener("click", () => void invoke("refresh"));
  byId("b-settings").addEventListener("click", () => void invoke("open_settings"));
  pillEl.addEventListener("click", () => void invoke("set_pill", { pill: false }));
  document.addEventListener("contextmenu", (e) => e.preventDefault());
  new ResizeObserver(() => syncSize()).observe(panelEl);
}

async function start(): Promise<void> {
  wire();
  await listen<Snapshot>("snapshot", (e) => {
    snaps.set(e.payload.provider, e.payload);
    render();
  });
  await listen<{ providers: string[]; snapshots: Snapshot[] }>("lineup", (e) => {
    order = e.payload.providers;
    snaps.clear();
    for (const s of e.payload.snapshots) snaps.set(s.provider, s);
    render();
  });
  await listen<{ lang: Lang; config: Config }>("config", (e) => applyConfig(e.payload.config, e.payload.lang));
  await listen("hidden", () => {
    inside = false;
    window.clearTimeout(leaveTimer);
    setBand(null);
  });
  hud = await invoke<HudState>("hud_state");
  order ??= hud.providers;
  for (const s of hud.snapshots) if (!snaps.has(s.provider)) snaps.set(s.provider, s);
  document.documentElement.classList.add(`material-${hud.material}`);
  applyConfig(hud.config, hud.lang);
  scheduleMinute();
}

void start();
