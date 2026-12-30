import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import strings from "./strings.json" with { type: "json" };
import {
  JUST_RESET,
  alertNote,
  alertOf,
  blockedNote,
  buildRows,
  detailOf,
  fitPill,
  formatAge,
  formatAmount,
  formatClock,
  formatCountdown,
  formatFull,
  formatPercent,
  formatReset,
  hasOutlook,
  headerCells,
  hintOf,
  hintText,
  isUrgent,
  liveOutlook,
  loginCommand,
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
  themeOf,
  toneOf,
  toneWord,
  canDrag,
  untilNextMinute,
  wantsHover,
  OPACITY_DEFAULT,
  OPACITY_MAX,
  OPACITY_MIN,
  backgroundTint,
  needsStrongInk,
  type Headline,
  type Snapshot,
} from "./view.ts";

const ORDER = ["claude", "codex", "antigravity", "kiro", "opencode"];
const SHORT: Record<string, string> = { claude: "Cl", codex: "Cx", kiro: "Ki" };
const head = (name: string, short: string, percent: number): Headline => ({
  name,
  short,
  kind: "fiveHour",
  label: "5h",
  percent,
  level: "normal",
});
const fixture: Snapshot[] = JSON.parse(
  readFileSync(new URL("../../../tests/fixtures/hud_snapshots.json", import.meta.url), "utf8"),
);

test("both languages have the same keys", () => {
  assert.deepEqual(Object.keys(strings.ko).sort(), Object.keys(strings.en).sort());
  for (const lang of ["ko", "en"] as const) {
    for (const value of Object.values(strings[lang])) assert.ok(value.trim().length > 0);
  }
  assert.equal(text("ko", "ui.ago", "12m"), "12m 전");
  assert.equal(text("en", "ui.ago", "12m"), "12m ago");
});

test("countdown formats", () => {
  const m = 60_000;
  assert.equal(formatCountdown((3 * 60 + 5) * m + 30_000), "3h05");
  assert.equal(formatCountdown((13 * 1440 + 21 * 60 + 7) * m), "13d21h");
  assert.equal(formatCountdown(12 * m), "12m");
  assert.equal(formatCountdown(-5), "0m");
  assert.equal(formatAge(12 * m), "12m");
  assert.equal(formatAge(3 * 60 * m), "3h");
  assert.equal(formatAge(2 * 1440 * m), "2d");
  assert.equal(untilNextMinute(120_000), 60_000);
  assert.equal(untilNextMinute(120_500), 59_500);
});

test("fixture rows cover every state", () => {
  const rows = buildRows(fixture, ORDER);
  assert.deepEqual(
    rows.map((r) => r.name),
    ["Claude", "Codex", "AG·Gem", "Kiro", "OpenCode"],
  );
  const [claude, codex, ag, kiro, opencode] = rows;
  assert.ok(claude.kind === "data" && claude.label === "7d" && claude.window === "sevenDay" && claude.level === "warn");
  assert.ok(codex.kind === "data" && codex.window === "fiveHour" && codex.level === "normal" && codex.stale);
  assert.ok(ag.kind === "data" && ag.level === "blocked" && ag.percent === 100 && ag.instead === "5h");
  assert.ok(kiro.kind === "note" && kiro.reason === "err.transient");
  assert.ok(opencode.kind === "note" && opencode.reason === "err.auth");
  const outlooks = (mode: "compact1Line" | "dual2Line") =>
    buildRows(fixture, ORDER, mode).flatMap((r) => (r.kind === "data" ? [`${r.label}:${r.outlook}`] : []));
  assert.deepEqual(outlooks("compact1Line"), ["7d:runsOut", "5h:unknown", "7d:exhausted"]);
  assert.deepEqual(outlooks("dual2Line"), [
    "7d:runsOut",
    "7d:runsOut",
    "5h:unknown",
    "7d:safe",
    "5h:unknown",
    "7d:exhausted",
  ]);
  const lines = fixture.flatMap((s) => [s.headline, ...(s.rows ?? []), s.compact]).filter((h) => h !== undefined);
  const longer = lines.filter((h) => h.kind !== "fiveHour");
  for (const outlook of ["unknown", "safe", "runsOut", "exhausted"]) {
    assert.ok(longer.some((h) => h.outlook === outlook), outlook);
  }
  assert.ok(lines.some((h) => h.kind === "fiveHour"));
  for (const h of lines.filter((h) => h.kind === "fiveHour")) {
    assert.ok(h.outlook === "unknown" && h.runsOutAt === undefined && h.urgentAt === undefined);
  }
  const now = Math.max(...fixture.map((s) => s.observedAt ?? 0));
  const looks = buildRows(fixture, ORDER, "dual2Line").map((r) =>
    r.kind === "data"
      ? `${toneOf(r.level, r.resetSeenAt, now)}${hasOutlook(r.window) && isUrgent(r.outlook, r.runsOutAt, r.urgentAt, now) ? "!" : ""}`
      : "note",
  );
  assert.deepEqual(looks, ["warn!", "normal", "reset", "normal", "danger", "blocked", "note", "note"]);
});

test("the one-line view and the pill use the chosen limit", () => {
  const snap: Snapshot = {
    provider: "claude",
    status: "ok",
    installed: true,
    stale: false,
    headline: { ...head("Claude", "Cl", 80), kind: "sevenDay", label: "7d" },
    compact: { ...head("Claude", "Cl", 30), outlook: "runsOut", runsOutAt: 5 },
  };
  const [one] = buildRows([snap], ORDER, "compact1Line");
  assert.ok(one.kind === "data" && one.label === "5h" && one.window === "fiveHour" && one.outlook === "runsOut" && one.runsOutAt === 5);
  assert.deepEqual(pillItems("en", buildRows([snap], ORDER), "used", 0).map((i) => i.text), ["Cl 30%"]);
  const [old] = buildRows([{ ...snap, compact: undefined }], ORDER);
  assert.ok(old.kind === "data" && old.label === "7d" && old.outlook === "unknown" && old.runsOutAt === null);
});

test("the title row follows the language and the numbers shown", () => {
  assert.deepEqual(headerCells("ko", "used"), ["이름", "주기", "사용량", "리셋", "예상 소진"]);
  assert.deepEqual(headerCells("ko", "remaining"), ["이름", "주기", "남은량", "리셋", "예상 소진"]);
  assert.deepEqual(headerCells("en", "used"), ["Tool", "Limit", "Used", "Reset", "Runs out"]);
  assert.deepEqual(headerCells("en", "remaining"), ["Tool", "Limit", "Left", "Reset", "Runs out"]);
});

