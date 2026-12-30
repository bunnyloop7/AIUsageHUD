import CoreGraphics
import Foundation

public struct Hint: Equatable, Sendable {
    public var key: String
    public var value: String

    public init(key: String, value: String) {
        self.key = key
        self.value = value
    }
}

public struct DataRow: Equatable, Sendable {
    public var provider: String
    public var name: String
    public var short: String
    public var label: String
    public var window: WindowKind
    public var percent: Double
    public var resetsAt: Int64?
    public var level: Level
    public var outlook: Outlook
    public var runsOutAt: Int64?
    public var urgentAt: Int64?
    public var instead: String?
    public var resetSeenAt: Int64?
    public var paceExpectedPercent: Double?
    public var recommendedNext: Bool
    public var stale: Bool
    public var observedAt: Int64?
    public var trouble: String?
    public var hint: Hint?
    public var cont: Bool
    public var alert: AlertKind?
}

public struct NoteRow: Equatable, Sendable {
    public var provider: String
    public var name: String
    public var short: String
    public var reason: String
    public var trouble: String?
    public var hint: Hint?
    public var alert: AlertKind?
}

public enum Row: Equatable, Sendable {
    case data(DataRow)
    case note(NoteRow)

    public var provider: String {
        switch self {
        case .data(let r): return r.provider
        case .note(let r): return r.provider
        }
    }

    public var name: String {
        switch self {
        case .data(let r): return r.name
        case .note(let r): return r.name
        }
    }

    public var data: DataRow? {
        if case .data(let r) = self { return r }
        return nil
    }

    public var note: NoteRow? {
        if case .note(let r) = self { return r }
        return nil
    }

    public var cont: Bool { data?.cont ?? false }

    public var alert: AlertKind? { data?.alert ?? note?.alert }
}

public enum Tone: String, Equatable, Sendable {
    case normal, warn, danger, blocked, reset
}

public enum Span: String, Equatable, Sendable {
    case short, long
}

public struct PillItem: Equatable, Sendable {
    public var provider: String
    public var short: String
    public var text: String
    public var tone: Tone?
    public var span: Span?
    public var urgent: Bool
    public var stale: Bool
    public var title: String
    public var alert: AlertKind?
}

public struct PillFit: Equatable, Sendable {
    public var count: Int
    public var width: Double

    public init(count: Int, width: Double) {
        self.count = count
        self.width = width
    }
}

public struct Theme: Equatable, Sendable {
    public var dark: Bool
    public var contrast: Bool

    public init(dark: Bool, contrast: Bool) {
        self.dark = dark
        self.contrast = contrast
    }
}

public struct Status: Equatable, Sendable {
    public var line: String
    public var hint: String
    public var retry: Bool

    public init(line: String, hint: String, retry: Bool) {
        self.line = line
        self.hint = hint
        self.retry = retry
    }
}

public let minuteMs: Int64 = 60_000
public let justReset: Int64 = 15 * minuteMs

public func text(_ lang: Lang, _ key: String, _ values: String...) -> String {
    let filled = values + Array(repeating: "", count: max(0, 3 - values.count))
    var out = Strings.table.lookup(lang, key) ?? key
    for (slot, value) in zip(["{t}", "{u}", "{v}"], filled) {
        if let range = out.range(of: slot) {
            out.replaceSubrange(range, with: value)
        }
    }
    return out
}

public func reasonOf(_ s: Snapshot) -> String {
    if s.isLocked { return "err.locked" }
    if s.status == "unsupported" { return "err.unsupported" }
    if s.status == "no-data" { return "err.nodata" }
    if s.troubleSeverity == .auth { return "err.auth" }
    if s.troubleSeverity == .setup || s.status == "setup" { return "err.setup" }
    return "err.transient"
}

private let loginCommands: [String: String] = [
    "claude": "claude auth login",
    "codex": "codex login",
    "antigravity": "agy login",
    "kiro": "kiro-cli login",
    "opencode": "opencode auth login",
]

public func loginCommand(_ provider: String, _ trouble: String? = nil) -> String {
    if let trouble, let open = trouble.range(of: "(run: ") {
        let rest = trouble[open.upperBound...]
        if let close = rest.firstIndex(of: ")"), close > rest.startIndex {
            let named = rest[..<close].trimmingCharacters(in: .whitespaces)
            if !named.isEmpty { return named }
        }
    }
    return loginCommands[provider] ?? ""
}

