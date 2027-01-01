import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyAccessibility, applyTheme, onPaint, solidForced, type Accessibility } from "./theme.ts";
import {
  alertNote,
  alertOf,
  backgroundTint,
  blockedNote,
  buildRows,
  canDrag,
  detailOf,
  fitPill,
  formatAge,
  formatCountdown,
  formatFull,
  formatPercent,
  formatReset,
  hasOutlook,
  headerCells,
  hintText,
  isUrgent,
  liveOutlook,
  needsStrongInk,
  outlookCell,
  outlookNote,
  paceNote,
  pillItems,
  refreshControl,
  rowColumns,
  shownPaceMark,
  shownPercent,
  spanOf,
  sparkPath,
  text,
  toneOf,
  toneWord,
  untilNextMinute,
  wantsHover,
  type Config,
  type DataRow,
  type Detail,
  type DetailTrend,
  type DetailWindow,
  type Key,
  type Lang,
  type NoteRow,
  type PillItem,
  type Side,
  type Snapshot,
  type Tone,
} from "./view.ts";

interface HudState {
  lang: Lang;
  material: "frosted" | "native";
  platform: "windows" | "macos";
  providers: string[];
  snapshots: Snapshot[];
  config: Config;
  accessibility?: Accessibility;
}

const HUD_WIDTH = 264;
const PILL_HEIGHT = 28;
const DRAG_THRESHOLD = 4;
const STAR_WIDTH = 12;
const LEAVE_DELAY = 150;
const FILL_MOTION = 200;
const FEEDBACK_OK = 1500;
const FEEDBACK_ERROR = 4000;

const ICONS: Record<Exclude<Tone, "normal"> | "note" | "stale" | "urgent" | "star", string[]> = {
  warn: ["M5 1.4 9 8.6H1z", "M5 4.2v1.9", "M5 7.3v.05"],
  danger: ["M5 1a4 4 0 1 1 0 8 4 4 0 1 1 0-8", "M5 3v2.4", "M5 7v.05"],
  blocked: ["M2.25 4.75h5.5v4.25h-5.5z", "M3.5 4.75V3.4a1.5 1.5 0 0 1 3 0v1.35"],
  reset: ["M2.25 5.25 4.25 7.25 7.75 3"],
  note: ["M5 1a4 4 0 1 1 0 8 4 4 0 1 1 0-8", "M3.6 3.6l2.8 2.8", "M6.4 3.6 3.6 6.4"],
  stale: ["M5 1a4 4 0 1 1 0 8 4 4 0 1 1 0-8", "M5 2.9V5l1.4 1"],
  urgent: ["M5 1.5v4.25", "M5 8.25v.05"],
  star: ["M5 0.8 6.12 3.86 9.37 3.98 6.81 5.99 7.7 9.12 5 7.3 2.3 9.12 3.19 5.99 0.63 3.98 3.88 3.86z"],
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
let room = Number.POSITIVE_INFINITY;
let pillWidth = 0;
const fills = new Map<string, number>();
const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)");
let minuteTimer: number | undefined;
let leaveTimer: number | undefined;
let inside = false;
let expanded: string | null = null;
let seen: string | null = null;
let feedback: { provider: string; text: string; error: boolean } | null = null;
let feedbackTimer: number | undefined;
let refreshing = false;

function lang(): Lang {
  return hud?.lang ?? "en";
}

function t(key: Key, ...values: string[]): string {
  return text(lang(), key, ...values);
}

function pill(): boolean {
  return hud?.config.pill ?? false;
}

function ghost(): boolean {
  return hud?.config.clickThrough ?? false;
}

