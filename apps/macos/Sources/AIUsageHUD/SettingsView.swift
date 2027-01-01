import AIUsageHUDCore
import AppKit
import Combine
import SwiftUI

@MainActor
final class SettingsModel: ObservableObject {
    @Published var errors: [String: String] = [:]
    @Published var capturing = false

    let store: AppStore
    private var monitor: Any?

    init(store: AppStore) {
        self.store = store
    }

    var lang: Lang { store.lang }

    func message(_ key: String) -> String? {
        if let error = errors[key] { return error }
        switch key {
        case "autostart" where store.autostart == nil:
            return store.t("settings.autostart.unknown")
        case "shortcut":
            return store.shortcutError.map { store.t("settings.shortcut.failed", $0) }
        default:
            return nil
        }
    }

    func patch(_ fields: [String: Any]) {
        for key in fields.keys {
            errors = errors.filter { $0.key != key && !$0.key.hasPrefix("\(key).") }
        }
        let result = store.patch(fields)
        guard !result.ok else { return }
        if let rejected = result.rejected, !rejected.isEmpty {
            for (key, code) in rejected { errors[key] = invalidText(lang, code) }
            return
        }
        let first = fields.first
        let key = first?.key ?? "providers"
        let sub = (first?.value as? [String: Any])?.keys.first
        errors[sub.map { "\(key).\($0)" } ?? key] = result.error ?? ""
    }

    func commitNumber(_ key: String, _ text: String) {
        guard let value = Double(text.trimmingCharacters(in: .whitespaces)), value.isFinite else {
            errors[key] = invalidText(lang, "type")
            return
        }
        patch([key: value])
    }

    func setOpacity(_ value: Double) {
        let next = value.rounded()
        guard next != opacityControl(store.config.backgroundOpacity, solid: store.solidBackground).value else { return }
        patch(["backgroundOpacity": next])
    }

    func commitQuiet(_ edge: QuietEdge, _ value: String) {
        switch quietEdit(store.config.quietHours ?? .standard, edge, value) {
        case .next(let hours): patch(["quietHours": hours.patch])
        case .same: errors["quietHours"] = store.t("settings.quiet.same")
        case .invalid: errors["quietHours"] = invalidText(lang, "range")
        }
    }

    func setAutostart(_ on: Bool) {
        errors["autostart"] = nil
        do {
            try Autostart.set(on)
        } catch {
            errors["autostart"] = store.t("settings.autostart.failed", error.localizedDescription)
        }
        store.autostart = Autostart.isEnabled()
    }

    func openDataDir() {
        errors["dataDir"] = nil
        guard let path = store.dataDir else {
            errors["dataDir"] = store.t("settings.dataDir.failed", "no data folder in this session")
            return
        }
        let url = URL(fileURLWithPath: path, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        } catch {
            errors["dataDir"] = store.t("settings.dataDir.failed", error.localizedDescription)
            return
        }
        if !NSWorkspace.shared.open(url) {
            errors["dataDir"] = store.t("settings.dataDir.failed", path)
        }
    }

    func startCapture() {
        stopCapture()
        capturing = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            let keyCode = event.keyCode
            let flags = event.modifierFlags
            let consumed = MainActor.assumeIsolated { self.captured(keyCode, flags) }
            return consumed ? nil : event
        }
    }

    func stopCapture() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        capturing = false
    }

    private func captured(_ keyCode: UInt16, _ flags: NSEvent.ModifierFlags) -> Bool {
        guard capturing else { return false }
        if keyCode == ShortcutParser.escapeKeyCode {
            stopCapture()
            return true
        }
        guard let combo = ShortcutParser.format(
            keyCode: keyCode,
            control: flags.contains(.control),
            option: flags.contains(.option),
            shift: flags.contains(.shift),
            command: flags.contains(.command)
        ) else { return true }
        stopCapture()
        patch(["shortcut": combo])
        return true
    }
}

struct CommitField: NSViewRepresentable {
    let value: String
    let hold: Bool
    var placeholder = ""
    var label = ""
    let onCommit: (String) -> Void

    final class Coordinator: NSObject, NSTextFieldDelegate {
        var onCommit: (String) -> Void
        var last = ""

        init(onCommit: @escaping (String) -> Void) {
            self.onCommit = onCommit
        }