public func hintOf(_ s: Snapshot) -> Hint? {
    if s.isLocked { return Hint(key: "hint.locked", value: "") }
    if s.status == "unsupported" || s.status == "no-data" { return nil }
    if s.troubleSeverity == .auth { return Hint(key: "hint.auth", value: loginCommand(s.provider, s.trouble)) }
    if s.troubleSeverity == .setup || s.status == "setup" || !s.installed {
        return Hint(key: "hint.setup", value: "")
    }
    if s.troubleSeverity == .transient || s.status == "error" { return Hint(key: "hint.transient", value: "") }
    return nil
}

public func hintText(_ lang: Lang, _ hint: Hint?) -> String {
    guard let hint else { return "" }
    return text(lang, hint.key, hint.value)
}

public func buildRows(_ snaps: [Snapshot], _ order: [String], _ mode: Layout = .compact1Line) -> [Row] {
    var rows: [Row] = []
    for provider in order {
        guard let s = snaps.first(where: { $0.provider == provider }) else { continue }
        if (!s.installed && s.headline == nil) || s.status == "loading" { continue }
        let hint = (s.trouble?.isEmpty == false) || s.isLocked ? hintOf(s) : nil
        if let h = s.headline {
            let heads: [Headline]
            if mode == .dual2Line, let list = s.rows, !list.isEmpty {
                heads = Array(list.prefix(2))
            } else {
                heads = [s.compact ?? h]
            }
            for (i, head) in heads.enumerated() {
                rows.append(.data(DataRow(
                    provider: provider,
                    name: head.name,
                    short: head.short,
                    label: head.label,
                    window: head.kind,
                    percent: head.percent,
                    resetsAt: head.resetsAt,
                    level: head.level,
                    outlook: head.outlook ?? .unknown,
                    runsOutAt: head.runsOutAt,
                    urgentAt: head.urgentAt,
                    instead: head.instead,
                    resetSeenAt: head.resetSeenAt,
                    paceExpectedPercent: head.paceExpectedPercent,
                    recommendedNext: i == 0 && s.isRecommended,
                    stale: s.stale,
                    observedAt: s.observedAt,
                    trouble: s.trouble,
                    hint: hint,
                    cont: i > 0,
                    alert: s.alert
                )))
            }
        } else {
            let name = s.name.flatMap { $0.isEmpty ? nil : $0 } ?? provider
            let short = s.short.flatMap { $0.isEmpty ? nil : $0 } ?? name
            rows.append(.note(NoteRow(
                provider: provider,
                name: name,
                short: short,
                reason: reasonOf(s),
                trouble: s.trouble,
                hint: hintOf(s),
                alert: s.alert
            )))
        }
    }
    return rows
}

public func shownPercent(_ used: Double, _ display: DisplayMode) -> Double {
    let clamped = min(100, max(0, used))
    return display == .remaining ? 100 - clamped : clamped
}

public func shownPaceMark(_ expected: Double?, _ display: DisplayMode) -> Double? {
    guard let expected, expected.isFinite else { return nil }
    return shownPercent(expected, display)
}

public func paceNote(_ lang: Lang, _ expected: Double?, _ display: DisplayMode) -> String {
    guard let mark = shownPaceMark(expected, display) else { return "" }
    return text(lang, "ui.pace", text(lang, display == .remaining ? "ui.left" : "ui.used", wholePercent(mark)))
}

public func syncRecommended(_ snaps: [String: Snapshot], _ all: [Snapshot]) -> [String: Snapshot] {
    let starred = Set(all.filter(\.isRecommended).map(\.provider))
    var out = snaps
    for (key, var snap) in snaps {
        let on = starred.contains(key)
        if snap.isRecommended != on {
            snap.recommendedNext = on
            out[key] = snap
        }
    }
    return out
}

public let statusLineFile = "claude-statusline.json"

public func statusLinePath(_ dataDir: String?) -> String {
    guard let dataDir, !dataDir.isEmpty else { return statusLineFile }
    return dataDir.hasSuffix("/") ? dataDir + statusLineFile : "\(dataDir)/\(statusLineFile)"
}

public func toneOf(_ level: Level, _ resetSeenAt: Int64?, _ now: Int64) -> Tone {
    switch level {
    case .warn: return .warn
    case .danger: return .danger
    case .blocked: return .blocked
    case .normal:
        guard let seen = resetSeenAt else { return .normal }
        return now >= seen && now - seen < justReset ? .reset : .normal
    }
}

