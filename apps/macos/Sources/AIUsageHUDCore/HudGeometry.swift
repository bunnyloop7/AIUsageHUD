import Foundation

public enum HudItem: Equatable, Sendable {
    case head
    case data(cont: Bool)
    case note
    case hint

    public var height: Double {
        self == .head ? HudGeometry.headHeight : HudGeometry.rowHeight
    }

    var cont: Bool { self == .data(cont: true) }
}

public struct ItemFrame: Equatable, Sendable {
    public var top: Double
    public var height: Double
    public var divider: Bool

    public init(top: Double, height: Double, divider: Bool) {
        self.top = top
        self.height = height
        self.divider = divider
    }
}

public struct PanelLayout: Equatable, Sendable {
    public var frames: [ItemFrame]
    public var height: Double
    public var pad: Double
}

public enum HudGeometry {
    public static let width: Double = 264
    public static let pillHeight: Double = 28
    public static let headHeight: Double = 20
    public static let rowHeight: Double = 26
    public static let headGap: Double = 4
    public static let rowGap: Double = 7
    public static let dividerOffset: Double = 5
    public static let toolSize: Double = 20
    public static let toolGap: Double = 1
    public static let toolbarPad: Double = 1
    public static let toolCount = 5
    public static let pillPad: Double = 12
    public static let pillGap: Double = 4
    public static let pillSep: Double = 1
    public static let pillIconGap: Double = 3
    public static let icon: Double = 10

    public static func pad(native: Bool) -> Double { native ? 4 : 6 }
    public static func outerRadius(native: Bool) -> Double { native ? 8 : 14 }
    public static func innerRadius(native: Bool) -> Double { native ? 4 : 8 }

    public static func items(_ rows: [Row]) -> [HudItem] {
        guard !rows.isEmpty else { return [.hint] }
        let body: [HudItem] = rows.map { row in
            if let data = row.data { return .data(cont: data.cont) }
            return .note
        }
        return rows.contains { $0.data != nil } ? [.head] + body : body
    }

    public static func panel(_ items: [HudItem], native: Bool) -> PanelLayout {
        let pad = pad(native: native)
        var frames: [ItemFrame] = []
        var y = pad
        for (i, item) in items.enumerated() {
            var divider = false
            if i > 0 && !item.cont {
                if items[i - 1] == .head {
                    y += headGap
                } else {
                    y += rowGap
                    divider = true
                }
            }
            frames.append(ItemFrame(top: y, height: item.height, divider: divider))
            y += item.height
        }
        return PanelLayout(frames: frames, height: y + pad, pad: pad)
    }

    public static var toolbarWidth: Double {
        Double(toolCount) * toolSize + Double(toolCount - 1) * toolGap + 2 * toolbarPad
    }

    public static var toolbarHeight: Double { toolSize + 2 * toolbarPad }

    public static func toolbarTop(_ side: Side) -> Double {
        side == .below ? 2 : 0
    }

    public static func toolFrame(_ index: Int, _ side: Side) -> (x: Double, y: Double, w: Double, h: Double) {
        let left = width - toolbarWidth + toolbarPad + Double(index) * (toolSize + toolGap)
        return (left, toolbarTop(side) + toolbarPad, toolSize, toolSize)
    }

    public static func pillItemWidth(text: Double, icon: Bool, urgent: Bool) -> Double {
        (icon ? HudGeometry.icon + pillIconGap : 0) + text + (urgent ? pillIconGap + HudGeometry.icon : 0)
    }

    public static var pillJoin: Double { 2 * pillGap + pillSep }
    public static var pillEdge: Double { 2 * pillPad }
}
