import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  browserKey,
  issueText,
  invalidText,
  missingWindows,
  moved,
  opacityControl,
  QUIET_DEFAULT,
  quietEdit,
  shortcutFrom,
  statusLinePath,
  statusOf,
  toggled,
  type Issue,
} from "./settings-model.ts";
import { applyAccessibility, applyTheme, onPaint, solidForced, type Accessibility } from "./theme.ts";
import {
  OPACITY_MAX,
  OPACITY_MIN,
  text,
  untilNextMinute,
  type CompactWindow,
  type Config,
  type Key,
  type Lang,
  type Snapshot,
} from "./view.ts";

interface Tool {
  id: string;
  name: string;
  snapshot: Snapshot | null;
}

interface SettingsState {
  lang: Lang;
  platform: "windows" | "macos";
  version: string;
  config: Config;
  tools: Tool[];
  issue: Issue | null;
  autostart: boolean | null;
  shortcutError: string | null;
  protectionSupported: boolean;
  dataDir: string | null;
  accessibility?: Accessibility;
}

type Choice = [string, Key];

const CHOICES: Record<string, Choice[]> = {
  layout: [
    ["compact1Line", "settings.layout.compact1Line"],
    ["dual2Line", "settings.layout.dual2Line"],
  ],
  display: [
    ["used", "settings.display.used"],
    ["remaining", "settings.display.remaining"],
  ],
  resetFormat: [
    ["countdown", "settings.resetFormat.countdown"],
    ["datetime", "settings.resetFormat.datetime"],
  ],
  appearance: [
    ["auto", "settings.appearance.auto"],
    ["light", "settings.appearance.light"],
    ["dark", "settings.appearance.dark"],
  ],
  language: [
    ["auto", "settings.language.auto"],
    ["ko", "settings.language.ko"],
    ["en", "settings.language.en"],
  ],
  notifications: [
    ["off", "settings.notifications.off"],
    ["whenHidden", "settings.notifications.whenHidden"],
    ["always", "settings.notifications.always"],
  ],
};

const WINDOWS: [CompactWindow, Key][] = [
  ["fiveHour", "settings.tool.window.fiveHour"],
  ["sevenDay", "settings.tool.window.sevenDay"],
  ["monthly", "settings.tool.window.monthly"],
  ["auto", "settings.tool.window.auto"],
];

const main = document.getElementById("settings") as HTMLElement;
let state: SettingsState | null = null;
let builtFor: Lang | null = null;
let capturing = false;
const errors = new Map<string, string>();
const notes = new Map<string, string>();

function t(key: Key, value = ""): string {
  return text(state?.lang ?? "en", key, value);
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<Record<string, string>> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) if (v !== undefined) node.setAttribute(k, v);
  node.append(...children);
  return node;
}

function find<T extends HTMLElement>(id: string): T | null {
  return document.getElementById(id) as T | null;
}

function errorSlot(key: string): HTMLElement {
  return el("p", { class: "error", id: `err-${key}`, role: "alert", hidden: "" });
}

function section(title: Key, ...children: Node[]): HTMLElement {
  const id = `h-${title}`;
  return el("section", { "aria-labelledby": id }, el("h2", { id }, t(title)), ...children);
}

function field(key: string, label: Key, control: HTMLElement, note?: string): HTMLElement {
  control.id = `f-${key}`;
  const parts: Node[] = [el("label", { for: control.id }, t(label)), control];
  const box = el("div", { class: "field" }, ...parts);
  if (note) {
    const noteEl = el("p", { class: "note", id: `note-${key}` }, note);
    control.setAttribute("aria-describedby", noteEl.id);
    box.append(noteEl);
  }
  box.append(errorSlot(key));
  return box;
}