public func toneWord(_ lang: Lang, _ tone: Tone) -> String {
    tone == .normal ? "" : text(lang, "level.\(tone.rawValue)")
}

public func hasOutlook(_ window: WindowKind) -> Bool {
    window != .fiveHour
}

public func spanOf(_ window: WindowKind) -> Span {
    window == .fiveHour ? .short : .long
}

public func liveOutlook(_ outlook: Outlook, _ runsOutAt: Int64?, _ now: Int64) -> Outlook {
    if outlook == .runsOut, runsOutAt == nil || runsOutAt! <= now { return .unknown }
    return outlook
}

public func isUrgent(_ outlook: Outlook, _ runsOutAt: Int64?, _ urgentAt: Int64?, _ now: Int64) -> Bool {
    guard liveOutlook(outlook, runsOutAt, now) == .runsOut, let urgentAt else { return false }
    return now >= urgentAt
}

private func wholePercent(_ percent: Double) -> String {
    "\(Int((percent + 0.5).rounded(.down)))%"
}

public func formatPercent(_ percent: Double) -> String {
    if percent > 0 && percent < 1 { return "<1%" }
    if percent > 99 && percent < 100 { return ">99%" }
    return wholePercent(percent)
}

public func pillItems(_ lang: Lang, _ rows: [Row], _ display: DisplayMode, _ now: Int64) -> [PillItem] {
    rows.filter { !$0.cont }.map { row in
        switch row {
        case .note(let r):
            return PillItem(
                provider: r.provider,
                short: r.short,
                text: "\(r.short) —",
                tone: nil,
                span: nil,
                urgent: false,
                stale: false,
                title: ["\(r.name) \(text(lang, r.reason))", alertNote(lang, r.alert)].filter { !$0.isEmpty }.joined(separator: " "),
                alert: r.alert
            )
        case .data(let r):
            let shown = formatPercent(shownPercent(r.percent, display))
            let tone = toneOf(r.level, r.resetSeenAt, now)
            let urgent = hasOutlook(r.window) && isUrgent(r.outlook, r.runsOutAt, r.urgentAt, now)
            let amount = text(lang, display == .remaining ? "ui.left" : "ui.used", shown)
            let soon = urgent ? text(lang, "ui.outlook.soon", formatCountdown((r.runsOutAt ?? now) - now)) : ""
            return PillItem(
                provider: r.provider,
                short: r.short,
                text: "\(r.short) \(shown)",
                tone: tone,
                span: spanOf(r.window),
                urgent: urgent,
                stale: r.stale,
                title: ["\(r.name) \(r.label) \(amount)", toneWord(lang, tone), soon, alertNote(lang, r.alert)].filter { !$0.isEmpty }.joined(separator: " "),
                alert: r.alert
            )
        }
    }
}

public func fitPill(_ items: [Double], join: Double, more: Double, edge: Double, room: Double) -> PillFit {
    func width(_ count: Int) -> Double {
        var parts = Array(items.prefix(count))
        if count < items.count { parts.append(more) }
        return edge + parts.reduce(0, +) + join * Double(max(0, parts.count - 1))
    }
    var count = items.count
    while count > 1 && width(count) > room { count -= 1 }
    return PillFit(count: count, width: min(width(count).rounded(.up), room.rounded(.down)))
}

public func formatCountdown(_ ms: Int64) -> String {
    let total = max(0, Int64((Double(ms) / Double(minuteMs)).rounded(.down)))
    let days = total / 1440
    let hours = (total % 1440) / 60
    let minutes = total % 60
    if days > 0 { return "\(days)d\(hours)h" }
    if hours > 0 { return "\(hours)h\(minutes < 10 ? "0" : "")\(minutes)" }
    return "\(minutes)m"
}

private func localeOf(_ lang: Lang) -> Locale {
    Locale(identifier: lang == .ko ? "ko_KR" : "en_US")
}

private func date(_ ms: Int64) -> Date {
    Date(timeIntervalSince1970: Double(ms) / 1000)
}

private func formatter(_ lang: Lang, _ timeZone: TimeZone?) -> DateFormatter {
    let f = DateFormatter()
    f.locale = localeOf(lang)
    f.calendar = Calendar(identifier: .gregorian)
    f.timeZone = timeZone ?? .current
    return f
}

public func formatClock(_ lang: Lang, _ at: Int64, _ now: Int64, _ timeZone: TimeZone? = nil) -> String {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = timeZone ?? .current
    let today = calendar.isDate(date(at), inSameDayAs: date(now))
    let f = formatter(lang, timeZone)
    f.dateFormat = today ? "HH:mm" : (lang == .ko ? "M. d." : "M/d")
    return f.string(from: date(at))
}

