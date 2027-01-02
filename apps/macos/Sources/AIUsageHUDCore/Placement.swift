import Foundation

public struct Rect: Equatable, Sendable {
    public var x: Int
    public var y: Int
    public var w: Int
    public var h: Int

    public init(x: Int, y: Int, w: Int, h: Int) {
        self.x = x
        self.y = y
        self.w = w
        self.h = h
    }

    public var right: Int { x + w }
    public var bottom: Int { y + h }

    func overlap(_ other: Rect) -> Int {
        let w = min(right, other.right) - max(x, other.x)
        let h = min(bottom, other.bottom) - max(y, other.y)
        return w > 0 && h > 0 ? w * h : 0
    }

    public func contains(_ px: Double, _ py: Double) -> Bool {
        px >= Double(x) && py >= Double(y) && px < Double(right) && py < Double(bottom)
    }
}

public enum Side: String, Equatable, Sendable {
    case below, above
}

public struct Anchor: Equatable, Sendable {
    public var right: Int
    public var top: Int

    public init(right: Int, top: Int) {
        self.right = right
        self.top = top
    }
}

public struct Screen: Equatable, Sendable {
    public var key: String
    public var work: Rect
    public var unit: Double
    public var primary: Bool

    public init(key: String, work: Rect, unit: Double = 1, primary: Bool) {
        self.key = key
        self.work = work
        self.unit = unit
        self.primary = primary
    }
}

public enum Placement {
    public static let edgeMargin: Double = 14
    public static let band: Double = 24
    public static let snap: Double = 12

    static func coord(_ value: Int) -> Int {
        min(max(value, Int(Int32.min)), Int(Int32.max))
    }

    static func px(_ logical: Double, _ unit: Double) -> Int {
        Int((logical * unit).rounded())
    }

    static func length(_ logical: Double, _ unit: Double) -> Int {
        min(max(px(logical, unit), 1), Int(UInt32.max))
    }

    public static func sizePx(_ width: Double, _ height: Double, _ unit: Double = 1) -> (w: Int, h: Int) {
        (length(width, unit), length(height, unit))
    }

    public static func bandPx(_ unit: Double = 1) -> Int {
        length(band, unit)
    }

    public static func panelRect(_ anchor: Anchor, _ size: (w: Int, h: Int)) -> Rect {
        Rect(x: coord(anchor.right - size.w), y: anchor.top, w: size.w, h: size.h)
    }

    public static func anchorOf(_ panel: Rect) -> Anchor {
        Anchor(right: coord(panel.right), top: panel.y)
    }

    public static func windowRect(_ panel: Rect, _ band: (side: Side, size: Int)?) -> Rect {
        guard let band else { return panel }
        switch band.side {
        case .below: return Rect(x: panel.x, y: panel.y, w: panel.w, h: panel.h + band.size)
        case .above: return Rect(x: panel.x, y: coord(panel.y - band.size), w: panel.w, h: panel.h + band.size)
        }
    }

    public static func panelOf(_ window: Rect, _ band: (side: Side, size: Int)?) -> Rect {
        guard let band else { return window }
        let h = max(window.h - band.size, 1)
        switch band.side {
        case .below: return Rect(x: window.x, y: window.y, w: window.w, h: h)
        case .above: return Rect(x: window.x, y: coord(window.y + band.size), w: window.w, h: h)
        }
    }

    public static func hoverSide(_ panel: Rect, _ band: Int, _ work: Rect) -> Side {
        panel.bottom + band <= work.bottom ? .below : .above
    }

    public static func dragOrigin(_ cursor: (Double, Double), _ grab: (Double, Double), _ unit: Double = 1) -> (x: Int, y: Int) {
        (
            coord(Int((cursor.0 - grab.0 * unit).rounded())),
            coord(Int((cursor.1 - grab.1 * unit).rounded()))
        )
    }

    static func tidy(_ v: Double) -> Double {
        (v * 100).rounded() / 100
    }

