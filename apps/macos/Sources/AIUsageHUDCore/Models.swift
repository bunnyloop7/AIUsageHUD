import Foundation

public enum Lang: String, Codable, CaseIterable, Sendable {
    case ko, en

    public static func fromLocale(_ tag: String) -> Lang {
        tag.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("ko") ? .ko : .en
    }
}

public enum Level: String, Codable, Sendable {
    case normal, warn, danger, blocked

    public init(from decoder: Decoder) throws {
        self = Level(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .normal
    }
}

public enum WindowKind: String, Codable, Sendable {
    case fiveHour, sevenDay, modelWeekly, extraUsage, monthly

    public init(from decoder: Decoder) throws {
        self = WindowKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .sevenDay
    }
}

public enum Outlook: String, Codable, Sendable {
    case unknown, safe, runsOut, exhausted

    public init(from decoder: Decoder) throws {
        self = Outlook(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
    }
}

public enum Layout: String, Codable, CaseIterable, Sendable {
    case compact1Line, dual2Line

    public init(from decoder: Decoder) throws {
        self = Layout(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .compact1Line
    }
}

public enum CompactWindow: String, Codable, CaseIterable, Sendable {
    case fiveHour, sevenDay, monthly, auto

    public init(from decoder: Decoder) throws {
        self = CompactWindow(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .fiveHour
    }
}

public enum DisplayMode: String, Codable, CaseIterable, Sendable {
    case used, remaining

    public init(from decoder: Decoder) throws {
        self = DisplayMode(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .used
    }
}

public enum ResetFormat: String, Codable, CaseIterable, Sendable {
    case countdown, datetime

    public init(from decoder: Decoder) throws {
        self = ResetFormat(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .countdown
    }
}

public enum Appearance: String, Codable, CaseIterable, Sendable {
    case auto, light, dark

    public init(from decoder: Decoder) throws {
        self = Appearance(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .auto
    }
}

public enum Language: String, Codable, CaseIterable, Sendable {
    case auto, ko, en

    public init(from decoder: Decoder) throws {
        self = Language(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .auto
    }
}

public enum Severity: String, Codable, Sendable {
    case transient, auth, setup

    public init(from decoder: Decoder) throws {
        self = Severity(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .transient
    }
}

public struct Amount: Codable, Equatable, Sendable {
    public var used: Double
    public var total: Double

    public init(used: Double, total: Double) {
        self.used = used
        self.total = total
    }
}

public struct UsageWindow: Codable, Equatable, Sendable {
    public var usedPercent: Double
    public var resetsAt: Int64?
    public var label: String?
    public var resetSeenAt: Int64?
    public var amount: Amount?

    public init(usedPercent: Double, resetsAt: Int64? = nil, label: String? = nil, resetSeenAt: Int64? = nil, amount: Amount? = nil) {
        self.usedPercent = usedPercent
        self.resetsAt = resetsAt
        self.label = label
        self.resetSeenAt = resetSeenAt
        self.amount = amount
    }
}

public struct BlockedBy: Codable, Equatable, Sendable {
    public var kind: WindowKind
    public var label: String
    public var resetsAt: Int64?

    public init(kind: WindowKind, label: String, resetsAt: Int64? = nil) {
        self.kind = kind
        self.label = label
        self.resetsAt = resetsAt
    }
}

public struct Slot: Codable, Equatable, Sendable {
    public var group: String
    public var fiveHour: UsageWindow?
    public var sevenDay: UsageWindow?

    public init(group: String, fiveHour: UsageWindow? = nil, sevenDay: UsageWindow? = nil) {
        self.group = group
        self.fiveHour = fiveHour
        self.sevenDay = sevenDay
    }
}

public struct PacePoint: Codable, Equatable, Sendable {
    public var elapsed: Double
    public var used: Double

    public init(elapsed: Double, used: Double) {
        self.elapsed = elapsed
        self.used = used
    }
}

public struct Headline: Codable, Equatable, Sendable {
    public var name: String
    public var short: String
    public var kind: WindowKind
    public var label: String
    public var percent: Double
    public var resetsAt: Int64?
    public var level: Level
    public var outlook: Outlook?
    public var runsOutAt: Int64?
    public var urgentAt: Int64?
    public var instead: String?
    public var resetSeenAt: Int64?
    public var paceExpectedPercent: Double?
    public var paceDeltaPercent: Double?
    public var paceSeries: [PacePoint]?