public func formatFull(_ lang: Lang, _ at: Int64, _ timeZone: TimeZone? = nil) -> String {
    let f = formatter(lang, timeZone)
    f.dateStyle = .medium
    f.timeStyle = .short
    return f.string(from: date(at))
}

public func formatReset(_ lang: Lang, _ at: Int64, _ now: Int64, _ format: ResetFormat, _ timeZone: TimeZone? = nil) -> String {
    format == .datetime ? formatClock(lang, at, now, timeZone) : formatCountdown(at - now)
}

public func outlookCell(_ lang: Lang, _ outlook: Outlook, _ runsOutAt: Int64?, _ now: Int64) -> String {
    switch liveOutlook(outlook, runsOutAt, now) {
    case .runsOut: return formatCountdown((runsOutAt ?? now) - now)
    case .safe: return text(lang, "ui.outlook.safe")
    case .exhausted: return text(lang, "ui.outlook.exhausted")
    case .unknown: return "—"
    }
}

public func outlookNote(
    _ lang: Lang,
    _ outlook: Outlook,
    _ runsOutAt: Int64?,
    _ resetsAt: Int64?,
    _ now: Int64,
    _ timeZone: TimeZone? = nil
) -> String {
    switch liveOutlook(outlook, runsOutAt, now) {
    case .runsOut:
        let at = runsOutAt ?? now
        let early = resetsAt.map { $0 > at ? formatCountdown($0 - at) : "0m" } ?? "0m"
        return text(lang, "ui.outlook.runsOut.note", formatCountdown(at - now), formatFull(lang, at, timeZone), early)
    case .safe: return text(lang, "ui.outlook.safe.note")
    case .exhausted: return text(lang, "ui.outlook.exhausted.note")
    case .unknown: return text(lang, "ui.outlook.unknown.note")
    }
}

public func headerCells(_ lang: Lang, _ display: DisplayMode) -> [String] {
    [
        text(lang, "ui.col.name"),
        text(lang, "ui.col.limit"),
        text(lang, display == .remaining ? "ui.col.left" : "ui.col.used"),
        text(lang, "ui.col.reset"),
        text(lang, "ui.col.outlook"),
    ]
}

public func formatAge(_ ms: Int64) -> String {
    let total = max(0, Int64((Double(ms) / Double(minuteMs)).rounded(.down)))
    if total < 60 { return "\(total)m" }
    if total < 1440 { return "\(total / 60)h" }
    return "\(total / 1440)d"
}

public func untilNextMinute(_ now: Int64) -> Int64 {
    minuteMs - (now % minuteMs)
}

public func wantsHover(_ inside: Bool, _ band: Side?, _ dragging: Bool, _ pill: Bool, ghost: Bool = false) -> Bool {
    inside && band == nil && !dragging && !pill && !ghost
}

public func refreshKey(_ busy: Bool) -> String {
    busy ? "ui.refreshing" : "ui.refresh"
}

public func canDrag(_ config: Config) -> Bool {
    !config.clickThrough && !config.lockPosition
}

public func snapsOnDrag(_ config: Config, shift: Bool) -> Bool {
    config.edgeSnap && !shift
}

public func joinsFullScreen(_ config: Config, revealed: Bool) -> Bool {
    !config.hideInFullscreen || revealed
}

public func toggleHides(_ config: Config, visible: Bool, onActiveSpace: Bool) -> Bool {
    visible && (!config.hideInFullscreen || onActiveSpace)
}

public let ghostOpacity = 0.78

public func hudOpacity(_ config: Config, contrast: Bool, reduceTransparency: Bool) -> Double {
    config.clickThrough && !contrast && !reduceTransparency ? ghostOpacity : 1
}

public let opacityRange: ClosedRange<Double> = 75...100
public let opacityDefault = 92.0

public func backgroundTint(_ chosen: Double?, solid: Bool, hovered: Bool) -> Double? {
    guard let chosen, opacityRange.contains(chosen) else { return nil }
    return solid || hovered ? opacityRange.upperBound : chosen
}

public func needsStrongInk(_ chosen: Double?, solid: Bool) -> Bool {
    backgroundTint(chosen, solid: solid, hovered: false).map { $0 < opacityDefault } ?? false
}