test("the runs-out column and its tooltip", () => {
  const m = 60_000;
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const at = now + 80 * m;
  const reset = at + 40 * m;
  assert.equal(outlookCell("ko", "runsOut", at, now), "1h20");
  assert.equal(outlookCell("en", "runsOut", now + 11 * 1440 * m + 14 * 60 * m, now), "11d14h");
  assert.equal(outlookCell("ko", "runsOut", now, now), "—");
  assert.equal(outlookCell("en", "runsOut", null, now), "—");
  assert.equal(liveOutlook("runsOut", now - 1, now), "unknown");
  assert.equal(outlookCell("ko", "safe", null, now), "여유");
  assert.equal(outlookCell("en", "safe", null, now), "OK");
  assert.equal(outlookCell("ko", "exhausted", null, now), "소진");
  assert.equal(outlookCell("en", "exhausted", null, now), "Out");
  assert.equal(outlookCell("en", "unknown", null, now), "—");
  const ko = outlookNote("ko", "runsOut", at, reset, now, "UTC");
  assert.equal(ko, `지금 속도면 1h20 뒤(${formatFull("ko", at, "UTC")}) 소진, 리셋보다 40m 빠름`);
  const en = outlookNote("en", "runsOut", at, reset, now, "UTC");
  assert.equal(en, `At this pace it runs out in 1h20 (${formatFull("en", at, "UTC")}), 40m before the reset`);
  assert.equal(outlookNote("en", "safe", null, reset, now), "At this pace it lasts until the reset");
  assert.equal(outlookNote("ko", "runsOut", now - 1, reset, now), strings.ko["ui.outlook.unknown.note"]);
  assert.equal(outlookNote("en", "exhausted", null, null, now), strings.en["ui.outlook.exhausted.note"]);
  assert.equal(text("ko", "ui.instead", "5h", "7d"), "고른 5h 대신 소진된 7d 한도를 표시");
  assert.equal(text("en", "ui.instead", "5h", "7d"), "Showing the used-up 7d limit instead of the chosen 5h");
});

test("locked tools explain the pause", () => {
  const locked: Snapshot = {
    provider: "kiro",
    status: "error",
    installed: true,
    stale: false,
    locked: true,
    name: "Kiro",
    troubleSeverity: "transient",
  };
  const [row] = buildRows([locked], ORDER);
  assert.ok(row.kind === "note" && row.reason === "err.locked" && row.name === "Kiro");
});

test("missing tools make no rows unless they report limits", () => {
  const missing: Snapshot = { provider: "kiro", status: "setup", installed: false, stale: false };
  const remembered: Snapshot = {
    provider: "codex",
    status: "ok",
    installed: false,
    stale: true,
    fiveHour: { usedPercent: 20 },
    headline: head("Codex", "Cx", 20),
  };
  const rows = buildRows([missing, remembered], ORDER);
  assert.deepEqual(rows.map((r) => r.provider), ["codex"]);
});

test("the pill lists every tool in display order with its state", () => {
  const snap = (provider: string, p: number): Snapshot => ({
    provider,
    status: "ok",
    installed: true,
    stale: false,
    fiveHour: { usedPercent: p },
    headline: head(provider, SHORT[provider] ?? provider, p),
  });
  const rows = buildRows([snap("kiro", 50), snap("codex", 70), snap("claude", 50)], ORDER);
  assert.deepEqual(pillItems("en", rows, "used", 0).map((i) => i.text), ["Cl 50%", "Cx 70%", "Ki 50%"]);
  assert.deepEqual(pillItems("en", [], "used", 0), []);

  const now = Math.max(...fixture.map((s) => s.observedAt ?? 0));
  const all = pillItems("ko", buildRows(fixture, ORDER), "used", now);
  assert.deepEqual(all.map((i) => i.text), ["Cl 80%", "Cx 2%", "AG 100%", "Ki —", "OC —"]);
  assert.deepEqual(all.map((i) => i.tone), ["warn", "reset", "blocked", null, null]);
  assert.deepEqual(all.map((i) => i.span), ["long", "short", "long", null, null]);
  for (const i of all) assert.ok(i.text.startsWith(`${i.short} `), i.text);
  assert.deepEqual(all.map((i) => i.stale), [false, true, false, false, false]);
  assert.deepEqual(all.map((i) => i.urgent), [true, false, false, false, false]);
  assert.equal(all[2].title, "AG·Gem 7d 100% 사용 소진");
  assert.equal(all[3].title, "Kiro 일시 오류");
  const left = pillItems("en", buildRows(fixture, ORDER), "remaining", now);
  assert.deepEqual(left.slice(0, 3).map((i) => [i.text, i.tone]), [
    ["Cl 20%", "warn"],
    ["Cx 98%", "reset"],
    ["AG 0%", "blocked"],
  ]);

  const m = 60_000;
  const due: Headline = { ...head("Claude", "Cl", 40), outlook: "runsOut", runsOutAt: now + 20 * m, urgentAt: now - 10 * m };
  const hurried: Snapshot = { ...snap("claude", 40), headline: { ...due, kind: "sevenDay", label: "7d" } };
  const [soon] = pillItems("en", buildRows([hurried], ORDER), "used", now);
  assert.ok(soon.urgent && soon.tone === "normal");
  assert.equal(soon.title, "Claude 7d 40% used Runs out in 20m");
  const [five] = pillItems("en", buildRows([{ ...hurried, headline: due }], ORDER), "used", now);
  assert.ok(!five.urgent && five.tone === "normal");
  assert.equal(five.title, "Claude 5h 40% used");
});

test("the pill grows to fit every tool and folds the last ones into +n", () => {
  const edge = 20;
  const join = 15;
  const dash = fitPill([9], join, 14, edge, 1920);
  assert.deepEqual(dash, { count: 1, width: 29 });
  assert.deepEqual(fitPill([40.2], join, 14, edge, 1920), { count: 1, width: 61 });
  const full = [52.4, 52.4, 52.4, 52.4, 52.4];
  const wide = fitPill(full, join, 14, edge, 1920);
  assert.deepEqual(wide, { count: 5, width: Math.ceil(edge + 5 * 52.4 + 4 * join) });
  assert.deepEqual(fitPill(full, join, 14, edge, wide.width), wide);
  assert.deepEqual(fitPill(full, join, 14, edge, wide.width - 1), { count: 4, width: Math.ceil(edge + 4 * 52.4 + 14 + 4 * join) });
  assert.deepEqual(fitPill(full, join, 14, edge, 50), { count: 1, width: 50 });
});

test("state colors follow the level first and a fresh reset second", () => {
  const t0 = Date.UTC(2025, 0, 2, 10, 0);
  assert.equal(toneOf("normal", null, t0), "normal");
  assert.equal(toneOf("normal", t0, t0), "reset");
  assert.equal(toneOf("normal", t0, t0 + JUST_RESET - 1), "reset");
  assert.equal(toneOf("normal", t0, t0 + JUST_RESET), "normal");
  assert.equal(toneOf("normal", t0, t0 - 1), "normal");
  for (const level of ["warn", "danger", "blocked"] as const) assert.equal(toneOf(level, t0, t0), level);
  assert.equal(toneWord("ko", "reset"), "방금 리셋됨");
  assert.equal(toneWord("en", "reset"), "Just reset");
  assert.equal(toneWord("en", "blocked"), "Used up");
  assert.equal(toneWord("en", "normal"), "");
});

