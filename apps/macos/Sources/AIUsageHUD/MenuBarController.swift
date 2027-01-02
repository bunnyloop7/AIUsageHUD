import AIUsageHUDCore
import AppKit
import Combine

@MainActor
final class MenuBarController: NSObject {
    let store: AppStore
    let hud: HudPanelController
    var openSettings: () -> Void = {}
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private var shownPercent: Double??
    private var shownAlert: AlertKind?
    private var queued = false
    private var bag = Set<AnyCancellable>()

    init(store: AppStore, hud: HudPanelController) {
        self.store = store
        self.hud = hud
        super.init()
        if let button = item.button {
            button.imagePosition = .imageOnly
            button.target = self
            button.action = #selector(clicked(_:))
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        }
        store.objectWillChange
            .sink { [weak self] _ in self?.schedule() }
            .store(in: &bag)
        update()
    }

    private func schedule() {
        guard !queued else { return }
        queued = true
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                self?.queued = false
                self?.update()
            }
        }
    }

    func update() {
        let summary = traySummary(store.lang, store.orderedSnapshots)
        guard let button = item.button else { return }
        let alert = badgeOf(store.orderedSnapshots)
        if shownPercent != .some(summary.top) || shownAlert != alert {
            shownPercent = .some(summary.top)
            shownAlert = alert
            button.image = FFIBridge.renderDonutImage(percent: summary.top, badge: alert != nil)
        }
        if button.toolTip != summary.tip { button.toolTip = summary.tip }
        button.setAccessibilityLabel(summary.tip)
    }

    @objc private func clicked(_ sender: Any?) {
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true {
            showMenu()
        } else {
            hud.toggle()
        }
    }

    private func entry(_ key: String, _ action: Selector, checked: Bool? = nil) -> NSMenuItem {
        let menuItem = NSMenuItem(title: store.t(key), action: action, keyEquivalent: "")
        menuItem.target = self
        if let checked { menuItem.state = checked ? .on : .off }
        return menuItem
    }

    func makeMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.addItem(entry("tray.toggle", #selector(toggleHud)))
        menu.addItem(entry("tray.settings", #selector(settings)))
        menu.addItem(entry("tray.pin", #selector(pin), checked: store.config.pinned))
        menu.addItem(entry("tray.protect", #selector(protect), checked: store.config.contentProtection))
        menu.addItem(entry("tray.clickThrough", #selector(toggleClickThrough), checked: store.config.clickThrough))
        menu.addItem(entry("tray.lockPosition", #selector(toggleLockPosition), checked: store.config.lockPosition))
        menu.addItem(.separator())
        let clear = entry("tray.clearAlerts", #selector(clearAlerts))
        clear.isEnabled = badgeOf(store.orderedSnapshots) != nil
        menu.addItem(clear)
        menu.addItem(entry("tray.refresh", #selector(refresh)))
        menu.addItem(entry("tray.reset", #selector(reset)))
        menu.addItem(.separator())
        menu.addItem(entry("tray.quit", #selector(quit)))
        return menu
    }

    private func showMenu() {
        item.menu = makeMenu()
        item.button?.performClick(nil)
        item.menu = nil
    }

    @objc private func toggleHud() { hud.toggle() }
    @objc private func settings() { openSettings() }
    @objc private func pin() { _ = store.patch(["pinned": !store.config.pinned]) }
    @objc private func protect() { _ = store.patch(["contentProtection": !store.config.contentProtection]) }
    @objc private func toggleClickThrough() { _ = store.patch(["clickThrough": !store.config.clickThrough]) }
    @objc private func toggleLockPosition() { _ = store.patch(["lockPosition": !store.config.lockPosition]) }
    @objc private func refresh() { store.refresh() }
    @objc private func clearAlerts() { store.acknowledge(nil) }
    @objc private func reset() { hud.resetPosition() }
    @objc private func quit() { NSApp.terminate(nil) }

    func shutdown() {
        bag.removeAll()
        NSStatusBar.system.removeStatusItem(item)
    }
}