public struct StrongInk: Equatable, Sendable {
    public var text2, short, long, warn, danger, blocked, reset, selected: UInt32
    public var selectedAlpha: Double

    public init(
        text2: UInt32, short: UInt32, long: UInt32, warn: UInt32, danger: UInt32, blocked: UInt32, reset: UInt32,
        selected: UInt32, selectedAlpha: Double
    ) {
        self.text2 = text2
        self.short = short
        self.long = long
        self.warn = warn
        self.danger = danger
        self.blocked = blocked
        self.reset = reset
        self.selected = selected
        self.selectedAlpha = selectedAlpha
    }

    public static let light = StrongInk(
        text2: 0x48484E, short: 0x024C74, long: 0x7B1585, warn: 0x6E3B00,
        danger: 0x8C1B13, blocked: 0x8B1414, reset: 0x11522A, selected: 0xFFFFFF, selectedAlpha: 0.35
    )

    public static let dark = StrongInk(
        text2: 0xCECED3, short: 0x8FD9FF, long: 0xE6C0FF, warn: 0xFCCB4B,
        danger: 0xFFBFBF, blocked: 0xFFD0D0, reset: 0x7EE8A5, selected: 0x000000, selectedAlpha: 0.2
    )
}

public struct OpacityControl: Equatable, Sendable {
    public var value: Double
    public var disabled: Bool
    public var resettable: Bool

    public init(value: Double, disabled: Bool, resettable: Bool) {
        self.value = value
        self.disabled = disabled
        self.resettable = resettable
    }
}

public func opacityControl(_ chosen: Double?, solid: Bool) -> OpacityControl {
    OpacityControl(value: chosen ?? opacityDefault, disabled: solid, resettable: chosen != nil)
}

public func themeOf(_ appearance: Appearance, _ highContrast: Bool, _ systemDark: Bool, _ systemContrast: Bool) -> Theme {
    Theme(
        dark: appearance == .dark || (appearance == .auto && systemDark),
        contrast: highContrast || systemContrast
    )
}

public func rowTime(_ lang: Lang, _ row: DataRow, _ format: ResetFormat, _ now: Int64) -> String {
    let future = row.resetsAt.flatMap { $0 > now ? $0 : nil }
    if row.stale && !row.cont {
        return text(lang, "ui.ago", row.observedAt.map { formatAge(now - $0) } ?? "")
    }
    guard let future else { return "—" }
    return formatReset(lang, future, now, format)
}

public func rowTitle(
    _ lang: Lang,
    _ row: DataRow,
    _ display: DisplayMode,
    _ format: ResetFormat,
    _ now: Int64,
    _ timeZone: TimeZone? = nil,
    blocked: BlockedBy? = nil
) -> String {
    let tone = toneOf(row.level, row.resetSeenAt, now)
    let shows = hasOutlook(row.window)
    let future = row.resetsAt.flatMap { $0 > now ? $0 : nil }
    let age = row.observedAt.map { formatAge(now - $0) } ?? ""
    let shown = shownPercent(row.percent, display)
    let amount = text(lang, display == .remaining ? "ui.left" : "ui.used", formatPercent(shown))
    let reset: String
    if let future {
        reset = format == .datetime
            ? text(lang, "ui.resetsAt", formatFull(lang, future, timeZone))
            : text(lang, "ui.resets", formatCountdown(future - now))
    } else {
        reset = ""
    }
    let stop = row.cont ? "" : blockedNote(lang, blocked, now, timeZone)
    let parts: [String] = [
        "\(row.name) \(row.label) \(amount)",
        row.cont ? "" : alertNote(lang, row.alert),
        row.recommendedNext ? text(lang, "ui.recommended") : "",
        toneWord(lang, tone),
        stop,
        row.instead.map { text(lang, "ui.instead", $0, row.label) } ?? "",
        reset,
        shows ? outlookNote(lang, row.outlook, row.runsOutAt, row.resetsAt, now, timeZone) : "",
        paceNote(lang, row.paceExpectedPercent, display),
        row.stale ? text(lang, "ui.updated", age) : "",
        row.stale ? (row.trouble ?? "") : "",
        row.stale ? hintText(lang, row.hint) : "",
    ]
    return parts.filter { !$0.isEmpty }.joined(separator: " · ")
}

public func noteTitle(_ lang: Lang, _ row: NoteRow) -> String {
    [row.name, alertNote(lang, row.alert), text(lang, row.reason), hintText(lang, row.hint), row.trouble ?? ""]
        .filter { !$0.isEmpty }
        .joined(separator: " · ")
}

