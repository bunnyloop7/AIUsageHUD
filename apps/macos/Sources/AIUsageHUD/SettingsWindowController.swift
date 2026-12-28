import AIUsageHUDCore
import AppKit
import Combine
import SwiftUI

@MainActor
final class SettingsWindowController: NSObject, NSWindowDelegate {
    let store: AppStore
    private var window: NSWindow?
    private var model: SettingsModel?
    private var bag = Set<AnyCancellable>()

    init(store: AppStore) {
        self.store = store
    }

    func open() {
        if let window {
            present(window)
            return
        }
        store.reload()
        let model = SettingsModel(store: store)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 620),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentMinSize = NSSize(width: 380, height: 360)
        let host = NSHostingView(rootView: SettingsView(store: store, model: model))
        host.sizingOptions = []
        window.contentView = host
        window.delegate = self
        window.center()
        self.window = window
        self.model = model
        store.$lang
            .combineLatest(store.$config.map(\.appearance).removeDuplicates())
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.restyle() }
            .store(in: &bag)
        restyle()
        present(window)
    }

    private func present(_ window: NSWindow) {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        window.orderFrontRegardless()
    }

    private func restyle() {
        guard let window else { return }
        window.title = store.t("settings.title")
        switch store.config.appearance {
        case .light: window.appearance = NSAppearance(named: .aqua)
        case .dark: window.appearance = NSAppearance(named: .darkAqua)
        case .auto: window.appearance = nil
        }
    }

    func windowDidResignKey(_ notification: Notification) {
        model?.stopCapture()
    }

    func windowWillClose(_ notification: Notification) {
        model?.stopCapture()
        bag.removeAll()
        window?.delegate = nil
        window?.contentView = nil
        window = nil
        model = nil
    }

    func close() {
        window?.close()
    }
}