function check(key: string, label: Key, note?: string): HTMLElement {
  const input = el("input", { type: "checkbox", id: `f-${key}` });
  const box = el("div", { class: "field check" }, input, el("label", { for: input.id }, t(label)));
  if (note) {
    const noteEl = el("p", { class: "note", id: `note-${key}` }, note);
    input.setAttribute("aria-describedby", noteEl.id);
    box.append(noteEl);
  }
  box.append(errorSlot(key));
  input.addEventListener("change", () => void patch({ [key]: input.checked }));
  return box;
}

function select(key: string, label: Key, note?: string): HTMLElement {
  const sel = el("select");
  for (const [value, name] of CHOICES[key]) sel.append(el("option", { value }, t(name)));
  sel.addEventListener("change", () => void patch({ [key]: sel.value }));
  return field(key, label, sel, note);
}

function number(key: string, label: Key, min: number, max: number): HTMLElement {
  const input = el("input", { type: "number", min: String(min), max: String(max), step: "1", inputmode: "numeric" });
  input.addEventListener("change", () => {
    const v = input.valueAsNumber;
    if (Number.isNaN(v)) {
      errors.set(key, invalidText(state?.lang ?? "en", "type"));
      paintErrors();
      return;
    }
    void patch({ [key]: v });
  });
  return field(key, label, input);
}

function button(id: string, label: string, onClick: () => void, aria?: string): HTMLButtonElement {
  const b = el("button", { type: "button", id, "aria-label": aria }, label);
  b.addEventListener("click", onClick);
  return b;
}

function backgroundOpacity(): HTMLElement {
  const input = el("input", {
    type: "range",
    id: "f-backgroundOpacity",
    min: String(OPACITY_MIN),
    max: String(OPACITY_MAX),
    step: "1",
    "aria-describedby": "note-backgroundOpacity err-backgroundOpacity",
  });
  const value = el("output", { id: "opacity-value", for: input.id });
  input.addEventListener("input", () => {
    value.textContent = `${input.value}%`;
    input.setAttribute("aria-valuetext", value.textContent);
  });
  input.addEventListener("change", () => void patch({ backgroundOpacity: input.valueAsNumber }));
  return el(
    "div",
    { class: "field" },
    el("label", { for: input.id }, t("settings.backgroundOpacity")),
    el(
      "div",
      { class: "inline" },
      input,
      value,
      button("opacity-reset", t("settings.backgroundOpacity.reset"), () => void patch({ backgroundOpacity: null })),
    ),
    el("p", { class: "note", id: "note-backgroundOpacity" }),
    errorSlot("backgroundOpacity"),
  );
}

function paintOpacity(): void {
  const input = find<HTMLInputElement>("f-backgroundOpacity");
  if (!state || !input) return;
  const control = opacityControl(state.config.backgroundOpacity, solidForced());
  const shown = `${control.value}%`;
  input.value = String(control.value);
  input.disabled = control.disabled;
  input.setAttribute("aria-valuetext", shown);
  const value = find("opacity-value");
  if (value) value.textContent = shown;
  const reset = find<HTMLButtonElement>("opacity-reset");
  if (reset) reset.disabled = !control.resettable;
  const note = find("note-backgroundOpacity");
  if (note) note.textContent = t(control.disabled ? "settings.backgroundOpacity.solid" : "settings.backgroundOpacity.note");
}

function quietHours(): HTMLElement {
  const on = el("input", { type: "checkbox", id: "f-quietHours" });
  on.addEventListener("change", () => void patch({ quietHours: on.checked ? QUIET_DEFAULT : null }));
  const time = (edge: "start" | "end") => {
    const input = el("input", { type: "time", id: `f-quiet-${edge}` });
    input.addEventListener("change", () => {
      const next = quietEdit(state?.config.quietHours ?? QUIET_DEFAULT, edge, input.value);
      if (next === "same") {
        errors.set("quietHours", t("settings.quiet.same"));
        paintErrors();
      } else if (next) void patch({ quietHours: next });
    });
    return el("label", { for: input.id }, t(`settings.quiet.${edge}`), input);
  };
  return el(
    "div",
    { class: "field" },
    el("div", { class: "inline" }, on, el("label", { for: on.id }, t("settings.quiet"))),
    el("div", { class: "inline quiet" }, time("start"), time("end")),
    errorSlot("quietHours"),
  );
}