public func emptyHint(_ order: [String], _ snaps: [String: Snapshot]) -> String {
    order.allSatisfy { snaps[$0] != nil } ? "ui.none" : "ui.loading"
}

public func updatedText(_ lang: Lang, _ snaps: [Snapshot], _ now: Int64) -> String {
    let latest = snaps.compactMap(\.observedAt).max() ?? 0
    return latest > 0 ? text(lang, "ui.updated", formatAge(now - latest)) : ""
}

public func traySummary(_ lang: Lang, _ snaps: [Snapshot]) -> (top: Double?, tip: String) {
    var top: Double?
    var lines = ["AIUsageHUD"]
    for s in snaps {
        guard let h = s.headline else { continue }
        let current = s.status == "ok" && !s.stale && s.locked != true
        if current && (top == nil || h.percent > top!) { top = h.percent }
        let old = current ? "" : " · \(text(lang, "tray.stale"))"
        let mark = s.alert.map { " · \(text(lang, "tray.alert.\($0.rawValue)"))" } ?? ""
        lines.append("\(h.name) \(h.label) \(formatPercent(shownPercent(h.percent, .used)))\(old)\(mark)")
    }
    if lines.count == 1 {
        lines.append(text(lang, "tray.empty"))
    } else if top == nil {
        lines.insert(text(lang, "tray.unknown"), at: 1)
    }
    return (top, lines.joined(separator: "\n"))
}

public func missingWindows(_ snap: Snapshot?) -> [CompactWindow] {
    guard let snap else { return [] }
    let slots = snap.slots ?? []
    let used: [UsageWindow?] = [snap.fiveHour, snap.sevenDay, snap.modelWeekly, snap.extraUsage, snap.monthly]
        + slots.flatMap { [$0.fiveHour, $0.sevenDay] }
    if !used.contains(where: { $0 != nil }) { return [] }
    let groups: [[CompactWindow: Bool]]
    if snap.provider == "antigravity" && !slots.isEmpty {
        groups = slots.map { [.fiveHour: $0.fiveHour != nil, .sevenDay: $0.sevenDay != nil, .monthly: false] }
    } else {
        groups = [[.fiveHour: snap.fiveHour != nil, .sevenDay: snap.sevenDay != nil, .monthly: snap.monthly != nil]]
    }
    return [CompactWindow.fiveHour, .sevenDay, .monthly].filter { k in !groups.contains { $0[k] == true } }
}

public func moved(_ list: [ProviderEntry], _ index: Int, _ by: Int) -> [ProviderEntry]? {
    let to = index + by
    guard index >= 0, index < list.count, to >= 0, to < list.count else { return nil }
    var next = list
    next.swapAt(index, to)
    return next
}

public func toggled(_ list: [ProviderEntry], _ id: String, _ enabled: Bool) -> [ProviderEntry] {
    list.map { ProviderEntry(id: $0.id, enabled: $0.id == id ? enabled : $0.enabled) }
}

public func invalidText(_ lang: Lang, _ code: String) -> String {
    let key = "invalid.\(code)"
    return Strings.table.has(key) ? text(lang, key) : text(lang, "invalid.type")
}

public func issueText(_ lang: Lang, _ issue: SaveIssue?) -> String {
    switch issue {
    case .newer(let version): return text(lang, "issue.newer", String(version))
    case .unreadable: return text(lang, "issue.unreadable")
    case .session: return text(lang, "issue.session")
    case .failed(let message): return text(lang, "issue.failed", message)
    case nil: return ""
    }
}

public func statusOf(_ lang: Lang, _ enabled: Bool, _ snap: Snapshot?, _ now: Int64) -> Status {
    if !enabled { return Status(line: text(lang, "settings.status.off"), hint: "", retry: false) }
    guard let snap, snap.status != "loading" else {
        return Status(line: text(lang, "settings.status.none"), hint: "", retry: true)
    }
    let troubled = snap.trouble.map { !$0.isEmpty } ?? false
    if snap.headline != nil && !snap.isLocked && (!snap.stale || !troubled) {
        let age = snap.observedAt.map { formatAge(now - $0) } ?? "0m"
        return Status(line: text(lang, "settings.status.ok", age), hint: "", retry: true)
    }
    let reason = text(lang, reasonOf(snap))
    return Status(
        line: troubled ? "\(reason): \(snap.trouble!)" : reason,
        hint: hintText(lang, hintOf(snap)),
        retry: true
    )
}