function paintTint(): void {
  const hovered = !ghost() && (inside || band !== null);
  const chosen = hud?.config.backgroundOpacity;
  const solid = solidForced();
  const tint = backgroundTint(chosen, solid, hovered);
  const el = document.documentElement;
  el.classList.toggle("strong-ink", needsStrongInk(chosen, solid));
  el.classList.toggle("tinted", tint !== null);
  if (tint === null) el.style.removeProperty("--tint");
  else el.style.setProperty("--tint", `${tint}%`);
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
  const tone = toneOf(row.level, row.resetSeenAt, now);
  const shows = hasOutlook(row.window);
  const urgent = shows && isUrgent(row.outlook, row.runsOutAt, row.urgentAt, now);
  const outlook = shows ? ` outlook-${liveOutlook(row.outlook, row.runsOutAt, now)}` : "";
  el.dataset.provider = row.provider;
  el.className = `row data tone-${tone} span-${spanOf(row.window)}${row.stale ? " stale" : ""}${row.cont ? " cont" : ""}${outlook}${urgent ? " urgent" : ""}${row.alert ? ` alert-${row.alert}` : ""}`;
  el.setAttribute("role", "row");
  const mark = cell("mark");
  if (tone !== "normal") mark.append(icon(tone));
  else if (row.stale && !row.cont) mark.append(icon("stale"));
  else mark.append(span("dot"));
  const future = row.resetsAt !== null && row.resetsAt > now ? row.resetsAt : null;
  const age = row.observedAt !== null ? formatAge(now - row.observedAt) : "";
  const time = row.stale && !row.cont ? t("ui.ago", age) : future !== null ? formatReset(lang(), future, now, format) : "—";
  const shown = shownPercent(row.percent, display);
  const bar = span("bar");
  bar.setAttribute("aria-hidden", "true");
  const fill = span("fill");
  showFill(fill, `${row.provider}:${row.cont ? 1 : 0}`, shown);
  bar.append(fill);
  const paceAt = shownPaceMark(row.paceExpectedPercent, display);
  const pace = span("pace");
  pace.setAttribute("aria-hidden", "true");
  if (paceAt !== null) {
    const mark = span("pace-mark");
    mark.style.setProperty("--pace", `${paceAt}%`);
    pace.append(mark);
  }
  const name = cell("name");
  if (!row.cont) {
    if (row.recommendedNext) {
      name.classList.add("has-star");
      const star = span("star");
      star.append(icon("star"));
      name.append(span("name-text", row.name), star);
    } else {
      name.textContent = row.name;
    }
  }
  const out = cell("out");
  if (urgent) out.append(icon("urgent"));
  if (shows) out.append(document.createTextNode(outlookCell(lang(), row.outlook, row.runsOutAt, now)));
  el.append(mark, name, cell("label", row.label), cell("pct", formatPercent(shown)), cell("time", time), out, bar, pace);
  const amount = t(display === "remaining" ? "ui.left" : "ui.used", formatPercent(shown));
  const reset =
    future === null
      ? ""
      : format === "datetime"
        ? t("ui.resetsAt", formatFull(lang(), future))
        : t("ui.resets", formatCountdown(future - now));
  const parts = [
    `${row.name} ${row.label} ${amount}`,
    row.cont ? "" : alertNote(lang(), row.alert),
    row.recommendedNext ? t("ui.recommended") : "",
    toneWord(lang(), tone),
    row.cont ? "" : blockedNote(lang(), snaps.get(row.provider)?.blockedBy, now),
    row.instead ? t("ui.instead", row.instead, row.label) : "",
    reset,
    shows ? outlookNote(lang(), row.outlook, row.runsOutAt, row.resetsAt, now) : "",
    paceNote(lang(), row.paceExpectedPercent, display),
    row.stale ? t("ui.updated", age) : "",
    row.stale && row.trouble ? row.trouble : "",
    row.stale ? hintText(lang(), row.hint) : "",
  ].filter(Boolean);
  el.title = parts.join(" · ");
  el.setAttribute("aria-label", el.title);
  return el;
}

function showFill(fill: HTMLElement, key: string, shown: number): void {
  const before = fills.get(key);
  fills.set(key, shown);
  fill.style.setProperty("--fill", `${shown}%`);
  if (before === undefined || before === shown || reduceMotion.matches || document.documentElement.classList.contains("reduce-motion")) return;
  fill.animate([{ width: `${before}%` }, { width: `${shown}%` }], { duration: FILL_MOTION, easing: "ease-out" });
}