function toolItem(tool: Tool): HTMLElement {
  const id = tool.id;
  const on = el("input", { type: "checkbox", id: `on-${id}` });
  on.addEventListener("change", () => {
    if (state) void patch({ providers: toggled(state.config.providers, id, on.checked) });
  });
  const move = (by: -1 | 1) => () => {
    if (!state) return;
    const list = state.config.providers;
    const next = moved(list, list.findIndex((p) => p.id === id), by);
    if (next) void patch({ providers: next }).then(() => find(`${by < 0 ? "up" : "down"}-${id}`)?.focus());
  };
  const path = el("input", {
    type: "text",
    id: `path-${id}`,
    spellcheck: "false",
    autocomplete: "off",
    placeholder: t("settings.tool.path.placeholder"),
    "aria-describedby": `err-cliPaths.${id}`,
  });
  path.addEventListener("change", () => void patch({ cliPaths: { [id]: path.value.trim() } }));
  const win = el("select", {
    id: `window-${id}`,
    "aria-label": t("settings.tool.window.label", tool.name),
    "aria-describedby": `note-tools err-compactWindows.${id}`,
  });
  for (const [value, name] of WINDOWS) win.append(el("option", { value }, t(name)));
  win.addEventListener("change", () => void patch({ compactWindows: { [id]: win.value } }));
  const extra: Node[] =
    id === "claude"
      ? [check("claudeStatusLine", "settings.claude.statusLine", t("settings.claude.statusLine.note", statusLinePath(state?.dataDir ?? null)))]
      : [];
  return el(
    "li",
    { class: "tool", id: `tool-${id}` },
    el(
      "div",
      { class: "tool-head" },
      on,
      el("label", { for: on.id, class: "tool-name" }, tool.name),
      button(`up-${id}`, "↑", move(-1), t("settings.tool.up", tool.name)),
      button(`down-${id}`, "↓", move(1), t("settings.tool.down", tool.name)),
    ),
    el(
      "div",
      { class: "tool-status" },
      el("p", { class: "status", id: `status-${id}`, "aria-live": "polite" }),
      button(`retry-${id}`, t("settings.tool.retry"), () => void invoke("retry_provider", { provider: id })),
    ),
    el("p", { class: "hint", id: `hint-${id}` }),
    el("label", { for: win.id, class: "sub" }, t("settings.tool.window")),
    win,
    errorSlot(`compactWindows.${id}`),
    el("label", { for: path.id, class: "sub" }, t("settings.tool.path")),
    path,
    errorSlot(`cliPaths.${id}`),
    ...extra,
  );
}

function protectNote(s: SettingsState): string {
  if (!s.protectionSupported) return t("settings.protect.unsupported");
  return t(s.platform === "macos" ? "settings.protect.note.macos" : "settings.protect.note.windows");
}

