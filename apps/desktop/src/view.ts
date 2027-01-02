import strings from "./strings.json" with { type: "json" };

export type Lang = "ko" | "en";
export type Level = "normal" | "warn" | "danger" | "blocked";
export type Key = keyof typeof strings.en;
export type Layout = "compact1Line" | "dual2Line";
export type CompactWindow = "fiveHour" | "sevenDay" | "monthly" | "auto";
export type Outlook = "unknown" | "safe" | "runsOut" | "exhausted";
export type DisplayMode = "used" | "remaining";
export type ResetFormat = "countdown" | "datetime";
export type Appearance = "auto" | "light" | "dark";
export type Side = "below" | "above";
export type AlertKind = "limit" | "recovered";
export type NotifyMode = "off" | "whenHidden" | "always";

export interface QuietHours {
  start: string;
  end: string;
}

export interface Amount {
  used: number;
  total: number;
}

export interface UsageWindow {
  usedPercent: number;
  resetsAt?: number;
  label?: string;
  resetSeenAt?: number;
  amount?: Amount;
}

export interface BlockedBy {
  kind: Headline["kind"];
  label: string;
  resetsAt?: number;
}

export interface Slot {
  group: string;
  fiveHour?: UsageWindow;
  sevenDay?: UsageWindow;
}

export interface PacePoint {
  elapsed: number;
  used: number;
}

export interface Headline {
  name: string;
  short: string;
  kind: "fiveHour" | "sevenDay" | "modelWeekly" | "extraUsage" | "monthly";
  label: string;
  percent: number;
  resetsAt?: number;
  level: Level;
  outlook?: Outlook;
  runsOutAt?: number;
  urgentAt?: number;
  instead?: string;
  resetSeenAt?: number;
  paceExpectedPercent?: number;
  paceDeltaPercent?: number;
  paceSeries?: PacePoint[];
}

export interface Snapshot {
  provider: string;
  status: string;
  installed: boolean;
  fiveHour?: UsageWindow;
  sevenDay?: UsageWindow;
  modelWeekly?: UsageWindow;
  extraUsage?: UsageWindow;
  monthly?: UsageWindow;
  slots?: Slot[];
  stale: boolean;
  observedAt?: number;
  trouble?: string;
  troubleSeverity?: "transient" | "auth" | "setup";
  locked?: boolean;
  name?: string;
  short?: string;
  headline?: Headline;
  rows?: Headline[];
  compact?: Headline;
  recommendedNext?: boolean;
  blockedBy?: BlockedBy;
  activeGroup?: string;
  details?: Headline[];
  alert?: AlertKind;
}

export interface ProviderEntry {
  id: string;
  enabled: boolean;
}

export interface Config {
  providers: ProviderEntry[];
  layout: Layout;
  compactWindows: Record<string, CompactWindow>;
  display: DisplayMode;
  resetFormat: ResetFormat;
  appearance: Appearance;
  highContrast: boolean;
  backgroundOpacity: number | null;
  contentProtection: boolean;
  clickThrough: boolean;
  lockPosition: boolean;
  edgeSnap: boolean;
  hideInFullscreen: boolean;
  warnAt: number;
  critAt: number;
  language: "auto" | Lang;
  topOffset: number;
  cliPaths: Record<string, string>;
  pinned: boolean;
  pill: boolean;
  shortcut: string | null;
  claudeStatusLine: boolean;
  sharedUsageCache: boolean;
  antigravityGroup: string | null;
  notifications: NotifyMode;
  quietHours: QuietHours | null;
  resetPing: boolean;
}

export interface DataRow {
  kind: "data";
  provider: string;
  name: string;
  short: string;
  label: string;
  window: Headline["kind"];
  percent: number;
  resetsAt: number | null;
  level: Level;
  outlook: Outlook;
  runsOutAt: number | null;
  urgentAt: number | null;
  instead: string | null;
  resetSeenAt: number | null;
  paceExpectedPercent: number | null;
  recommendedNext: boolean;
  stale: boolean;
  observedAt: number | null;
  trouble: string | null;
  hint: Hint | null;
  cont: boolean;
  alert: AlertKind | null;
}