function noteRow(row: NoteRow): HTMLElement {
  const el = document.createElement("div");
  el.className = `row note${row.alert ? ` alert-${row.alert}` : ""}`;
  el.dataset.provider = row.provider;
  el.setAttribute("role", "row");
  const mark = cell("mark");
  mark.append(icon("note"));
  el.append(mark, cell("name", row.name), cell("reason", t(row.reason)));
  el.title = [row.name, alertNote(lang(), row.alert), t(row.reason), hintText(lang(), row.hint), row.trouble ?? ""]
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

function errorText(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  try {
    return JSON.stringify(err);
  } catch {
    return String(err);
  }
}

function collapse(): void {
  expanded = null;
  feedback = null;
  window.clearTimeout(feedbackTimer);
}

function showFeedback(provider: string, message: string, error: boolean): void {
  window.clearTimeout(feedbackTimer);
  feedback = { provider, text: message, error };
  render();
  feedbackTimer = window.setTimeout(() => {
    feedback = null;
    render();
  }, error ? FEEDBACK_ERROR : FEEDBACK_OK);
}

function act(provider: string, run: Promise<unknown>, done: string | null): void {
  run.then(
    () => {
      if (done !== null) showFeedback(provider, done, false);
    },
    (err: unknown) => showFeedback(provider, t("ui.detail.failed", errorText(err)), true),
  );
}

function actionButton(label: Key, onClick: () => void): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "detail-btn";
  btn.textContent = t(label);
  btn.addEventListener("click", onClick);
  return btn;
}

let svgSpace: string | null = null;

function svgNamespace(): string | null {
  if (svgSpace === null) {
    const tpl = document.createElement("template");
    tpl.innerHTML = "<svg></svg>";
    svgSpace = tpl.content.firstElementChild?.namespaceURI ?? null;
  }
  return svgSpace;
}

function shape(tag: string, attributes: Record<string, string>): SVGElement {
  const el = document.createElementNS(svgNamespace(), tag) as SVGElement;
  for (const [name, value] of Object.entries(attributes)) el.setAttribute(name, value);
  return el;
}

function sparkline(trend: DetailTrend): SVGElement {
  const label = [trend.label, trend.note].filter(Boolean).join(" · ");
  const svg = shape("svg", { class: "detail-spark", viewBox: "0 0 100 24", preserveAspectRatio: "none", role: "img", "aria-label": label });
  const title = shape("title", {});
  title.textContent = label;
  const [from, to] = trend.even;
  svg.append(
    title,
    shape("path", { class: "even", d: sparkPath([[0, from], [100, to]]) }),
    shape("path", { class: "line", d: sparkPath(trend.points) }),
    shape("path", { class: "dot", d: `${sparkPath(trend.points.slice(-1))}h0` }),
  );
  return svg;
}

function detailWindow(w: DetailWindow, key: string): HTMLElement {
  const el = document.createElement("div");
  const outlook = w.outlook !== null ? ` outlook-${w.outlook}` : "";
  el.className = `detail-win tone-${w.tone} span-${w.span}${outlook}`;
  const line = document.createElement("div");
  line.className = "detail-line";
  const head = span("detail-head");
  head.append(span("label", w.label));
  if (w.trend?.badge) {
    const gap = span(`gap${w.trend.over ? " over" : ""}`, w.trend.badge);
    gap.title = w.trend.note;
    head.append(gap);
  }
  line.append(head, span("pct", formatPercent(w.percent)), span("time", w.reset), span("out", w.outlookText));
  const meter = span("detail-meter");
  meter.setAttribute("aria-hidden", "true");
  const bar = span("detail-bar");
  const fill = span("fill");
  showFill(fill, key, w.percent);
  bar.append(fill);
  meter.append(bar);
  if (w.pace !== null) {
    const mark = span("pace-mark");
    mark.style.setProperty("--pace", `${w.pace}%`);
    meter.append(mark);
  }
  el.append(line, meter);
  if (w.trend && w.trend.points.length > 0) el.append(sparkline(w.trend));
  if (w.amount !== null) el.append(span("detail-amount", w.amount));
  const parts = [w.label, formatPercent(w.percent), w.reset !== "—" ? w.reset : "", w.outlookText !== "—" ? w.outlookText : "", w.amount ?? "", w.trend?.note ?? ""];
  el.setAttribute("aria-label", parts.filter(Boolean).join(" "));
  return el;
}

