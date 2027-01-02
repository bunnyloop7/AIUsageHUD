import { test } from "node:test";
import assert from "node:assert/strict";
import strings from "./strings.json" with { type: "json" };
import {
  browserKey,
  invalidText,
  issueText,
  missingWindows,
  moved,
  shortcutFrom,
  statusLinePath,
  statusOf,
  toggled,
  type KeyPress,
  QUIET_DEFAULT,
  quietEdit,
  opacityControl,
} from "./settings-model.ts";
import type { Headline, ProviderEntry, Snapshot } from "./view.ts";

const list: ProviderEntry[] = [
  { id: "claude", enabled: true },
  { id: "codex", enabled: false },
  { id: "kiro", enabled: true },
];
const press = (code: string, mods: Partial<KeyPress> = {}): KeyPress => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

test("order buttons swap neighbours and stop at the ends", () => {
  assert.deepEqual(moved(list, 1, -1)?.map((p) => p.id), ["codex", "claude", "kiro"]);
  assert.deepEqual(moved(list, 1, 1)?.map((p) => p.id), ["claude", "kiro", "codex"]);
  assert.equal(moved(list, 0, -1), null);
  assert.equal(moved(list, 2, 1), null);
  assert.equal(moved(list, -1, 1), null);
  assert.deepEqual(list.map((p) => p.id), ["claude", "codex", "kiro"]);
});

test("toggling one tool keeps the others and the order", () => {
  const next = toggled(list, "codex", true);
  assert.deepEqual(next.map((p) => [p.id, p.enabled]), [
    ["claude", true],
    ["codex", true],
    ["kiro", true],
  ]);
  assert.equal(list[1].enabled, false);
});

test("captured keys become shortcut strings per platform", () => {
  assert.equal(shortcutFrom(press("KeyH", { ctrlKey: true, shiftKey: true }), "windows"), "Ctrl+Shift+H");
  assert.equal(shortcutFrom(press("Digit1", { altKey: true }), "windows"), "Alt+1");
  assert.equal(shortcutFrom(press("KeyU", { metaKey: true, altKey: true }), "macos"), "Option+Cmd+U");
  assert.equal(shortcutFrom(press("F5", { metaKey: true }), "windows"), "Super+F5");
  assert.equal(shortcutFrom(press("KeyH"), "windows"), null);
  assert.equal(shortcutFrom(press("ShiftLeft", { shiftKey: true }), "windows"), null);
  assert.equal(shortcutFrom(press("ControlRight", { ctrlKey: true }), "macos"), null);
});

test("every rejection code has its own message in both languages", () => {
  const codes = ["unknown", "read-only", "type", "range", "order", "relative", "missing", "not-program", "shortcut"];
  for (const lang of ["ko", "en"] as const) {
    const seen = new Set(codes.map((c) => invalidText(lang, c)));
    assert.equal(seen.size, codes.length);
    for (const c of codes) assert.equal(invalidText(lang, c), strings[lang][`invalid.${c}` as keyof typeof strings.en]);
    assert.equal(invalidText(lang, "nonsense"), strings[lang]["invalid.type"]);
  }
});

test("save problems turn into a banner and no problem shows nothing", () => {
  assert.equal(issueText("en", null), "");
  assert.match(issueText("en", { kind: "newer", version: 9 }), /version 9/);
  assert.match(issueText("en", { kind: "failed", message: "disk full" }), /disk full/);
  for (const kind of ["unreadable", "session"] as const) assert.notEqual(issueText("ko", { kind }), "");
});

test("tool status shows age, trouble and when retry makes sense", () => {
  const now = 10 * 60_000;
  const headline: Headline = { name: "Claude", short: "Cl", kind: "fiveHour", label: "5h", percent: 10, level: "normal" };
  const ok: Snapshot = { provider: "claude", status: "ok", installed: true, stale: false, headline, observedAt: now - 120_000 };
  assert.deepEqual(statusOf("en", false, ok, now), { line: "Turned off", hint: "", retry: false });
  assert.deepEqual(statusOf("en", true, null, now), { line: "Not checked yet", hint: "", retry: true });
  assert.deepEqual(statusOf("en", true, ok, now), { line: "Checked 2m ago", hint: "", retry: true });
  const locked = statusOf("ko", true, { ...ok, locked: true, trouble: "blocked" }, now);
  assert.equal(locked.hint, "모델 응답으로 처리될 수 있어 자동 조회를 멈췄습니다");
  assert.ok(locked.retry);
  const auth = statusOf("en", true, { ...ok, headline: undefined, troubleSeverity: "auth", trouble: "expired" }, now);
  assert.equal(auth.line, "Sign-in needed: expired");
  assert.equal(auth.hint, "Sign-in needed. Run in a terminal: claude auth login");
});