test("the runs-out time turns urgent in the last tenth of the period", () => {
  const m = 60_000;
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const week = now + 16 * 60 * m + 48 * m;
  assert.equal(isUrgent("runsOut", week, week - (7 * 1440 * m) / 10, now), true);
  assert.equal(isUrgent("runsOut", week + 1, week + 1 - (7 * 1440 * m) / 10, now), false);
  assert.equal(isUrgent("runsOut", null, now - m, now), false);
  assert.equal(isUrgent("runsOut", now - 1, now - m, now), false);
  assert.equal(isUrgent("safe", null, null, now), false);
  assert.equal(isUrgent("exhausted", null, null, now), false);
  assert.equal(isUrgent("runsOut", week, null, now), false);
  assert.equal(hasOutlook("fiveHour"), false);
  for (const kind of ["sevenDay", "modelWeekly", "extraUsage", "monthly"] as const) assert.equal(hasOutlook(kind), true);
});

test("five-hour limits get one color and the longer limits share another", () => {
  assert.equal(spanOf("fiveHour"), "short");
  for (const kind of ["sevenDay", "modelWeekly", "extraUsage", "monthly"] as const) assert.equal(spanOf(kind), "long");
  const rows = buildRows(fixture, ORDER, "dual2Line").flatMap((r) => (r.kind === "data" ? [`${r.label}:${spanOf(r.window)}`] : []));
  assert.deepEqual(rows, ["7d:long", "7d:long", "5h:short", "7d:long", "5h:short", "7d:long"]);
});

const ago = (minutes: number) => minutes * 60_000;
const dual: Snapshot = {
  provider: "claude",
  status: "ok",
  installed: true,
  stale: false,
  headline: head("Claude", "Cl", 40),
  rows: [head("Claude", "Cl", 40), { ...head("Claude", "Cl", 75), kind: "sevenDay", label: "7d" }],
};

test("two-line layout adds a continuation row the pill ignores", () => {
  const one = buildRows([dual], ORDER, "compact1Line");
  assert.equal(one.length, 1);
  const two = buildRows([dual], ORDER, "dual2Line");
  assert.deepEqual(
    two.map((r) => (r.kind === "data" ? [r.label, r.percent, r.cont] : null)),
    [
      ["5h", 40, false],
      ["7d", 75, true],
    ],
  );
  assert.deepEqual(pillItems("en", two, "used", 0).map((i) => i.text), ["Cl 40%"]);
  const single = buildRows([{ ...dual, rows: undefined }], ORDER, "dual2Line");
  assert.equal(single.length, 1);
});

test("remaining mode shows what is left and clamps", () => {
  assert.equal(shownPercent(30, "used"), 30);
  assert.equal(shownPercent(30, "remaining"), 70);
  assert.equal(shownPercent(120, "used"), 100);
  assert.equal(shownPercent(120, "remaining"), 0);
  assert.equal(shownPercent(-5, "remaining"), 100);
  assert.equal(formatPercent(shownPercent(33.4, "remaining")), "67%");
});

test("reset times show as a countdown or a clock", () => {
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const today = Date.UTC(2025, 0, 2, 13, 5);
  const later = Date.UTC(2025, 0, 9, 1, 0);
  assert.equal(formatReset("en", today, now, "countdown", "UTC"), "3h05");
  assert.equal(formatReset("en", today, now, "datetime", "UTC"), "13:05");
  assert.equal(formatReset("en", later, now, "datetime", "UTC"), "1/9");
  assert.equal(formatReset("ko", later, now, "datetime", "UTC"), "1. 9.");
  assert.equal(formatClock("ko", Date.UTC(2025, 0, 2, 0, 7), now, "UTC"), "00:07");
  const night = Date.UTC(2025, 0, 2, 16, 0);
  assert.equal(formatClock("en", night, now, "UTC"), "16:00");
  assert.equal(formatClock("en", night, now, "Asia/Seoul"), "1/3");
  assert.match(formatFull("en", today, "UTC"), /2025/);
  assert.match(formatFull("ko", today, "UTC"), /2025/);
  assert.equal(formatCountdown(ago(90)), "1h30");
});

test("trouble hints match the error grade", () => {
  const base: Snapshot = { provider: "opencode", status: "error", installed: true, stale: false, trouble: "x" };
  const auth = hintOf({ ...base, troubleSeverity: "auth" });
  assert.deepEqual(auth, { key: "hint.auth", value: "opencode auth login" });
  assert.equal(
    hintOf({ ...base, troubleSeverity: "auth", trouble: "expired (run: opencode auth login --x)" })?.value,
    "opencode auth login --x",
  );
  assert.equal(hintText("en", auth), "Sign-in needed. Run in a terminal: opencode auth login");
  assert.equal(hintOf({ ...base, troubleSeverity: "setup" })?.key, "hint.setup");
  assert.equal(hintOf({ ...base, status: "setup", installed: false })?.key, "hint.setup");
  assert.equal(hintOf({ ...base, troubleSeverity: "transient" })?.key, "hint.transient");
  assert.equal(hintOf({ ...base, locked: true })?.key, "hint.locked");
  assert.equal(hintText("ko", hintOf({ ...base, locked: true })), "모델 응답으로 처리될 수 있어 자동 조회를 멈췄습니다");
  assert.equal(hintOf({ ...base, status: "no-data" }), null);
  assert.equal(loginCommand("unknown"), "");
  for (const id of ORDER) assert.notEqual(loginCommand(id), "");
  const [row] = buildRows([{ ...dual, trouble: "slow", troubleSeverity: "transient", stale: true }], ORDER);
  assert.ok(row.kind === "data" && row.hint?.key === "hint.transient");
});

test("appearance can force a theme and contrast follows either switch", () => {
  assert.deepEqual(themeOf("auto", false, true, false), { dark: true, contrast: false });
  assert.deepEqual(themeOf("light", false, true, false), { dark: false, contrast: false });
  assert.deepEqual(themeOf("dark", false, false, false), { dark: true, contrast: false });
  assert.deepEqual(themeOf("auto", true, false, false), { dark: false, contrast: true });
  assert.deepEqual(themeOf("auto", false, false, true), { dark: false, contrast: true });
});

