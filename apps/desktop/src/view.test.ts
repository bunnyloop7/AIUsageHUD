import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import strings from "./strings.json" with { type: "json" };
import {
  buildRows,
  formatAge,
  formatClock,
  formatCountdown,
  formatFull,
  formatPercent,
  formatReset,
  headerCells,
  hintOf,
  hintText,
  liveOutlook,
  loginCommand,
  outlookCell,
  outlookNote,
  pillRows,
  shownPercent,
  text,
  themeOf,
  untilNextMinute,
  wantsHover,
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
  assert.ok(claude.kind === "data" && claude.label === "5h" && claude.level === "normal");
  assert.ok(codex.kind === "data" && codex.level === "warn" && codex.stale);
  assert.ok(ag.kind === "data" && ag.level === "blocked" && ag.percent === 100 && ag.instead === "5h");
  assert.ok(kiro.kind === "note" && kiro.reason === "err.transient");
  assert.ok(opencode.kind === "note" && opencode.reason === "err.auth");
  const outlooks = (mode: "compact1Line" | "dual2Line" | "headline") =>
    buildRows(fixture, ORDER, mode).flatMap((r) => (r.kind === "data" ? [`${r.label}:${r.outlook}`] : []));
  assert.deepEqual(outlooks("compact1Line"), ["5h:runsOut", "5h:runsOut", "7d:exhausted"]);
  assert.deepEqual(outlooks("dual2Line"), [
    "5h:runsOut",
    "7d:safe",
    "5h:runsOut",
    "7d:unknown",
    "5h:runsOut",
    "7d:exhausted",
  ]);
  const [pillAg] = pillRows(buildRows(fixture, ORDER, "headline"));
  assert.ok(pillAg.instead === null && pillAg.percent === 100);
});

test("the one-line view uses the chosen limit and the pill keeps the fullest", () => {
  const snap: Snapshot = {
    provider: "claude",
    status: "ok",
    installed: true,
    stale: false,
    headline: { ...head("Claude", "Cl", 80), kind: "sevenDay", label: "7d" },
    compact: { ...head("Claude", "Cl", 30), outlook: "runsOut", runsOutAt: 5 },
  };
  const [one] = buildRows([snap], ORDER, "compact1Line");
  assert.ok(one.kind === "data" && one.label === "5h" && one.outlook === "runsOut" && one.runsOutAt === 5);
  assert.deepEqual(pillRows(buildRows([snap], ORDER, "headline")).map((r) => r.label), ["7d"]);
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

test("pill shows the top two by usage with display order on ties", () => {
  const snap = (provider: string, p: number): Snapshot => ({
    provider,
    status: "ok",
    installed: true,
    stale: false,
    fiveHour: { usedPercent: p },
    headline: head(provider, SHORT[provider] ?? provider, p),
  });
  const rows = buildRows([snap("claude", 50), snap("codex", 70), snap("kiro", 50)], ORDER);
  assert.deepEqual(pillRows(rows).map((r) => r.short), ["Cx", "Cl"]);
  assert.deepEqual(pillRows(buildRows([snap("kiro", 10)], ORDER)).map((r) => r.short), ["Ki"]);
  assert.deepEqual(pillRows([]), []);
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
  assert.deepEqual(pillRows(two).map((r) => r.percent), [40]);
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
});
