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

const NAMES: Record<string, [string, string]> = {
  claude: ["Claude", "Cl"],
  codex: ["Codex", "Cx"],
  antigravity: ["Antigravity", "AG"],
  kiro: ["Kiro", "Ki"],
  opencode: ["OpenCode", "OC"],
};

const TOP_WINDOWS: [keyof Snapshot, string][] = [
  ["fiveHour", "5h"],
  ["sevenDay", "7d"],
  ["modelWeekly", "7d"],
  ["extraUsage", "Mo"],
  ["monthly", "Mo"],
];

export function text(lang: Lang, key: Key, t = ""): string {
  return (strings[lang][key] ?? strings.en[key] ?? key).replace("{t}", t);
}

export function levelOf(percent: number): Level {
  if (percent >= 100) return "blocked";
  if (percent >= 90) return "danger";
  if (percent >= 75) return "warn";
  return "normal";
}

function hasUsage(s: Snapshot): boolean {
  return (
    TOP_WINDOWS.some(([k]) => s[k] !== undefined) ||
    (s.slots ?? []).some((g) => g.fiveHour !== undefined || g.sevenDay !== undefined)
  );
}

interface Pick {
  name: string;
  short: string;
  label: string;
  window: UsageWindow;
}

function better(best: Pick | null, next: Pick): Pick {
  return best === null || next.window.usedPercent > best.window.usedPercent ? next : best;
}

export function tightest(s: Snapshot): Pick | null {
  const [name, short] = NAMES[s.provider] ?? [s.provider, s.provider.slice(0, 2)];
  let best: Pick | null = null;
  if (s.provider === "antigravity" && (s.slots ?? []).length > 0) {
    for (const g of s.slots ?? []) {
      const group = /gemini/i.test(g.group) ? "AG·Gem" : "AG·3P";
      for (const [w, label] of [
        [g.fiveHour, "5h"],
        [g.sevenDay, "7d"],
      ] as const) {
        if (w) best = better(best, { name: group, short: "AG", label, window: w });
      }
    }
    return best;
  }
  for (const [key, label] of TOP_WINDOWS) {
    const w = s[key] as UsageWindow | undefined;
    if (w) best = better(best, { name, short, label, window: w });
  }
  return best;
}

function reasonOf(s: Snapshot): Key {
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
    if (!s || (!s.installed && !hasUsage(s)) || s.status === "loading") continue;
    const pick = tightest(s);
    if (pick) {
      const percent = Math.min(100, Math.max(0, pick.window.usedPercent));
      rows.push({
        kind: "data",
        provider,
        name: pick.name,
        short: pick.short,
        label: pick.label,
        percent,
        resetsAt: pick.window.resetsAt ?? null,
        level: levelOf(percent),
        stale: s.stale,
        observedAt: s.observedAt ?? null,
        trouble: s.trouble ?? null,
      });
    } else {
      rows.push({
        kind: "note",
        provider,
        name: (NAMES[provider] ?? [provider])[0],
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