    public init(
        name: String,
        short: String,
        kind: WindowKind = .fiveHour,
        label: String = "5h",
        percent: Double,
        resetsAt: Int64? = nil,
        level: Level = .normal,
        outlook: Outlook? = nil,
        runsOutAt: Int64? = nil,
        urgentAt: Int64? = nil,
        instead: String? = nil,
        resetSeenAt: Int64? = nil,
        paceExpectedPercent: Double? = nil,
        paceDeltaPercent: Double? = nil,
        paceSeries: [PacePoint]? = nil
    ) {
        self.name = name
        self.short = short
        self.kind = kind
        self.label = label
        self.percent = percent
        self.resetsAt = resetsAt
        self.level = level
        self.outlook = outlook
        self.runsOutAt = runsOutAt
        self.urgentAt = urgentAt
        self.instead = instead
        self.resetSeenAt = resetSeenAt
        self.paceExpectedPercent = paceExpectedPercent
        self.paceDeltaPercent = paceDeltaPercent
        self.paceSeries = paceSeries
    }
}

public struct Snapshot: Codable, Equatable, Sendable {
    public var provider: String
    public var status: String
    public var installed: Bool
    public var fiveHour: UsageWindow?
    public var sevenDay: UsageWindow?
    public var modelWeekly: UsageWindow?
    public var extraUsage: UsageWindow?
    public var monthly: UsageWindow?
    public var slots: [Slot]?
    public var stale: Bool
    public var observedAt: Int64?
    public var trouble: String?
    public var troubleSeverity: Severity?
    public var locked: Bool?
    public var name: String?
    public var short: String?
    public var headline: Headline?
    public var rows: [Headline]?
    public var compact: Headline?
    public var recommendedNext: Bool?
    public var blockedBy: BlockedBy?
    public var activeGroup: String?
    public var details: [Headline]?
    public var alert: AlertKind?

    public init(
        provider: String,
        status: String = "ok",
        installed: Bool = true,
        fiveHour: UsageWindow? = nil,
        sevenDay: UsageWindow? = nil,
        modelWeekly: UsageWindow? = nil,
        extraUsage: UsageWindow? = nil,
        monthly: UsageWindow? = nil,
        slots: [Slot]? = nil,
        stale: Bool = false,
        observedAt: Int64? = nil,
        trouble: String? = nil,
        troubleSeverity: Severity? = nil,
        locked: Bool? = nil,
        name: String? = nil,
        short: String? = nil,
        headline: Headline? = nil,
        rows: [Headline]? = nil,
        compact: Headline? = nil,
        recommendedNext: Bool? = nil,
        blockedBy: BlockedBy? = nil,
        activeGroup: String? = nil,
        details: [Headline]? = nil,
        alert: AlertKind? = nil
    ) {
        self.provider = provider
        self.status = status
        self.installed = installed
        self.fiveHour = fiveHour
        self.sevenDay = sevenDay
        self.modelWeekly = modelWeekly
        self.extraUsage = extraUsage
        self.monthly = monthly
        self.slots = slots
        self.stale = stale
        self.observedAt = observedAt
        self.trouble = trouble
        self.troubleSeverity = troubleSeverity
        self.locked = locked
        self.name = name
        self.short = short
        self.headline = headline
        self.rows = rows
        self.compact = compact
        self.recommendedNext = recommendedNext
        self.blockedBy = blockedBy
        self.activeGroup = activeGroup
        self.details = details
        self.alert = alert
    }

    public var isLocked: Bool { locked ?? false }
    public var isRecommended: Bool { recommendedNext ?? false }
}

public struct ProviderEntry: Codable, Equatable, Sendable {
    public var id: String
    public var enabled: Bool

    public init(id: String, enabled: Bool) {
        self.id = id
        self.enabled = enabled
    }

    public var patch: [String: Any] { ["id": id, "enabled": enabled] }
}

public struct Offset: Codable, Equatable, Sendable {
    public var right: Double
    public var top: Double

    public init(right: Double, top: Double) {
        self.right = right
        self.top = top
    }
}

public struct Config: Codable, Equatable, Sendable {
    public var providers: [ProviderEntry]
    public var layout: Layout
    public var compactWindows: [String: CompactWindow]
    public var display: DisplayMode
    public var resetFormat: ResetFormat
    public var appearance: Appearance
    public var highContrast: Bool
    public var contentProtection: Bool
    public var clickThrough: Bool
    public var lockPosition: Bool
    public var edgeSnap: Bool
    public var hideInFullscreen: Bool
    public var warnAt: Double
    public var critAt: Double
    public var language: Language
    public var topOffset: Double
    public var cliPaths: [String: String]
    public var pinned: Bool
    public var pill: Bool
    public var shortcut: String?
    public var positions: [String: Offset]
    public var lastMonitor: String?
    public var claudeStatusLine: Bool
    public var sharedUsageCache: Bool
    public var antigravityGroup: String?
    public var notifications: NotifyMode
    public var quietHours: QuietHours?
    public var resetPing: Bool
    public var backgroundOpacity: Double?

