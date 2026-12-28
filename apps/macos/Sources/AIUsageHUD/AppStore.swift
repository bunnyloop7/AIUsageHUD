import AIUsageHUDCore
import AppKit
import Combine

enum Material: String {
    case frosted, native

    static func requested() -> Material {
        let value = ProcessInfo.processInfo.environment["AIUSAGEHUD_MATERIAL"] ?? ""
        return value.trimmingCharacters(in: .whitespaces).lowercased() == "native" ? .native : .frosted
    }
}

enum HoverTarget: Equatable {
    case row(Int)
    case tool(Int)
    case pill
}

@MainActor
final class AppStore: ObservableObject {
    @Published var config = Config()
    @Published var providers: [String] = []
    @Published var snapshots: [String: Snapshot] = [:]
    @Published var tools: [ToolInfo] = []
    @Published var issue: SaveIssue?
    @Published var dataDir: String?
    @Published var version = ""
    @Published var lang: Lang = .en
    @Published var strings = StringsTable()
    @Published var accessibility = AccessibilityState()
    @Published var systemDark = false
    @Published var hoverSide: Side?
    @Published var bandSide: Side = .below
    @Published var isDragging = false
    @Published var pressed = false
    @Published var hover: HoverTarget?
    @Published var shortcutError: String?
    @Published var autostart: Bool?
    @Published var nowMs: Int64 = AppStore.clock()

    let material = Material.requested()
    let osLang = Lang.fromLocale(Locale.preferredLanguages.first ?? "")
    var bridge: FFIBridge?
    private var minuteTimer: Timer?

    static func clock() -> Int64 {
        Int64((Date().timeIntervalSince1970 * 1000).rounded(.down))
    }

    var native: Bool { material == .native }

    var orderedSnapshots: [Snapshot] {
        providers.compactMap { snapshots[$0] }
    }

    var theme: Theme {
        themeOf(config.appearance, config.highContrast, systemDark, accessibility.increaseContrast)
    }

    func t(_ key: String, _ values: String...) -> String {
        switch values.count {
        case 0: return text(lang, key)
        case 1: return text(lang, key, values[0])
        case 2: return text(lang, key, values[0], values[1])
        default: return text(lang, key, values[0], values[1], values[2])
        }
    }

    func reload() {
        guard let state = bridge?.state() else { return }
        Strings.table = state.strings
        strings = state.strings
        version = state.version
        providers = state.providers
        snapshots = Dictionary(state.snapshots.map { ($0.provider, $0) }, uniquingKeysWith: { _, last in last })
        tools = state.tools
        issue = state.issue
        dataDir = state.dataDir
        lang = langFor(os: osLang, chosen: state.config.language)
        if config != state.config { config = state.config }
        autostart = Autostart.isEnabled()
    }

    func handle(_ json: String) {
        guard let event = try? JSONDecoder().decode(HubEventPayload.self, from: Data(json.utf8)) else { return }
        if event.kind == "snapshot", let snap = event.snapshot {
            var next = snapshots
            next[snap.provider] = snap
            snapshots = syncRecommended(next, event.snapshots)
            if let i = tools.firstIndex(where: { $0.id == snap.provider }) {
                tools[i].snapshot = snap
            }
        } else {
            providers = event.providers
            snapshots = Dictionary(event.snapshots.map { ($0.provider, $0) }, uniquingKeysWith: { _, last in last })
            reload()
        }
    }

    func patch(_ fields: [String: Any]) -> PatchResult {
        if let shortcut = fields["shortcut"] as? String, !ShortcutParser.isValid(shortcut.trimmingCharacters(in: .whitespaces)) {
            return PatchResult(ok: false, rejected: ["shortcut": "shortcut"])
        }
        guard let bridge else { return PatchResult(ok: false, error: "the usage hub is not running") }
        let result = bridge.patch(fields)
        reload()
        return result
    }

    func setPill(_ pill: Bool) {
        if pill { hoverSide = nil }
        hover = nil
        config.pill = pill
        bridge?.setPill(pill)
    }

    func refresh() {
        bridge?.refresh()
    }

    func retry(_ provider: String) {
        bridge?.retry(provider)
    }

    func startClock() {
        minuteTimer?.invalidate()
        let wait = Double(untilNextMinute(AppStore.clock()) + 25) / 1000
        let timer = Timer(timeInterval: wait, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.nowMs = AppStore.clock()
                self?.startClock()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        minuteTimer = timer
    }

    func tick() {
        nowMs = AppStore.clock()
        startClock()
    }

    func stopClock() {
        minuteTimer?.invalidate()
        minuteTimer = nil
    }
}