test("the toolbar opens when the pointer is already over the restored panel", () => {
  assert.equal(wantsHover(true, null, false, false), true);
  assert.equal(wantsHover(false, null, false, false), false);
  assert.equal(wantsHover(true, "below", false, false), false);
  assert.equal(wantsHover(true, null, true, false), false);
  assert.equal(wantsHover(true, null, false, true), false);
  assert.equal(wantsHover(true, null, false, false, false), true);
  assert.equal(wantsHover(true, null, false, false, true), false);
});

test("ghost mode and the position lock stop dragging but only ghost mode stops the toolbar", () => {
  assert.equal(canDrag({ clickThrough: false, lockPosition: false }), true);
  assert.equal(canDrag({ clickThrough: true, lockPosition: false }), false);
  assert.equal(canDrag({ clickThrough: false, lockPosition: true }), false);
  assert.equal(canDrag({ clickThrough: true, lockPosition: true }), false);
  assert.equal(canDrag(null), true);
  assert.equal(canDrag(undefined), true);
  const locked = { clickThrough: false, lockPosition: true };
  assert.equal(wantsHover(true, null, false, false, locked.clickThrough), true);
});

test("ghost mode and position lock are labelled in both languages", () => {
  const keys = [
    "tray.clickThrough",
    "tray.lockPosition",
    "settings.clickThrough",
    "settings.clickThrough.note.windows",
    "settings.clickThrough.note.macos",
    "settings.lockPosition",
    "settings.lockPosition.note",
  ];
  const table = strings as Record<string, Record<string, string>>;
  assert.deepEqual(Object.keys(table.ko).sort(), Object.keys(table.en).sort());
  for (const lang of ["ko", "en"]) {
    for (const key of keys) assert.ok(table[lang][key]?.trim(), `${lang}:${key}`);
  }
  assert.notEqual(table.ko["tray.clickThrough"], table.en["tray.clickThrough"]);
});

test("edge snapping is labelled in both languages and names the Shift escape", () => {
  const table = strings as Record<string, Record<string, string>>;
  for (const lang of ["ko", "en"]) {
    assert.ok(table[lang]["settings.edgeSnap"]?.trim(), `${lang}:settings.edgeSnap`);
    assert.match(table[lang]["settings.edgeSnap.note"] ?? "", /Shift/);
  }
  assert.notEqual(table.ko["settings.edgeSnap"], table.en["settings.edgeSnap"]);
});

test("fullscreen auto-hide is labelled in both languages for both systems", () => {
  const table = strings as Record<string, Record<string, string>>;
  const keys = ["settings.hideInFullscreen", "settings.hideInFullscreen.note.windows", "settings.hideInFullscreen.note.macos"];
  for (const lang of ["ko", "en"]) {
    for (const key of keys) assert.ok(table[lang][key]?.trim(), `${lang}:${key}`);
  }
  for (const key of keys) assert.notEqual(table.ko[key], table.en[key]);
});

type Rgba = [number, number, number, number];
const themeCss = readFileSync(new URL("./theme.css", import.meta.url), "utf8");

function tokens(selector: string): Record<string, string> {
  const start = themeCss.indexOf(`${selector} {`);
  assert.ok(start >= 0, selector);
  const body = themeCss.slice(start, themeCss.indexOf("}", start));
  return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));
}

function color(theme: Record<string, string>, name: string): Rgba {
  const value = theme[name] ?? "";
  const ref = value.match(/^var\(--([\w-]+)\)$/);
  if (ref) return color(theme, ref[1]);
  const hex = value.match(/^#([0-9a-f]{6})$/i);
  if (hex) return [0, 2, 4].map((i) => parseInt(hex[1].slice(i, i + 2), 16)).concat(1) as Rgba;
  const rgb = value.match(/^rgb\((\d+) (\d+) (\d+)(?: \/ ([\d.]+))?\)$/);
  assert.ok(rgb, `${name}: ${value}`);
  return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3]), rgb[4] === undefined ? 1 : Number(rgb[4])];
}

function over(top: Rgba, below: Rgba): Rgba {
  const a = top[3];
  return [0, 1, 2].map((i) => top[i] * a + below[i] * (1 - a)).concat(1) as Rgba;
}

function luminance(c: Rgba): number {
  const [r, g, b] = c.slice(0, 3).map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: Rgba, b: Rgba): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

test("text, bars and icons stay readable over a white or black desktop", () => {
  const light = tokens(":root");
  const dark = { ...light, ...tokens(":root.dark") };
  const high = tokens(":root.contrast");
  assert.equal(color(light, "surface")[3], 0.92);
  assert.equal(color(dark, "surface")[3], 0.92);
  const texts = ["text", "text-2", "normal", "short", "long", "warn", "danger", "blocked", "reset"];
  const marks = ["normal", "short", "long", "warn-fill", "danger-fill", "blocked-fill", "reset-fill"];
  for (const [name, base] of [
    ["light", light],
    ["dark", dark],
  ] as const) {
    for (const theme of [base, { ...base, ...high }]) {
      for (const desk of [
        [255, 255, 255, 1],
        [0, 0, 0, 1],
      ] as Rgba[]) {
        const surface = over(color(theme, "surface"), desk);
        for (const key of texts) {
          const ratio = contrast(color(theme, key), surface);
          assert.ok(ratio >= 4.5, `${name} ${key} ${ratio.toFixed(2)} over ${desk[0]}`);
        }
        for (const key of marks) {
          const ratio = contrast(color(theme, key), surface);
          assert.ok(ratio >= 3, `${name} ${key} ${ratio.toFixed(2)} over ${desk[0]}`);
        }
      }
    }
  }
});

test("the even-pace mark flips with the numbers shown and joins the tooltip", () => {
  assert.equal(shownPaceMark(null, "used"), null);
  assert.equal(shownPaceMark(Number.NaN, "used"), null);
  assert.equal(shownPaceMark(42.5, "used"), 42.5);
  assert.equal(shownPaceMark(42.5, "remaining"), 57.5);
  assert.equal(shownPaceMark(0, "remaining"), 100);
  assert.equal(shownPaceMark(120, "used"), 100);
  assert.equal(shownPaceMark(-3, "remaining"), 100);
  assert.equal(paceNote("ko", 28.6, "used"), "균등 기준 29% 사용");
  assert.equal(paceNote("en", 28.6, "remaining"), "Even pace 71% left");
  assert.equal(paceNote("en", null, "used"), "");
  const rows = buildRows(fixture, ORDER, "dual2Line");
  const marks = rows.flatMap((r) => (r.kind === "data" ? [`${r.label}:${r.paceExpectedPercent}`] : []));
  assert.deepEqual(marks, ["7d:28.6", "7d:14.3", "5h:0.3", "7d:14.2", "5h:20", "7d:28.6"]);
  const plain: Snapshot = { provider: "kiro", status: "ok", installed: true, stale: false, headline: head("Kiro", "Ki", 10) };
  const [row] = buildRows([plain], ORDER);
  assert.ok(row.kind === "data" && row.paceExpectedPercent === null);
});