function build(): void {
  const s = state;
  if (!s) return;
  builtFor = s.lang;
  document.title = t("settings.title");
  const shortcutValue = el("output", { id: "shortcut-value", for: "f-shortcut" });
  const shortcutBtn = button("f-shortcut", t("settings.shortcut.change"), () => startCapture());
  shortcutBtn.addEventListener("blur", () => stopCapture());
  shortcutBtn.setAttribute("aria-describedby", "note-shortcut");
  const autostart = el("input", { type: "checkbox", id: "f-autostart" });
  autostart.addEventListener("change", () => void setAutostart(autostart.checked));
  main.replaceChildren(
    el("div", { id: "banner", class: "banner", role: "status", hidden: "" }),
    el("h1", {}, t("settings.title")),
    section(
      "settings.tools",
      el("p", { class: "note", id: "note-tools" }, t("settings.tools.note")),
      el("ul", { id: "tools", class: "tools" }, ...s.tools.map(toolItem)),
      errorSlot("providers"),
      check("sharedUsageCache", "settings.sharedCache", t("settings.sharedCache.note")),
    ),
    section(
      "settings.display",
      select("layout", "settings.layout"),
      select("display", "settings.displayMode"),
      select("resetFormat", "settings.resetFormat"),
      select("appearance", "settings.appearance"),
      check("highContrast", "settings.highContrast"),
      backgroundOpacity(),
      number("warnAt", "settings.warnAt", 1, 99),
      number("critAt", "settings.critAt", 1, 100),
      select("language", "settings.language"),
      number("topOffset", "settings.topOffset", 0, 1000),
    ),
    section(
      "settings.notifications",
      el("p", { class: "note", id: "note-alerts" }, t("settings.notifications.note")),
      select(
        "notifications",
        "settings.notifications.mode",
        t(s.platform === "macos" ? "settings.notifications.macos" : "settings.notifications.windows"),
      ),
      quietHours(),
      check("resetPing", "settings.resetPing", t("settings.resetPing.note")),
    ),
    section(
      "settings.window",
      check("pinned", "settings.pinned"),
      check("contentProtection", "settings.protect", protectNote(s)),
      check(
        "clickThrough",
        "settings.clickThrough",
        t(s.platform === "macos" ? "settings.clickThrough.note.macos" : "settings.clickThrough.note.windows"),
      ),
      check("lockPosition", "settings.lockPosition", t("settings.lockPosition.note")),
      check("edgeSnap", "settings.edgeSnap", t("settings.edgeSnap.note")),
      check(
        "hideInFullscreen",
        "settings.hideInFullscreen",
        t(s.platform === "macos" ? "settings.hideInFullscreen.note.macos" : "settings.hideInFullscreen.note.windows"),
      ),
      el(
        "div",
        { class: "field" },
        el("span", { class: "label", id: "label-shortcut" }, t("settings.shortcut")),
        el(
          "div",
          { class: "inline", role: "group", "aria-labelledby": "label-shortcut" },
          shortcutValue,
          shortcutBtn,
          button("shortcut-off", t("settings.shortcut.off"), () => void patch({ shortcut: null })),
        ),
        el("p", { class: "note", id: "note-shortcut" }, t("settings.shortcut.note")),
        errorSlot("shortcut"),
      ),
      el(
        "div",
        { class: "field check" },
        autostart,
        el("label", { for: autostart.id }, t("settings.autostart")),
        errorSlot("autostart"),
      ),
    ),
    section(
      "settings.about",
      el("p", { id: "version" }, t("settings.version", s.version)),
      el(
        "div",
        { class: "field" },
        button("open-data", t("settings.dataDir"), () => void openData()),
        el("p", { class: "note path", id: "data-path" }, s.dataDir ?? ""),
        errorSlot("dataDir"),
      ),
    ),
  );
}

function setValue(key: string, value: string | number | boolean): void {
  const input = find<HTMLInputElement | HTMLSelectElement>(`f-${key}`);
  if (!input) return;
  if (input instanceof HTMLInputElement && input.type === "checkbox") input.checked = Boolean(value);
  else if (document.activeElement !== input || input instanceof HTMLSelectElement) input.value = String(value);
}

