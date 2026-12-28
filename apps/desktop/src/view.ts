import strings from "./strings.json" with { type: "json" };

export type Lang = "ko" | "en";
export type Level = "normal" | "warn" | "danger" | "blocked";
export type Key = keyof typeof strings.en;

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
  stale: boolean;
  observedAt: number | null;
  trouble: string | null;
}

export interface NoteRow {
  kind: "note";
  provider: string;
  name: string;
  reason: Key;
  trouble: string | null;
}

export type Row = DataRow | NoteRow;

export function text(lang: Lang, key: Key, t = ""): string {
  return (strings[lang][key] ?? strings.en[key] ?? key).replace("{t}", t);
}

function reasonOf(s: Snapshot): Key {
  if (s.locked) return "err.locked";
  if (s.status === "unsupported") return "err.unsupported";
  if (s.status === "no-data") return "err.nodata";
  if (s.troubleSeverity === "auth") return "err.auth";
  if (s.troubleSeverity === "setup" || s.status === "setup") return "err.setup";
  return "err.transient";
}

export function buildRows(snaps: Snapshot[], order: string[]): Row[] {
  const rows: Row[] = [];
  for (const provider of order) {
    const s = snaps.find((x) => x.provider === provider);
    if (!s || (!s.installed && !s.headline) || s.status === "loading") continue;
    const h = s.headline;
    if (h) {
      rows.push({
        kind: "data",
        provider,
        name: h.name,
        short: h.short,
        label: h.label,
        percent: h.percent,
        resetsAt: h.resetsAt ?? null,
        level: h.level,
        stale: s.stale,
        observedAt: s.observedAt ?? null,
        trouble: s.trouble ?? null,
      });
    } else {
      rows.push({
        kind: "note",
        provider,
        name: s.name ?? provider,
        reason: reasonOf(s),
        trouble: s.trouble ?? null,
      });
    }
  }
  return rows;
}
export function pillRows(rows: Row[], max = 2): DataRow[] {
  return rows
    .filter((r): r is DataRow => r.kind === "data")
    .map((r, i) => ({ r, i }))
    .sort((a, b) => b.r.percent - a.r.percent || a.i - b.i)
    .slice(0, max)
    .map((x) => x.r);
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

export function formatAge(ms: number): string {
  const total = Math.max(0, Math.floor(ms / MINUTE));
  if (total < 60) return `${total}m`;
  if (total < 1440) return `${Math.floor(total / 60)}h`;
  return `${Math.floor(total / 1440)}d`;
}

export function untilNextMinute(now: number): number {
  return MINUTE - (now % MINUTE);
}

export function formatPercent(percent: number): string {
  return `${Math.round(percent)}%`;
}
