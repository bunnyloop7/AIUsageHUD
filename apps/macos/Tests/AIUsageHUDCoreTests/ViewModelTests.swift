import AppKit
import Foundation
import Testing
@testable import AIUsageHUDCore

private let m: Int64 = 60_000

@Test func bothLanguagesHaveTheSameKeys() {
    _ = stringsLoaded
    let ko = Strings.table.table["ko"] ?? [:]
    let en = Strings.table.table["en"] ?? [:]
    #expect(!ko.isEmpty)
    #expect(Set(ko.keys) == Set(en.keys))
    #expect(text(.ko, "ui.ago", "12m") == "12m 전")
    #expect(text(.en, "ui.ago", "12m") == "12m ago")
    #expect(text(.en, "no.such.key") == "no.such.key")
}

@Test func countdownFormats() {
    #expect(formatCountdown((3 * 60 + 5) * m + 30_000) == "3h05")
    #expect(formatCountdown((13 * 1440 + 21 * 60 + 7) * m) == "13d21h")
    #expect(formatCountdown(12 * m) == "12m")
    #expect(formatCountdown(-5) == "0m")
    #expect(formatAge(12 * m) == "12m")
    #expect(formatAge(3 * 60 * m) == "3h")
    #expect(formatAge(2 * 1440 * m) == "2d")
    #expect(untilNextMinute(120_000) == 60_000)
    #expect(untilNextMinute(120_500) == 59_500)
}

@Test func fixtureRowsCoverEveryState() {
    let snaps = fixture()
    let rows = buildRows(snaps, order)
    #expect(rows.map(\.name) == ["Claude", "Codex", "AG·Gem", "Kiro", "OpenCode"])
    let claude = rows[0].data!, codex = rows[1].data!, ag = rows[2].data!
    #expect(claude.label == "7d" && claude.window == .sevenDay && claude.level == .warn)
    #expect(codex.window == .fiveHour && codex.level == .normal && codex.stale)
    #expect(ag.level == .blocked && ag.percent == 100 && ag.instead == "5h")
    #expect(rows[3].note?.reason == "err.transient")
    #expect(rows[4].note?.reason == "err.auth")
    func outlooks(_ mode: Layout) -> [String] {
        buildRows(snaps, order, mode).compactMap { $0.data.map { "\($0.label):\($0.outlook.rawValue)" } }
    }
    #expect(outlooks(.compact1Line) == ["7d:runsOut", "5h:unknown", "7d:exhausted"])
    #expect(outlooks(.dual2Line) == ["7d:runsOut", "7d:runsOut", "5h:unknown", "7d:safe", "5h:unknown", "7d:exhausted"])
    let now = snaps.compactMap(\.observedAt).max()!
    let looks = buildRows(snaps, order, .dual2Line).map { row -> String in
        guard let r = row.data else { return "note" }
        let urgent = hasOutlook(r.window) && isUrgent(r.outlook, r.runsOutAt, r.urgentAt, now)
        return toneOf(r.level, r.resetSeenAt, now).rawValue + (urgent ? "!" : "")
    }
    #expect(looks == ["warn!", "normal", "reset", "normal", "danger", "blocked", "note", "note"])
}

@Test func twoLineLayoutShowsShortestAndLongestLimits() {
    let rows = buildRows(fixture(), order, .dual2Line).compactMap(\.data)
    #expect(rows.map { "\($0.label):\(spanOf($0.window).rawValue):\($0.cont)" } == [
        "7d:long:false", "7d:long:true", "5h:short:false", "7d:long:true", "5h:short:false", "7d:long:true",
    ])
    let opencode = Snapshot(
        provider: "opencode",
        name: "OpenCode",
        headline: head("OpenCode", "OC", 20),
        rows: [head("OpenCode", "OC", 20), Headline(name: "OpenCode", short: "OC", kind: .monthly, label: "Mo", percent: 55)]
    )
    let two = buildRows([opencode], order, .dual2Line).compactMap(\.data)
    #expect(two.map(\.label) == ["5h", "Mo"])
    #expect(two.map(\.cont) == [false, true])
    #expect(spanOf(two[1].window) == .long)
    #expect(pillItems(.en, buildRows([opencode], order, .dual2Line), .used, 0).map(\.text) == ["OC 20%"])
}

@Test func oneLineViewAndPillUseTheChosenLimit() {
    _ = stringsLoaded
    let snap = Snapshot(
        provider: "claude",
        headline: Headline(name: "Claude", short: "Cl", kind: .sevenDay, label: "7d", percent: 80),
        compact: Headline(name: "Claude", short: "Cl", percent: 30, outlook: .runsOut, runsOutAt: 5)
    )
    let one = buildRows([snap], order, .compact1Line)[0].data!
    #expect(one.label == "5h" && one.window == .fiveHour && one.outlook == .runsOut && one.runsOutAt == 5)
    #expect(pillItems(.en, buildRows([snap], order), .used, 0).map(\.text) == ["Cl 30%"])
    var old = snap
    old.compact = nil
    let back = buildRows([old], order)[0].data!
    #expect(back.label == "7d" && back.outlook == .unknown && back.runsOutAt == nil)
}

@Test func titleRowFollowsLanguageAndNumbers() {
    _ = stringsLoaded
    #expect(headerCells(.ko, .used) == ["이름", "주기", "사용량", "리셋", "예상 소진"])
    #expect(headerCells(.ko, .remaining) == ["이름", "주기", "남은량", "리셋", "예상 소진"])
    #expect(headerCells(.en, .used) == ["Tool", "Limit", "Used", "Reset", "Runs out"])
    #expect(headerCells(.en, .remaining) == ["Tool", "Limit", "Left", "Reset", "Runs out"])
}

@Test func runsOutColumnAndTooltip() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let at = now + 80 * m
    let reset = at + 40 * m
    let zone = TimeZone(identifier: "UTC")
    #expect(outlookCell(.ko, .runsOut, at, now) == "1h20")
    #expect(outlookCell(.en, .runsOut, now + 11 * 1440 * m + 14 * 60 * m, now) == "11d14h")
    #expect(outlookCell(.ko, .runsOut, now, now) == "—")
    #expect(outlookCell(.en, .runsOut, nil, now) == "—")
    #expect(liveOutlook(.runsOut, now - 1, now) == .unknown)
    #expect(outlookCell(.ko, .safe, nil, now) == "여유")
    #expect(outlookCell(.en, .safe, nil, now) == "OK")
    #expect(outlookCell(.ko, .exhausted, nil, now) == "소진")
    #expect(outlookCell(.en, .exhausted, nil, now) == "Out")
    #expect(outlookCell(.en, .unknown, nil, now) == "—")
    #expect(outlookNote(.ko, .runsOut, at, reset, now, zone) == "지금 속도면 1h20 뒤(\(formatFull(.ko, at, zone))) 소진, 리셋보다 40m 빠름")
    #expect(outlookNote(.en, .runsOut, at, reset, now, zone) == "At this pace it runs out in 1h20 (\(formatFull(.en, at, zone))), 40m before the reset")
    #expect(outlookNote(.en, .safe, nil, reset, now) == "At this pace it lasts until the reset")
    #expect(outlookNote(.ko, .runsOut, now - 1, reset, now) == text(.ko, "ui.outlook.unknown.note"))
    #expect(text(.ko, "ui.instead", "5h", "7d") == "고른 5h 대신 소진된 7d 한도를 표시")
    #expect(text(.en, "ui.instead", "5h", "7d") == "Showing the used-up 7d limit instead of the chosen 5h")
}

@Test func lockedAndMissingTools() {
    let locked = Snapshot(provider: "kiro", status: "error", locked: true, name: "Kiro")
    let row = buildRows([locked], order)[0].note!
    #expect(row.reason == "err.locked" && row.name == "Kiro" && row.hint?.key == "hint.locked")
    let missing = Snapshot(provider: "kiro", status: "setup", installed: false)
    let remembered = Snapshot(provider: "codex", installed: false, fiveHour: UsageWindow(usedPercent: 20), stale: true, headline: head("Codex", "Cx", 20))
    #expect(buildRows([missing, remembered], order).map(\.provider) == ["codex"])
    #expect(buildRows([Snapshot(provider: "claude", status: "loading")], order).isEmpty)
}

@Test func pillListsEveryToolInOrderWithItsState() {
    let snap = { (provider: String, p: Double) in
        Snapshot(provider: provider, fiveHour: UsageWindow(usedPercent: p), headline: head(provider, shorts[provider] ?? provider, p))
    }
    let rows = buildRows([snap("kiro", 50), snap("codex", 70), snap("claude", 50)], order)
    #expect(pillItems(.en, rows, .used, 0).map(\.text) == ["Cl 50%", "Cx 70%", "Ki 50%"])
    #expect(pillItems(.en, [], .used, 0).isEmpty)

    let snaps = fixture()
    let now = snaps.compactMap(\.observedAt).max()!
    let all = pillItems(.ko, buildRows(snaps, order), .used, now)
    #expect(all.map(\.text) == ["Cl 80%", "Cx 2%", "AG 100%", "Ki —", "OC —"])
    #expect(all.map(\.tone) == [.warn, .reset, .blocked, nil, nil])
    #expect(all.map(\.span) == [.long, .short, .long, nil, nil])
    #expect(all.map(\.stale) == [false, true, false, false, false])
    #expect(all.map(\.urgent) == [true, false, false, false, false])
    #expect(all[2].title == "AG·Gem 7d 100% 사용 소진")
    #expect(all[3].title == "Kiro 일시 오류")
    let left = pillItems(.en, buildRows(snaps, order), .remaining, now)
    #expect(left.prefix(3).map(\.text) == ["Cl 20%", "Cx 98%", "AG 0%"])

    let due = Headline(name: "Claude", short: "Cl", percent: 40, outlook: .runsOut, runsOutAt: now + 20 * m, urgentAt: now - 10 * m)
    var weekly = due
    weekly.kind = .sevenDay
    weekly.label = "7d"
    var hurried = snap("claude", 40)
    hurried.headline = weekly
    let soon = pillItems(.en, buildRows([hurried], order), .used, now)[0]
    #expect(soon.urgent && soon.tone == .normal)
    #expect(soon.title == "Claude 7d 40% used Runs out in 20m")
    hurried.headline = due
    let five = pillItems(.en, buildRows([hurried], order), .used, now)[0]
    #expect(!five.urgent && five.title == "Claude 5h 40% used")
}