function detailCard(d: Detail): HTMLElement {
  const el = document.createElement("div");
  el.className = "detail";
  el.setAttribute("role", "group");
  el.setAttribute("aria-label", t("ui.detail", d.name));
  if (d.blocked) {
    const banner = document.createElement("div");
    banner.className = "detail-blocked";
    const mark = span("detail-icon");
    mark.append(icon("blocked"));
    banner.append(mark, span("detail-text", d.blocked));
    el.append(banner);
  }
  if (d.chips.length > 0) {
    const chips = document.createElement("div");
    chips.className = "detail-chips";
    chips.setAttribute("role", "group");
    chips.setAttribute("aria-label", t("ui.detail.groups"));
    for (const chip of d.chips) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `chip${chip.active ? " on" : ""}`;
      btn.textContent = chip.label;
      btn.title = chip.title;
      btn.setAttribute("aria-pressed", String(chip.active));
      btn.addEventListener("click", () => act(d.provider, invoke("set_antigravity_group", { group: chip.group }), null));
      chips.append(btn);
    }
    el.append(chips);
  }
  d.windows.forEach((w, i) => el.append(detailWindow(w, `detail:${d.provider}:${i}`)));
  if (d.observed) el.append(span("detail-observed", d.observed));
  if (d.trouble) {
    const box = document.createElement("div");
    box.className = "detail-trouble";
    box.append(span("detail-reason", d.trouble.reason));
    if (d.trouble.hint) box.append(span("detail-text", d.trouble.hint));
    if (d.trouble.detail) box.append(span("detail-text detail-raw", d.trouble.detail));
    el.append(box);
  }
  const bar = document.createElement("div");
  bar.className = "detail-actions";
  const provider = d.provider;
  bar.append(
    actionButton("ui.detail.copy", () => act(provider, invoke("copy_summary", { provider }), t("ui.detail.copied"))),
    actionButton("ui.detail.retry", () => act(provider, invoke("retry_provider", { provider }), null)),
  );
  if (d.signIn) {
    bar.append(
      actionButton("ui.detail.signIn", () => act(provider, invoke("trigger_login", { provider }), t("ui.detail.signIn.started"))),
    );
  }
  if (d.copyCmd) {
    bar.append(
      actionButton("ui.detail.copyCmd", () => act(provider, invoke("copy_login_command", { provider }), t("ui.detail.copied"))),
    );
  }
  if (d.settings) bar.append(actionButton("ui.detail.settings", () => act(provider, invoke("open_settings"), null)));
  el.append(bar);
  if (feedback?.provider === provider) {
    const msg = span(`detail-msg${feedback.error ? " error" : ""}`, feedback.text);
    msg.setAttribute("role", "status");
    msg.title = feedback.text;
    el.append(msg);
  }
  return el;
}

function textWidth(el: Element): number {
  const range = document.createRange();
  range.selectNodeContents(el);
  return range.getBoundingClientRect().width;
}

function fitColumns(): void {
  const widest = (selector: string, width = textWidth) => Math.max(0, ...[...rowsEl.querySelectorAll(selector)].map(width));
  const columns = rowColumns({
    name: widest(".row:not(.head) > .name", (el) => {
      const starred = el.querySelector(".name-text");
      return starred ? textWidth(starred) + STAR_WIDTH : textWidth(el);
    }),
    label: widest(".row.data > .label"),
    pct: widest(".row.data > .pct"),
    time: widest(".row.data > .time"),
    out: widest(".row.data > .out"),
  });
  for (const key of ["name", "label", "pct", "time"] as const) rowsEl.style.setProperty(`--col-${key}`, `${columns[key]}px`);
}

