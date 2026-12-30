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

struct DetailFeedback: Equatable {
    var provider: String
    var text: String
    var error: Bool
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
    @Published var hovering = false
    @Published var shortcutError: String?
    @Published var autostart: Bool?
    @Published var nowMs: Int64 = AppStore.clock()
    @Published var expandedProvider: String?
    @Published var detailFeedback: DetailFeedback?
    @Published var refreshing = false

    let material = Material.requested()
    let osLang = Lang.fromLocale(Locale.preferredLanguages.first ?? "")
    var bridge: FFIBridge?
    var notices = Notices()
    var hudVisible: () -> Bool = { true }
    private var minuteTimer: Timer?
    private var feedbackTimer: Timer?
    static let feedbackOk: TimeInterval = 1.5
    static let feedbackError: TimeInterval = 4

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

    var solidBackground: Bool {
        theme.contrast || accessibility.reduceTransparency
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
        nowMs = AppStore.clock()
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
        settleDetail()
    }

    func handle(_ json: String) {
        guard let event = try? JSONDecoder().decode(HubEventPayload.self, from: Data(json.utf8)) else { return }
        if let busy = event.refreshBusy {
            refreshing = busy
        } else if event.kind == "notify" {
            notices.deliver(event, lang, hudVisible: hudVisible())
        } else if event.kind == "snapshot", let snap = event.snapshot {
            nowMs = AppStore.clock()
            var next = snapshots
            next[snap.provider] = snap
            snapshots = syncRecommended(next, event.snapshots)
            if let i = tools.firstIndex(where: { $0.id == snap.provider }) {
                tools[i].snapshot = snap
            }
            settleDetail()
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
        let before = config.notifications
        let result = bridge.patch(fields)
        reload()
        if result.ok { notices.chose(fields, before: before, after: config.notifications) }
        return result
    }

    func setPill(_ pill: Bool) {
        if pill {
            hoverSide = nil
            hovering = false
            collapseDetail()
        }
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

    func toggleExpanded(_ provider: String) {
        let next = expandedProvider == provider ? nil : provider
        collapseDetail()
        expandedProvider = next
        if snapshots[provider]?.alert != nil { acknowledge(provider) }
    }

    func acknowledge(_ provider: String?) {
        _ = patch(["acknowledge": provider.map { $0 as Any } ?? NSNull()])
    }

    func collapseDetail() {
        feedbackTimer?.invalidate()
        feedbackTimer = nil
        if detailFeedback != nil { detailFeedback = nil }
        if expandedProvider != nil { expandedProvider = nil }
    }

    private func settleDetail() {
        guard let provider = expandedProvider else { return }
        if config.pill || !providers.contains(provider) || snapshots[provider] == nil { collapseDetail() }
    }

    private func showFeedback(_ provider: String, _ message: String, error: Bool) {
        feedbackTimer?.invalidate()
        detailFeedback = DetailFeedback(provider: provider, text: message, error: error)
        let timer = Timer(timeInterval: error ? Self.feedbackError : Self.feedbackOk, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.feedbackTimer = nil
                self?.detailFeedback = nil
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        feedbackTimer = timer
    }

    private func failed(_ provider: String, _ reason: String) {
        showFeedback(provider, t("ui.detail.failed", reason), error: true)
    }

    private func copy(_ text: String) -> Bool {
        let board = NSPasteboard.general
        board.clearContents()
        return board.setString(text, forType: .string)
    }

    func setAntigravityGroup(_ group: String?) {
        let result = patch(["antigravityGroup": group.map { $0 as Any } ?? NSNull()])
        guard !result.ok else { return }
        let reason = result.error ?? result.rejected?.values.first.map { invalidText(lang, $0) } ?? ""
        failed("antigravity", reason)
    }

    func copySummary(_ provider: String) {
        guard let summary = bridge?.summary(provider: provider, lang: lang), !summary.isEmpty else {
            failed(provider, "there is nothing to copy for this tool yet")
            return
        }
        if copy(summary) {
            showFeedback(provider, t("ui.detail.copied"), error: false)
        } else {
            failed(provider, "the text could not be placed on the clipboard")
        }
    }

    func copyLoginCommand(_ provider: String) {
        let command = loginCommand(provider)
        guard !command.isEmpty, copy(command) else {
            failed(provider, "the text could not be placed on the clipboard")
            return
        }
        showFeedback(provider, t("ui.detail.copied"), error: false)
    }

    func triggerLogin(_ provider: String) {
        guard let bridge else {
            failed(provider, "the usage hub is not running")
            return
        }
        let result = bridge.login(provider: provider)
        if result.ok {
            showFeedback(provider, t("ui.detail.signIn.started"), error: false)
        } else {
            failed(provider, result.error ?? "")
        }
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