test("the recommended star sits on the first row of one tool and names itself", () => {
  const two = (provider: string, name: string, star: boolean): Snapshot => ({
    provider,
    status: "ok",
    installed: true,
    stale: false,
    headline: head(name, name.slice(0, 2), 10),
    rows: [head(name, name.slice(0, 2), 10), { ...head(name, name.slice(0, 2), 20), kind: "sevenDay", label: "7d" }],
    recommendedNext: star,
  });
  const snaps = [two("claude", "Claude", false), two("codex", "Codex", true)];
  const stars = (mode: "compact1Line" | "dual2Line") =>
    buildRows(snaps, ORDER, mode).map((r) => (r.kind === "data" ? `${r.name}:${r.cont}:${r.recommendedNext}` : ""));
  assert.deepEqual(stars("compact1Line"), ["Claude:false:false", "Codex:false:true"]);
  assert.deepEqual(stars("dual2Line"), ["Claude:false:false", "Claude:true:false", "Codex:false:true", "Codex:true:false"]);
  assert.ok(buildRows(fixture, ORDER).every((r) => r.kind === "note" || r.recommendedNext === false));
  assert.equal(text("ko", "ui.recommended"), "다음 추천 도구");
  assert.equal(text("en", "ui.recommended"), "Recommended next tool");
});

test("blocked notes name the used-up limit and when it frees up", () => {
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const at = now + (2 * 60 + 5) * 60_000;
  assert.equal(blockedNote("en", undefined, now), "");
  assert.equal(blockedNote("en", { kind: "sevenDay", label: "7d" }, now), "Blocked by the used-up 7d limit");
  assert.equal(blockedNote("ko", { kind: "sevenDay", label: "7d", resetsAt: now }, now), "소진된 7d 한도 때문에 지금은 쓸 수 없음");
  assert.equal(
    blockedNote("en", { kind: "fiveHour", label: "5h", resetsAt: at }, now, "UTC"),
    `Blocked by the used-up 5h limit for 2h05 more (until ${formatFull("en", at, "UTC")})`,
  );
  assert.equal(
    blockedNote("ko", { kind: "fiveHour", label: "5h", resetsAt: at }, now, "UTC"),
    `소진된 5h 한도 때문에 2h05 더 쓸 수 없음(${formatFull("ko", at, "UTC")}까지)`,
  );
});

test("credit amounts group thousands and keep up to two decimals", () => {
  assert.equal(formatAmount({ used: 1234.5, total: 2000 }), "1,234.5 / 2,000");
  assert.equal(formatAmount({ used: 0, total: 50 }), "0 / 50");
  assert.equal(formatAmount({ used: 12.346, total: 1_000_000 }), "12.35 / 1,000,000");
  assert.equal(formatAmount({ used: 7.1, total: 10.25 }), "7.1 / 10.25");
  assert.equal(formatAmount({ used: -3, total: 10 }), "-3 / 10");
  assert.equal(formatAmount({ used: -0.001, total: 999.999 }), "0 / 1,000");
});

test("the detail view lists every limit with its reset, outlook and pace", () => {
  const now = Math.max(...fixture.map((s) => s.observedAt ?? 0));
  const claude = fixture.find((s) => s.provider === "claude")!;
  const named = { ...claude, modelWeekly: { ...claude.modelWeekly!, label: " Opus " } };
  const d = detailOf("en", named, "used", "countdown", now);
  assert.equal(d.provider, "claude");
  assert.equal(d.name, "Claude");
  assert.deepEqual(
    d.windows.map((w) => `${w.window}:${w.label}:${w.percent}:${w.tone}:${w.span}:${w.outlook}:${w.outlookText}:${w.pace}`),
    [
      "sevenDay:7d:80:warn:long:runsOut:12h00:28.6",
      "modelWeekly:7d Opus:40:normal:long:runsOut:1d12h:14.3",
      "extraUsage:Mo Extra:85:warn:long:unknown:—:null",
    ],
  );
  assert.equal(d.windows[0].reset, formatCountdown(1798886734000 - now));
  assert.deepEqual(d.windows.map((w) => w.amount), [null, null, null]);
  assert.equal(d.blocked, "");
  assert.deepEqual(d.chips, []);
  assert.equal(d.trouble, null);
  assert.ok(!d.signIn && !d.copyCmd && !d.settings && !d.troubled);
  assert.equal(detailOf("ko", named, "used", "countdown", now).windows[2].label, "Mo 추가");
  const left = detailOf("en", claude, "remaining", "datetime", now, null, "UTC");
  assert.deepEqual(left.windows.map((w) => w.percent), [20, 60, 15]);
  assert.equal(left.windows[0].pace, 71.4);
  assert.equal(left.windows[0].reset, formatClock("en", 1798886734000, now, "UTC"));
  const codex = detailOf("en", fixture.find((s) => s.provider === "codex")!, "used", "countdown", now);
  assert.deepEqual(codex.windows.map((w) => `${w.label}:${w.tone}:${w.outlook}:${w.outlookText}`), ["5h:reset:null:", "7d:normal:safe:OK"]);
  assert.ok(codex.troubled && codex.trouble?.detail === "codex app-server timed out" && !codex.signIn);
});

test("the detail view shows Kiro credits from the raw limits", () => {
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const kiro: Snapshot = {
    provider: "kiro",
    status: "ok",
    installed: true,
    stale: false,
    name: "Kiro",
    short: "Ki",
    monthly: { usedPercent: 61.7, resetsAt: now + 3 * 1440 * 60_000, amount: { used: 1234.5, total: 2000 } },
  };
  const d = detailOf("en", kiro, "used", "countdown", now);
  assert.equal(d.windows.length, 1);
  const [w] = d.windows;
  assert.deepEqual(
    [w.window, w.label, w.percent, w.tone, w.reset, w.outlook, w.outlookText, w.pace, w.amount],
    ["monthly", "Mo", 61.7, "normal", "3d0h", "unknown", "—", null, "1,234.5 / 2,000"],
  );
  const plain = detailOf("en", { ...kiro, monthly: { usedPercent: 10 } }, "used", "countdown", now);
  assert.equal(plain.windows[0].amount, null);
  assert.equal(plain.windows[0].reset, "—");
});

