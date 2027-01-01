import AIUsageHUDCore
import AppKit
import Combine
import SwiftUI

final class HudPanel: NSPanel {
    let joinsFullScreen: Bool

    init(joinsFullScreen: Bool = true) {
        self.joinsFullScreen = joinsFullScreen
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: HudGeometry.width, height: 40),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        hidesOnDeactivate = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        isMovable = false
        isReleasedWhenClosed = false
        animationBehavior = .none
        collectionBehavior = [.canJoinAllSpaces, .stationary, joinsFullScreen ? .fullScreenAuxiliary : .fullScreenNone]
        title = "AIUsageHUD"
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

final class FirstMouseHostingView<Content: View>: NSHostingView<Content> {
    var onHoverChange: ((Bool) -> Void)?
    var onMouseMove: ((NSPoint) -> Void)?
    private var area: NSTrackingArea?

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area { removeTrackingArea(area) }
        let next = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .mouseMoved, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(next)
        area = next
    }

    override func mouseEntered(with event: NSEvent) {
        super.mouseEntered(with: event)
        onHoverChange?(true)
        onMouseMove?(convert(event.locationInWindow, from: nil))
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        onHoverChange?(false)
    }

    override func mouseMoved(with event: NSEvent) {
        super.mouseMoved(with: event)
        onMouseMove?(convert(event.locationInWindow, from: nil))
    }
}

@MainActor
final class HudPanelController {
    static let minSide: Double = 20
    static let maxSide: Double = 640
    static let leaveDelay: TimeInterval = 0.15
    static let dragThreshold: Double = 4
    static let spaceSettle: TimeInterval = 0.1

    let store: AppStore
    private(set) var panel = HudPanel()
    var openSettings: () -> Void = {}
    var onVisibilityChange: () -> Void = {}

    private var host: FirstMouseHostingView<HudRootView>!
    private let effect = NSVisualEffectView()
    private var size = (w: HudGeometry.width, h: 40.0)
    private var home: (anchor: AIUsageHUDCore.Anchor, work: Rect)?
    private var side: Side?
    private var grab: (x: Double, y: Double)?
    private var pressAt: NSPoint?
    private var dragged = false
    private var leaveTimer: Timer?
    private var queued = false
    private var topOffset: Double?
    private var revealed = false
    private var items: [HudItem] = [.hint]
    private var layout = HudGeometry.panel([.hint], native: false)
    private var bag = Set<AnyCancellable>()

    init(store: AppStore) {
        self.store = store
        let actions = HudActions(
            dragChanged: { [weak self] in self?.dragChanged() },
            dragEnded: { [weak self] in self?.dragEnded() ?? false },
            expand: { [weak self] in self?.store.setPill(false) },
            togglePin: { [weak self] in
                guard let self else { return }
                _ = self.store.patch(["pinned": !self.store.config.pinned])
            },
            collapse: { [weak self] in self?.store.setPill(true) },
            hide: { [weak self] in self?.hide() },
            quit: { NSApp.terminate(nil) },
            refresh: { [weak self] in
                guard let self, !self.store.refreshing else { return }
                self.store.refresh()
            },
            settings: { [weak self] in self?.openSettings() },
            room: { [weak self] in self?.room() ?? HudPanelController.maxSide }
        )
        let host = FirstMouseHostingView(rootView: HudRootView(store: store, actions: actions))
        host.sizingOptions = []
        host.autoresizingMask = [.width, .height]
        host.onHoverChange = { [weak self] inside in self?.hoverChanged(inside) }
        host.onMouseMove = { [weak self] point in self?.mouseMoved(point) }
        self.host = host

        effect.material = .hudWindow
        effect.blendingMode = .behindWindow
        effect.state = .active
        effect.wantsLayer = true
        effect.layer?.cornerRadius = HudGeometry.outerRadius(native: true)
        effect.layer?.masksToBounds = true
        effect.autoresizingMask = [.width, .height]

        let container = NSView(frame: panel.contentRect(forFrameRect: panel.frame))
        container.autoresizingMask = [.width, .height]
        effect.frame = container.bounds
        host.frame = container.bounds
        container.addSubview(effect)
        container.addSubview(host)
        panel.contentView = container

        store.objectWillChange
            .sink { [weak self] _ in self?.schedule() }
            .store(in: &bag)
        relayout()
    }