    public static func offsetOf(_ panel: Rect, _ screen: Screen) -> Offset {
        Offset(
            right: tidy(Double(screen.work.right - panel.right) / screen.unit),
            top: tidy(Double(panel.y - screen.work.y) / screen.unit)
        )
    }

    public static func anchorOn(_ screen: Screen, _ offset: Offset?, _ topOffset: Double) -> Anchor {
        let right = offset?.right ?? edgeMargin
        let top = offset?.top ?? topOffset
        return Anchor(
            right: coord(screen.work.right - px(right, screen.unit)),
            top: coord(screen.work.y + px(top, screen.unit))
        )
    }

    public static func shown(_ anchor: Anchor, _ size: (w: Int, h: Int), _ work: Rect) -> Rect {
        clampInto(panelRect(anchor, size), work)
    }

    public static func restore(_ screens: [Screen], _ positions: [String: Offset], _ last: String?) -> (index: Int, offset: Offset?)? {
        let index = last.flatMap { key in screens.firstIndex { $0.key == key } }
            ?? screens.firstIndex { $0.primary }
            ?? (screens.isEmpty ? nil : 0)
        guard let index else { return nil }
        return (index, positions[screens[index].key])
    }

    public static func fallbackKey(_ name: String, _ logical: (Double, Double), _ origin: (Int, Int)) -> String {
        "\(name)|\(number(logical.0.rounded()))x\(number(logical.1.rounded()))|\(origin.0),\(origin.1)"
    }

    static func number(_ v: Double) -> String {
        if v.isFinite, v == v.rounded(), abs(v) < 1e15 {
            return v == 0 && v.sign == .minus ? "-0" : String(Int64(v))
        }
        return String(v)
    }

    public static func monitorKeys(_ raw: [(id: String?, fallback: String)]) -> [String] {
        raw.map { entry in
            if let id = entry.id, !id.isEmpty, raw.filter({ $0.id == id }).count == 1 {
                return id
            }
            return entry.fallback
        }
    }

    public static func clampInto(_ rect: Rect, _ work: Rect) -> Rect {
        func fit(_ pos: Int, _ size: Int, _ start: Int, _ span: Int) -> Int {
            coord(max(min(pos, start + span - size), start))
        }
        return Rect(
            x: fit(rect.x, rect.w, work.x, work.w),
            y: fit(rect.y, rect.h, work.y, work.h),
            w: rect.w,
            h: rect.h
        )
    }

    public static func bestArea(_ rect: Rect, _ areas: [Rect]) -> Int? {
        var best: (index: Int, overlap: Int)?
        for (i, area) in areas.enumerated() {
            let o = rect.overlap(area)
            if o > 0, best == nil || o > best!.overlap {
                best = (i, o)
            }
        }
        return best?.index
    }

    public static func snapPanel(_ panel: Rect, _ screens: [Screen], _ topOffset: Double) -> Rect {
        guard let i = bestArea(panel, screens.map(\.work)) ?? screens.firstIndex(where: { $0.primary }) else { return panel }
        let screen = screens[i]
        let work = screen.work
        let reach = snap * screen.unit
        func nearest(_ pos: Int, _ lines: [Int]) -> Int {
            let near = lines.filter { Double(abs($0 - pos)) <= reach }
            return near.min { abs($0 - pos) < abs($1 - pos) }.map(coord) ?? pos
        }
        return Rect(
            x: nearest(panel.x, [work.x, work.right - panel.w]),
            y: nearest(panel.y, [work.y, work.bottom - panel.h, work.y + px(topOffset, screen.unit)]),
            w: panel.w,
            h: panel.h
        )
    }

    public static func snapWindow(_ window: Rect, _ band: (side: Side, size: Int)?, _ screens: [Screen], _ topOffset: Double) -> Rect {
        windowRect(snapPanel(panelOf(window, band), screens, topOffset), band)
    }
}