test("Antigravity model groups become chips and the chosen one falls back to auto", () => {
  const now = Math.max(...fixture.map((s) => s.observedAt ?? 0));
  const ag = fixture.find((s) => s.provider === "antigravity")!;
  const chips = (chosen: string | null) =>
    detailOf("en", ag, "used", "countdown", now, chosen).chips.map((c) => `${c.group}:${c.label}:${c.title}:${c.active}`);
  assert.deepEqual(chips(null), [
    "null:Auto:Auto:true",
    "Gemini Models:Gemini Models:Gemini Models:false",
    "Claude and GPT models:Claude and GPT models:Claude and GPT models:false",
  ]);
  assert.deepEqual(chips("Claude and GPT models").map((c) => c.endsWith(":true")), [false, false, true]);
  assert.deepEqual(chips("Gone").map((c) => c.endsWith(":true")), [true, false, false]);
  assert.equal(detailOf("ko", ag, "used", "countdown", now).chips[0].label, "자동");
  const d = detailOf("en", ag, "used", "countdown", now, null, "UTC");
  assert.deepEqual(d.windows.map((w) => `${w.label}:${w.percent}:${w.tone}`), ["5h:90:danger", "7d:100:blocked"]);
  assert.equal(d.blocked, `Blocked by the used-up 7d limit for 5d0h more (until ${formatFull("en", 1798886734000, "UTC")})`);
  const raw = detailOf("en", { ...ag, details: undefined, activeGroup: "Claude and GPT models" }, "used", "countdown", now);
  assert.deepEqual(raw.windows.map((w) => `${w.label}:${w.percent}`), ["5h:20", "7d:55"]);
  const lost = detailOf("en", { ...ag, details: undefined, activeGroup: "Gone" }, "used", "countdown", now);
  assert.deepEqual(lost.windows.map((w) => w.percent), [90, 100]);
  const one = { ...ag, slots: ag.slots!.slice(0, 1) };
  assert.deepEqual(detailOf("en", one, "used", "countdown", now).chips, []);
  const other = { ...ag, provider: "claude" };
  assert.deepEqual(detailOf("en", other, "used", "countdown", now).chips, []);
});

test("detail trouble follows the error grade and offers the matching actions", () => {
  const now = Math.max(...fixture.map((s) => s.observedAt ?? 0));
  const kiro = detailOf("en", fixture.find((s) => s.provider === "kiro")!, "used", "countdown", now);
  assert.deepEqual(kiro.trouble, {
    reason: text("en", "err.transient"),
    hint: text("en", "hint.transient"),
    detail: "kiro-cli chat timed out",
  });
  assert.deepEqual(kiro.windows, []);
  assert.ok(kiro.troubled && !kiro.signIn && !kiro.copyCmd && !kiro.settings);
  const auth = detailOf("en", fixture.find((s) => s.provider === "opencode")!, "used", "countdown", now);
  assert.equal(auth.trouble?.reason, text("en", "err.auth"));
  assert.equal(auth.trouble?.hint, "Sign-in needed. Run in a terminal: opencode auth login");
  assert.ok(auth.signIn && auth.copyCmd && !auth.settings);
  const base: Snapshot = { provider: "kiro", status: "setup", installed: false, stale: false, troubleSeverity: "setup" };
  const setup = detailOf("ko", base, "used", "countdown", now);
  assert.ok(setup.settings && !setup.signIn && !setup.copyCmd);
  assert.equal(setup.trouble?.detail, "");
  assert.equal(setup.trouble?.hint, text("ko", "hint.setup"));
  const locked = detailOf("en", { ...base, status: "error", installed: true, troubleSeverity: undefined, locked: true }, "used", "countdown", now);
  assert.equal(locked.trouble?.reason, text("en", "err.locked"));
  assert.ok(!locked.settings && !locked.signIn);
  const quiet = detailOf("en", { ...base, status: "ok", installed: true, troubleSeverity: undefined, trouble: "  " }, "used", "countdown", now);
  assert.ok(quiet.troubled && quiet.trouble?.detail === "");
});

test("alerts mark every row and the pill entry of a tool and explain how to dismiss", () => {
  const marked = fixture.map((s) => (s.provider === "claude" ? { ...s, alert: "limit" as const } : s));
  const rows = buildRows(marked, ORDER, "dual2Line");
  const claude = rows.filter((r) => r.provider === "claude");
  assert.ok(claude.length > 1);
  assert.ok(claude.every((r) => r.alert === "limit"));
  assert.ok(rows.filter((r) => r.provider !== "claude").every((r) => r.alert === null));
  const note = buildRows([{ provider: "kiro", status: "error", installed: true, stale: false, alert: "recovered" }], ORDER);
  assert.equal(note[0].alert, "recovered");

  const items = pillItems("en", rows, "used", 0);
  const item = items.find((i) => i.provider === "claude");
  assert.equal(item?.alert, "limit");
  assert.ok(item?.title.includes("Reached the danger level"), item?.title);
  assert.equal(items.find((i) => i.provider === "codex")?.alert, null);

  assert.equal(alertOf(rows), "limit");
  assert.equal(alertOf(note), "recovered");
  assert.equal(alertOf(buildRows(fixture, ORDER)), null);
  assert.equal(alertNote("ko", "recovered"), "리셋되어 다시 사용 가능 · 클릭하면 표시 해제");
  assert.equal(alertNote("en", null), "");
});

test("the refresh button names the running refresh in both languages", () => {
  assert.deepEqual(refreshControl("en", false), { label: "Refresh", busy: false });
  assert.deepEqual(refreshControl("en", true), { label: "Refreshing…", busy: true });
  assert.deepEqual(refreshControl("ko", false), { label: "새로고침", busy: false });
  assert.deepEqual(refreshControl("ko", true), { label: "새로고침 중…", busy: true });
});

test("the detail view reports the gap from even pace and draws only real readings", () => {
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const line = (over: Partial<Headline> = {}): Headline => ({
    name: "Codex",
    short: "Cx",
    kind: "sevenDay",
    label: "7d",
    percent: 60,
    level: "normal",
    resetsAt: now + 3_600_000,
    paceDeltaPercent: 18.4,
    paceSeries: [
      { elapsed: 10, used: 5 },
      { elapsed: 40, used: 30 },
      { elapsed: 50, used: 60 },
    ],
    ...over,
  });
  const trend = (lang: "ko" | "en", h: Headline, display: "used" | "remaining" = "used", stale = false) => {
    const snap: Snapshot = { provider: "codex", status: "ok", installed: true, stale, details: [h] };
    return detailOf(lang, snap, display, "countdown", now).windows[0].trend;
  };
  assert.deepEqual(trend("en", line()), {
    badge: "18 pts over",
    note: "18 points ahead of even pace",
    over: true,
    points: [[10, 5], [40, 30], [50, 60]],
    even: [0, 100],
    label: "Trend 5% used → 60% used; dashed line is even pace",
  });
  assert.deepEqual(trend("ko", line(), "remaining"), {
    badge: "18%p 빠름",
    note: "균등 소진보다 18%p 빠름",
    over: true,
    points: [[10, 95], [40, 70], [50, 40]],
    even: [100, 0],
    label: "추세 95% 남음 → 40% 남음, 점선은 균등 소진 기준",
  });
  assert.equal(trend("en", line({ paceDeltaPercent: -12.5 }))?.badge, "13 pts under");
  assert.equal(trend("ko", line({ paceDeltaPercent: -12.5 }))?.badge, "13%p 여유");
  assert.equal(trend("en", line({ paceDeltaPercent: 0.4 }))?.badge, "on pace");
  assert.equal(trend("en", line({ paceDeltaPercent: -0.4 }))?.over, false);

  const thin = trend("en", line({ paceSeries: [{ elapsed: 10, used: 5 }] }));
  assert.deepEqual([thin?.badge, thin?.points, thin?.label], ["18 pts over", [], ""]);
  const broken = [{ elapsed: Number.NaN, used: 1 }, { elapsed: 10, used: 120 }, { elapsed: 20, used: 30 }];
  assert.deepEqual(trend("en", line({ paceSeries: broken }))?.points, []);
  const old = trend("en", line(), "used", true);
  assert.deepEqual([old?.badge, old?.note, old?.points.length], ["", "", 3]);
  for (const h of [
    line({ paceDeltaPercent: undefined, paceSeries: undefined }),
    line({ resetsAt: now }),
    line({ resetsAt: undefined }),
  ]) {
    assert.equal(trend("en", h), undefined);
  }

  assert.equal(sparkPath([[0, 0], [50, 50], [100, 100]]), "M1 22L50 12L99 2");
  assert.equal(sparkPath([]), "");
});