export interface NoteRow {
  kind: "note";
  provider: string;
  name: string;
  short: string;
  reason: Key;
  trouble: string | null;
  hint: Hint | null;
  alert: AlertKind | null;
}

export type Row = DataRow | NoteRow;

export interface Hint {
  key: Key;
  value: string;
}

export function text(lang: Lang, key: Key, ...values: string[]): string {
  const [t = "", u = "", v = ""] = values;
  return (strings[lang][key] ?? strings.en[key] ?? key).replace("{t}", t).replace("{u}", u).replace("{v}", v);
}

export function reasonOf(s: Snapshot): Key {
  if (s.locked) return "err.locked";
  if (s.status === "unsupported") return "err.unsupported";
  if (s.status === "no-data") return "err.nodata";
  if (s.troubleSeverity === "auth") return "err.auth";
  if (s.troubleSeverity === "setup" || s.status === "setup") return "err.setup";
  return "err.transient";
}

const LOGIN: Record<string, string> = {
  claude: "claude auth login",
  codex: "codex login",
  antigravity: "agy login",
  kiro: "kiro-cli login",
  opencode: "opencode auth login",
};

export function loginCommand(provider: string, trouble?: string | null): string {
  const named = trouble?.match(/\(run: ([^)]+)\)/)?.[1]?.trim();
  return named || LOGIN[provider] || "";
}

export function hintOf(s: Snapshot): Hint | null {
  if (s.locked) return { key: "hint.locked", value: "" };
  if (s.status === "unsupported" || s.status === "no-data") return null;
  if (s.troubleSeverity === "auth") return { key: "hint.auth", value: loginCommand(s.provider, s.trouble) };
  if (s.troubleSeverity === "setup" || s.status === "setup" || !s.installed) {
    return { key: "hint.setup", value: "" };
  }
  if (s.troubleSeverity === "transient" || s.status === "error") return { key: "hint.transient", value: "" };
  return null;
}

export function hintText(lang: Lang, hint: Hint | null): string {
  return hint ? text(lang, hint.key, hint.value) : "";
}

export function buildRows(snaps: Snapshot[], order: string[], mode: Layout = "compact1Line"): Row[] {
  const rows: Row[] = [];
  for (const provider of order) {
    const s = snaps.find((x) => x.provider === provider);
    if (!s || (!s.installed && !s.headline) || s.status === "loading") continue;
    const h = s.headline;
    const hint = s.trouble || s.locked ? hintOf(s) : null;
    if (h) {
      const heads = mode === "dual2Line" && s.rows && s.rows.length > 0 ? s.rows.slice(0, 2) : [s.compact ?? h];
      heads.forEach((head, i) =>
        rows.push({
          kind: "data",
          provider,
          name: head.name,
          short: head.short,
          label: head.label,
          window: head.kind,
          percent: head.percent,
          resetsAt: head.resetsAt ?? null,
          level: head.level,
          outlook: head.outlook ?? "unknown",
          runsOutAt: head.runsOutAt ?? null,
          urgentAt: head.urgentAt ?? null,
          instead: head.instead ?? null,
          resetSeenAt: head.resetSeenAt ?? null,
          paceExpectedPercent: head.paceExpectedPercent ?? null,
          recommendedNext: i === 0 && s.recommendedNext === true,
          stale: s.stale,
          observedAt: s.observedAt ?? null,
          trouble: s.trouble ?? null,
          hint,
          cont: i > 0,
          alert: s.alert ?? null,
        }),
      );
    } else {
      rows.push({
        kind: "note",
        provider,
        name: s.name ?? provider,
        short: s.short || s.name || provider,
        reason: reasonOf(s),
        trouble: s.trouble ?? null,
        hint: hintOf(s),
        alert: s.alert ?? null,
      });
    }
  }
  return rows;
}