        func controlTextDidEndEditing(_ note: Notification) {
            guard let field = note.object as? NSTextField else { return }
            let text = field.stringValue
            if text != last {
                last = text
                onCommit(text)
            }
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(onCommit: onCommit)
    }

    func makeNSView(context: Context) -> NSTextField {
        let field = NSTextField(string: value)
        field.delegate = context.coordinator
        field.placeholderString = placeholder
        field.lineBreakMode = .byTruncatingTail
        field.usesSingleLineMode = true
        field.isAutomaticTextCompletionEnabled = false
        field.setAccessibilityLabel(label)
        context.coordinator.last = value
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.onCommit = onCommit
        field.placeholderString = placeholder
        field.setAccessibilityLabel(label)
        guard field.currentEditor() == nil, !hold, field.stringValue != value else { return }
        field.stringValue = value
        context.coordinator.last = value
    }
}

struct SettingsView: View {
    @ObservedObject var store: AppStore
    @ObservedObject var model: SettingsModel

    static let choices: [String: [(String, String)]] = [
        "layout": [("compact1Line", "settings.layout.compact1Line"), ("dual2Line", "settings.layout.dual2Line")],
        "display": [("used", "settings.display.used"), ("remaining", "settings.display.remaining")],
        "resetFormat": [("countdown", "settings.resetFormat.countdown"), ("datetime", "settings.resetFormat.datetime")],
        "appearance": [("auto", "settings.appearance.auto"), ("light", "settings.appearance.light"), ("dark", "settings.appearance.dark")],
        "language": [("auto", "settings.language.auto"), ("ko", "settings.language.ko"), ("en", "settings.language.en")],
        "notifications": [
            ("off", "settings.notifications.off"),
            ("whenHidden", "settings.notifications.whenHidden"),
            ("always", "settings.notifications.always"),
        ],
    ]

    static let windows: [(CompactWindow, String)] = [
        (.fiveHour, "settings.tool.window.fiveHour"),
        (.sevenDay, "settings.tool.window.sevenDay"),
        (.monthly, "settings.tool.window.monthly"),
        (.auto, "settings.tool.window.auto"),
    ]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                let banner = issueText(store.lang, store.issue)
                if !banner.isEmpty {
                    Text(banner)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(10)
                        .background(RoundedRectangle(cornerRadius: 6).fill(Color.orange.opacity(0.18)))
                        .accessibilityAddTraits(.updatesFrequently)
                }
                Text(store.t("settings.title")).font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
                section("settings.tools") {
                    note(store.t("settings.tools.note"))
                    ForEach(Array(store.config.providers.enumerated()), id: \.element.id) { index, entry in
                        if let tool = store.tools.first(where: { $0.id == entry.id }) {
                            toolItem(tool, entry, index)
                        }
                    }
                    errorSlot("providers")
                    check("sharedUsageCache", "settings.sharedCache", store.config.sharedUsageCache, note: store.t("settings.sharedCache.note"))
                }
                section("settings.display") {
                    select("layout", "settings.layout")
                    select("display", "settings.displayMode")
                    select("resetFormat", "settings.resetFormat")
                    select("appearance", "settings.appearance")
                    check("highContrast", "settings.highContrast", store.config.highContrast)
                    opacityField
                    number("warnAt", "settings.warnAt", store.config.warnAt)
                    number("critAt", "settings.critAt", store.config.critAt)
                    select("language", "settings.language")
                    number("topOffset", "settings.topOffset", store.config.topOffset)
                }
                section("settings.notifications") {
                    note(store.t("settings.notifications.note"))
                    select("notifications", "settings.notifications.mode")
                    note(store.t("settings.notifications.macos"))
                    quietHours
                    check("resetPing", "settings.resetPing", store.config.resetPing, note: store.t("settings.resetPing.note"))
                }
                section("settings.window") {
                    check("pinned", "settings.pinned", store.config.pinned)
                    check("contentProtection", "settings.protect", store.config.contentProtection, note: store.t("settings.protect.note.macos"))
                    check("clickThrough", "settings.clickThrough", store.config.clickThrough, note: store.t("settings.clickThrough.note.macos"))
                    check("lockPosition", "settings.lockPosition", store.config.lockPosition, note: store.t("settings.lockPosition.note"))
                    check("edgeSnap", "settings.edgeSnap", store.config.edgeSnap, note: store.t("settings.edgeSnap.note"))
                    check("hideInFullscreen", "settings.hideInFullscreen", store.config.hideInFullscreen, note: store.t("settings.hideInFullscreen.note.macos"))
                    shortcutField
                    VStack(alignment: .leading, spacing: 4) {
                        Toggle(store.t("settings.autostart"), isOn: Binding(
                            get: { store.autostart == true },
                            set: { model.setAutostart($0) }
                        ))
                        .toggleStyle(.checkbox)
                        errorSlot("autostart")
                    }
                }
                section("settings.about") {
                    Text(store.t("settings.version", store.version))
                    VStack(alignment: .leading, spacing: 4) {
                        Button(store.t("settings.dataDir")) { model.openDataDir() }
                        if let dir = store.dataDir {
                            Text(dir).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                        }
                        errorSlot("dataDir")
                    }
                }
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func section<C: View>(_ title: String, @ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(store.t(title)).font(.headline).accessibilityAddTraits(.isHeader)
            content()
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(store.t(title))
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder
    private func errorSlot(_ key: String) -> some View {
        if let message = model.message(key), !message.isEmpty {
            Text(message)
                .font(.caption)
                .foregroundStyle(Color.red)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.updatesFrequently)
        }
    }

