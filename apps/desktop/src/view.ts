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

export interface UsageWindow {
  usedPercent: number;
  resetsAt?: number;
  label?: string;
  resetSeenAt?: number;
}

export interface Slot {
  group: string;
  fiveHour?: UsageWindow;
  sevenDay?: UsageWindow;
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
  contentProtection: boolean;
  warnAt: number;
  critAt: number;
  language: "auto" | Lang;
  topOffset: number;
  cliPaths: Record<string, string>;
  pinned: boolean;
  pill: boolean;
  shortcut: string | null;
  claudeStatusLine: boolean;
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
}

export interface NoteRow {
  kind: "note";
  provider: string;
  name: string;
  short: string;
  reason: Key;
  trouble: string | null;
  hint: Hint | null;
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
      });
    }
  }
  return rows;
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
  return text(lang, "ui.pace", text(lang, display === "remaining" ? "ui.left" : "ui.used", formatPercent(mark)));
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
          title: `${r.name} ${text(lang, r.reason)}`,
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
        title: [`${r.name} ${r.label} ${amount}`, toneWord(lang, tone), soon].filter(Boolean).join(" "),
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

export function formatAge(ms: number): string {
  const total = Math.max(0, Math.floor(ms / MINUTE));
  if (total < 60) return `${total}m`;
  if (total < 1440) return `${Math.floor(total / 60)}h`;
  return `${Math.floor(total / 1440)}d`;
}

export function untilNextMinute(now: number): number {
  return MINUTE - (now % MINUTE);
}

export function wantsHover(inside: boolean, band: Side | null, dragging: boolean, pill: boolean): boolean {
  return inside && band === null && !dragging && !pill;
}

export function formatPercent(percent: number): string {
  return `${Math.round(percent)}%`;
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