function updateTools(): void {
  const s = state;
  const list = find<HTMLUListElement>("tools");
  if (!s || !list) return;
  const now = Date.now();
  const focused = document.activeElement?.id;
  s.config.providers.forEach((p, i) => {
    const item = find(`tool-${p.id}`);
    if (!item) return;
    if (list.children[i] !== item) list.insertBefore(item, list.children[i] ?? null);
    const tool = s.tools.find((x) => x.id === p.id);
    const status = statusOf(s.lang, p.enabled, tool?.snapshot ?? null, now);
    const on = find<HTMLInputElement>(`on-${p.id}`);
    if (on) on.checked = p.enabled;
    const line = find(`status-${p.id}`);
    if (line) line.textContent = status.line;
    const hint = find(`hint-${p.id}`);
    if (hint) {
      hint.textContent = status.hint;
      hint.hidden = status.hint === "";
    }
    const retry = find<HTMLButtonElement>(`retry-${p.id}`);
    if (retry) retry.disabled = !status.retry;
    const up = find<HTMLButtonElement>(`up-${p.id}`);
    if (up) up.disabled = i === 0;
    const down = find<HTMLButtonElement>(`down-${p.id}`);
    if (down) down.disabled = i === s.config.providers.length - 1;
    const win = find<HTMLSelectElement>(`window-${p.id}`);
    if (win) {
      const missing = missingWindows(tool?.snapshot ?? null);
      WINDOWS.forEach(([value, name], j) => {
        const label = missing.includes(value) ? `${t(name)} ${t("settings.tool.window.missing")}` : t(name);
        const option = win.options[j];
        if (option && option.textContent !== label) option.textContent = label;
      });
      const chosen = s.config.compactWindows[p.id] ?? "fiveHour";
      if (win.value !== chosen) win.value = chosen;
    }
    const path = find<HTMLInputElement>(`path-${p.id}`);
    if (path && document.activeElement !== path && !errors.has(`cliPaths.${p.id}`)) {
      path.value = s.config.cliPaths[p.id] ?? "";
    }
  });
  if (focused && document.activeElement?.id !== focused) find(focused)?.focus();
}

function paintErrors(): void {
  for (const slot of main.querySelectorAll<HTMLElement>("p.error")) {
    const key = slot.id.slice(4);
    const message = errors.get(key) ?? notes.get(key) ?? "";
    slot.textContent = message;
    slot.hidden = message === "";
    const control = key.startsWith("cliPaths.")
      ? find(`path-${key.slice(9)}`)
      : key.startsWith("compactWindows.")
        ? find(`window-${key.slice(15)}`)
        : find(`f-${key}`);
    if (errors.has(key)) control?.setAttribute("aria-invalid", "true");
    else control?.removeAttribute("aria-invalid");
  }
}

function update(): void {
  const s = state;
  if (!s) return;
  if (builtFor !== s.lang) build();
  applyTheme(s.config.appearance, s.config.highContrast, s.platform, s.lang);
  const c = s.config;
  setValue("layout", c.layout);
  setValue("display", c.display);
  setValue("resetFormat", c.resetFormat);
  setValue("appearance", c.appearance);
  setValue("language", c.language);
  setValue("highContrast", c.highContrast);
  setValue("warnAt", c.warnAt);
  setValue("critAt", c.critAt);
  setValue("topOffset", c.topOffset);
  setValue("pinned", c.pinned);
  setValue("contentProtection", c.contentProtection);
  setValue("clickThrough", c.clickThrough);
  setValue("lockPosition", c.lockPosition);
  setValue("edgeSnap", c.edgeSnap);
  setValue("hideInFullscreen", c.hideInFullscreen);
  setValue("claudeStatusLine", c.claudeStatusLine);
  setValue("sharedUsageCache", c.sharedUsageCache);
  setValue("notifications", c.notifications);
  setValue("resetPing", c.resetPing);
  setValue("quietHours", c.quietHours !== null);
  for (const edge of ["start", "end"] as const) {
    const input = find<HTMLInputElement>(`f-quiet-${edge}`);
    if (!input) continue;
    input.disabled = c.quietHours === null;
    if (document.activeElement !== input && !errors.has("quietHours")) input.value = (c.quietHours ?? QUIET_DEFAULT)[edge];
  }
  const protect = find<HTMLInputElement>("f-contentProtection");
  if (protect) protect.disabled = !s.protectionSupported;
  const autostart = find<HTMLInputElement>("f-autostart");
  if (autostart) autostart.checked = s.autostart === true;
  if (s.autostart === null) notes.set("autostart", t("settings.autostart.unknown"));
  else notes.delete("autostart");
  if (s.shortcutError) notes.set("shortcut", t("settings.shortcut.failed", s.shortcutError));
  else notes.delete("shortcut");
  const value = find("shortcut-value");
  if (value && !capturing) value.textContent = c.shortcut ?? t("settings.shortcut.none");
  const off = find<HTMLButtonElement>("shortcut-off");
  if (off) off.disabled = c.shortcut === null;
  const banner = find("banner");
  if (banner) {
    banner.textContent = issueText(s.lang, s.issue);
    banner.hidden = banner.textContent === "";
  }
  paintOpacity();
  updateTools();
  paintErrors();
}