    var isVisible: Bool { panel.isVisible }

    private var primaryHeight: Double {
        Double(NSScreen.screens.first?.frame.height ?? 0)
    }

    private func topLeft(_ frame: NSRect) -> Rect {
        Rect(
            x: Int(frame.minX.rounded()),
            y: Int((primaryHeight - Double(frame.maxY)).rounded()),
            w: Int(frame.width.rounded()),
            h: Int(frame.height.rounded())
        )
    }

    private func cocoa(_ r: Rect) -> NSRect {
        NSRect(x: Double(r.x), y: primaryHeight - Double(r.y) - Double(r.h), width: Double(r.w), height: Double(r.h))
    }

    private static func uuid(_ screen: NSScreen) -> String? {
        guard let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber,
              let id = CGDisplayCreateUUIDFromDisplayID(number.uint32Value)?.takeRetainedValue(),
              let text = CFUUIDCreateString(nil, id)
        else { return nil }
        return text as String
    }

    func screens() -> [Screen] {
        let all = NSScreen.screens
        let works = all.map { topLeft($0.visibleFrame) }
        let raw: [(id: String?, fallback: String)] = zip(all, works).map { screen, work in
            (
                Self.uuid(screen),
                Placement.fallbackKey(
                    screen.localizedName,
                    (Double(screen.frame.width), Double(screen.frame.height)),
                    (work.x, work.y)
                )
            )
        }
        return zip(Placement.monitorKeys(raw), works).enumerated().map { i, entry in
            Screen(key: entry.0, work: entry.1, unit: 1, primary: i == 0)
        }
    }

    private func screenIndex(_ screens: [Screen], _ rect: Rect) -> Int? {
        Placement.bestArea(rect, screens.map(\.work)) ?? screens.firstIndex { $0.primary }
    }

    private func band() -> (side: Side, size: Int)? {
        side.map { ($0, Placement.bandPx()) }
    }

    private func panelNow() -> Rect? {
        guard let home else { return nil }
        return Placement.shown(home.anchor, Placement.sizePx(size.w, size.h), home.work)
    }

    private func windowNow() -> Rect? {
        panelNow().map { Placement.windowRect($0, band()) }
    }

    func room() -> Double {
        max(home.map { Double($0.work.w) } ?? Self.maxSide, Self.minSide)
    }

    private func apply() {
        guard let next = windowNow() else { return }
        let frame = cocoa(next)
        if panel.frame != frame {
            panel.setFrame(frame, display: true)
        }
    }

    func place() {
        guard grab == nil else { return }
        let screens = screens()
        let config = store.config
        guard let found = Placement.restore(screens, config.positions, config.lastMonitor) else { return }
        let screen = screens[found.index]
        home = (Placement.anchorOn(screen, found.offset, config.topOffset), screen.work)
        apply()
    }