export function alertNote(lang: Lang, alert: AlertKind | null): string {
  return alert ? text(lang, `alert.${alert}` as Key) : "";
}

export function alertOf(rows: Row[]): AlertKind | null {
  if (rows.some((r) => r.alert === "limit")) return "limit";
  return rows.some((r) => r.alert === "recovered") ? "recovered" : null;
}

export function shownPercent(used: number, display: DisplayMode): number {
  const clamped = Math.min(100, Math.max(0, used));
  return display === "remaining" ? 100 - clamped : clamped;
}

export function shownPaceMark(expected: number | null, display: DisplayMode): number | null {
  if (expected === null || !Number.isFinite(expected)) return null;
  return shownPercent(expected, display);
}

export function paceNote(lang: Lang, expected: number | null, display: DisplayMode): string {
  const mark = shownPaceMark(expected, display);
  if (mark === null) return "";
  return text(lang, "ui.pace", text(lang, display === "remaining" ? "ui.left" : "ui.used", `${Math.round(mark)}%`));
}

const MINUTE = 60_000;
export const JUST_RESET = 15 * MINUTE;

export type Tone = Level | "reset";

export function toneOf(level: Level, resetSeenAt: number | null, now: number): Tone {
  if (level !== "normal") return level;
  const fresh = resetSeenAt !== null && now >= resetSeenAt && now - resetSeenAt < JUST_RESET;
  return fresh ? "reset" : "normal";
}

export function toneWord(lang: Lang, tone: Tone): string {
  return tone === "normal" ? "" : text(lang, `level.${tone}` as Key);
}

export function hasOutlook(window: Headline["kind"]): boolean {
  return window !== "fiveHour";
}

export type Span = "short" | "long";

export function spanOf(window: Headline["kind"]): Span {
  return window === "fiveHour" ? "short" : "long";
}

export function isUrgent(outlook: Outlook, runsOutAt: number | null, urgentAt: number | null, now: number): boolean {
  return liveOutlook(outlook, runsOutAt, now) === "runsOut" && urgentAt !== null && now >= urgentAt;
}

export interface PillItem {
  provider: string;
  short: string;
  text: string;
  tone: Tone | null;
  span: Span | null;
  urgent: boolean;
  stale: boolean;
  title: string;
  alert: AlertKind | null;
}

export function pillItems(lang: Lang, rows: Row[], display: DisplayMode, now: number): PillItem[] {
  return rows
    .filter((r) => r.kind === "note" || !r.cont)
    .map((r) => {
      if (r.kind === "note") {
        return {
          provider: r.provider,
          short: r.short,
          text: `${r.short} —`,
          tone: null,
          span: null,
          urgent: false,
          stale: false,
          title: [`${r.name} ${text(lang, r.reason)}`, alertNote(lang, r.alert)].filter(Boolean).join(" "),
          alert: r.alert,
        };
      }
      const shown = formatPercent(shownPercent(r.percent, display));
      const tone = toneOf(r.level, r.resetSeenAt, now);
      const urgent = hasOutlook(r.window) && isUrgent(r.outlook, r.runsOutAt, r.urgentAt, now);
      const amount = text(lang, display === "remaining" ? "ui.left" : "ui.used", shown);
      const soon = urgent ? text(lang, "ui.outlook.soon", formatCountdown((r.runsOutAt ?? now) - now)) : "";
      return {
        provider: r.provider,
        short: r.short,
        text: `${r.short} ${shown}`,
        tone,
        span: spanOf(r.window),
        urgent,
        stale: r.stale,
        title: [`${r.name} ${r.label} ${amount}`, toneWord(lang, tone), soon, alertNote(lang, r.alert)].filter(Boolean).join(" "),
        alert: r.alert,
      };
    });
}

export interface PillFit {
  count: number;
  width: number;
}