    private func current(_ key: String) -> String {
        let c = store.config
        switch key {
        case "layout": return c.layout.rawValue
        case "display": return c.display.rawValue
        case "resetFormat": return c.resetFormat.rawValue
        case "appearance": return c.appearance.rawValue
        case "notifications": return c.notifications.rawValue
        default: return c.language.rawValue
        }
    }

    private func select(_ key: String, _ label: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Picker(store.t(label), selection: Binding(get: { current(key) }, set: { model.patch([key: $0]) })) {
                ForEach(Self.choices[key] ?? [], id: \.0) { value, name in
                    Text(store.t(name)).tag(value)
                }
            }
            .fixedSize()
            errorSlot(key)
        }
    }

    private func check(_ key: String, _ label: String, _ on: Bool, note text: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Toggle(store.t(label), isOn: Binding(get: { on }, set: { model.patch([key: $0]) }))
                .toggleStyle(.checkbox)
                .accessibilityHint(text ?? "")
            if let text { note(text) }
            errorSlot(key)
        }
    }

    private static func numberText(_ v: Double) -> String {
        v == v.rounded() && abs(v) < 1e15 ? String(Int64(v)) : String(v)
    }

    private func number(_ key: String, _ label: String, _ value: Double) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(store.t(label))
                CommitField(
                    value: Self.numberText(value),
                    hold: model.errors[key] != nil,
                    label: store.t(label),
                    onCommit: { model.commitNumber(key, $0) }
                )
                .frame(width: 80)
            }
            errorSlot(key)
        }
    }

    private var opacityField: some View {
        let control = opacityControl(store.config.backgroundOpacity, solid: store.solidBackground)
        let shown = "\(Int(control.value.rounded()))%"
        let text = store.t(control.disabled ? "settings.backgroundOpacity.solid" : "settings.backgroundOpacity.note")
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(store.t("settings.backgroundOpacity"))
                Slider(value: Binding(get: { control.value }, set: { model.setOpacity($0) }), in: opacityRange)
                    .frame(width: 130)
                    .disabled(control.disabled)
                    .accessibilityLabel(store.t("settings.backgroundOpacity"))
                    .accessibilityValue(shown)
                    .accessibilityHint(text)
                Text(shown)
                    .monospacedDigit()
                    .frame(width: 40, alignment: .trailing)
                Button(store.t("settings.backgroundOpacity.reset")) { model.patch(["backgroundOpacity": NSNull()]) }
                    .disabled(!control.resettable)
            }
            note(text)
            errorSlot("backgroundOpacity")
        }
    }

    private var quietHours: some View {
        VStack(alignment: .leading, spacing: 4) {
            Toggle(store.t("settings.quiet"), isOn: Binding(
                get: { store.config.quietHours != nil },
                set: { model.patch(["quietHours": $0 ? QuietHours.standard.patch : NSNull()]) }
            ))
            .toggleStyle(.checkbox)
            HStack(spacing: 12) {
                quietTime(.start, "settings.quiet.start")
                quietTime(.end, "settings.quiet.end")
            }
            .disabled(store.config.quietHours == nil)
            errorSlot("quietHours")
        }
    }

    private func quietTime(_ edge: QuietEdge, _ label: String) -> some View {
        let hours = store.config.quietHours ?? .standard
        return DatePicker(
            store.t(label),
            selection: Binding(
                get: { clockDate(edge == .start ? hours.start : hours.end) },
                set: { model.commitQuiet(edge, clockText($0)) }
            ),
            displayedComponents: .hourAndMinute
        )
        .environment(\.timeZone, TimeZone(secondsFromGMT: 0)!)
        .fixedSize()
    }

    private var shortcutField: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(store.t("settings.shortcut"))
            HStack {
                Text(model.capturing ? store.t("settings.shortcut.capture") : (store.config.shortcut ?? store.t("settings.shortcut.none")))
                    .monospaced()
                    .accessibilityLabel(store.t("settings.shortcut"))
                Button(store.t("settings.shortcut.change")) { model.startCapture() }
                    .accessibilityHint(store.t("settings.shortcut.note"))
                Button(store.t("settings.shortcut.off")) { model.patch(["shortcut": NSNull()]) }
                    .disabled(store.config.shortcut == nil)
            }
            .accessibilityElement(children: .contain)
            note(store.t("settings.shortcut.note"))
            errorSlot("shortcut")
        }
    }

    private func toolItem(_ tool: ToolInfo, _ entry: ProviderEntry, _ index: Int) -> some View {
        let id = tool.id
        let list = store.config.providers
        let status = statusOf(store.lang, entry.enabled, tool.snapshot, store.nowMs)
        let missing = missingWindows(tool.snapshot)
        let move = { (by: Int) in
            let list = store.config.providers
            if let i = list.firstIndex(where: { $0.id == id }), let next = moved(list, i, by) {
                model.patch(["providers": next.map(\.patch)])
            }
        }
        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Toggle(tool.name, isOn: Binding(
                    get: { entry.enabled },
                    set: { model.patch(["providers": toggled(store.config.providers, id, $0).map(\.patch)]) }
                ))
                .toggleStyle(.checkbox)
                .font(.body.weight(.medium))
                Spacer()
                Button("↑") { move(-1) }
                    .disabled(index == 0)
                    .accessibilityLabel(store.t("settings.tool.up", tool.name))
                Button("↓") { move(1) }
                    .disabled(index == list.count - 1)
                    .accessibilityLabel(store.t("settings.tool.down", tool.name))
            }
            HStack(alignment: .firstTextBaseline) {
                Text(status.line)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.updatesFrequently)
                Spacer()
                Button(store.t("settings.tool.retry")) { store.retry(id) }
                    .disabled(!status.retry)
            }
            if !status.hint.isEmpty {
                Text(status.hint).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            }
            Picker(store.t("settings.tool.window"), selection: Binding(
                get: { store.config.compactWindows[id]?.rawValue ?? CompactWindow.fiveHour.rawValue },
                set: { model.patch(["compactWindows": [id: $0]]) }
            )) {
                ForEach(Self.windows, id: \.0) { value, name in
                    Text(missing.contains(value) ? "\(store.t(name)) \(store.t("settings.tool.window.missing"))" : store.t(name))
                        .tag(value.rawValue)
                }
            }
            .fixedSize()
            .accessibilityLabel(store.t("settings.tool.window.label", tool.name))
            .accessibilityHint(store.t("settings.tools.note"))
            errorSlot("compactWindows.\(id)")
            Text(store.t("settings.tool.path")).font(.caption)
            CommitField(
                value: store.config.cliPaths[id] ?? "",
                hold: model.errors["cliPaths.\(id)"] != nil,
                placeholder: store.t("settings.tool.path.placeholder"),
                label: store.t("settings.tool.path"),
                onCommit: { model.patch(["cliPaths": [id: $0.trimmingCharacters(in: .whitespaces)]]) }
            )
            errorSlot("cliPaths.\(id)")
            if id == "claude" {
                check(
                    "claudeStatusLine",
                    "settings.claude.statusLine",
                    store.config.claudeStatusLine,
                    note: store.t("settings.claude.statusLine.note", statusLinePath(store.dataDir))
                )
            }
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.04)))
    }
}