    private func schedule() {
        guard !queued else { return }
        queued = true
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                self?.queued = false
                self?.relayout()
            }
        }
    }

    private func measure() -> (w: Double, h: Double) {
        let limit = room()
        let config = store.config
        items = PanelContent.make(store).items
        layout = HudGeometry.panel(items, native: store.native)
        if config.pill {
            let width = PillLayout.make(store, room: limit).width.rounded(.up)
            return (min(max(width, Self.minSide), limit), HudGeometry.pillHeight)
        }
        return (
            min(max(HudGeometry.width, Self.minSide), limit),
            min(max(layout.height, Self.minSide), Self.maxSide)
        )
    }

    func relayout() {
        let config = store.config
        let level: NSWindow.Level = config.pinned ? .floating : .normal
        if panel.level != level { panel.level = level }
        joinSpaces()
        let sharing: NSWindow.SharingType = config.contentProtection ? .none : .readOnly
        if panel.sharingType != sharing { panel.sharingType = sharing }
        let solid = !store.native || store.accessibility.reduceTransparency
        if effect.isHidden != solid { effect.isHidden = solid }
        let radius = CGFloat(config.pill ? HudGeometry.pillHeight / 2 : HudGeometry.outerRadius(native: true))
        if effect.layer?.cornerRadius != radius { effect.layer?.cornerRadius = radius }
        let appearance = NSAppearance(named: store.theme.dark ? .darkAqua : .aqua)
        if effect.appearance?.name != appearance?.name { effect.appearance = appearance }
        if panel.ignoresMouseEvents != config.clickThrough { panel.ignoresMouseEvents = config.clickThrough }
        if config.clickThrough {
            store.collapseDetail()
            if store.hover != nil { store.hover = nil }
            setHovering(false)
            leaveTimer?.invalidate()
            leaveTimer = nil
        }
        if config.pill || config.clickThrough || !panel.isVisible, side != nil, grab == nil { side = nil }
        size = measure()
        if topOffset != config.topOffset {
            let first = topOffset == nil
            topOffset = config.topOffset
            if !first || home == nil { place() }
        }
        if grab == nil { apply() }
        if store.hoverSide != side { store.hoverSide = side }
    }

    private func setSide(_ next: Side?) {
        if let next, store.bandSide != next { store.bandSide = next }
        side = next
        apply()
        if store.hoverSide != next { store.hoverSide = next }
    }

    private func hoverChanged(_ inside: Bool) {
        guard grab == nil, !store.config.clickThrough else { return }
        leaveTimer?.invalidate()
        leaveTimer = nil
        if inside {
            setHovering(panel.isVisible)
            if store.config.pill || !panel.isVisible {
                setSide(nil)
            } else if side == nil, let panelRect = panelNow(), let home {
                setSide(Placement.hoverSide(panelRect, Placement.bandPx(), home.work))
            }
            return
        }
        let timer = Timer(timeInterval: Self.leaveDelay, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.settleLeave() }
        }
        RunLoop.main.add(timer, forMode: .common)
        leaveTimer = timer
    }

    private func settleLeave() {
        leaveTimer = nil
        guard grab == nil else { return }
        if NSMouseInRect(NSEvent.mouseLocation, panel.frame, false) { return }
        if store.hover != nil { store.hover = nil }
        setHovering(false)
        setSide(nil)
    }

    private func setHovering(_ next: Bool) {
        if store.hovering != next { store.hovering = next }
    }

    private func mouseMoved(_ point: NSPoint) {
        guard grab == nil, !store.config.clickThrough else { return }
        setHovering(true)
        let next = target(x: Double(point.x), y: host.isFlipped ? Double(point.y) : Double(host.bounds.height - point.y))
        if store.hover != next { store.hover = next }
    }

    private func target(x: Double, y: Double) -> HoverTarget? {
        if store.config.pill { return .pill }
        let panelTop = side == .above ? Placement.band : 0
        let inPanel = y - panelTop
        if inPanel >= 0 && inPanel < layout.height {
            let pad = HudGeometry.pad(native: store.native)
            guard x >= pad && x < HudGeometry.width - pad else { return nil }
            for (i, frame) in layout.frames.enumerated() where items[i] != .head && !items[i].isDetail {
                if inPanel >= frame.top && inPanel < frame.top + frame.height { return .row(i) }
            }
            return nil
        }
        guard let side else { return nil }
        let inBand = side == .below ? y - layout.height : y
        for i in 0..<HudGeometry.toolCount {
            let tool = HudGeometry.toolFrame(i, side)
            if x >= tool.x && x < tool.x + tool.w && inBand >= tool.y && inBand < tool.y + tool.h {
                return .tool(i)
            }
        }
        return nil
    }

    private var shiftHeld: Bool {
        NSApp.currentEvent?.modifierFlags.contains(.shift) ?? false
    }

    private func dragChanged() {
        let config = store.config
        if grab == nil, !canDrag(config) {
            if config.pill, !config.clickThrough, !store.pressed { store.pressed = true }
            return
        }
        let mouse = NSEvent.mouseLocation
        guard let start = pressAt, let grab else {
            pressAt = mouse
            dragged = false
            leaveTimer?.invalidate()
            leaveTimer = nil
            let frame = panel.frame
            grab = (Double(mouse.x - frame.minX), Double(frame.maxY - mouse.y))
            if store.config.pill { store.pressed = true }
            return
        }
        if !dragged {
            guard hypot(Double(mouse.x - start.x), Double(mouse.y - start.y)) >= Self.dragThreshold else { return }
            dragged = true
            store.isDragging = true
            store.hover = nil
        }
        var origin = Placement.dragOrigin((Double(mouse.x), primaryHeight - Double(mouse.y)), grab)
        if snapsOnDrag(config, shift: shiftHeld) {
            var window = topLeft(panel.frame)
            (window.x, window.y) = origin
            let next = Placement.snapWindow(window, band(), screens(), config.topOffset)
            origin = (next.x, next.y)
        }
        panel.setFrameTopLeftPoint(NSPoint(x: Double(origin.x), y: primaryHeight - Double(origin.y)))
    }

    private func dragEnded() -> Bool {
        let moved = dragged
        pressAt = nil
        dragged = false
        if store.pressed { store.pressed = false }
        guard grab != nil else { return false }
        guard moved else {
            grab = nil
            return false
        }
        store.isDragging = false
        let window = topLeft(panel.frame)
        var panelRect = Placement.panelOf(window, band())
        let screens = screens()
        if snapsOnDrag(store.config, shift: shiftHeld) {
            panelRect = Placement.snapPanel(panelRect, screens, store.config.topOffset)
        }
        grab = nil
        guard let i = screenIndex(screens, panelRect) else {
            apply()
            return true
        }
        let screen = screens[i]
        let settled = Placement.clampInto(panelRect, screen.work)
        let offset = Placement.offsetOf(settled, screen)
        store.bridge?.rememberPosition(screen.key, right: offset.right, top: offset.top)
        home = (Placement.anchorOf(settled), screen.work)
        setSide(side.map { _ in Placement.hoverSide(settled, Placement.bandPx(), screen.work) })
        setHovering(NSMouseInRect(NSEvent.mouseLocation, panel.frame, false))
        store.reload()
        return true
    }

    func show(reveal: Bool = true) {
        place()
        joinSpaces()
        panel.level = store.config.pinned ? .floating : .normal
        panel.orderFrontRegardless()
        if reveal, store.config.hideInFullscreen {
            DispatchQueue.main.asyncAfter(deadline: .now() + Self.spaceSettle) { [weak self] in
                MainActor.assumeIsolated { self?.revealIfAbsent() }
            }
        }
        onVisibilityChange()
    }

    private func revealIfAbsent() {
        guard store.config.hideInFullscreen, panel.isVisible, !panel.isOnActiveSpace else { return }
        revealed = true
        joinSpaces()
    }

    func spaceChanged() {
        guard revealed else { return }
        revealed = false
        joinSpaces()
    }

    private func joinSpaces() {
        if !store.config.hideInFullscreen { revealed = false }
        let joins = joinsFullScreen(store.config, revealed: revealed)
        guard grab == nil, joins != panel.joinsFullScreen else { return }
        let old = panel
        let next = HudPanel(joinsFullScreen: joins)
        next.level = old.level
        next.sharingType = old.sharingType
        next.ignoresMouseEvents = old.ignoresMouseEvents
        next.setFrame(old.frame, display: false)
        let content = old.contentView
        old.contentView = NSView()
        next.contentView = content
        panel = next
        if old.isVisible { next.orderFrontRegardless() }
        old.close()
    }

    func hide() {
        revealed = false
        store.collapseDetail()
        panel.orderOut(nil)
        leaveTimer?.invalidate()
        leaveTimer = nil
        if store.hover != nil { store.hover = nil }
        setHovering(false)
        if grab == nil { setSide(nil) }
        onVisibilityChange()
    }

    func toggle() {
        toggleHides(store.config, visible: isVisible, onActiveSpace: panel.isOnActiveSpace) ? hide() : show()
    }

    func resetPosition() {
        let screens = screens()
        guard let panelRect = panelNow(), let i = screenIndex(screens, panelRect) else { return }
        store.bridge?.resetPosition(screens[i].key)
        store.reload()
        place()
    }

    func shutdown() {
        leaveTimer?.invalidate()
        leaveTimer = nil
        bag.removeAll()
        panel.orderOut(nil)
    }
}