test("the detail card widens its number columns and drops the pace badge below the period name", () => {
  const css = readFileSync(new URL("./style.css", import.meta.url), "utf8");
  const rule = (selector: string) => {
    const start = css.indexOf(`\n${selector} {`);
    assert.notEqual(start, -1, selector);
    return css.slice(start, css.indexOf("}", start));
  };
  assert.match(
    rule(".detail-line"),
    /grid-template-columns: minmax\(0, 1fr\) minmax\(36px, max-content\) minmax\(40px, max-content\) minmax\(44px, max-content\);/,
  );
  assert.match(rule(".detail-line"), /min-height: 16px;/);
  assert.doesNotMatch(rule(".detail-line"), /\n\s+height:/);
  assert.match(rule(".detail-head"), /flex-wrap: wrap;/);
  assert.match(rule(".detail-head .label"), /max-width: 100%;/);
  assert.match(rule(".detail-head .gap"), /line-height: 13px;/);
});

test("the collapsed list keeps 3 px between numbers and short values keep their places", () => {
  const base = { name: 68, label: 24, pct: 36, time: 40, out: 44 };
  assert.deepEqual(rowColumns({ name: 57, label: 15, pct: 30, time: 28, out: 20 }), base);
  assert.deepEqual(rowColumns({ name: 0, label: 0, pct: 0, time: 0, out: 0 }), base);
  const system = { name: 61.4, label: 16.7, pct: 38.2, time: 41.3, out: 44 };
  assert.deepEqual(rowColumns(system), { name: 65, label: 24, pct: 38, time: 41, out: 44 });
  const wide = { name: 62, label: 18, pct: 44.3, time: 41.8, out: 46.8 };
  assert.deepEqual(rowColumns(wide), { name: 62, label: 19, pct: 44, time: 41, out: 46 });
  const stale = { name: 74, label: 18, pct: 44.3, time: 48.7, out: 20 };
  assert.deepEqual(rowColumns(stale), { name: 58, label: 18, pct: 44, time: 48, out: 44 });
  for (const content of [system, wide, stale]) {
    const columns = rowColumns(content);
    assert.equal(Object.values(columns).reduce((a, b) => a + b, 0), 212);
    for (const key of ["pct", "time", "out"] as const) assert.ok(4 - Math.max(0, content[key] - columns[key]) >= 3, key);
  }
});

test("the collapsed list applies the shared columns to every row and grows numbers to the left", () => {
  const css = readFileSync(new URL("./style.css", import.meta.url), "utf8");
  const rule = (selector: string) => {
    const start = css.indexOf(`\n${selector} {`);
    assert.notEqual(start, -1, selector);
    return css.slice(start, css.indexOf("}", start));
  };
  assert.match(
    rule(".row"),
    /grid-template-columns: 10px var\(--col-name, 68px\) var\(--col-label, 24px\) var\(--col-pct, 36px\) var\(--col-time, 40px\) 1fr;/,
  );
  assert.match(rule(".row .pct,\n.row .time"), /display: flex;\s+justify-content: flex-end;/);
  assert.match(rule(".row.head > .label"), /overflow: visible;/);
});