    private enum CodingKeys: String, CodingKey {
        case providers, layout, compactWindows, display, resetFormat, appearance, highContrast, contentProtection
        case warnAt, critAt, language, topOffset, cliPaths, pinned, pill, shortcut, positions, lastMonitor
        case claudeStatusLine, antigravityGroup, clickThrough, lockPosition, edgeSnap, notifications, quietHours
        case resetPing, backgroundOpacity, hideInFullscreen, sharedUsageCache
    }

    public init(
        providers: [ProviderEntry] = [],
        layout: Layout = .compact1Line,
        compactWindows: [String: CompactWindow] = [:],
        display: DisplayMode = .used,
        resetFormat: ResetFormat = .countdown,
        appearance: Appearance = .auto,
        highContrast: Bool = false,
        contentProtection: Bool = false,
        clickThrough: Bool = false,
        lockPosition: Bool = false,
        edgeSnap: Bool = false,
        warnAt: Double = 70,
        critAt: Double = 90,
        language: Language = .auto,
        topOffset: Double = 112,
        cliPaths: [String: String] = [:],
        pinned: Bool = true,
        pill: Bool = false,
        shortcut: String? = nil,
        positions: [String: Offset] = [:],
        lastMonitor: String? = nil,
        claudeStatusLine: Bool = false,
        antigravityGroup: String? = nil,
        notifications: NotifyMode = .off,
        quietHours: QuietHours? = nil,
        resetPing: Bool = true,
        backgroundOpacity: Double? = nil,
        hideInFullscreen: Bool = false,
        sharedUsageCache: Bool = false
    ) {
        self.providers = providers
        self.layout = layout
        self.compactWindows = compactWindows
        self.display = display
        self.resetFormat = resetFormat
        self.appearance = appearance
        self.highContrast = highContrast
        self.contentProtection = contentProtection
        self.clickThrough = clickThrough
        self.lockPosition = lockPosition
        self.edgeSnap = edgeSnap
        self.warnAt = warnAt
        self.critAt = critAt
        self.language = language
        self.topOffset = topOffset
        self.cliPaths = cliPaths
        self.pinned = pinned
        self.pill = pill
        self.shortcut = shortcut
        self.positions = positions
        self.lastMonitor = lastMonitor
        self.claudeStatusLine = claudeStatusLine
        self.antigravityGroup = antigravityGroup
        self.notifications = notifications
        self.quietHours = quietHours
        self.resetPing = resetPing
        self.backgroundOpacity = backgroundOpacity
        self.hideInFullscreen = hideInFullscreen
        self.sharedUsageCache = sharedUsageCache
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        providers = try c.decode([ProviderEntry].self, forKey: .providers)
        layout = try c.decode(Layout.self, forKey: .layout)
        compactWindows = try c.decode([String: CompactWindow].self, forKey: .compactWindows)
        display = try c.decode(DisplayMode.self, forKey: .display)
        resetFormat = try c.decode(ResetFormat.self, forKey: .resetFormat)
        appearance = try c.decode(Appearance.self, forKey: .appearance)
        highContrast = try c.decode(Bool.self, forKey: .highContrast)
        contentProtection = try c.decode(Bool.self, forKey: .contentProtection)
        clickThrough = try c.decodeIfPresent(Bool.self, forKey: .clickThrough) ?? false
        lockPosition = try c.decodeIfPresent(Bool.self, forKey: .lockPosition) ?? false
        edgeSnap = try c.decodeIfPresent(Bool.self, forKey: .edgeSnap) ?? false
        hideInFullscreen = try c.decodeIfPresent(Bool.self, forKey: .hideInFullscreen) ?? false
        warnAt = try c.decode(Double.self, forKey: .warnAt)
        critAt = try c.decode(Double.self, forKey: .critAt)
        language = try c.decode(Language.self, forKey: .language)
        topOffset = try c.decode(Double.self, forKey: .topOffset)
        cliPaths = try c.decode([String: String].self, forKey: .cliPaths)
        pinned = try c.decode(Bool.self, forKey: .pinned)
        pill = try c.decode(Bool.self, forKey: .pill)
        shortcut = try c.decodeIfPresent(String.self, forKey: .shortcut)
        positions = try c.decode([String: Offset].self, forKey: .positions)
        lastMonitor = try c.decodeIfPresent(String.self, forKey: .lastMonitor)
        claudeStatusLine = try c.decodeIfPresent(Bool.self, forKey: .claudeStatusLine) ?? false
        sharedUsageCache = try c.decodeIfPresent(Bool.self, forKey: .sharedUsageCache) ?? false
        antigravityGroup = try? c.decodeIfPresent(String.self, forKey: .antigravityGroup)
        notifications = try c.decodeIfPresent(NotifyMode.self, forKey: .notifications) ?? .off
        quietHours = try? c.decodeIfPresent(QuietHours.self, forKey: .quietHours)
        resetPing = try c.decodeIfPresent(Bool.self, forKey: .resetPing) ?? true
        backgroundOpacity = try? c.decodeIfPresent(Double.self, forKey: .backgroundOpacity)
    }
}

public struct ToolInfo: Codable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var snapshot: Snapshot?