function render(): void {
  const now = Date.now();
  const config = hud?.config;
  const isPill = pill();
  root.classList.toggle("is-pill", isPill);
  panelEl.hidden = isPill;
  pillEl.hidden = !isPill;
  if (isPill && expanded !== null) collapse();
  if (isPill) {
    renderPill(now);
  } else {
    const rows = buildRows([...snaps.values()], order ?? [], config?.layout);
    const children: HTMLElement[] = rows.map((r) => (r.kind === "data" ? dataRow(r, now) : noteRow(r)));
    const snap = expanded !== null && (order ?? []).includes(expanded) ? snaps.get(expanded) : undefined;
    const last = snap ? rows.map((r) => r.provider).lastIndexOf(snap.provider) : -1;
    if (expanded !== null && last < 0) collapse();
    if (snap && last >= 0) {
      const display = config?.display ?? "used";
      const format = config?.resetFormat ?? "countdown";
      const detail = detailOf(lang(), snap, display, format, now, config?.antigravityGroup ?? null);
      children.splice(last + 1, 0, detailCard(detail));
      for (const child of children) {
        if (child.dataset.provider === snap.provider) child.setAttribute("aria-expanded", "true");
      }
    }
    if (rows.some((r) => r.kind === "data")) children.unshift(headRow());
    if (children.length === 0) {
      const reported = (order ?? []).every((p) => snaps.has(p));
      children.push(hintRow(reported ? "ui.none" : "ui.loading"));
    }
    rowsEl.replaceChildren(...children);
    fitColumns();
  }
  const latest = Math.max(0, ...[...snaps.values()].map((s) => s.observedAt ?? 0));
  statusEl.textContent = latest > 0 ? t("ui.updated", formatAge(now - latest)) : "";
  syncSize();
}

function pillItem(item: PillItem): HTMLElement {
  const el = span(`pill-item${item.tone ? ` tone-${item.tone}` : " none"}${item.span ? ` span-${item.span}` : ""}${item.stale ? " stale" : ""}${item.urgent ? " urgent" : ""}${item.alert ? ` alert-${item.alert}` : ""}`);
  if (item.tone && item.tone !== "normal") el.append(icon(item.tone));
  if (item.span) {
    const label = span("pill-text");
    label.append(span("pill-short", item.short), document.createTextNode(item.text.slice(item.short.length)));
    el.append(label);
  } else {
    el.append(document.createTextNode(item.text));
  }
  if (item.urgent) el.append(icon("urgent"));
  return el;
}

function joined(items: HTMLElement[]): HTMLElement[] {
  return items.flatMap((item, i) => {
    if (i === 0) return [item];
    const sep = span("pill-sep");
    sep.setAttribute("aria-hidden", "true");
    return [sep, item];
  });
}