test("the HUD script takes the SVG namespace from parsed markup", () => {
  const source = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
  assert.doesNotMatch(source, /:\/\//);
  assert.match(source, /createElementNS\(svgNamespace\(\), tag\)/);
});

test("the background tint keeps the default look until a value is chosen", () => {
  assert.deepEqual([OPACITY_MIN, OPACITY_DEFAULT, OPACITY_MAX], [75, 92, 100]);
  for (const solid of [false, true]) {
    for (const hovered of [false, true]) {
      assert.equal(backgroundTint(null, solid, hovered), null);
      assert.equal(backgroundTint(undefined, solid, hovered), null);
    }
  }
  for (const bad of [74.9, 100.1, 0, Number.NaN, Number.POSITIVE_INFINITY]) {
    assert.equal(backgroundTint(bad, false, false), null);
  }
});

test("a chosen tint turns solid on hover and under accessibility overrides", () => {
  for (const chosen of [75, 80, 100]) {
    assert.equal(backgroundTint(chosen, false, false), chosen);
    assert.equal(backgroundTint(chosen, false, true), 100);
    assert.equal(backgroundTint(chosen, true, false), 100);
    assert.equal(backgroundTint(chosen, true, true), 100);
  }
});

test("the background opacity setting is labelled in both languages", () => {
  for (const lang of ["ko", "en"] as const) {
    for (const key of ["", ".note", ".solid", ".reset"]) {
      assert.ok(`settings.backgroundOpacity${key}` in strings[lang], `${lang} ${key}`);
    }
  }
});

const staleInk = ([r, g, b]: Rgba): Rgba => {
  const s = 0.25;
  const clamp = (v: number) => Math.min(255, Math.max(0, v));
  return [
    clamp((0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b),
    clamp((0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b),
    clamp((0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b),
    1,
  ];
};

test("stronger ink applies only below the default opacity and never over a solid surface", () => {
  for (const chosen of [null, undefined, 74, 92, 100]) assert.equal(needsStrongInk(chosen, false), false, `${chosen}`);
  for (const chosen of [75, 80, 91]) {
    assert.equal(needsStrongInk(chosen, false), true, `${chosen}`);
    assert.equal(needsStrongInk(chosen, true), false, `${chosen}`);
  }
});

test("every HUD text color keeps 4.5:1 over white and black at every chosen opacity", () => {
  const light = tokens(":root");
  const dark = { ...light, ...tokens(":root.dark") };
  const strongLight = { ...light, ...tokens(":root.strong-ink") };
  const strongDark = { ...dark, ...tokens(":root.strong-ink"), ...tokens(":root.dark.strong-ink") };
  const texts = ["text", "text-2", "short", "long", "warn", "danger", "blocked", "reset"];
  for (const [name, base, strong] of [
    ["light", light, strongLight],
    ["dark", dark, strongDark],
  ] as const) {
    for (let chosen = OPACITY_MIN; chosen <= OPACITY_MAX; chosen++) {
      const boosted = needsStrongInk(chosen, false);
      const theme = boosted ? strong : base;
      for (const desk of [
        [255, 255, 255, 1],
        [0, 0, 0, 1],
      ] as Rgba[]) {
        const solid = color(theme, "surface-solid");
        const surface = over([solid[0], solid[1], solid[2], chosen / 100], desk);
        const unders = boosted ? [surface, over(color(theme, "selected"), surface)] : [surface];
        for (const key of texts) {
          const ink = color(theme, key);
          for (const under of unders) {
            const lowest = Math.min(contrast(ink, under), contrast(staleInk(ink), under));
            assert.ok(lowest >= 4.5, `${name} ${key} ${lowest.toFixed(2)} at ${chosen}% over ${desk[0]}`);
          }
        }
      }
    }
  }
});

test("the HUD turns on stronger ink with the tint and uses it for the selected fills", () => {
  const source = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
  assert.match(source, /classList\.toggle\("strong-ink", needsStrongInk\(chosen, solid\)\)/);
  const css = readFileSync(new URL("./style.css", import.meta.url), "utf8");
  assert.match(css, /\.row\[aria-expanded="true"\] \{\s+background: var\(--selected, var\(--hover\)\);/);
  assert.match(css, /\.chip\.on \{\s+background: var\(--selected, var\(--active\)\);/);
});

test("the detail view dates its own tool's reading and marks old values", () => {
  const now = Date.UTC(2025, 0, 2, 10, 0);
  const m = 60_000;
  const snap = (over: Partial<Snapshot> = {}): Snapshot => ({
    provider: "codex",
    status: "ok",
    installed: true,
    stale: false,
    fiveHour: { usedPercent: 10 },
    observedAt: now - 12 * m,
    ...over,
  });
  const line = (lang: "ko" | "en", s: Snapshot, at = now) => detailOf(lang, s, "used", "countdown", at).observed;
  assert.equal(line("ko", snap()), "12m 전 관측 · 최신 값");
  assert.equal(line("en", snap()), "Observed 12m ago · current");
  assert.equal(line("ko", snap({ stale: true })), "12m 전 관측 · 오래된 값");
  assert.equal(line("en", snap({ stale: true })), "Observed 12m ago · stale");
  assert.equal(line("en", snap(), now + m), "Observed 13m ago · current");
  assert.equal(line("en", snap(), now + 48 * m), "Observed 1h ago · current");
  assert.equal(line("en", snap({ stale: true, observedAt: now - 2 * 1440 * m })), "Observed 2d ago · stale");
  assert.equal(line("en", snap({ observedAt: now })), "Observed 0m ago · current");
  assert.equal(line("en", snap({ observedAt: 0 })), `Observed ${formatAge(now)} ago · current`);
  for (const observedAt of [undefined, now + 1, now + 60 * m, -1, Number.NaN]) {
    assert.equal(line("ko", snap({ observedAt })), "관측 시각 알 수 없음", String(observedAt));
    assert.equal(line("en", snap({ observedAt })), "Observation time unknown", String(observedAt));
    assert.equal(line("ko", snap({ observedAt, stale: true })), "관측 시각 알 수 없음 · 오래된 값", String(observedAt));
    assert.equal(line("en", snap({ observedAt, stale: true })), "Observation time unknown · stale", String(observedAt));
  }
  for (const stale of [false, true]) {
    assert.equal(line("en", snap({ fiveHour: undefined, stale })), "");
    assert.equal(line("ko", snap({ fiveHour: undefined, status: "error", stale })), "");
  }
  const details = snap({ fiveHour: undefined, details: [head("Codex", "Cx", 10)] });
  assert.equal(line("en", details), "Observed 12m ago · current");
  const newest = fixture.map((s) => (s.provider === "claude" ? { ...s, observedAt: now } : { ...s, observedAt: now - 5 * 60 * m }));
  assert.equal(line("en", newest.find((s) => s.provider === "codex")!), "Observed 5h ago · stale");
});

test("the detail card shows the reading age as one quiet line between the limits and the trouble box", () => {
  const source = readFileSync(new URL("./main.ts", import.meta.url), "utf8");
  assert.match(
    source,
    /d\.windows\.forEach\(.*\);\s+if \(d\.observed\) el\.append\(span\("detail-observed", d\.observed\)\);\s+if \(d\.trouble\) \{/,
  );
  assert.match(source, /const latest = Math\.max\(0, \.\.\.\[\.\.\.snaps\.values\(\)\]\.map\(\(s\) => s\.observedAt \?\? 0\)\);/);
  const css = readFileSync(new URL("./style.css", import.meta.url), "utf8");
  assert.match(css, /\.detail-amount,\s+\.detail-observed \{\s+font-size: var\(--font-xs\);\s+line-height: 13px;\s+color: var\(--text-2\);/);
});

const EDGES: [number, string, string][] = [
  [0, "0%", "100%"],
  [0.4, "<1%", ">99%"],
  [0.9, "<1%", ">99%"],
  [1, "1%", "99%"],
  [42.5, "43%", "58%"],
  [99, "99%", "1%"],
  [99.4, ">99%", "<1%"],
  [99.6, ">99%", "<1%"],
  [100, "100%", "0%"],
];

test("zero and a hundred percent are written only at the exact ends", () => {
  for (const [used, asUsed, asLeft] of EDGES) {
    assert.equal(formatPercent(shownPercent(used, "used")), asUsed, `${used}`);
    assert.equal(formatPercent(shownPercent(used, "remaining")), asLeft, `${used}`);
    const snap = {
      provider: "claude",
      status: "ok",
      installed: true,
      stale: false,
      headline: { name: "Claude", short: "Cl", kind: "fiveHour", label: "5h", percent: used, level: "normal" },
    } as Snapshot;
    const [pill] = pillItems("en", buildRows([snap], ORDER), "used", 0);
    assert.equal(pill.text, `Cl ${asUsed}`);
    assert.equal(pill.title, `Claude 5h ${asUsed} used`);
  }
  assert.equal(shownPercent(99.6, "used"), 99.6);
  assert.equal(paceNote("en", 0.4, "used"), "Even pace 0% used");
});