    public init(id: String, name: String, snapshot: Snapshot? = nil) {
        self.id = id
        self.name = name
        self.snapshot = snapshot
    }
}

public enum SaveIssue: Codable, Equatable, Sendable {
    case newer(version: UInt64)
    case unreadable
    case session
    case failed(message: String)

    private enum Keys: String, CodingKey {
        case kind, version, message
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "newer": self = .newer(version: try c.decodeIfPresent(UInt64.self, forKey: .version) ?? 0)
        case "unreadable": self = .unreadable
        case "session": self = .session
        default: self = .failed(message: try c.decodeIfPresent(String.self, forKey: .message) ?? "")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        switch self {
        case .newer(let version):
            try c.encode("newer", forKey: .kind)
            try c.encode(version, forKey: .version)
        case .unreadable: try c.encode("unreadable", forKey: .kind)
        case .session: try c.encode("session", forKey: .kind)
        case .failed(let message):
            try c.encode("failed", forKey: .kind)
            try c.encode(message, forKey: .message)
        }
    }
}

public struct StringsTable: Codable, Equatable, Sendable {
    public var table: [String: [String: String]]

    public init(_ table: [String: [String: String]] = [:]) {
        self.table = table
    }

    public init(from decoder: Decoder) throws {
        table = (try? decoder.singleValueContainer().decode([String: [String: String]].self)) ?? [:]
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(table)
    }

    public func lookup(_ lang: Lang, _ key: String) -> String? {
        table[lang.rawValue]?[key] ?? table[Lang.en.rawValue]?[key]
    }

    public func has(_ key: String) -> Bool {
        table[Lang.en.rawValue]?[key] != nil
    }
}

public enum Strings {
    public static var table = StringsTable()
}

public struct HubStatePayload: Decodable, Equatable, Sendable {
    public var version: String
    public var providers: [String]
    public var snapshots: [Snapshot]
    public var config: Config
    public var issue: SaveIssue?
    public var dataDir: String?
    public var tools: [ToolInfo]
    public var strings: StringsTable
}

public struct HubEventPayload: Decodable, Equatable, Sendable {
    public var kind: String
    public var snapshot: Snapshot?
    public var providers: [String]
    public var snapshots: [Snapshot]
    public var onlyHidden: Bool?
    public var notice: [String: NoticeText]?

    public var refreshBusy: Bool? {
        kind == "refresh" ? !providers.isEmpty : nil
    }
}

public struct PatchResult: Decodable, Equatable, Sendable {
    public var ok: Bool
    public var config: Config?
    public var providers: [String]?
    public var snapshots: [Snapshot]?
    public var rejected: [String: String]?
    public var error: String?

    public init(ok: Bool, config: Config? = nil, rejected: [String: String]? = nil, error: String? = nil) {
        self.ok = ok
        self.config = config
        self.rejected = rejected
        self.error = error
    }
}

public struct AccessibilityState: Equatable, Sendable {
    public var reduceTransparency: Bool
    public var increaseContrast: Bool
    public var reduceMotion: Bool

    public init(reduceTransparency: Bool = false, increaseContrast: Bool = false, reduceMotion: Bool = false) {
        self.reduceTransparency = reduceTransparency
        self.increaseContrast = increaseContrast
        self.reduceMotion = reduceMotion
    }
}

public func langFor(os: Lang, chosen: Language) -> Lang {
    switch chosen {
    case .ko: return .ko
    case .en: return .en
    case .auto: return os
    }
}

public let toolNames: [String: String] = [
    "claude": "Claude",
    "codex": "Codex",
    "antigravity": "Antigravity",
    "kiro": "Kiro",
    "opencode": "OpenCode",
]