function renderPill(now: number): void {
  const display = hud?.config.display ?? "used";
  const rows = buildRows([...snaps.values()], order ?? []);
  const items = pillItems(lang(), rows, display, now);
  const alert = alertOf(rows);
  pillEl.classList.toggle("alert-limit", alert === "limit");
  pillEl.classList.toggle("alert-recovered", alert === "recovered");
  const parts = items.length > 0 ? items.map(pillItem) : [span("pill-item", "—")];
  const more = span("pill-item more", `+${Math.max(1, parts.length - 1)}`);
  pillEl.style.width = "";
  pillEl.replaceChildren(...joined([...parts, more]));
  const style = getComputedStyle(pillEl);
  const gap = parseFloat(style.columnGap) || 0;
  const sides = ["paddingLeft", "paddingRight", "borderLeftWidth", "borderRightWidth"] as const;
  const edge = sides.reduce((sum, k) => sum + (parseFloat(style[k]) || 0), 0);
  const dot = pillEl.querySelector(".pill-sep")?.getBoundingClientRect().width ?? 0;
  const fit = fitPill(
    parts.map((p) => p.getBoundingClientRect().width),
    2 * gap + dot,
    more.getBoundingClientRect().width,
    edge,
    room,
  );
  const hidden = parts.length - fit.count;
  more.textContent = `+${hidden}`;
  pillEl.replaceChildren(...joined(hidden > 0 ? [...parts.slice(0, fit.count), more] : parts));
  pillEl.style.width = `${fit.width}px`;
  pillWidth = fit.width;
  pillEl.title = [t("ui.expand"), ...items.map((i) => i.title)].join(" · ");
  pillEl.setAttribute("aria-label", pillEl.title);
}

function syncSize(force = false): void {
  const isPill = pill();
  const width = isPill ? pillWidth : HUD_WIDTH;
  const height = isPill ? PILL_HEIGHT : Math.ceil(panelEl.getBoundingClientRect().height);
  const scale = window.devicePixelRatio;
  const key = `${width}x${height}@${scale}:${band ?? ""}`;
  if ((!force && seen === null && key === sentSize) || height <= 0 || width <= 0) return;
  sentSize = key;
  const dismissed = seen;
  seen = null;
  resized = invoke<number>("resize_hud", { width, height, scale, seen: dismissed }).then((limit) => {
    if (limit === room) return;
    room = limit;
    if (pill()) render();
  });
}

