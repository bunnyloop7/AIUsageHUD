import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import strings from "./strings.json" with { type: "json" };
import {
  buildRows,
  formatAge,
  formatCountdown,
  pillRows,
  text,
  untilNextMinute,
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
  assert.ok(ag.kind === "data" && ag.level === "danger" && ag.percent === 90);
  assert.ok(kiro.kind === "note" && kiro.reason === "err.transient");
  assert.ok(opencode.kind === "note" && opencode.reason === "err.auth");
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