private func grouped(_ value: Double) -> String {
    guard let hundredths = Int64(exactly: (abs(value) * 100 + 0.5).rounded(.down)) else { return "—" }
    let whole = String(hundredths / 100)
    let cents = hundredths % 100
    var out = ""
    for (i, digit) in whole.enumerated() {
        if i > 0 && (whole.count - i) % 3 == 0 { out.append(",") }
        out.append(digit)
    }
    if cents > 0 {
        var tail = cents < 10 ? "0\(cents)" : "\(cents)"
        while tail.hasSuffix("0") { tail.removeLast() }
        out += ".\(tail)"
    }
    return value < 0 && hundredths > 0 ? "-\(out)" : out
}

public func formatAmount(_ amount: Amount) -> String {
    "\(grouped(amount.used)) / \(grouped(amount.total))"
}

public func blockedNote(_ lang: Lang, _ blocked: BlockedBy?, _ now: Int64, _ timeZone: TimeZone? = nil) -> String {
    guard let blocked else { return "" }
    guard let at = blocked.resetsAt, at > now else { return text(lang, "ui.blockedBy", blocked.label) }
    return text(lang, "ui.blockedBy.at", blocked.label, formatCountdown(at - now), formatFull(lang, at, timeZone))
}

public struct DetailWindow: Equatable, Sendable {
    public var window: WindowKind
    public var label: String
    public var percent: Double
    public var tone: Tone
    public var span: Span
    public var reset: String
    public var outlook: Outlook?
    public var outlookText: String
    public var pace: Double?
    public var amount: String?
    public var trend: DetailTrend? = nil
}

public struct DetailTrend: Equatable, Sendable {
    public var badge: String
    public var note: String
    public var over: Bool
    public var points: [CGPoint]
    public var evenFrom: Double
    public var evenTo: Double
    public var label: String
}

public struct DetailChip: Equatable, Sendable {
    public var group: String?
    public var label: String
    public var title: String
    public var active: Bool
}

public struct DetailTrouble: Equatable, Sendable {
    public var reason: String
    public var hint: String
    public var detail: String
}

public struct Detail: Equatable, Sendable {
    public var provider: String
    public var name: String
    public var blocked: String
    public var chips: [DetailChip]
    public var windows: [DetailWindow]
    public var observed: String
    public var trouble: DetailTrouble?
    public var signIn: Bool
    public var copyCmd: Bool
    public var settings: Bool
    public var troubled: Bool
}

private func rawWindows(_ s: Snapshot) -> [(WindowKind, UsageWindow)] {
    if s.provider == "antigravity", let slots = s.slots, let first = slots.first {
        let slot = slots.first { $0.group == s.activeGroup } ?? first
        return [(WindowKind.fiveHour, slot.fiveHour), (.sevenDay, slot.sevenDay)].compactMap { kind, w in w.map { (kind, $0) } }
    }
    let all: [(WindowKind, UsageWindow?)] = [
        (.fiveHour, s.fiveHour), (.sevenDay, s.sevenDay), (.modelWeekly, s.modelWeekly), (.extraUsage, s.extraUsage), (.monthly, s.monthly),
    ]
    return all.compactMap { kind, w in w.map { (kind, $0) } }
}

private func baseLabel(_ kind: WindowKind) -> String {
    switch kind {
    case .fiveHour: return "5h"
    case .sevenDay, .modelWeekly: return "7d"
    case .extraUsage, .monthly: return "Mo"
    }
}

private func scopedLabel(_ lang: Lang, _ kind: WindowKind, _ base: String, _ w: UsageWindow?) -> String {
    let scope: String
    switch kind {
    case .modelWeekly: scope = w?.label?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    case .extraUsage: scope = text(lang, "ui.extra")
    default: scope = ""
    }
    return scope.isEmpty ? base : "\(base) \(scope)"
}