@Test func pillGrowsToFitAndFoldsIntoMore() {
    let edge = 20.0, join = 15.0
    #expect(fitPill([9], join: join, more: 14, edge: edge, room: 1920) == PillFit(count: 1, width: 29))
    #expect(fitPill([40.2], join: join, more: 14, edge: edge, room: 1920) == PillFit(count: 1, width: 61))
    let full = [52.4, 52.4, 52.4, 52.4, 52.4]
    let wide = fitPill(full, join: join, more: 14, edge: edge, room: 1920)
    #expect(wide == PillFit(count: 5, width: (edge + 5 * 52.4 + 4 * join).rounded(.up)))
    #expect(fitPill(full, join: join, more: 14, edge: edge, room: wide.width) == wide)
    #expect(fitPill(full, join: join, more: 14, edge: edge, room: wide.width - 1) == PillFit(count: 4, width: (edge + 4 * 52.4 + 14 + 4 * join).rounded(.up)))
    #expect(fitPill(full, join: join, more: 14, edge: edge, room: 50) == PillFit(count: 1, width: 50))
}

@Test func toneFollowsLevelThenFreshReset() {
    _ = stringsLoaded
    let t0 = utc(2025, 1, 2, 10, 0)
    #expect(toneOf(.normal, nil, t0) == .normal)
    #expect(toneOf(.normal, t0, t0) == .reset)
    #expect(toneOf(.normal, t0, t0 + justReset - 1) == .reset)
    #expect(toneOf(.normal, t0, t0 + justReset) == .normal)
    #expect(toneOf(.normal, t0, t0 - 1) == .normal)
    for level in [Level.warn, .danger, .blocked] {
        #expect(toneOf(level, t0, t0).rawValue == level.rawValue)
    }
    #expect(toneWord(.ko, .reset) == "방금 리셋됨")
    #expect(toneWord(.en, .blocked) == "Used up")
    #expect(toneWord(.en, .normal) == "")
}

@Test func runsOutTurnsUrgentInTheLastTenth() {
    let now = utc(2025, 1, 2, 10, 0)
    let week = now + 16 * 60 * m + 48 * m
    #expect(isUrgent(.runsOut, week, week - (7 * 1440 * m) / 10, now))
    #expect(!isUrgent(.runsOut, week + 1, week + 1 - (7 * 1440 * m) / 10, now))
    #expect(!isUrgent(.runsOut, nil, now - m, now))
    #expect(!isUrgent(.runsOut, now - 1, now - m, now))
    #expect(!isUrgent(.safe, nil, nil, now))
    #expect(!isUrgent(.runsOut, week, nil, now))
    #expect(!hasOutlook(.fiveHour))
    for kind in [WindowKind.sevenDay, .modelWeekly, .extraUsage, .monthly] {
        #expect(hasOutlook(kind) && spanOf(kind) == .long)
    }
    #expect(spanOf(.fiveHour) == .short)
}

@Test func remainingModeClamps() {
    #expect(shownPercent(30, .used) == 30)
    #expect(shownPercent(30, .remaining) == 70)
    #expect(shownPercent(120, .used) == 100)
    #expect(shownPercent(120, .remaining) == 0)
    #expect(shownPercent(-5, .remaining) == 100)
    #expect(formatPercent(shownPercent(33.4, .remaining)) == "67%")
    #expect(formatPercent(2.5) == "3%")
}

@Test func resetTimesShowAsCountdownOrClock() {
    let zone = TimeZone(identifier: "UTC")
    let now = utc(2025, 1, 2, 10, 0)
    let today = utc(2025, 1, 2, 13, 5)
    let later = utc(2025, 1, 9, 1, 0)
    #expect(formatReset(.en, today, now, .countdown, zone) == "3h05")
    #expect(formatReset(.en, today, now, .datetime, zone) == "13:05")
    #expect(formatReset(.en, later, now, .datetime, zone) == "1/9")
    #expect(formatReset(.ko, later, now, .datetime, zone) == "1. 9.")
    #expect(formatClock(.ko, utc(2025, 1, 2, 0, 7), now, zone) == "00:07")
    let night = utc(2025, 1, 2, 16, 0)
    #expect(formatClock(.en, night, now, zone) == "16:00")
    #expect(formatClock(.en, night, now, TimeZone(identifier: "Asia/Seoul")) == "1/3")
    #expect(formatFull(.en, today, zone).contains("2025"))
    #expect(formatFull(.ko, today, zone).contains("2025"))
}

