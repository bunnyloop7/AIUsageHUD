import AIUsageHUDCore
import AppKit
import Combine

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private let instance = SingleInstance()
    private let store = AppStore()
    private let hotKey = GlobalHotKey()
    private var hud: HudPanelController?
    private var menu: MenuBarController?
    private var settings: SettingsWindowController?
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    private var appearance: NSKeyValueObservation?
    private var bag = Set<AnyCancellable>()

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard instance.acquire() else {
            instance.announce()
            exit(0)
        }
        NSApp.setActivationPolicy(.accessory)
        NSApp.mainMenu = Self.makeMainMenu()
        guard let bridge = FFIBridge(onEvent: { [weak store] json in
            MainActor.assumeIsolated { store?.handle(json) }
        }) else {
            let alert = NSAlert()
            alert.messageText = "AIUsageHUD"
            alert.informativeText = FFIBridge.compatible
                ? "The usage hub could not start."
                : "The usage hub library does not match this app version."
            alert.runModal()
            NSApp.terminate(nil)
            return
        }
        store.bridge = bridge
        let notifier = SystemNotifier.available()
        store.notices = Notices(sink: notifier)
        store.systemDark = Self.isDark()
        store.accessibility = Self.readAccessibility()
        store.reload()
        store.startClock()

        let hud = HudPanelController(store: store)
        let settings = SettingsWindowController(store: store)
        let menu = MenuBarController(store: store, hud: hud)
        hud.openSettings = { [weak settings] in settings?.open() }
        menu.openSettings = { [weak settings] in settings?.open() }
        hud.onVisibilityChange = { [weak menu] in menu?.update() }
        store.hudVisible = { [weak hud] in hud?.isVisible ?? true }
        self.hud = hud
        self.settings = settings
        self.menu = menu

        notifier?.onOpen = { [weak hud] in hud?.show() }
        hotKey.onPress = { [weak hud] in hud?.toggle() }
        registerShortcut(store.config.shortcut)
        store.$config
            .map(\.shortcut)
            .removeDuplicates()
            .dropFirst()
            .receive(on: DispatchQueue.main)
            .sink { [weak self] shortcut in self?.registerShortcut(shortcut) }
            .store(in: &bag)

        observe()
        hud.show(reveal: false)
    }

    private static func makeMainMenu() -> NSMenu {
        let main = NSMenu()
        func submenu(_ title: String, _ items: [NSMenuItem]) {
            let menu = NSMenu(title: title)
            items.forEach(menu.addItem)
            let holder = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            holder.submenu = menu
            main.addItem(holder)
        }
        func item(_ title: String, _ action: Selector, _ key: String, _ mask: NSEvent.ModifierFlags = .command) -> NSMenuItem {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
            item.keyEquivalentModifierMask = mask
            return item
        }
        submenu("AIUsageHUD", [item("Quit AIUsageHUD", #selector(NSApplication.terminate(_:)), "q")])
        submenu("File", [item("Close", #selector(NSWindow.performClose(_:)), "w")])
        submenu("Edit", [
            item("Undo", Selector(("undo:")), "z"),
            item("Redo", Selector(("redo:")), "z", [.command, .shift]),
            .separator(),
            item("Cut", #selector(NSText.cut(_:)), "x"),
            item("Copy", #selector(NSText.copy(_:)), "c"),
            item("Paste", #selector(NSText.paste(_:)), "v"),
            item("Select All", #selector(NSText.selectAll(_:)), "a"),
        ])
        return main
    }

    private func registerShortcut(_ shortcut: String?) {
        let error = hotKey.register(shortcut)
        if let error { NSLog("the global shortcut could not be registered: %@", error) }
        if store.shortcutError != error { store.shortcutError = error }
    }

    private static func isDark() -> Bool {
        NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    private static func readAccessibility() -> AccessibilityState {
        let workspace = NSWorkspace.shared
        return AccessibilityState(
            reduceTransparency: workspace.accessibilityDisplayShouldReduceTransparency,
            increaseContrast: workspace.accessibilityDisplayShouldIncreaseContrast,
            reduceMotion: workspace.accessibilityDisplayShouldReduceMotion
        )
    }

    private func listen(_ center: NotificationCenter, _ name: Notification.Name, _ body: @escaping @MainActor (AppDelegate) -> Void) {
        let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                body(self)
            }
        }
        observers.append((center, token))
    }

    private func power(_ cause: PowerCause, _ on: Bool) {
        store.bridge?.setPower(cause, on)
    }

    private func observe() {
        let workspace = NSWorkspace.shared.notificationCenter
        listen(workspace, NSWorkspace.activeSpaceDidChangeNotification) { $0.hud?.spaceChanged() }
        listen(workspace, NSWorkspace.willSleepNotification) { $0.power(.sleep, true) }
        listen(workspace, NSWorkspace.didWakeNotification) { $0.power(.sleep, false) }
        listen(workspace, NSWorkspace.screensDidSleepNotification) { $0.power(.display, true) }
        listen(workspace, NSWorkspace.screensDidWakeNotification) { $0.power(.display, false) }
        listen(workspace, NSWorkspace.accessibilityDisplayOptionsDidChangeNotification) {
            $0.store.accessibility = Self.readAccessibility()
        }
        let distributed = DistributedNotificationCenter.default()
        listen(distributed, Notification.Name("com.apple.screenIsLocked")) { $0.power(.lock, true) }
        listen(distributed, Notification.Name("com.apple.screenIsUnlocked")) { $0.power(.lock, false) }
        listen(distributed, SingleInstance.showNotification) { $0.hud?.show() }
        listen(NotificationCenter.default, NSApplication.didChangeScreenParametersNotification) { $0.hud?.place() }
        appearance = NSApp.observe(\.effectiveAppearance, options: [.new]) { [weak self] _, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self else { return }
                    let dark = Self.isDark()
                    if self.store.systemDark != dark { self.store.systemDark = dark }
                }
            }
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        hud?.show()
        return false
    }

    func applicationWillTerminate(_ notification: Notification) {
        for (center, token) in observers { center.removeObserver(token) }
        observers.removeAll()
        appearance?.invalidate()
        appearance = nil
        bag.removeAll()
        hotKey.shutdown()
        settings?.close()
        menu?.shutdown()
        hud?.shutdown()
        store.stopClock()
        store.bridge?.shutdown()
        store.bridge = nil
        instance.release()
    }
}
