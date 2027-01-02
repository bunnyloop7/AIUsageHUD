import strings from "./strings.json" with { type: "json" };
import {
  formatAge,
  hintOf,
  hintText,
  OPACITY_DEFAULT,
  reasonOf,
  text,
  type CompactWindow,
  type Key,
  type Lang,
  type ProviderEntry,
  type QuietHours,
  type Snapshot,
} from "./view.ts";

export type Issue =
  | { kind: "newer"; version: number }
  | { kind: "unreadable" }
  | { kind: "session" }
  | { kind: "failed"; message: string };

export interface KeyPress {
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

export type BrowserKey = "block" | "close" | null;

const BROWSER_KEYS = new Set(["F3", "F5", "F7"]);
const BROWSER_CTRL_KEYS = new Set(["f", "g", "j", "o", "p", "r", "s", "u"]);

export function browserKey(e: KeyPress & { key: string }): BrowserKey {
  if (e.metaKey) return null;
  if (!e.ctrlKey) return BROWSER_KEYS.has(e.key) && !e.altKey ? "block" : null;
  if (e.altKey) return null;
  if (BROWSER_KEYS.has(e.key)) return "block";
  const letter = /^[a-z]$/i.test(e.key) ? e.key.toLowerCase() : e.code.replace(/^Key/, "").toLowerCase();
  if (letter === "w" && !e.shiftKey) return "close";
  return BROWSER_CTRL_KEYS.has(letter) ? "block" : null;
}

export interface Status {
  line: string;
  hint: string;
  retry: boolean;
}

type Windows = Pick<Snapshot, "fiveHour" | "sevenDay" | "monthly">;

export const STATUS_LINE_FILE = "claude-statusline.json";

export const QUIET_DEFAULT: QuietHours = { start: "22:00", end: "07:00" };

const CLOCK = /^([01]\d|2[0-3]):[0-5]\d(:[0-5]\d)?$/;

export function quietEdit(current: QuietHours, edge: keyof QuietHours, value: string): QuietHours | "same" | null {
  if (!CLOCK.test(value)) return null;
  const next = { ...current, [edge]: value.slice(0, 5) };
  return next.start === next.end ? "same" : next;
}

export function opacityControl(chosen: number | null | undefined, solid: boolean): { value: number; disabled: boolean; resettable: boolean } {
  return { value: chosen ?? OPACITY_DEFAULT, disabled: solid, resettable: chosen !== null && chosen !== undefined };
}

export function statusLinePath(dataDir: string | null): string {
  if (!dataDir) return STATUS_LINE_FILE;
  const sep = dataDir.includes("\\") && !dataDir.includes("/") ? "\\" : "/";
  return dataDir.endsWith(sep) ? `${dataDir}${STATUS_LINE_FILE}` : `${dataDir}${sep}${STATUS_LINE_FILE}`;
}

export function missingWindows(snap: Snapshot | null): CompactWindow[] {
  if (!snap) return [];
  const slots = snap.slots ?? [];
  const used = [snap.fiveHour, snap.sevenDay, snap.modelWeekly, snap.extraUsage, snap.monthly, ...slots.flatMap((s) => [s.fiveHour, s.sevenDay])];
  if (!used.some((w) => w !== undefined)) return [];
  const groups: Windows[] = snap.provider === "antigravity" && slots.length > 0 ? slots : [snap];
  return (["fiveHour", "sevenDay", "monthly"] as const).filter((k) => !groups.some((g) => g[k] !== undefined));
}

export function moved(list: ProviderEntry[], index: number, by: -1 | 1): ProviderEntry[] | null {
  const to = index + by;
  if (index < 0 || index >= list.length || to < 0 || to >= list.length) return null;
  const next = list.map((p) => ({ id: p.id, enabled: p.enabled }));
  [next[index], next[to]] = [next[to], next[index]];
  return next;
}

export function toggled(list: ProviderEntry[], id: string, enabled: boolean): ProviderEntry[] {
  return list.map((p) => ({ id: p.id, enabled: p.id === id ? enabled : p.enabled }));
}

const MODIFIER = /^(Control|Shift|Alt|Meta|OS)(Left|Right)?$/;

export function shortcutFrom(e: KeyPress, platform: string): string | null {
  if (MODIFIER.test(e.code) || e.code === "") return null;
  const mac = platform === "macos";
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push(mac ? "Option" : "Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push(mac ? "Cmd" : "Super");
  if (mods.length === 0) return null;
  const key = /^Key[A-Z]$/.test(e.code) ? e.code.slice(3) : /^Digit\d$/.test(e.code) ? e.code.slice(5) : e.code;
  return [...mods, key].join("+");
}

export function invalidText(lang: Lang, code: unknown): string {
  const key = `invalid.${String(code)}`;
  return key in strings.en ? text(lang, key as Key) : text(lang, "invalid.type");
}

export function issueText(lang: Lang, issue: Issue | null): string {
  switch (issue?.kind) {
    case "newer":
      return text(lang, "issue.newer", String(issue.version));
    case "unreadable":
      return text(lang, "issue.unreadable");
    case "session":
      return text(lang, "issue.session");
    case "failed":
      return text(lang, "issue.failed", issue.message);
    default:
      return "";
  }
}

export function statusOf(lang: Lang, enabled: boolean, snap: Snapshot | null, now: number): Status {
  if (!enabled) return { line: text(lang, "settings.status.off"), hint: "", retry: false };
  if (!snap || snap.status === "loading") return { line: text(lang, "settings.status.none"), hint: "", retry: true };
  if (snap.headline && !snap.locked && (!snap.stale || !snap.trouble)) {
    const age = snap.observedAt ? formatAge(now - snap.observedAt) : "0m";
    return { line: text(lang, "settings.status.ok", age), hint: "", retry: true };
  }
  const reason = text(lang, reasonOf(snap));
  return {
    line: snap.trouble ? `${reason}: ${snap.trouble}` : reason,
    hint: hintText(lang, hintOf(snap)),
    retry: true,
  };
}