@Test func troubleHintsMatchTheErrorGrade() {
    _ = stringsLoaded
    let base = Snapshot(provider: "opencode", status: "error", trouble: "x")
    var auth = base
    auth.troubleSeverity = .auth
    #expect(hintOf(auth) == Hint(key: "hint.auth", value: "opencode auth login"))
    auth.trouble = "expired (run: opencode auth login --x)"
    #expect(hintOf(auth)?.value == "opencode auth login --x")
    auth.trouble = "x"
    #expect(hintText(.en, hintOf(auth)) == "Sign-in needed. Run in a terminal: opencode auth login")
    var setup = base
    setup.troubleSeverity = .setup
    #expect(hintOf(setup)?.key == "hint.setup")
    var noData = base
    noData.status = "no-data"
    #expect(hintOf(noData) == nil)
    #expect(loginCommand("unknown") == "")
    for id in order { #expect(loginCommand(id) != "") }
}

@Test func appearanceAndContrast() {
    #expect(themeOf(.auto, false, true, false) == Theme(dark: true, contrast: false))
    #expect(themeOf(.light, false, true, false) == Theme(dark: false, contrast: false))
    #expect(themeOf(.dark, false, false, false) == Theme(dark: true, contrast: false))
    #expect(themeOf(.auto, true, false, false) == Theme(dark: false, contrast: true))
    #expect(themeOf(.auto, false, false, true) == Theme(dark: false, contrast: true))
    #expect(wantsHover(true, nil, false, false))
    #expect(!wantsHover(true, .below, false, false))
    #expect(!wantsHover(true, nil, true, false))
    #expect(!wantsHover(true, nil, false, true))
    #expect(wantsHover(true, nil, false, false, ghost: false))
    #expect(!wantsHover(true, nil, false, false, ghost: true))
}

@Test func ghostModeAndPositionLock() throws {
    _ = stringsLoaded
    #expect(canDrag(Config()))
    #expect(!canDrag(Config(clickThrough: true)))
    #expect(!canDrag(Config(lockPosition: true)))
    #expect(!canDrag(Config(clickThrough: true, lockPosition: true)))
    #expect(hudOpacity(Config(), contrast: false, reduceTransparency: false) == 1)
    #expect(hudOpacity(Config(clickThrough: true), contrast: false, reduceTransparency: false) == ghostOpacity)
    #expect(hudOpacity(Config(clickThrough: true), contrast: true, reduceTransparency: false) == 1)
    #expect(hudOpacity(Config(clickThrough: true), contrast: false, reduceTransparency: true) == 1)
    #expect(hudOpacity(Config(lockPosition: true), contrast: false, reduceTransparency: false) == 1)
    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
     "highContrast":false,"contentProtection":false,"warnAt":75.0,"critAt":90.0,"language":"auto","topOffset":0.0,"cliPaths":{},
     "pinned":true,"pill":false,"shortcut":null,"positions":{},"lastMonitor":null
    """
    let old = try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8))
    #expect(!old.clickThrough && !old.lockPosition)
    let on = try JSONDecoder().decode(Config.self, from: Data((base + #","clickThrough":true,"lockPosition":true}"#).utf8))
    #expect(on.clickThrough && on.lockPosition)
    let back = try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(on))
    #expect(back == on)
    #expect(!Config().clickThrough && !Config().lockPosition)
    for lang in Lang.allCases {
        for key in ["tray.clickThrough", "tray.lockPosition", "settings.clickThrough", "settings.clickThrough.note.macos", "settings.lockPosition", "settings.lockPosition.note"] {
            #expect(text(lang, key) != key)
        }
    }
}

@Test func rowCellsAndTooltips() {
    let snaps = fixture()
    let now = snaps.compactMap(\.observedAt).max()!
    let rows = buildRows(snaps, order)
    let codex = rows[1].data!
    #expect(rowTime(.en, codex, .countdown, now).hasSuffix(" ago"))
    let claude = rows[0].data!
    #expect(rowTime(.en, claude, .countdown, now) == formatCountdown(claude.resetsAt! - now))
    let title = rowTitle(.en, claude, .used, .countdown, now)
    #expect(title.hasPrefix("Claude 7d 80% used · Warning · Resets in "))
    #expect(noteTitle(.en, rows[3].note!).hasPrefix("Kiro · Temporary error · "))
    #expect(emptyHint(order, [:]) == "ui.loading")
    #expect(emptyHint([], [:]) == "ui.none")
    #expect(updatedText(.en, [], now) == "")
    let tray = traySummary(.en, snaps)
    #expect(tray.top == 100)
    #expect(tray.tip.hasPrefix("AIUsageHUD\nClaude Mo 85%\n"))
    #expect(traySummary(.ko, []).tip == "AIUsageHUD\n아직 사용량이 없습니다")
}

@Test func settingsOrderToggleAndStatus() {
    _ = stringsLoaded
    let list = [ProviderEntry(id: "claude", enabled: true), ProviderEntry(id: "codex", enabled: false), ProviderEntry(id: "kiro", enabled: true)]
    #expect(moved(list, 1, -1)?.map(\.id) == ["codex", "claude", "kiro"])
    #expect(moved(list, 1, 1)?.map(\.id) == ["claude", "kiro", "codex"])
    #expect(moved(list, 0, -1) == nil)
    #expect(moved(list, 2, 1) == nil)
    #expect(moved(list, -1, 1) == nil)
    #expect(toggled(list, "codex", true).map(\.enabled) == [true, true, true])
    let codes = ["unknown", "read-only", "type", "range", "order", "relative", "missing", "not-program", "shortcut"]
    for lang in Lang.allCases {
        #expect(Set(codes.map { invalidText(lang, $0) }).count == codes.count)
        #expect(invalidText(lang, "nonsense") == text(lang, "invalid.type"))
    }
    #expect(issueText(.en, nil) == "")
    #expect(issueText(.en, .newer(version: 9)).contains("version 9"))
    #expect(issueText(.en, .failed(message: "disk full")).contains("disk full"))
    #expect(!issueText(.ko, .session).isEmpty)
    let now = 10 * m
    let ok = Snapshot(provider: "claude", observedAt: now - 120_000, headline: head("Claude", "Cl", 10))
    #expect(statusOf(.en, false, ok, now) == Status(line: "Turned off", hint: "", retry: false))
    #expect(statusOf(.en, true, nil, now) == Status(line: "Not checked yet", hint: "", retry: true))
    #expect(statusOf(.en, true, ok, now) == Status(line: "Checked 2m ago", hint: "", retry: true))
    var auth = ok
    auth.headline = nil
    auth.troubleSeverity = .auth
    auth.trouble = "expired"
    let status = statusOf(.en, true, auth, now)
    #expect(status.line == "Sign-in needed: expired")
    #expect(status.hint == "Sign-in needed. Run in a terminal: claude auth login")
}

@Test func missingLimitsAreMarkedOnlyWithUsage() {
    let base = Snapshot(provider: "kiro")
    #expect(missingWindows(nil).isEmpty)
    #expect(missingWindows(base).isEmpty)
    var monthly = base
    monthly.monthly = UsageWindow(usedPercent: 40)
    #expect(missingWindows(monthly) == [.fiveHour, .sevenDay])
    var ag = base
    ag.provider = "antigravity"
    ag.slots = [Slot(group: "gemini", fiveHour: UsageWindow(usedPercent: 10)), Slot(group: "other", sevenDay: UsageWindow(usedPercent: 5))]
    #expect(missingWindows(ag) == [.monthly])
    var claude = base
    claude.provider = "claude"
    claude.extraUsage = UsageWindow(usedPercent: 3)
    #expect(missingWindows(claude) == [.fiveHour, .sevenDay, .monthly])
}

@Test func panelGeometryMatchesTheStylesheet() {
    let rows = buildRows(fixture(), order)
    let items = HudGeometry.items(rows)
    #expect(items == [.head, .data(cont: false), .data(cont: false), .data(cont: false), .note, .note])
    let layout = HudGeometry.panel(items, native: false)
    #expect(layout.height == 194)
    #expect(layout.frames.map(\.top) == [6, 30, 63, 96, 129, 162])
    #expect(layout.frames.map(\.divider) == [false, false, true, true, true, true])
    let dual = HudGeometry.panel(HudGeometry.items(buildRows(fixture(), order, .dual2Line)), native: false)
    #expect(dual.height == 194 + 3 * 26)
    #expect(HudGeometry.panel([.hint], native: false).height == 38)
    #expect(HudGeometry.panel([.hint], native: true).height == 34)
    #expect(HudGeometry.toolbarWidth == 131)
    #expect(HudGeometry.toolFrame(0, .below) == (134, 3, 20, 20))
    #expect(HudGeometry.toolFrame(0, .above) == (134, 1, 20, 20))
    #expect(HudGeometry.toolFrame(1, .below) == (159, 3, 20, 20))
    #expect(HudGeometry.toolFrame(5, .above).x == 243)
    #expect(HudGeometry.pillJoin == 9 && HudGeometry.pillEdge == 24)
}

@Test func decodesHubPayloads() throws {
    let state = """
    {"version":"0.1.0","providers":["codex"],"snapshots":[],"issue":{"kind":"newer","version":3},"dataDir":null,
     "tools":[{"id":"codex","name":"Codex","snapshot":null}],"strings":{"en":{"a":"b"}},
     "config":{"providers":[{"id":"codex","enabled":true,"autoOff":true}],"layout":"dual2Line","compactWindows":{"codex":"auto"},
     "display":"remaining","resetFormat":"datetime","appearance":"dark","highContrast":true,"contentProtection":false,
     "warnAt":70.0,"critAt":90.0,"language":"ko","topOffset":112.0,"cliPaths":{},"pinned":true,"pill":false,
     "shortcut":null,"positions":{"m1":{"right":14.0,"top":112.0}},"lastMonitor":"m1","future":1}}
    """
    let s = try JSONDecoder().decode(HubStatePayload.self, from: Data(state.utf8))
    #expect(s.issue == .newer(version: 3))
    #expect(s.config.layout == .dual2Line && s.config.compactWindows["codex"] == .auto && s.config.shortcut == nil)
    #expect(s.config.positions["m1"] == Offset(right: 14, top: 112))
    #expect(s.tools.first?.snapshot == nil && s.strings.table["en"]?["a"] == "b")
    let event = try JSONDecoder().decode(HubEventPayload.self, from: Data(#"{"kind":"lineup","snapshot":null,"providers":["a"],"snapshots":[]}"#.utf8))
    #expect(event.kind == "lineup" && event.providers == ["a"])
    let bad = try JSONDecoder().decode(PatchResult.self, from: Data(#"{"ok":false,"rejected":{"layout":"type"}}"#.utf8))
    #expect(!bad.ok && bad.rejected == ["layout": "type"])
    let odd = try JSONDecoder().decode(Headline.self, from: Data(#"{"name":"a","short":"b","kind":"weird","label":"x","percent":1,"level":"strange"}"#.utf8))
    #expect(odd.level == .normal && odd.outlook == nil)
    #expect(langFor(os: .ko, chosen: .auto) == .ko && langFor(os: .ko, chosen: .en) == .en)
    #expect(Lang.fromLocale("ko-KR") == .ko && Lang.fromLocale("ja-JP") == .en && Lang.fromLocale("") == .en)
}

@Test func evenPaceMarkFlipsWithTheNumbersShown() {
    _ = stringsLoaded
    #expect(shownPaceMark(nil, .used) == nil)
    #expect(shownPaceMark(.nan, .used) == nil)
    #expect(shownPaceMark(42.5, .used) == 42.5)
    #expect(shownPaceMark(42.5, .remaining) == 57.5)
    #expect(shownPaceMark(0, .remaining) == 100)
    #expect(shownPaceMark(120, .used) == 100)
    #expect(paceNote(.ko, 28.6, .used) == "균등 기준 29% 사용")
    #expect(paceNote(.en, 28.6, .remaining) == "Even pace 71% left")
    #expect(paceNote(.en, nil, .used) == "")
    let marks = buildRows(fixture(), order, .dual2Line).compactMap(\.data).map { r in
        "\(r.label):\(r.paceExpectedPercent.map { String(format: "%g", $0) } ?? "nil")"
    }
    #expect(marks == ["7d:28.6", "7d:14.3", "5h:0.3", "7d:14.2", "5h:20", "7d:28.6"])
    let plain = buildRows([Snapshot(provider: "kiro", headline: head("Kiro", "Ki", 10))], order)[0].data!
    #expect(plain.paceExpectedPercent == nil)
    let now = fixture().compactMap(\.observedAt).max()!
    let claude = buildRows(fixture(), order)[0].data!
    #expect(rowTitle(.en, claude, .used, .countdown, now).contains("Even pace 29% used"))
}

@Test func recommendedStarSitsOnTheFirstRowOfOneTool() {
    _ = stringsLoaded
    func two(_ provider: String, _ name: String, _ star: Bool) -> Snapshot {
        let short = String(name.prefix(2))
        let week = Headline(name: name, short: short, kind: .sevenDay, label: "7d", percent: 20)
        return Snapshot(provider: provider, headline: head(name, short, 10), rows: [head(name, short, 10), week], recommendedNext: star)
    }
    let snaps = [two("claude", "Claude", false), two("codex", "Codex", true)]
    func stars(_ mode: Layout) -> [String] {
        buildRows(snaps, order, mode).compactMap(\.data).map { "\($0.name):\($0.cont):\($0.recommendedNext)" }
    }
    #expect(stars(.compact1Line) == ["Claude:false:false", "Codex:false:true"])
    #expect(stars(.dual2Line) == ["Claude:false:false", "Claude:true:false", "Codex:false:true", "Codex:true:false"])
    #expect(buildRows(fixture(), order).compactMap(\.data).allSatisfy { !$0.recommendedNext })
    let row = buildRows(snaps, order)[1].data!
    #expect(rowTitle(.en, row, .used, .countdown, 0).contains(" · Recommended next tool"))
    #expect(!rowTitle(.en, buildRows(snaps, order)[0].data!, .used, .countdown, 0).contains("Recommended"))
    #expect(text(.ko, "ui.recommended") == "다음 추천 도구")

    var stale = ["claude": two("claude", "Claude", true), "codex": two("codex", "Codex", false)]
    stale = syncRecommended(stale, snaps)
    #expect(stale["claude"]?.isRecommended == false && stale["codex"]?.isRecommended == true)
    #expect(syncRecommended(stale, []).values.allSatisfy { !$0.isRecommended })
}

@Test func statusLineCacheSettingIsOptionalAndOffByDefault() throws {
    _ = stringsLoaded
    #expect(statusLinePath(nil) == "claude-statusline.json")
    #expect(statusLinePath("") == "claude-statusline.json")
    #expect(statusLinePath("/Users/me/Library/Application Support/AIUsageHUD") == "/Users/me/Library/Application Support/AIUsageHUD/claude-statusline.json")
    #expect(statusLinePath("/data/") == "/data/claude-statusline.json")
    for lang in Lang.allCases {
        #expect(text(lang, "settings.claude.statusLine") != "settings.claude.statusLine")
        #expect(text(lang, "settings.claude.statusLine.note", "X").contains("X"))
    }
    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
     "highContrast":false,"contentProtection":true,"warnAt":75.0,"critAt":90.0,"language":"auto","topOffset":0.0,"cliPaths":{},
     "pinned":false,"pill":false,"shortcut":null,"positions":{},"lastMonitor":null
    """
    let old = try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8))
    #expect(!old.claudeStatusLine)
    let on = try JSONDecoder().decode(Config.self, from: Data((base + #","claudeStatusLine":true}"#).utf8))
    #expect(on.claudeStatusLine)
    let back = try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(on))
    #expect(back == on)
    #expect(!Config().claudeStatusLine)
}

@Test func decodesCreditsBlocksGroupsAndOldPayloads() throws {
    let fresh = """
    {"provider":"kiro","status":"ok","installed":true,"stale":false,
     "monthly":{"usedPercent":61.7,"resetsAt":5,"amount":{"used":1234.5,"total":2000}},
     "blockedBy":{"kind":"monthly","label":"Mo","resetsAt":9},"activeGroup":"g",
     "details":[{"name":"Kiro","short":"Ki","kind":"monthly","label":"Mo","percent":61.7,"level":"normal"}]}
    """
    let snap = try JSONDecoder().decode(Snapshot.self, from: Data(fresh.utf8))
    #expect(snap.monthly?.amount == Amount(used: 1234.5, total: 2000))
    #expect(snap.blockedBy == BlockedBy(kind: .monthly, label: "Mo", resetsAt: 9))
    #expect(snap.activeGroup == "g" && snap.details?.count == 1)
    let old = try JSONDecoder().decode(Snapshot.self, from: Data(#"{"provider":"kiro","status":"ok","installed":true,"stale":false,"monthly":{"usedPercent":3}}"#.utf8))
    #expect(old.monthly?.amount == nil && old.blockedBy == nil && old.activeGroup == nil && old.details == nil)
    let bare = try JSONDecoder().decode(BlockedBy.self, from: Data(#"{"kind":"fiveHour","label":"5h"}"#.utf8))
    #expect(bare == BlockedBy(kind: .fiveHour, label: "5h"))
    #expect(fixture()[2].blockedBy == BlockedBy(kind: .sevenDay, label: "7d", resetsAt: 1798886734000))
    #expect(fixture()[2].activeGroup == "Gemini Models")

    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
     "highContrast":false,"contentProtection":true,"warnAt":75.0,"critAt":90.0,"language":"auto","topOffset":0.0,"cliPaths":{},
     "pinned":false,"pill":false,"shortcut":null,"positions":{},"lastMonitor":null
    """
    #expect(try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8)).antigravityGroup == nil)
    #expect(try JSONDecoder().decode(Config.self, from: Data((base + #","antigravityGroup":null}"#).utf8)).antigravityGroup == nil)
    #expect(try JSONDecoder().decode(Config.self, from: Data((base + #","antigravityGroup":5}"#).utf8)).antigravityGroup == nil)
    let chosen = try JSONDecoder().decode(Config.self, from: Data((base + #","antigravityGroup":"Gemini Models"}"#).utf8))
    #expect(chosen.antigravityGroup == "Gemini Models")
    #expect(try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(chosen)) == chosen)
    #expect(Config().antigravityGroup == nil)
}

@Test func blockedNotesAndCreditAmounts() {
    _ = stringsLoaded
    let zone = TimeZone(identifier: "UTC")
    let now = utc(2025, 1, 2, 10, 0)
    let at = now + (2 * 60 + 5) * m
    #expect(blockedNote(.en, nil, now) == "")
    #expect(blockedNote(.en, BlockedBy(kind: .sevenDay, label: "7d"), now) == "Blocked by the used-up 7d limit")
    #expect(blockedNote(.ko, BlockedBy(kind: .sevenDay, label: "7d", resetsAt: now), now) == "소진된 7d 한도 때문에 지금은 쓸 수 없음")
    #expect(blockedNote(.en, BlockedBy(kind: .fiveHour, label: "5h", resetsAt: at), now, zone)
        == "Blocked by the used-up 5h limit for 2h05 more (until \(formatFull(.en, at, zone)))")
    #expect(blockedNote(.ko, BlockedBy(kind: .fiveHour, label: "5h", resetsAt: at), now, zone)
        == "소진된 5h 한도 때문에 2h05 더 쓸 수 없음(\(formatFull(.ko, at, zone))까지)")
    #expect(formatAmount(Amount(used: 1234.5, total: 2000)) == "1,234.5 / 2,000")
    #expect(formatAmount(Amount(used: 0, total: 50)) == "0 / 50")
    #expect(formatAmount(Amount(used: 12.346, total: 1_000_000)) == "12.35 / 1,000,000")
    #expect(formatAmount(Amount(used: 7.1, total: 10.25)) == "7.1 / 10.25")
    #expect(formatAmount(Amount(used: -3, total: 10)) == "-3 / 10")
    #expect(formatAmount(Amount(used: -0.001, total: 999.999)) == "0 / 1,000")
    #expect(formatAmount(Amount(used: 1, total: 1e25)) == "1 / —")
    #expect(formatAmount(Amount(used: -.infinity, total: .nan)) == "— / —")
    #expect(formatAmount(Amount(used: 0, total: .greatestFiniteMagnitude)) == "0 / —")
    let snaps = fixture()
    let rows = buildRows(snaps, order)
    let ag = rows[2].data!
    let title = rowTitle(.en, ag, .used, .countdown, ag.observedAt!, zone, blocked: snaps[2].blockedBy)
    #expect(title.contains(" · Blocked by the used-up 7d limit for 5d0h more (until "))
    #expect(!rowTitle(.en, ag, .used, .countdown, ag.observedAt!, zone).contains("Blocked"))
}

@Test func detailListsEveryLimitWithResetOutlookAndPace() {
    let snaps = fixture()
    let now = snaps.compactMap(\.observedAt).max()!
    var claude = snaps[0]
    claude.modelWeekly?.label = " Opus "
    let d = detailOf(.en, claude, .used, .countdown, now)
    #expect(d.provider == "claude" && d.name == "Claude")
    #expect(d.windows.map { "\($0.window.rawValue):\($0.label):\(formatPercent($0.percent)):\($0.tone.rawValue):\($0.span.rawValue):\($0.outlook?.rawValue ?? "nil"):\($0.outlookText):\($0.pace.map { String(format: "%g", $0) } ?? "nil")" } == [
        "sevenDay:7d:80%:warn:long:runsOut:12h00:28.6",
        "modelWeekly:7d Opus:40%:normal:long:runsOut:1d12h:14.3",
        "extraUsage:Mo Extra:85%:warn:long:unknown:—:nil",
    ])
    #expect(d.windows[0].reset == formatCountdown(1798886734000 - now))
    #expect(d.windows.allSatisfy { $0.amount == nil })
    #expect(d.blocked.isEmpty && d.chips.isEmpty && d.trouble == nil)
    #expect(!d.signIn && !d.copyCmd && !d.settings && !d.troubled)
    #expect(detailOf(.ko, claude, .used, .countdown, now).windows[2].label == "Mo 추가")
    let zone = TimeZone(identifier: "UTC")
    let left = detailOf(.en, snaps[0], .remaining, .datetime, now, nil, zone)
    #expect(left.windows.map(\.percent) == [20, 60, 15])
    #expect(abs((left.windows[0].pace ?? 0) - 71.4) < 1e-9)
    #expect(left.windows[0].reset == formatClock(.en, 1798886734000, now, zone))
    let codex = detailOf(.en, snaps[1], .used, .countdown, now)
    #expect(codex.windows.map { "\($0.label):\($0.tone.rawValue):\($0.outlook?.rawValue ?? "nil"):\($0.outlookText)" } == ["5h:reset:nil:", "7d:normal:safe:OK"])
    #expect(codex.troubled && codex.trouble?.detail == "codex app-server timed out" && !codex.signIn)
}

@Test func detailShowsKiroCreditsFromTheRawLimits() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let kiro = Snapshot(
        provider: "kiro",
        monthly: UsageWindow(usedPercent: 61.7, resetsAt: now + 3 * 1440 * m, amount: Amount(used: 1234.5, total: 2000)),
        name: "Kiro",
        short: "Ki"
    )
    let d = detailOf(.en, kiro, .used, .countdown, now)
    #expect(d.windows == [DetailWindow(
        window: .monthly, label: "Mo", percent: 61.7, tone: .normal, span: .long, reset: "3d0h",
        outlook: .unknown, outlookText: "—", pace: nil, amount: "1,234.5 / 2,000"
    )])
    var plain = kiro
    plain.monthly = UsageWindow(usedPercent: 10)
    let p = detailOf(.en, plain, .used, .countdown, now)
    #expect(p.windows[0].amount == nil && p.windows[0].reset == "—")
}

@Test func antigravityGroupsBecomeChipsAndFallBackToAuto() {
    let snaps = fixture()
    let now = snaps.compactMap(\.observedAt).max()!
    let ag = snaps[2]
    func chips(_ chosen: String?) -> [String] {
        detailOf(.en, ag, .used, .countdown, now, chosen).chips.map { "\($0.group ?? "nil"):\($0.label):\($0.title):\($0.active)" }
    }
    #expect(chips(nil) == [
        "nil:Auto:Auto:true",
        "Gemini Models:Gemini Models:Gemini Models:false",
        "Claude and GPT models:Claude and GPT models:Claude and GPT models:false",
    ])
    #expect(chips("Claude and GPT models").map { $0.hasSuffix(":true") } == [false, false, true])
    #expect(chips("Gone").map { $0.hasSuffix(":true") } == [true, false, false])
    #expect(detailOf(.ko, ag, .used, .countdown, now).chips[0].label == "자동")
    let zone = TimeZone(identifier: "UTC")
    let d = detailOf(.en, ag, .used, .countdown, now, nil, zone)
    #expect(d.windows.map { "\($0.label):\(formatPercent($0.percent)):\($0.tone.rawValue)" } == ["5h:90%:danger", "7d:100%:blocked"])
    #expect(d.blocked == "Blocked by the used-up 7d limit for 5d0h more (until \(formatFull(.en, 1798886734000, zone)))")
    var raw = ag
    raw.details = nil
    raw.activeGroup = "Claude and GPT models"
    #expect(detailOf(.en, raw, .used, .countdown, now).windows.map { "\($0.label):\(formatPercent($0.percent))" } == ["5h:20%", "7d:55%"])
    raw.activeGroup = "Gone"
    #expect(detailOf(.en, raw, .used, .countdown, now).windows.map(\.percent) == [90, 100])
    var one = ag
    one.slots = Array(ag.slots!.prefix(1))
    #expect(detailOf(.en, one, .used, .countdown, now).chips.isEmpty)
    var other = ag
    other.provider = "claude"
    #expect(detailOf(.en, other, .used, .countdown, now).chips.isEmpty)
}

@Test func detailTroubleFollowsTheGradeAndOffersMatchingActions() {
    let snaps = fixture()
    let now = snaps.compactMap(\.observedAt).max()!
    let kiro = detailOf(.en, snaps[3], .used, .countdown, now)
    #expect(kiro.trouble == DetailTrouble(reason: text(.en, "err.transient"), hint: text(.en, "hint.transient"), detail: "kiro-cli chat timed out"))
    #expect(kiro.windows.isEmpty && kiro.troubled && !kiro.signIn && !kiro.copyCmd && !kiro.settings)
    let auth = detailOf(.en, snaps[4], .used, .countdown, now)
    #expect(auth.trouble?.reason == text(.en, "err.auth"))
    #expect(auth.trouble?.hint == "Sign-in needed. Run in a terminal: opencode auth login")
    #expect(auth.signIn && auth.copyCmd && !auth.settings)
    let base = Snapshot(provider: "kiro", status: "setup", installed: false, troubleSeverity: .setup)
    let setup = detailOf(.ko, base, .used, .countdown, now)
    #expect(setup.settings && !setup.signIn && !setup.copyCmd)
    #expect(setup.trouble?.detail == "" && setup.trouble?.hint == text(.ko, "hint.setup"))
    var locked = base
    locked.status = "error"
    locked.installed = true
    locked.troubleSeverity = nil
    locked.locked = true
    let l = detailOf(.en, locked, .used, .countdown, now)
    #expect(l.trouble?.reason == text(.en, "err.locked") && !l.settings && !l.signIn)
}

@Test func expandedDetailSitsUnderItsToolAndKeepsTheRightTopCorner() {
    let snaps = fixture()
    let now = snaps.compactMap(\.observedAt).max()!
    let rows = buildRows(snaps, order)
    let items = HudGeometry.items(rows, detail: ("codex", 100))
    #expect(items == [.head, .data(cont: false), .data(cont: false), .detail(height: 100), .data(cont: false), .note, .note])
    #expect(HudGeometry.items(rows, detail: ("opencode", 50)).last == .detail(height: 50))
    #expect(HudGeometry.items(rows, detail: ("nobody", 50)) == HudGeometry.items(rows))
    let dual = HudGeometry.items(buildRows(snaps, order, .dual2Line), detail: ("claude", 40))
    #expect(Array(dual.prefix(4)) == [.head, .data(cont: false), .data(cont: true), .detail(height: 40)])
    #expect(HudGeometry.rowIndex(items, 0) == nil)
    #expect(HudGeometry.rowIndex(items, 1) == 0)
    #expect(HudGeometry.rowIndex(items, 3) == nil)
    #expect(HudGeometry.rowIndex(items, 4) == 2)
    #expect(HudGeometry.rowIndex(items, 6) == 4)
    #expect(HudGeometry.rowIndex(items, 7) == nil)
    let layout = HudGeometry.panel(items, native: false)
    #expect(layout.frames.map(\.top) == [6, 30, 63, 91, 198, 231, 264])
    #expect(layout.frames.map(\.divider) == [false, false, true, false, true, true, true])
    #expect(layout.height == 194 + HudGeometry.detailGap + 100)

    let claude = detailOf(.en, snaps[0], .used, .countdown, now)
    #expect(HudGeometry.detail(claude, feedback: false, native: false).height == 124)
    #expect(HudGeometry.detail(claude, feedback: true, native: false).height == 142)
    let ag = detailOf(.en, snaps[2], .used, .countdown, now)
    let agLayout = HudGeometry.detail(ag, feedback: false, native: true)
    #expect(agLayout == DetailLayout(blocked: 1, hint: 0, detail: 0, height: 139))
    var widths: [Double] = []
    let wrapped = HudGeometry.detail(ag, feedback: false, native: false) { _, w in
        widths.append(w)
        return 2
    }
    #expect(wrapped.blocked == 2 && wrapped.height == agLayout.height + 14)
    #expect(widths == [HudGeometry.detailInner(native: false) - HudGeometry.icon - HudGeometry.detailIconGap])
    #expect(HudGeometry.detailInner(native: false) == 240 && HudGeometry.detailWidth(native: true) == 256)
    let kiro = detailOf(.en, snaps[3], .used, .countdown, now)
    #expect(HudGeometry.detail(kiro, feedback: false, native: false).height == 78)
    let tall = HudGeometry.detail(kiro, feedback: false, native: false) { _, _ in 9 }
    #expect(tall.hint == 3 && tall.detail == 3 && tall.height == 134)
    let credits = Snapshot(provider: "kiro", monthly: UsageWindow(usedPercent: 5, amount: Amount(used: 1, total: 2)))
    let c = detailOf(.en, credits, .used, .countdown, now)
    #expect(HudGeometry.detail(c, feedback: false, native: false).height == 87)

    let screen = Screen(key: "a", work: work1080, primary: true)
    let anchor = Placement.anchorOn(screen, Offset(right: 40, top: 200), 112)
    let collapsed = HudGeometry.panel(HudGeometry.items(rows), native: false).height
    let open = HudGeometry.panel(HudGeometry.items(rows, detail: ("antigravity", agLayout.height)), native: false).height
    #expect(open == collapsed + HudGeometry.detailGap + agLayout.height)
    for height in [collapsed, open, collapsed] {
        let panel = Placement.shown(anchor, Placement.sizePx(HudGeometry.width, height), work1080)
        #expect(Placement.anchorOf(panel) == anchor)
        #expect(panel.h == Int(height))
        for side in [Side.below, .above] {
            let win = Placement.windowRect(panel, (side, Placement.bandPx()))
            #expect(win.right == anchor.right)
            #expect(Placement.panelOf(win, (side, Placement.bandPx())) == panel)
        }
    }
}

private let work1080 = Rect(x: 0, y: 0, w: 1920, h: 1032)

private func observed(_ name: String, _ percent: Double, stale: Bool = false) -> Snapshot {
    Snapshot(provider: name.lowercased(), stale: stale, headline: head(name, "Xx", percent))
}

@Test func menuBarGaugeUsesOnlyCurrentObservations() {
    _ = stringsLoaded
    var snaps = [observed("Claude", 99, stale: true), observed("Codex", 42)]
    let mixed = traySummary(.en, snaps)
    #expect(mixed.top == 42)
    #expect(mixed.tip == "AIUsageHUD\nClaude 5h 99% · stale\nCodex 5h 42%")
    #expect(traySummary(.ko, snaps).tip == "AIUsageHUD\nClaude 5h 99% · 오래됨\nCodex 5h 42%")

    snaps[0].stale = false
    snaps[0].locked = true
    #expect(traySummary(.en, snaps) == mixed)
    snaps[0].locked = nil
    snaps[0].status = "error"
    #expect(traySummary(.en, snaps) == mixed)

    snaps[0].status = "ok"
    let recovered = traySummary(.en, snaps)
    #expect(recovered.top == 99)
    #expect(recovered.tip == "AIUsageHUD\nClaude 5h 99%\nCodex 5h 42%")
}

@Test func menuBarGaugeIsUnknownWhenEverythingIsStale() {
    _ = stringsLoaded
    var alerted = observed("Claude", 99, stale: true)
    alerted.alert = .limit
    let summary = traySummary(.en, [alerted])
    #expect(summary.top == nil)
    #expect(summary.tip == "AIUsageHUD\nCurrent usage unknown\nClaude 5h 99% · stale · limit warning")
    #expect(traySummary(.ko, [alerted]).tip == "AIUsageHUD\n현재 사용량 미상\nClaude 5h 99% · 오래됨 · 한도 경고")
    #expect(traySummary(.en, []).tip == "AIUsageHUD\nNo usage yet")
}

@Test func theRefreshButtonFollowsTheHubRefreshEvents() throws {
    _ = stringsLoaded
    func event(_ json: String) throws -> HubEventPayload {
        try JSONDecoder().decode(HubEventPayload.self, from: Data(json.utf8))
    }
    let busy = try event(#"{"kind":"refresh","snapshot":null,"providers":["codex"],"snapshots":[]}"#)
    let idle = try event(#"{"kind":"refresh","snapshot":null,"providers":[],"snapshots":[]}"#)
    let lineup = try event(#"{"kind":"lineup","snapshot":null,"providers":["codex"],"snapshots":[]}"#)
    #expect(busy.refreshBusy == true)
    #expect(idle.refreshBusy == false)
    #expect(lineup.refreshBusy == nil)
    #expect(text(.en, refreshKey(false)) == "Refresh")
    #expect(text(.en, refreshKey(true)) == "Refreshing…")
    #expect(text(.ko, refreshKey(false)) == "새로고침")
    #expect(text(.ko, refreshKey(true)) == "새로고침 중…")
}

private func trendLine(
    _ delta: Double? = 18.4,
    _ series: [PacePoint]? = [PacePoint(elapsed: 10, used: 5), PacePoint(elapsed: 40, used: 30), PacePoint(elapsed: 50, used: 60)],
    resetsAt: Int64?
) -> Headline {
    Headline(
        name: "Codex", short: "Cx", kind: .sevenDay, label: "7d", percent: 60, resetsAt: resetsAt,
        paceDeltaPercent: delta, paceSeries: series
    )
}

private func trendDetail(_ lang: Lang, _ h: Headline, _ display: DisplayMode = .used, stale: Bool = false, now: Int64) -> Detail {
    detailOf(lang, Snapshot(provider: "codex", stale: stale, details: [h]), display, .countdown, now)
}

@Test func detailReportsTheGapFromEvenPaceAndDrawsOnlyRealReadings() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let reset = now + 60 * m
    func trend(_ lang: Lang, _ h: Headline, _ display: DisplayMode = .used, stale: Bool = false) -> DetailTrend? {
        trendDetail(lang, h, display, stale: stale, now: now).windows[0].trend
    }
    #expect(trend(.en, trendLine(resetsAt: reset)) == DetailTrend(
        badge: "18 pts over", note: "18 points ahead of even pace", over: true,
        points: [CGPoint(x: 10, y: 5), CGPoint(x: 40, y: 30), CGPoint(x: 50, y: 60)],
        evenFrom: 0, evenTo: 100, label: "Trend 5% used → 60% used; dashed line is even pace"
    ))
    #expect(trend(.ko, trendLine(resetsAt: reset), .remaining) == DetailTrend(
        badge: "18%p 빠름", note: "균등 소진보다 18%p 빠름", over: true,
        points: [CGPoint(x: 10, y: 95), CGPoint(x: 40, y: 70), CGPoint(x: 50, y: 40)],
        evenFrom: 100, evenTo: 0, label: "추세 95% 남음 → 40% 남음, 점선은 균등 소진 기준"
    ))
    #expect(trend(.en, trendLine(-12.5, resetsAt: reset))?.badge == "13 pts under")
    #expect(trend(.ko, trendLine(-12.5, resetsAt: reset))?.badge == "13%p 여유")
    #expect(trend(.en, trendLine(0.4, resetsAt: reset))?.badge == "on pace")
    #expect(trend(.en, trendLine(-0.4, resetsAt: reset))?.over == false)

    let thin = trend(.en, trendLine(18.4, [PacePoint(elapsed: 10, used: 5)], resetsAt: reset))
    #expect(thin?.badge == "18 pts over" && thin?.points == [] && thin?.label == "")
    let broken = [PacePoint(elapsed: .nan, used: 1), PacePoint(elapsed: 10, used: 120), PacePoint(elapsed: 20, used: 30)]
    #expect(trend(.en, trendLine(18.4, broken, resetsAt: reset))?.points == [])
    let old = trend(.en, trendLine(resetsAt: reset), stale: true)
    #expect(old?.badge == "" && old?.note == "" && old?.points.count == 3)
    #expect(trend(.en, trendLine(nil, nil, resetsAt: reset)) == nil)
    #expect(trend(.en, trendLine(resetsAt: now)) == nil)
    #expect(trend(.en, trendLine(resetsAt: nil)) == nil)
}

@Test func detailMakesRoomForTheTrendGraphOnly() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let reset = now + 60 * m
    func height(_ h: Headline) -> Double {
        HudGeometry.detail(trendDetail(.en, h, now: now), feedback: false, native: false).height
    }
    let plain = height(trendLine(nil, nil, resetsAt: reset))
    #expect(height(trendLine(18.4, nil, resetsAt: reset)) == plain)
    #expect(height(trendLine(resetsAt: reset)) == plain + 26)
    #expect(HudGeometry.detailSpark == 24)
    let size = CGSize(width: 102, height: 24)
    #expect(HudGeometry.sparkPoint(CGPoint(x: 0, y: 0), size) == CGPoint(x: 1, y: 22))
    #expect(HudGeometry.sparkPoint(CGPoint(x: 100, y: 100), size) == CGPoint(x: 101, y: 2))
}

@Test func paceTrendFieldsDecodeAndStayOptional() throws {
    let json = #"{"name":"Codex","short":"Cx","kind":"sevenDay","label":"7d","percent":60,"level":"normal","paceDeltaPercent":-3.2,"paceSeries":[{"elapsed":1.5,"used":2}]}"#
    let h = try JSONDecoder().decode(Headline.self, from: Data(json.utf8))
    #expect(h.paceDeltaPercent == -3.2)
    #expect(h.paceSeries == [PacePoint(elapsed: 1.5, used: 2)])
    let old = #"{"name":"Codex","short":"Cx","kind":"sevenDay","label":"7d","percent":60,"level":"normal"}"#
    let plain = try JSONDecoder().decode(Headline.self, from: Data(old.utf8))
    #expect(plain.paceDeltaPercent == nil && plain.paceSeries == nil)
}

private func systemWidth(_ s: String, _ size: Double, _ weight: DetailWeight) -> Double {
    let weights: [DetailWeight: NSFont.Weight] = [.regular: .regular, .medium: .medium, .semibold: .semibold, .bold: .bold]
    let font = NSFont.monospacedDigitSystemFont(ofSize: size, weight: weights[weight]!)
    return Double((s as NSString).size(withAttributes: [.font: font]).width)
}

private func crowded(_ lang: Lang, _ label: String, _ delta: Double, left: Int64, percent: Double = 100) -> Detail {
    let now = utc(2025, 1, 2, 10, 0)
    let head = Headline(
        name: "Codex", short: "Cx", kind: .sevenDay, label: label, percent: percent, resetsAt: now + left,
        outlook: .runsOut, runsOutAt: now + left - m, paceDeltaPercent: delta
    )
    return trendDetail(lang, head, now: now)
}

@Test func detailColumnsGrowSoNoNumberIsCut() {
    #expect(HudGeometry.detailColumn(HudGeometry.detailTime, 22) == 40)
    #expect(HudGeometry.detailColumn(HudGeometry.detailTime, 40.4) == 41)
    let window = crowded(.en, "Mo", 26, left: (19 * 24 + 23) * 60 * m).windows[0]
    #expect(window.reset == "19d23h")
    let time = HudGeometry.detailColumn(HudGeometry.detailTime, systemWidth(window.reset, 11, .regular))
    #expect(time >= systemWidth(window.reset, 11, .regular))
    let head = HudGeometry.detailHeadWidth(window, inner: 240, measure: systemWidth)
    #expect(head <= 240 - 3 * 4 - 36 - time - 44)
}

@Test func detailMovesThePaceBadgeDownOnlyWhenThePeriodNameLeavesNoRoom() {
    _ = stringsLoaded
    let month: Int64 = (30 * 24 + 23) * 60 * m
    let inner = HudGeometry.detailInner(native: false)
    for lang in [Lang.ko, .en] {
        for label in ["5h", "7d", "Mo", "7d Opus"] {
            for delta in [-100.0, -99, 0, 22, 99, 100] {
                let window = crowded(lang, label, delta, left: month).windows[0]
                let head = HudGeometry.detailHeadWidth(window, inner: inner, measure: systemWidth)
                let name = systemWidth(label, 11, .semibold)
                let badge = systemWidth(window.trend!.badge, 10, window.trend!.over ? .medium : .regular)
                let wraps = HudGeometry.detailBadgeWraps(window, inner: inner, measure: systemWidth)
                #expect(name <= head && badge <= head, "\(label) \(window.trend!.badge)")
                #expect(wraps || name + 4 + badge <= head, "\(label) \(window.trend!.badge)")
            }
        }
    }
    let short = crowded(.en, "5h", 22, left: 2 * 60 * m, percent: 82)
    let full = crowded(.en, "7d Opus", -99, left: month)
    #expect(!HudGeometry.detailBadgeWraps(short.windows[0], inner: inner, measure: systemWidth))
    #expect(HudGeometry.detailBadgeWraps(full.windows[0], inner: inner, measure: systemWidth))

    let inline = HudGeometry.detail(full, feedback: false, native: false)
    let moved = HudGeometry.detail(full, feedback: false, native: false, measure: systemWidth)
    #expect(inline.wrapped == [])
    #expect(moved.wrapped == [0])
    #expect(moved.height == inline.height + HudGeometry.detailBadge)
    #expect(HudGeometry.detail(short, feedback: false, native: false, measure: systemWidth).wrapped == [])
}

private func wideWidth(_ s: String, _ size: Double, _ weight: DetailWeight) -> Double {
    let font = NSFont(name: weight == .regular || weight == .medium ? "Verdana" : "Verdana-Bold", size: size)!
    return Double((s as NSString).size(withAttributes: [.font: font]).width)
}

private func listed(_ provider: String, _ name: String, _ percent: Double, left: Int64, outlook: Outlook = .exhausted, runsOut: Int64? = nil, stale: Bool = false, now: Int64) -> Snapshot {
    let head = Headline(
        name: name, short: "x", kind: .monthly, label: "Mo", percent: percent, resetsAt: now + left,
        outlook: outlook, runsOutAt: runsOut.map { now + $0 }
    )
    return Snapshot(provider: provider, stale: stale, observedAt: now - 59 * m, headline: head)
}

@Test func collapsedColumnsKeepThreePointsBetweenNumbersAndShortValuesKeepTheirPlaces() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let far: Int64 = (30 * 24 + 23) * 60 * m
    let base = RowColumns(name: 68, label: 24, pct: 36, time: 40, out: 44)
    #expect(RowColumns.base == base)
    #expect(HudGeometry.rowColumns(RowColumns(name: 57, label: 15, pct: 30, time: 28, out: 20)) == base)
    #expect(HudGeometry.rowColumns(RowColumns(name: 61.4, label: 16.7, pct: 38.2, time: 41.3, out: 44)) == RowColumns(name: 65, label: 24, pct: 38, time: 41, out: 44))
    #expect(HudGeometry.rowColumns(RowColumns(name: 62, label: 18, pct: 44.3, time: 41.8, out: 46.8)) == RowColumns(name: 62, label: 19, pct: 44, time: 41, out: 46))
    #expect(HudGeometry.rowColumns(RowColumns(name: 74, label: 18, pct: 44.3, time: 48.7, out: 20)) == RowColumns(name: 58, label: 18, pct: 44, time: 48, out: 44))

    let short = buildRows([listed("codex", "Codex", 42, left: 3 * 60 * m, outlook: .safe, now: now)], ["codex"])
    let long = buildRows([
        listed("codex", "Codex", 100, left: far, now: now),
        listed("opencode", "OpenCode", 100, left: far, outlook: .runsOut, runsOut: far - 60 * m, now: now),
    ], ["codex", "opencode"])
    for measure in [systemWidth, wideWidth] as [DetailMeasure] {
        for lang in [Lang.ko, .en] {
            #expect(HudGeometry.rowColumns(lang, short, .used, .countdown, now, measure: measure) == base)
            let cols = HudGeometry.rowColumns(lang, long, .used, .countdown, now, measure: measure)
            #expect(cols.name + cols.label + cols.pct + cols.time + cols.out == 212)
            #expect(cols.name >= measure("OpenCode", 12, .medium))
            #expect(cols.label >= measure("Mo", 11, .semibold))
            for row in long.compactMap(\.data) {
                #expect(measure("100%", 13, .semibold) - cols.pct <= 1)
                #expect(measure(rowTime(lang, row, .countdown, now), 11, .regular) - cols.time <= 1)
                let shown = outlookCell(lang, row.outlook, row.runsOutAt, now)
                #expect(measure(shown, 11, row.outlook == .exhausted ? .bold : .medium) - cols.out <= 1)
            }
        }
    }
}

@Test func collapsedColumnsCountTheStarTheUrgentMarkAndStaleAges() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let flat: DetailMeasure = { s, _, _ in Double(s.count) * 8 }
    var rows = buildRows([listed("codex", "Codex", 100, left: 3 * 60 * m, stale: true, now: now)], ["codex"])
    #expect(HudGeometry.rowColumns(.en, rows, .used, .countdown, now, measure: flat).time == 55)
    var star = rows[0].data!
    star.name = "Claude"
    star.stale = false
    star.recommendedNext = true
    star.outlook = .runsOut
    star.runsOutAt = now + 2 * 60 * m
    star.urgentAt = now - m
    rows = [.data(star)]
    let cols = HudGeometry.rowColumns(.en, rows, .used, .countdown, now, measure: flat)
    #expect(cols.out == 44 && cols.name == 68)
    star.runsOutAt = now + (23 * 60 + 59) * m
    let grown = HudGeometry.rowColumns(.en, [.data(star)], .used, .countdown, now, measure: flat)
    #expect(grown.out == 51 && grown.time == 40)
}

@Test func edgeSnapIsOptInAndShiftSuspendsIt() throws {
    _ = stringsLoaded
    #expect(!Config().edgeSnap)
    #expect(!snapsOnDrag(Config(), shift: false))
    #expect(snapsOnDrag(Config(edgeSnap: true), shift: false))
    #expect(!snapsOnDrag(Config(edgeSnap: true), shift: true))
    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
    "highContrast":false,"contentProtection":false,"warnAt":70,"critAt":90,"language":"auto","topOffset":112,"cliPaths":{},
    "pinned":true,"pill":false,"positions":{}
    """
    let old = try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8))
    #expect(!old.edgeSnap)
    let on = try JSONDecoder().decode(Config.self, from: Data((base + #","edgeSnap":true}"#).utf8))
    #expect(on.edgeSnap)
    #expect(try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(on)) == on)
    for lang in Lang.allCases {
        for key in ["settings.edgeSnap", "settings.edgeSnap.note"] {
            #expect(text(lang, key) != key)
        }
    }
}

@Test func fullscreenAutoHideIsOptInAndSurvivesEncoding() throws {
    _ = stringsLoaded
    #expect(!Config().hideInFullscreen)
    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
    "highContrast":false,"contentProtection":false,"warnAt":70,"critAt":90,"language":"auto","topOffset":112,"cliPaths":{},
    "pinned":true,"pill":false,"positions":{}
    """
    let old = try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8))
    #expect(!old.hideInFullscreen)
    let on = try JSONDecoder().decode(Config.self, from: Data((base + #","hideInFullscreen":true}"#).utf8))
    #expect(on.hideInFullscreen)
    #expect(try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(on)) == on)
    for lang in Lang.allCases {
        for key in ["settings.hideInFullscreen", "settings.hideInFullscreen.note.macos", "settings.hideInFullscreen.note.windows"] {
            #expect(text(lang, key) != key)
        }
    }
}

@Test func theHudLeavesFullscreenSpacesOnlyWhenAskedAndNotRevealed() {
    #expect(joinsFullScreen(Config(), revealed: false))
    #expect(joinsFullScreen(Config(), revealed: true))
    #expect(!joinsFullScreen(Config(hideInFullscreen: true), revealed: false))
    #expect(joinsFullScreen(Config(hideInFullscreen: true), revealed: true))
}

@Test func togglingAHudThatIsOnAnotherSpaceShowsItInsteadOfHidingIt() {
    #expect(!toggleHides(Config(), visible: false, onActiveSpace: true))
    #expect(toggleHides(Config(), visible: true, onActiveSpace: true))
    #expect(toggleHides(Config(), visible: true, onActiveSpace: false))
    let auto = Config(hideInFullscreen: true)
    #expect(!toggleHides(auto, visible: false, onActiveSpace: false))
    #expect(toggleHides(auto, visible: true, onActiveSpace: true))
    #expect(!toggleHides(auto, visible: true, onActiveSpace: false))
}

@Test func backgroundTintKeepsTheDefaultUntilChosen() {
    #expect(opacityRange == 75...100)
    #expect(opacityDefault == 92)
    for solid in [false, true] {
        for hovered in [false, true] {
            #expect(backgroundTint(nil, solid: solid, hovered: hovered) == nil)
        }
    }
    for bad in [74.9, 100.1, 0, Double.nan, Double.infinity] {
        #expect(backgroundTint(bad, solid: false, hovered: false) == nil)
    }
}

@Test func backgroundTintTurnsSolidOnHoverAndAccessibility() {
    for chosen in [75.0, 80, 100] {
        #expect(backgroundTint(chosen, solid: false, hovered: false) == chosen)
        #expect(backgroundTint(chosen, solid: false, hovered: true) == 100)
        #expect(backgroundTint(chosen, solid: true, hovered: false) == 100)
        #expect(backgroundTint(chosen, solid: true, hovered: true) == 100)
    }
}

@Test func backgroundOpacityControl() {
    #expect(opacityControl(nil, solid: false) == OpacityControl(value: 92, disabled: false, resettable: false))
    #expect(opacityControl(75, solid: false) == OpacityControl(value: 75, disabled: false, resettable: true))
    #expect(opacityControl(80, solid: true) == OpacityControl(value: 80, disabled: true, resettable: true))
    #expect(opacityControl(nil, solid: true) == OpacityControl(value: 92, disabled: true, resettable: false))
}

@Test func backgroundOpacityDecodesAndOlderStateStillLoads() throws {
    let base = try JSONSerialization.jsonObject(with: JSONEncoder().encode(Config())) as! [String: Any]
    #expect(base["backgroundOpacity"] == nil)
    let decode = { (value: Any?) throws -> Config in
        var next = base
        next["backgroundOpacity"] = value
        return try JSONDecoder().decode(Config.self, from: JSONSerialization.data(withJSONObject: next))
    }
    #expect(try decode(nil).backgroundOpacity == nil)
    #expect(try decode(NSNull()).backgroundOpacity == nil)
    #expect(try decode("80").backgroundOpacity == nil)
    #expect(try decode(80).backgroundOpacity == 80)
    #expect(Config(backgroundOpacity: 75).backgroundOpacity == 75)
}

private struct Shade {
    var r, g, b: Double

    init(_ r: Double, _ g: Double, _ b: Double) {
        (self.r, self.g, self.b) = (r, g, b)
    }

    init(_ hex: UInt32) {
        self.init(Double((hex >> 16) & 0xFF) / 255, Double((hex >> 8) & 0xFF) / 255, Double(hex & 0xFF) / 255)
    }

    func over(_ under: Shade, _ alpha: Double) -> Shade {
        Shade(r * alpha + under.r * (1 - alpha), g * alpha + under.g * (1 - alpha), b * alpha + under.b * (1 - alpha))
    }

    var luminance: Double {
        let linear = { (v: Double) in v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    var stale: Shade {
        let s = 0.25
        let clamp = { (v: Double) in min(1, max(0, v)) }
        return Shade(
            clamp((0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b),
            clamp((0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b),
            clamp((0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b)
        )
    }

    func contrast(_ other: Shade) -> Double {
        (max(luminance, other.luminance) + 0.05) / (min(luminance, other.luminance) + 0.05)
    }
}

@Test func strongerInkAppliesOnlyBelowTheDefaultOpacity() {
    for chosen in [nil, 74.0, 92, 100] {
        #expect(!needsStrongInk(chosen, solid: false))
    }
    for chosen in [75.0, 80, 91] {
        #expect(needsStrongInk(chosen, solid: false))
        #expect(!needsStrongInk(chosen, solid: true))
    }
}

@Test func strongerInkKeepsReadableContrastOverWhiteAndBlack() {
    for (ink, surface, text) in [(StrongInk.light, UInt32(0xF4F4F6), UInt32(0x1D1D1F)), (StrongInk.dark, 0x1E1E21, 0xF5F5F7)] {
        for chosen in stride(from: 75.0, to: opacityDefault, by: 1) {
            for behind in [Shade(0x000000), Shade(0xFFFFFF)] {
                let base = Shade(surface).over(behind, chosen / 100)
                let selected = Shade(ink.selected).over(base, ink.selectedAlpha)
                for hex in [text, ink.text2, ink.short, ink.long, ink.warn, ink.danger, ink.blocked, ink.reset] {
                    for under in [base, selected] {
                        #expect(Shade(hex).contrast(under) >= 4.5)
                        #expect(Shade(hex).stale.contrast(under) >= 4.5)
                    }
                }
            }
        }
    }
}

@Test func strongerInkMatchesTheWindowsTokens() {
    #expect(StrongInk.light == StrongInk(
        text2: 0x48484E, short: 0x024C74, long: 0x7B1585, warn: 0x6E3B00,
        danger: 0x8C1B13, blocked: 0x8B1414, reset: 0x11522A, selected: 0xFFFFFF, selectedAlpha: 0.35
    ))
    #expect(StrongInk.dark == StrongInk(
        text2: 0xCECED3, short: 0x8FD9FF, long: 0xE6C0FF, warn: 0xFCCB4B,
        danger: 0xFFBFBF, blocked: 0xFFD0D0, reset: 0x7EE8A5, selected: 0x000000, selectedAlpha: 0.2
    ))
}

@Test func sharedUsageCacheSettingIsOptionalAndOffByDefault() throws {
    _ = stringsLoaded
    for lang in Lang.allCases {
        #expect(text(lang, "settings.sharedCache") != "settings.sharedCache")
        #expect(text(lang, "settings.sharedCache.note") != "settings.sharedCache.note")
    }
    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
     "highContrast":false,"contentProtection":true,"warnAt":75.0,"critAt":90.0,"language":"auto","topOffset":0.0,"cliPaths":{},
     "pinned":false,"pill":false,"shortcut":null,"positions":{},"lastMonitor":null
    """
    let old = try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8))
    #expect(!old.sharedUsageCache)
    let on = try JSONDecoder().decode(Config.self, from: Data((base + #","sharedUsageCache":true}"#).utf8))
    #expect(on.sharedUsageCache)
    #expect(try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(on)) == on)
    #expect(!Config().sharedUsageCache)
}

@Test func resetPingSettingDefaultsOnAndRoundTrips() throws {
    _ = stringsLoaded
    for lang in Lang.allCases {
        #expect(text(lang, "settings.resetPing") != "settings.resetPing")
        #expect(text(lang, "settings.resetPing.note") != "settings.resetPing.note")
    }
    let base = """
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown","appearance":"auto",
     "highContrast":false,"contentProtection":true,"warnAt":75.0,"critAt":90.0,"language":"auto","topOffset":0.0,"cliPaths":{},
     "pinned":false,"pill":false,"shortcut":null,"positions":{},"lastMonitor":null
    """
    let old = try JSONDecoder().decode(Config.self, from: Data((base + "}").utf8))
    #expect(old.resetPing)
    let off = try JSONDecoder().decode(Config.self, from: Data((base + #","resetPing":false}"#).utf8))
    #expect(!off.resetPing)
    #expect(try JSONDecoder().decode(Config.self, from: JSONEncoder().encode(off)) == off)
    #expect(Config().resetPing)
}

private func readingSnapshot(_ observedAt: Int64?, stale: Bool = false, status: String = "ok", window: UsageWindow? = UsageWindow(usedPercent: 10)) -> Snapshot {
    Snapshot(provider: "codex", status: status, fiveHour: window, stale: stale, observedAt: observedAt)
}

@Test func detailDatesItsOwnReadingAndMarksOldValues() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    func line(_ lang: Lang, _ s: Snapshot, _ at: Int64 = utc(2025, 1, 2, 10, 0)) -> String {
        detailOf(lang, s, .used, .countdown, at).observed
    }
    #expect(line(.ko, readingSnapshot(now - 12 * m)) == "12m 전 관측 · 최신 값")
    #expect(line(.en, readingSnapshot(now - 12 * m)) == "Observed 12m ago · current")
    #expect(line(.ko, readingSnapshot(now - 12 * m, stale: true)) == "12m 전 관측 · 오래된 값")
    #expect(line(.en, readingSnapshot(now - 12 * m, stale: true)) == "Observed 12m ago · stale")
    #expect(line(.en, readingSnapshot(now - 12 * m), now + m) == "Observed 13m ago · current")
    #expect(line(.en, readingSnapshot(now - 12 * m), now + 48 * m) == "Observed 1h ago · current")
    #expect(line(.en, readingSnapshot(now - 2 * 1440 * m, stale: true)) == "Observed 2d ago · stale")
    #expect(line(.en, readingSnapshot(now)) == "Observed 0m ago · current")
    #expect(line(.en, readingSnapshot(0)) == "Observed \(formatAge(now)) ago · current")
    let unknown: [Int64?] = [nil, now + 1, now + 60 * m, -1, Int64.min]
    for at in unknown {
        #expect(line(.ko, readingSnapshot(at)) == "관측 시각 알 수 없음")
        #expect(line(.en, readingSnapshot(at)) == "Observation time unknown")
        #expect(line(.ko, readingSnapshot(at, stale: true)) == "관측 시각 알 수 없음 · 오래된 값")
        #expect(line(.en, readingSnapshot(at, stale: true)) == "Observation time unknown · stale")
    }
    for stale in [false, true] {
        #expect(line(.en, readingSnapshot(now, stale: stale, window: nil)) == "")
        #expect(line(.ko, readingSnapshot(now, stale: stale, status: "error", window: nil)) == "")
    }
    var details = readingSnapshot(now - 12 * m, window: nil)
    details.details = [head("Codex", "Cx", 10)]
    #expect(line(.en, details) == "Observed 12m ago · current")
    let newest = fixture().map { s in
        var copy = s
        copy.observedAt = s.provider == "claude" ? now : now - 5 * 60 * m
        return copy
    }
    #expect(line(.en, newest[1]) == "Observed 5h ago · stale")
}

@Test func detailMakesOneLineOfRoomForTheReadingAgeOnlyWithNumbers() {
    _ = stringsLoaded
    let now = utc(2025, 1, 2, 10, 0)
    let dated = detailOf(.en, readingSnapshot(now - 12 * m), .used, .countdown, now)
    var undated = dated
    undated.observed = ""
    let with = HudGeometry.detail(dated, feedback: false, native: false)
    let without = HudGeometry.detail(undated, feedback: false, native: false)
    #expect(with.height == without.height + HudGeometry.detailSpacing + HudGeometry.detailAmount)

    let collapsed = HudGeometry.panel(HudGeometry.items(buildRows(fixture(), order)), native: false)
    #expect(HudGeometry.width == 264 && collapsed.height == 194)
}

@Test func zeroAndAHundredPercentAreWrittenOnlyAtTheExactEnds() {
    _ = stringsLoaded
    let edges: [(Double, String, String)] = [
        (0, "0%", "100%"), (0.4, "<1%", ">99%"), (0.9, "<1%", ">99%"), (1, "1%", "99%"), (42.5, "43%", "58%"),
        (99, "99%", "1%"), (99.4, ">99%", "<1%"), (99.6, ">99%", "<1%"), (100, "100%", "0%"),
    ]
    for (used, asUsed, asLeft) in edges {
        #expect(formatPercent(shownPercent(used, .used)) == asUsed)
        #expect(formatPercent(shownPercent(used, .remaining)) == asLeft)
        let snap = Snapshot(provider: "claude", headline: head("Claude", "Cl", used))
        let rows = buildRows([snap], order)
        let pill = pillItems(.en, rows, .used, 0)[0]
        #expect(pill.text == "Cl \(asUsed)")
        #expect(pill.title == "Claude 5h \(asUsed) used")
        #expect(rowTitle(.en, rows[0].data!, .remaining, .countdown, 0).hasPrefix("Claude 5h \(asLeft) left"))
        let tray = traySummary(.en, [snap])
        #expect(tray.tip == "AIUsageHUD\nClaude 5h \(asUsed)")
        #expect(tray.top == used)
    }
    #expect(shownPercent(99.6, .used) == 99.6)
    #expect(paceNote(.en, 0.4, .used) == "Even pace 0% used")
    let now = utc(2025, 1, 2, 10, 0)
    let near = buildRows([listed("opencode", "OpenCode", 99.6, left: (30 * 24 + 23) * 60 * m, now: now)], ["opencode"])
    for measure in [systemWidth, wideWidth] as [DetailMeasure] {
        let cols = HudGeometry.rowColumns(.en, near, .used, .countdown, now, measure: measure)
        #expect(cols.name + cols.label + cols.pct + cols.time + cols.out == 212)
        #expect(measure(">99%", 13, .semibold) - cols.pct <= 1)
        #expect(cols.name >= measure("OpenCode", 12, .medium))
    }
}
