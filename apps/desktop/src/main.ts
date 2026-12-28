import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  buildRows,
  formatAge,
  formatCountdown,
  formatPercent,
  pillRows,
  text,
  untilNextMinute,
  type DataRow,
  type Key,
  type Lang,
  type Level,
  type Row,
  type Snapshot,
} from "./view.ts";

interface HudState {
  lang: Lang;
  material: "frosted" | "native";
  platform: "windows" | "macos";
  pinned: boolean;
  providers: string[];
  snapshots: Snapshot[];
}

const HUD_WIDTH = 224;
const PILL_WIDTH = 142;
const PILL_HEIGHT = 26;
const DRAG_THRESHOLD = 4;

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
let pill = false;
let sentSize = "";
let minuteTimer: number | undefined;

function lang(): Lang {
  return hud?.lang ?? "en";
}

function t(key: Key, value = ""): string {
  return text(lang(), key, value);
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

function levelWord(level: Level): string {
  return level === "normal" ? "" : t(`level.${level}` as Key);
}

function dataRow(row: DataRow, now: number): HTMLElement {
  const el = document.createElement("div");
  el.className = `row level-${row.level}${row.stale ? " stale" : ""}`;
  el.setAttribute("role", "listitem");
  const mark = span("mark");
  if (row.level !== "normal") mark.append(icon(row.level));
  else if (row.stale) mark.append(icon("stale"));
  const remaining = row.resetsAt !== null && row.resetsAt > now ? row.resetsAt - now : null;
  const age = row.observedAt !== null ? formatAge(now - row.observedAt) : "";
  const time = row.stale
    ? t("ui.ago", age)
    : remaining !== null
      ? formatCountdown(remaining)
      : "—";
  const bar = span("bar");
  const fill = span("fill");
  fill.style.setProperty("--fill", `${row.percent}%`);
  bar.append(fill);
  el.append(
    mark,
    span("name", row.name),
    span("label", row.label),
    span("pct", formatPercent(row.percent)),
    span("time", time),
    bar,
  );
  const parts = [
    `${row.name} ${row.label} ${formatPercent(row.percent)}`,
    levelWord(row.level),
    remaining !== null ? t("ui.resets", formatCountdown(remaining)) : "",
    row.stale ? t("ui.updated", age) : "",
    row.stale && row.trouble ? row.trouble : "",
  ].filter(Boolean);
  el.title = parts.join(" · ");
  el.setAttribute("aria-label", el.title);
  return el;
}

function noteRow(name: string, reason: Key, trouble: string | null): HTMLElement {
  const el = document.createElement("div");
  el.className = "row note";
  el.setAttribute("role", "listitem");
  const mark = span("mark");
  mark.append(icon("note"));
  el.append(mark, span("name", name), span("reason", t(reason)));
  el.title = [name, t(reason), trouble ?? ""].filter(Boolean).join(" · ");
  el.setAttribute("aria-label", el.title);
  return el;
}

function hintRow(key: Key): HTMLElement {
  const el = document.createElement("div");
  el.className = "row hint";
  el.setAttribute("role", "listitem");
  el.append(span("reason", t(key)));
  return el;
}

function currentRows(): Row[] {
  return buildRows([...snaps.values()], order ?? []);
}

function render(): void {
  const now = Date.now();
  const rows = currentRows();
  root.classList.toggle("is-pill", pill);
  panelEl.hidden = pill;
  pillEl.hidden = !pill;
  if (pill) {
    const top = pillRows(rows);
    pillEl.replaceChildren();
    if (top.length === 0) pillEl.append(span("pill-item", "—"));
    top.forEach((r, i) => {
      if (i > 0) pillEl.append(span("pill-sep", "·"));
      const item = span(`pill-item level-${r.level}${r.stale ? " stale" : ""}`);
      if (r.level !== "normal") item.append(icon(r.level));
      item.append(document.createTextNode(`${r.short} ${formatPercent(r.percent)}`));
      pillEl.append(item);
    });
    const summary = top.map((r) => `${r.name} ${r.label} ${formatPercent(r.percent)}`).join(" · ");
    pillEl.title = [t("ui.expand"), summary].filter(Boolean).join(" · ");
    pillEl.setAttribute("aria-label", pillEl.title);
  } else {
    const children: HTMLElement[] = rows.map((r) =>
      r.kind === "data" ? dataRow(r, now) : noteRow(r.name, r.reason, r.trouble),
    );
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

function syncSize(): void {
  const width = pill ? PILL_WIDTH : HUD_WIDTH;
  const height = pill ? PILL_HEIGHT : Math.ceil(root.getBoundingClientRect().height);
  const key = `${width}x${height}`;
  if (key === sentSize || height <= 0) return;
  sentSize = key;
  void invoke("resize_hud", { width, height });
}

function scheduleMinute(): void {
  window.clearTimeout(minuteTimer);
  minuteTimer = window.setTimeout(() => {
    render();
    scheduleMinute();
  }, untilNextMinute(Date.now()) + 25);
}

function setPinned(on: boolean): void {
  if (hud) hud.pinned = on;
  pinBtn.setAttribute("aria-pressed", String(on));
  pinBtn.classList.toggle("on", on);
}

function labelButtons(platform: HudState["platform"]): void {
  const labels: [string, Key][] = [
    ["b-pin", "ui.pin"],
    ["b-pill", "ui.pill"],
    ["b-hide", platform === "macos" ? "ui.hide.menubar" : "ui.hide.tray"],
    ["b-refresh", "ui.refresh"],
  ];
  for (const [id, key] of labels) {
    const btn = byId<HTMLButtonElement>(id);
    btn.title = t(key);
    btn.setAttribute("aria-label", t(key));
  }
}

let press: { x: number; y: number; id: number } | null = null;
let dragging = false;
let frame = 0;
let suppressClick = false;

function onPointerDown(e: PointerEvent): void {
  if (e.button !== 0) return;
  press = { x: e.screenX, y: e.screenY, id: e.pointerId };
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
    void invoke("drag_start");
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
  void invoke("drag_move").then(() => invoke("drag_end"));
}


function wire(): void {
  root.addEventListener("pointerdown", onPointerDown);
  root.addEventListener("pointermove", onPointerMove);
  root.addEventListener("pointerup", onPointerUp);
  root.addEventListener("pointercancel", onPointerUp);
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
  pinBtn.addEventListener("click", () => void invoke("set_pinned", { pinned: !(hud?.pinned ?? true) }));
  byId("b-pill").addEventListener("click", () => {
    pill = true;
    render();
  });
  byId("b-hide").addEventListener("click", () => void invoke("hide_hud"));
  byId("b-refresh").addEventListener("click", () => void invoke("refresh"));
  pillEl.addEventListener("click", () => {
    pill = false;
    render();
  });
  document.addEventListener("contextmenu", (e) => e.preventDefault());
  new ResizeObserver(() => syncSize()).observe(root);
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
  await listen<boolean>("pinned", (e) => setPinned(e.payload));
  hud = await invoke<HudState>("hud_state");
  order ??= hud.providers;
  for (const s of hud.snapshots) if (!snaps.has(s.provider)) snaps.set(s.provider, s);
  document.documentElement.lang = hud.lang;
  document.documentElement.classList.add(`material-${hud.material}`, `platform-${hud.platform}`);
  labelButtons(hud.platform);
  setPinned(hud.pinned);
  render();
  scheduleMinute();
}

void start();