function followScale(): void {
  matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`).addEventListener(
    "change",
    () => {
      syncSize();
      followScale();
    },
    { once: true },
  );
}

function setBand(side: Side | null): void {
  band = side;
  if (side) root.dataset.band = side;
  root.classList.toggle("expanded", side !== null);
  paintTint();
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
    ["b-quit", "tray.quit"],
    ["b-pin", "ui.pin"],
    ["b-pill", "ui.pill"],
    ["b-hide", platform === "macos" ? "ui.hide.menubar" : "ui.hide.tray"],
    ["b-settings", "ui.settings"],
  ];
  for (const [id, key] of labels) {
    const btn = byId<HTMLButtonElement>(id);
    btn.title = t(key);
    btn.setAttribute("aria-label", t(key));
  }
  rowsEl.setAttribute("aria-label", t("ui.table"));
  showRefresh();
}

function showRefresh(): void {
  const btn = byId<HTMLButtonElement>("b-refresh");
  const { label, busy } = refreshControl(lang(), refreshing);
  btn.title = label;
  btn.setAttribute("aria-label", label);
  btn.setAttribute("aria-busy", String(busy));
  btn.setAttribute("aria-disabled", String(busy));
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
  root.classList.toggle("ghost", next.clickThrough);
  if ((next.pill !== wasPill && next.pill) || next.clickThrough) {
    band = null;
    root.classList.remove("expanded");
  }
  if (next.clickThrough && expanded !== null) collapse();
  if (next.clickThrough || (next.pill && !wasPill)) inside = false;
  paintTint();
  render();
  if (wasPill && !next.pill) {
    void resized.then(() => {
      if (wantsHover(inside, band, dragging, pill(), ghost())) void hover(true);
    });
  }
}

let press: { x: number; y: number; clientX: number; clientY: number; id: number } | null = null;
let dragging = false;
let free = false;
let frame = 0;
let suppressClick = false;

function onPointerDown(e: PointerEvent): void {
  if (e.button !== 0) return;
  if ((e.target as Element | null)?.closest(".detail button")) return;
  if (!canDrag(hud?.config)) {
    press = null;
    return;
  }
  press = { x: e.screenX, y: e.screenY, clientX: e.clientX, clientY: e.clientY, id: e.pointerId };
  dragging = false;
  suppressClick = false;
}

function onPointerMove(e: PointerEvent): void {
  if (!press || e.pointerId !== press.id) return;
  free = e.shiftKey;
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
      if (dragging) void invoke("drag_move", { free });
    });
  }
}

function onPointerUp(e: PointerEvent): void {
  if (!press || e.pointerId !== press.id) return;
  press = null;
  if (!dragging) return;
  dragging = false;
  suppressClick = true;
  if (e.type !== "pointercancel") free = e.shiftKey;
  if (frame !== 0) {
    cancelAnimationFrame(frame);
    frame = 0;
  }
  root.classList.remove("dragging");
  if (root.hasPointerCapture(e.pointerId)) root.releasePointerCapture(e.pointerId);
  void invoke("drag_move", { free })
    .then(() => invoke<Side | null>("drag_end", { free }))
    .then((side) => {
      setBand(side);
      syncSize(true);
    });
}

function onHoverEnter(): void {
  inside = true;
  window.clearTimeout(leaveTimer);
  paintTint();
  if (wantsHover(inside, band, dragging, pill(), ghost())) void hover(true);
}

function onHoverLeave(): void {
  inside = false;
  window.clearTimeout(leaveTimer);
  paintTint();
  leaveTimer = window.setTimeout(() => void hover(false), LEAVE_DELAY);
}

function wire(): void {
  root.addEventListener("pointerdown", onPointerDown);
  root.addEventListener("pointermove", onPointerMove);
  root.addEventListener("pointerup", onPointerUp);
  root.addEventListener("pointercancel", onPointerUp);
  document.documentElement.addEventListener("pointerenter", () => {
    if (hud?.platform !== "macos") onHoverEnter();
  });
  document.documentElement.addEventListener("pointerleave", () => {
    if (hud?.platform !== "macos") onHoverLeave();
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
  byId("b-quit").addEventListener("click", () => void invoke("quit_app"));
  pinBtn.addEventListener("click", () => void invoke("set_pinned", { pinned: !(hud?.config.pinned ?? true) }));
  byId("b-pill").addEventListener("click", () => void invoke("set_pill", { pill: true }));
  byId("b-hide").addEventListener("click", () => void invoke("hide_hud"));
  byId("b-refresh").addEventListener("click", () => {
    if (!refreshing) void invoke("refresh");
  });
  byId("b-settings").addEventListener("click", () => void invoke("open_settings"));
  pillEl.addEventListener("click", () => void invoke("set_pill", { pill: false }));
  rowsEl.addEventListener("click", (e) => {
    const target = e.target as Element | null;
    if (!target || target.closest(".detail")) return;
    const provider = (target.closest(".row.data, .row.note") as HTMLElement | null)?.dataset.provider;
    if (!provider || dragging) return;
    if (snaps.get(provider)?.alert) seen = provider;
    const next = expanded === provider ? null : provider;
    collapse();
    expanded = next;
    render();
  });
  document.addEventListener("contextmenu", (e) => e.preventDefault());
  new ResizeObserver(() => syncSize()).observe(panelEl);
}

async function start(): Promise<void> {
  onPaint(paintTint);
  wire();
  followScale();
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
  await listen<boolean>("refreshing", (e) => {
    refreshing = e.payload;
    showRefresh();
  });
  await listen<Accessibility>("accessibility", (e) => applyAccessibility(e.payload));
  await listen<boolean>("native-hover", (e) => (e.payload ? onHoverEnter() : onHoverLeave()));
  await listen("hidden", () => {
    if (expanded !== null) {
      collapse();
      render();
    }
    inside = false;
    window.clearTimeout(leaveTimer);
    setBand(null);
  });
  hud = await invoke<HudState>("hud_state");
  order ??= hud.providers;
  for (const s of hud.snapshots) if (!snaps.has(s.provider)) snaps.set(s.provider, s);
  document.documentElement.classList.add(`material-${hud.material}`);
  applyAccessibility(hud.accessibility);
  applyConfig(hud.config, hud.lang);
  scheduleMinute();
}

void start();