export function fitPill(items: number[], join: number, more: number, edge: number, room: number): PillFit {
  const width = (count: number): number => {
    const parts = items.slice(0, count);
    if (count < items.length) parts.push(more);
    return edge + parts.reduce((sum, w) => sum + w, 0) + join * Math.max(0, parts.length - 1);
  };
  let count = items.length;
  while (count > 1 && width(count) > room) count -= 1;
  return { count, width: Math.min(Math.ceil(width(count)), Math.floor(room)) };
}

export function formatCountdown(ms: number): string {
  const total = Math.max(0, Math.floor(ms / MINUTE));
  const days = Math.floor(total / 1440);
  const hours = Math.floor((total % 1440) / 60);
  const minutes = total % 60;
  if (days > 0) return `${days}d${hours}h`;
  if (hours > 0) return `${hours}h${String(minutes).padStart(2, "0")}`;
  return `${minutes}m`;
}

const LOCALE: Record<Lang, string> = { ko: "ko-KR", en: "en-US" };

function parts(at: number, timeZone?: string): Record<string, string> {
  const fmt = new Intl.DateTimeFormat("en-US", {
    timeZone,
    year: "numeric",
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
  return Object.fromEntries(fmt.formatToParts(at).map((p) => [p.type, p.value]));
}

export function formatClock(lang: Lang, at: number, now: number, timeZone?: string): string {
  const a = parts(at, timeZone);
  const b = parts(now, timeZone);
  const today = a.year === b.year && a.month === b.month && a.day === b.day;
  const options: Intl.DateTimeFormatOptions = today
    ? { timeZone, hour: "2-digit", minute: "2-digit", hourCycle: "h23" }
    : { timeZone, month: "numeric", day: "numeric" };
  return new Intl.DateTimeFormat(LOCALE[lang], options).format(at);
}

export function formatFull(lang: Lang, at: number, timeZone?: string): string {
  return new Intl.DateTimeFormat(LOCALE[lang], {
    timeZone,
    dateStyle: "medium",
    timeStyle: "short",
  }).format(at);
}

export function formatReset(lang: Lang, at: number, now: number, format: ResetFormat, timeZone?: string): string {
  return format === "datetime" ? formatClock(lang, at, now, timeZone) : formatCountdown(at - now);
}

export function liveOutlook(outlook: Outlook, runsOutAt: number | null, now: number): Outlook {
  return outlook === "runsOut" && (runsOutAt === null || runsOutAt <= now) ? "unknown" : outlook;
}

export function outlookCell(lang: Lang, outlook: Outlook, runsOutAt: number | null, now: number): string {
  switch (liveOutlook(outlook, runsOutAt, now)) {
    case "runsOut":
      return formatCountdown((runsOutAt ?? now) - now);
    case "safe":
      return text(lang, "ui.outlook.safe");
    case "exhausted":
      return text(lang, "ui.outlook.exhausted");
    default:
      return "—";
  }
}

export function outlookNote(
  lang: Lang,
  outlook: Outlook,
  runsOutAt: number | null,
  resetsAt: number | null,
  now: number,
  timeZone?: string,
): string {
  switch (liveOutlook(outlook, runsOutAt, now)) {
    case "runsOut": {
      const at = runsOutAt ?? now;
      const early = resetsAt !== null && resetsAt > at ? formatCountdown(resetsAt - at) : "0m";
      return text(lang, "ui.outlook.runsOut.note", formatCountdown(at - now), formatFull(lang, at, timeZone), early);
    }
    case "safe":
      return text(lang, "ui.outlook.safe.note");
    case "exhausted":
      return text(lang, "ui.outlook.exhausted.note");
    default:
      return text(lang, "ui.outlook.unknown.note");
  }
}

export function headerCells(lang: Lang, display: DisplayMode): string[] {
  return [
    text(lang, "ui.col.name"),
    text(lang, "ui.col.limit"),
    text(lang, display === "remaining" ? "ui.col.left" : "ui.col.used"),
    text(lang, "ui.col.reset"),
    text(lang, "ui.col.outlook"),
  ];
}

export interface RowColumns {
  name: number;
  label: number;
  pct: number;
  time: number;
  out: number;
}

const ROW_COLUMNS: RowColumns = { name: 68, label: 24, pct: 36, time: 40, out: 44 };
const ROW_OVERHANG = 1;

export function rowColumns(content: RowColumns): RowColumns {
  const grown = (key: "pct" | "time" | "out") => Math.max(ROW_COLUMNS[key], Math.ceil(content[key] - ROW_OVERHANG));
  const spare = (key: "name" | "label") => Math.max(0, ROW_COLUMNS[key] - Math.ceil(content[key]));
  const [pct, time, out] = [grown("pct"), grown("time"), grown("out")];
  const need = pct + time + out - (ROW_COLUMNS.pct + ROW_COLUMNS.time + ROW_COLUMNS.out);
  const fromName = Math.min(need, spare("name"));
  const fromLabel = Math.min(need - fromName, spare("label"));
  return { name: ROW_COLUMNS.name - (need - fromLabel), label: ROW_COLUMNS.label - fromLabel, pct, time, out };
}

export function formatAge(ms: number): string {
  const total = Math.max(0, Math.floor(ms / MINUTE));
  if (total < 60) return `${total}m`;
  if (total < 1440) return `${Math.floor(total / 60)}h`;
  return `${Math.floor(total / 1440)}d`;
}

export function untilNextMinute(now: number): number {
  return MINUTE - (now % MINUTE);
}

export function wantsHover(inside: boolean, band: Side | null, dragging: boolean, pill: boolean, ghost = false): boolean {
  return inside && band === null && !dragging && !pill && !ghost;
}

export function refreshControl(lang: Lang, busy: boolean): { label: string; busy: boolean } {
  return { label: text(lang, busy ? "ui.refreshing" : "ui.refresh"), busy };
}

export function canDrag(config: Pick<Config, "clickThrough" | "lockPosition"> | null | undefined): boolean {
  return !config?.clickThrough && !config?.lockPosition;
}

export function formatPercent(percent: number): string {
  if (percent > 0 && percent < 1) return "<1%";
  if (percent > 99 && percent < 100) return ">99%";
  return `${Math.round(percent)}%`;
}

export const OPACITY_MIN = 75;
export const OPACITY_DEFAULT = 92;
export const OPACITY_MAX = 100;

export function backgroundTint(chosen: number | null | undefined, solid: boolean, hovered: boolean): number | null {
  if (typeof chosen !== "number" || !(chosen >= OPACITY_MIN && chosen <= OPACITY_MAX)) return null;
  return solid || hovered ? OPACITY_MAX : chosen;
}

export function needsStrongInk(chosen: number | null | undefined, solid: boolean): boolean {
  const tint = backgroundTint(chosen, solid, false);
  return tint !== null && tint < OPACITY_DEFAULT;
}

export function themeOf(
  appearance: Appearance,
  highContrast: boolean,
  systemDark: boolean,
  systemContrast: boolean,
): { dark: boolean; contrast: boolean } {
  return {
    dark: appearance === "dark" || (appearance === "auto" && systemDark),
    contrast: highContrast || systemContrast,
  };
}

function grouped(value: number): string {
  const hundredths = Math.round(Math.abs(value) * 100);
  const whole = Math.floor(hundredths / 100);
  const cents = hundredths % 100;
  let out = String(whole).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  if (cents > 0) out += `.${String(cents).padStart(2, "0").replace(/0+$/, "")}`;
  return value < 0 && hundredths > 0 ? `-${out}` : out;
}

export function formatAmount(amount: Amount): string {
  return `${grouped(amount.used)} / ${grouped(amount.total)}`;
}

export function blockedNote(lang: Lang, blocked: BlockedBy | undefined, now: number, timeZone?: string): string {
  if (!blocked) return "";
  const at = blocked.resetsAt;
  if (at === undefined || at <= now) return text(lang, "ui.blockedBy", blocked.label);
  return text(lang, "ui.blockedBy.at", blocked.label, formatCountdown(at - now), formatFull(lang, at, timeZone));
}

export interface DetailWindow {
  window: Headline["kind"];
  label: string;
  percent: number;
  tone: Tone;
  span: Span;
  reset: string;
  outlook: Outlook | null;
  outlookText: string;
  pace: number | null;
  amount: string | null;
  trend?: DetailTrend;
}

export interface DetailTrend {
  badge: string;
  note: string;
  over: boolean;
  points: [number, number][];
  even: [number, number];
  label: string;
}

export interface DetailChip {
  group: string | null;
  label: string;
  title: string;
  active: boolean;
}

export interface DetailTrouble {
  reason: string;
  hint: string;
  detail: string;
}

export interface Detail {
  provider: string;
  name: string;
  blocked: string;
  chips: DetailChip[];
  windows: DetailWindow[];
  observed: string;
  trouble: DetailTrouble | null;
  signIn: boolean;
  copyCmd: boolean;
  settings: boolean;
  troubled: boolean;
}

function rawWindows(s: Snapshot): [Headline["kind"], UsageWindow][] {
  if (s.provider === "antigravity" && s.slots && s.slots.length > 0) {
    const slot = s.slots.find((x) => x.group === s.activeGroup) ?? s.slots[0];
    return [
      ["fiveHour", slot.fiveHour],
      ["sevenDay", slot.sevenDay],
    ].filter((p): p is [Headline["kind"], UsageWindow] => p[1] !== undefined);
  }
  const kinds: Headline["kind"][] = ["fiveHour", "sevenDay", "modelWeekly", "extraUsage", "monthly"];
  return kinds.flatMap((k) => (s[k] ? [[k, s[k]] as [Headline["kind"], UsageWindow]] : []));
}

const BASE: Record<Headline["kind"], string> = {
  fiveHour: "5h",
  sevenDay: "7d",
  modelWeekly: "7d",
  extraUsage: "Mo",
  monthly: "Mo",
};

function scopedLabel(lang: Lang, kind: Headline["kind"], base: string, w: UsageWindow | undefined): string {
  const scope = kind === "modelWeekly" ? w?.label?.trim() : kind === "extraUsage" ? text(lang, "ui.extra") : "";
  return scope ? `${base} ${scope}` : base;
}

function trendOf(lang: Lang, h: Headline, display: DisplayMode, stale: boolean, now: number): DetailTrend | undefined {
  if (h.resetsAt === undefined || h.resetsAt <= now) return undefined;
  const inside = (n: number) => Number.isFinite(n) && n >= 0 && n <= 100;
  const real = (h.paceSeries ?? []).filter((p) => inside(p.elapsed) && inside(p.used));
  const points = real.length > 1 ? real.map((p): [number, number] => [p.elapsed, shownPercent(p.used, display)]) : [];
  const delta = stale ? undefined : h.paceDeltaPercent;
  const gap = delta !== undefined && Number.isFinite(delta) ? Math.sign(delta) * Math.round(Math.abs(delta)) : null;
  if (gap === null && points.length === 0) return undefined;
  const way = gap === null ? null : gap > 0 ? "over" : gap < 0 ? "under" : "even";
  const amount = String(Math.abs(gap ?? 0));
  const value = (point: [number, number]) => text(lang, display === "remaining" ? "ui.left" : "ui.used", formatPercent(point[1]));
  return {
    badge: way === null ? "" : text(lang, `ui.trend.${way}`, amount),
    note: way === null ? "" : text(lang, `ui.trend.${way}.note`, amount),
    over: way === "over",
    points,
    even: display === "remaining" ? [100, 0] : [0, 100],
    label: points.length > 0 ? text(lang, "ui.trend.graph", value(points[0]), value(points[points.length - 1])) : "",
  };
}

function observedNote(lang: Lang, observedAt: number | undefined, stale: boolean, now: number): string {
  if (typeof observedAt !== "number" || !(observedAt >= 0 && observedAt <= now)) {
    return text(lang, stale ? "ui.observed.unknown.stale" : "ui.observed.unknown");
  }
  return text(lang, stale ? "ui.observed.stale" : "ui.observed.current", formatAge(now - observedAt));
}

export function sparkPath(points: [number, number][]): string {
  const at = (n: number) => Math.round(n * 100) / 100;
  return points.map(([x, y], i) => `${i === 0 ? "M" : "L"}${at(1 + x * 0.98)} ${at(22 - y * 0.2)}`).join("");
}

export function detailOf(
  lang: Lang,
  s: Snapshot,
  display: DisplayMode,
  format: ResetFormat,
  now: number,
  chosenGroup: string | null = null,
  timeZone?: string,
): Detail {
  const raw = rawWindows(s);
  const heads: Headline[] =
    s.details && s.details.length > 0
      ? s.details
      : raw.map(([kind, w]) => ({
          name: s.name ?? s.provider,
          short: s.short ?? s.provider,
          kind,
          label: BASE[kind],
          percent: w.usedPercent,
          resetsAt: w.resetsAt,
          level: "normal",
          resetSeenAt: w.resetSeenAt,
        }));
  const windows = heads.map((h): DetailWindow => {
    const w = raw.find(([k]) => k === h.kind)?.[1];
    const future = h.resetsAt !== undefined && h.resetsAt > now ? h.resetsAt : null;
    const shows = hasOutlook(h.kind);
    const outlook = shows ? liveOutlook(h.outlook ?? "unknown", h.runsOutAt ?? null, now) : null;
    const trend = trendOf(lang, h, display, s.stale, now);
    return {
      window: h.kind,
      label: scopedLabel(lang, h.kind, h.label, w),
      percent: shownPercent(h.percent, display),
      tone: toneOf(h.level, h.resetSeenAt ?? null, now),
      span: spanOf(h.kind),
      reset: future === null ? "—" : formatReset(lang, future, now, format, timeZone),
      outlook,
      outlookText: shows ? outlookCell(lang, h.outlook ?? "unknown", h.runsOutAt ?? null, now) : "",
      pace: shownPaceMark(h.paceExpectedPercent ?? null, display),
      amount: w?.amount ? formatAmount(w.amount) : null,
      ...(trend ? { trend } : {}),
    };
  });
  const slots = s.provider === "antigravity" ? (s.slots ?? []) : [];
  const chosen = slots.some((x) => x.group === chosenGroup) ? chosenGroup : null;
  const chips: DetailChip[] =
    slots.length > 1
      ? [
          { group: null, label: text(lang, "ui.detail.auto"), title: text(lang, "ui.detail.auto"), active: chosen === null },
          ...slots.map((x) => ({ group: x.group, label: x.group, title: x.group, active: chosen === x.group })),
        ]
      : [];
  const troubled = Boolean(s.trouble) || s.locked === true || s.status !== "ok";
  const trouble = troubled
    ? { reason: text(lang, reasonOf(s)), hint: hintText(lang, hintOf(s)), detail: s.trouble?.trim() ?? "" }
    : null;
  const auth = s.troubleSeverity === "auth";
  return {
    provider: s.provider,
    name: s.name ?? s.provider,
    blocked: blockedNote(lang, s.blockedBy, now, timeZone),
    chips,
    windows,
    observed: windows.length > 0 ? observedNote(lang, s.observedAt, s.stale, now) : "",
    trouble,
    signIn: auth,
    copyCmd: auth,
    settings: !auth && (s.troubleSeverity === "setup" || s.status === "setup" || !s.installed),
    troubled,
  };
}