private func trendOf(_ lang: Lang, _ h: Headline, _ display: DisplayMode, _ stale: Bool, _ now: Int64) -> DetailTrend? {
    guard let reset = h.resetsAt, reset > now else { return nil }
    func inside(_ n: Double) -> Bool { n.isFinite && n >= 0 && n <= 100 }
    let real = (h.paceSeries ?? []).filter { inside($0.elapsed) && inside($0.used) }
    let points = real.count > 1 ? real.map { CGPoint(x: $0.elapsed, y: shownPercent($0.used, display)) } : []
    let gap = (stale ? nil : h.paceDeltaPercent).flatMap { $0.isFinite ? $0.rounded() : nil }
    if gap == nil && points.isEmpty { return nil }
    let way = gap.map { $0 > 0 ? "over" : ($0 < 0 ? "under" : "even") }
    let amount = String(format: "%.0f", abs(gap ?? 0))
    func value(_ point: CGPoint) -> String {
        text(lang, display == .remaining ? "ui.left" : "ui.used", formatPercent(Double(point.y)))
    }
    var label = ""
    if let first = points.first, let last = points.last {
        label = text(lang, "ui.trend.graph", value(first), value(last))
    }
    return DetailTrend(
        badge: way.map { text(lang, "ui.trend.\($0)", amount) } ?? "",
        note: way.map { text(lang, "ui.trend.\($0).note", amount) } ?? "",
        over: way == "over",
        points: points,
        evenFrom: display == .remaining ? 100 : 0,
        evenTo: display == .remaining ? 0 : 100,
        label: label
    )
}

private func observedNote(_ lang: Lang, _ observedAt: Int64?, _ stale: Bool, _ now: Int64) -> String {
    guard let at = observedAt, at >= 0, at <= now else {
        return text(lang, stale ? "ui.observed.unknown.stale" : "ui.observed.unknown")
    }
    return text(lang, stale ? "ui.observed.stale" : "ui.observed.current", formatAge(now - at))
}

public func detailOf(
    _ lang: Lang,
    _ s: Snapshot,
    _ display: DisplayMode,
    _ format: ResetFormat,
    _ now: Int64,
    _ chosenGroup: String? = nil,
    _ timeZone: TimeZone? = nil
) -> Detail {
    let raw = rawWindows(s)
    let name = s.name ?? s.provider
    let heads: [Headline]
    if let details = s.details, !details.isEmpty {
        heads = details
    } else {
        heads = raw.map { kind, w in
            Headline(
                name: name,
                short: s.short ?? s.provider,
                kind: kind,
                label: baseLabel(kind),
                percent: w.usedPercent,
                resetsAt: w.resetsAt,
                resetSeenAt: w.resetSeenAt
            )
        }
    }
    let windows = heads.map { h -> DetailWindow in
        let w = raw.first { $0.0 == h.kind }?.1
        let future = h.resetsAt.flatMap { $0 > now ? $0 : nil }
        let shows = hasOutlook(h.kind)
        return DetailWindow(
            window: h.kind,
            label: scopedLabel(lang, h.kind, h.label, w),
            percent: shownPercent(h.percent, display),
            tone: toneOf(h.level, h.resetSeenAt, now),
            span: spanOf(h.kind),
            reset: future.map { formatReset(lang, $0, now, format, timeZone) } ?? "—",
            outlook: shows ? liveOutlook(h.outlook ?? .unknown, h.runsOutAt, now) : nil,
            outlookText: shows ? outlookCell(lang, h.outlook ?? .unknown, h.runsOutAt, now) : "",
            pace: shownPaceMark(h.paceExpectedPercent, display),
            amount: w?.amount.map(formatAmount),
            trend: trendOf(lang, h, display, s.stale, now)
        )
    }
    let slots = s.provider == "antigravity" ? (s.slots ?? []) : []
    let chosen = slots.contains { $0.group == chosenGroup } ? chosenGroup : nil
    let auto = text(lang, "ui.detail.auto")
    let chips: [DetailChip] = slots.count > 1
        ? [DetailChip(group: nil, label: auto, title: auto, active: chosen == nil)]
            + slots.map { DetailChip(group: $0.group, label: $0.group, title: $0.group, active: chosen == $0.group) }
        : []
    let troubled = (s.trouble.map { !$0.isEmpty } ?? false) || s.isLocked || s.status != "ok"
    let trouble = troubled
        ? DetailTrouble(
            reason: text(lang, reasonOf(s)),
            hint: hintText(lang, hintOf(s)),
            detail: s.trouble?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        )
        : nil
    let auth = s.troubleSeverity == .auth
    return Detail(
        provider: s.provider,
        name: name,
        blocked: blockedNote(lang, s.blockedBy, now, timeZone),
        chips: chips,
        windows: windows,
        observed: windows.isEmpty ? "" : observedNote(lang, s.observedAt, s.stale, now),
        trouble: trouble,
        signIn: auth,
        copyCmd: auth,
        settings: !auth && (s.troubleSeverity == .setup || s.status == "setup" || !s.installed),
        troubled: troubled
    )
}
