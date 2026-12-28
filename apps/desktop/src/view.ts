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
  instead?: string;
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
  headline?: Headline;
  rows?: Headline[];
  compact?: Headline;
}

export interface ProviderEntry {
  id: string;
  enabled: boolean;
}

export interface Config {
  providers: ProviderEntry[];
  layout: Layout;
  compactWindow: CompactWindow;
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
}

export interface DataRow {
  kind: "data";
  provider: string;
  name: string;
  short: string;
  label: string;
  percent: number;
  resetsAt: number | null;
  level: Level;
  outlook: Outlook;
  runsOutAt: number | null;
  instead: string | null;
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

export function buildRows(snaps: Snapshot[], order: string[], mode: Layout | "headline" = "compact1Line"): Row[] {
  const rows: Row[] = [];
  for (const provider of order) {
    const s = snaps.find((x) => x.provider === provider);
    if (!s || (!s.installed && !s.headline) || s.status === "loading") continue;
    const h = s.headline;
    const hint = s.trouble || s.locked ? hintOf(s) : null;
    if (h) {
      const heads =
        mode === "dual2Line" && s.rows && s.rows.length > 0
          ? s.rows.slice(0, 2)
          : [mode === "compact1Line" ? (s.compact ?? h) : h];
      heads.forEach((head, i) =>
        rows.push({
          kind: "data",
          provider,
          name: head.name,
          short: head.short,
          label: head.label,
          percent: head.percent,
          resetsAt: head.resetsAt ?? null,
          level: head.level,
          outlook: head.outlook ?? "unknown",
          runsOutAt: head.runsOutAt ?? null,
          instead: head.instead ?? null,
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
        reason: reasonOf(s),
        trouble: s.trouble ?? null,
        hint: hintOf(s),
      });
    }
  }
  return rows;
}

export function pillRows(rows: Row[], max = 2): DataRow[] {
  return rows
    .filter((r): r is DataRow => r.kind === "data" && !r.cont)
    .map((r, i) => ({ r, i }))
    .sort((a, b) => b.r.percent - a.r.percent || a.i - b.i)
    .slice(0, max)
    .map((x) => x.r);
}

export function shownPercent(used: number, display: DisplayMode): number {
  const clamped = Math.min(100, Math.max(0, used));
  return display === "remaining" ? 100 - clamped : clamped;
}

const MINUTE = 60_000;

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