test("a limit is marked missing only when the tool reported usage without it", () => {
  const base: Snapshot = { provider: "kiro", status: "ok", installed: true, stale: false };
  assert.deepEqual(missingWindows(null), []);
  assert.deepEqual(missingWindows(base), []);
  assert.deepEqual(missingWindows({ ...base, monthly: { usedPercent: 40 } }), ["fiveHour", "sevenDay"]);
  const ag: Snapshot = {
    ...base,
    provider: "antigravity",
    slots: [
      { group: "gemini", fiveHour: { usedPercent: 10 } },
      { group: "other", sevenDay: { usedPercent: 5 } },
    ],
  };
  assert.deepEqual(missingWindows(ag), ["monthly"]);
  assert.deepEqual(missingWindows({ ...ag, slots: [{ group: "gemini", sevenDay: { usedPercent: 1 } }], fiveHour: { usedPercent: 3 } }), [
    "fiveHour",
    "monthly",
  ]);
  assert.deepEqual(missingWindows({ ...base, provider: "claude", extraUsage: { usedPercent: 3 } }), ["fiveHour", "sevenDay", "monthly"]);
  assert.deepEqual(
    missingWindows({ ...base, provider: "codex", fiveHour: { usedPercent: 1 }, sevenDay: { usedPercent: 2 } }),
    ["monthly"],
  );
});

test("the statusLine cache path follows the data folder", () => {
  assert.equal(statusLinePath(null), "claude-statusline.json");
  assert.equal(statusLinePath(""), "claude-statusline.json");
  assert.equal(statusLinePath("/Users/me/Library/Application Support/AIUsageHUD"), "/Users/me/Library/Application Support/AIUsageHUD/claude-statusline.json");
  assert.equal(statusLinePath("/data/"), "/data/claude-statusline.json");
  assert.equal(statusLinePath("C:\\Users\\me\\AppData\\Roaming\\AIUsageHUD"), "C:\\Users\\me\\AppData\\Roaming\\AIUsageHUD\\claude-statusline.json");
  for (const lang of ["ko", "en"] as const) {
    assert.ok(strings[lang]["settings.claude.statusLine"].length > 0);
    assert.ok(strings[lang]["settings.claude.statusLine.note"].includes("{t}"));
  }
});

test("quiet hours edits keep a valid pair and report equal ends", () => {
  assert.deepEqual(QUIET_DEFAULT, { start: "22:00", end: "07:00" });
  assert.deepEqual(quietEdit(QUIET_DEFAULT, "start", "23:30"), { start: "23:30", end: "07:00" });
  assert.deepEqual(quietEdit(QUIET_DEFAULT, "end", "06:05:00"), { start: "22:00", end: "06:05" });
  assert.equal(quietEdit(QUIET_DEFAULT, "end", "22:00"), "same");
  assert.equal(quietEdit(QUIET_DEFAULT, "start", ""), null);
  assert.equal(quietEdit(QUIET_DEFAULT, "start", "24:00"), null);
});

test("the background opacity control shows the default, locks when solid and offers a reset", () => {
  assert.deepEqual(opacityControl(null, false), { value: 92, disabled: false, resettable: false });
  assert.deepEqual(opacityControl(undefined, false), { value: 92, disabled: false, resettable: false });
  assert.deepEqual(opacityControl(75, false), { value: 75, disabled: false, resettable: true });
  assert.deepEqual(opacityControl(92, false), { value: 92, disabled: false, resettable: true });
  assert.deepEqual(opacityControl(80, true), { value: 80, disabled: true, resettable: true });
  assert.deepEqual(opacityControl(null, true), { value: 92, disabled: true, resettable: false });
});

test("the shared usage cache choice is explained in both languages", () => {
  for (const lang of ["ko", "en"] as const) {
    assert.ok(strings[lang]["settings.sharedCache"].length > 0);
    assert.ok(strings[lang]["settings.sharedCache.note"].includes(lang === "ko" ? "같은 계정" : "same account"));
  }
});

test("browser-only keys are blocked while editing keys stay", () => {
  const key = (name: string, code: string, mods: Partial<KeyPress> = {}) => browserKey({ ...press(code, mods), key: name });
  const ctrl = { ctrlKey: true };
  for (const f of ["F3", "F5", "F7"]) assert.equal(key(f, f), "block");
  assert.equal(key("F5", "F5", ctrl), "block");
  for (const c of ["f", "g", "j", "o", "p", "r", "s", "u"]) assert.equal(key(c, `Key${c.toUpperCase()}`, ctrl), "block");
  assert.equal(key("R", "KeyR", { ctrlKey: true, shiftKey: true }), "block");
  assert.equal(key("ㄱ", "KeyR", ctrl), "block");
  assert.equal(key("w", "KeyW", ctrl), "close");
  assert.equal(key("W", "KeyW", { ctrlKey: true, shiftKey: true }), null);
  for (const c of ["a", "c", "v", "x", "y", "z"]) assert.equal(key(c, `Key${c.toUpperCase()}`, ctrl), null);
  assert.equal(key("r", "KeyR"), null);
  assert.equal(key("r", "KeyR", { ctrlKey: true, altKey: true }), null);
  assert.equal(key("Tab", "Tab"), null);
  assert.equal(key("F4", "F4", { altKey: true }), null);
  assert.equal(key("Process", "KeyR"), null);
});