async function reload(): Promise<void> {
  state = await invoke<SettingsState>("settings_state");
  update();
}

async function patch(fields: Record<string, unknown>): Promise<void> {
  for (const key of Object.keys(fields)) {
    for (const k of [...errors.keys()]) if (k === key || k.startsWith(`${key}.`)) errors.delete(k);
  }
  try {
    await invoke("patch_config", { patch: fields });
  } catch (e) {
    const lang = state?.lang ?? "en";
    if (e && typeof e === "object") {
      for (const [k, code] of Object.entries(e as Record<string, unknown>)) errors.set(k, invalidText(lang, code));
    } else {
      const [key = "providers", value] = Object.entries(fields)[0] ?? [];
      const sub = value && typeof value === "object" && !Array.isArray(value) ? Object.keys(value)[0] : undefined;
      errors.set(sub ? `${key}.${sub}` : key, String(e));
    }
  }
  await reload();
}

async function setAutostart(on: boolean): Promise<void> {
  errors.delete("autostart");
  try {
    await invoke<boolean>("set_autostart", { enabled: on });
  } catch (e) {
    errors.set("autostart", t("settings.autostart.failed", String(e)));
  }
  await reload();
}

async function openData(): Promise<void> {
  errors.delete("dataDir");
  try {
    await invoke("open_data_dir");
  } catch (e) {
    errors.set("dataDir", t("settings.dataDir.failed", String(e)));
  }
  paintErrors();
}

function startCapture(): void {
  capturing = true;
  const value = find("shortcut-value");
  if (value) value.textContent = t("settings.shortcut.capture");
}

function stopCapture(): void {
  if (!capturing) return;
  capturing = false;
  update();
}

window.addEventListener(
  "keydown",
  (e) => {
    if (!capturing) {
      const act = browserKey(e);
      if (act) e.preventDefault();
      if (act === "close") void invoke("close_settings");
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      stopCapture();
      return;
    }
    const combo = shortcutFrom(e, state?.platform ?? "windows");
    if (!combo) return;
    capturing = false;
    void patch({ shortcut: combo });
  },
  true,
);

window.addEventListener("contextmenu", (e) => {
  const typed = e.target instanceof HTMLInputElement && ["text", "number"].includes(e.target.type);
  if (!typed && getSelection()?.isCollapsed !== false) e.preventDefault();
});

function scheduleMinute(): void {
  window.setTimeout(() => {
    updateTools();
    scheduleMinute();
  }, untilNextMinute(Date.now()) + 25);
}

async function start(): Promise<void> {
  onPaint(paintOpacity);
  await listen<Snapshot>("snapshot", (e) => {
    const tool = state?.tools.find((x) => x.id === e.payload.provider);
    if (tool) tool.snapshot = e.payload;
    updateTools();
  });
  await listen("lineup", () => void reload());
  await listen("config", () => void reload());
  await listen<Accessibility>("accessibility", (e) => applyAccessibility(e.payload));
  await reload();
  applyAccessibility(state?.accessibility);
  scheduleMinute();
}

void start();
