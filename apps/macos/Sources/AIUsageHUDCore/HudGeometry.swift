import Foundation

public enum HudItem: Equatable, Sendable {
    case head
    case data(cont: Bool)
    case note
    case hint
    case detail(height: Double)

    public var height: Double {
        switch self {
        case .head: return HudGeometry.headHeight
        case .detail(let height): return height
        default: return HudGeometry.rowHeight
        }
    }

    var cont: Bool { self == .data(cont: true) }

    public var isDetail: Bool {
        if case .detail = self { return true }
        return false
    }

    public var isRow: Bool {
        switch self {
        case .data, .note: return true
        default: return false
        }
    }
}

public enum DetailWeight: Sendable {
    case regular, medium, semibold, bold
}

public typealias DetailMeasure = (String, Double, DetailWeight) -> Double

public struct DetailLayout: Equatable, Sendable {
    public var blocked: Int
    public var hint: Int
    public var detail: Int
    public var wrapped: Set<Int>
    public var height: Double

    public init(blocked: Int, hint: Int, detail: Int, height: Double, wrapped: Set<Int> = []) {
        self.blocked = blocked
        self.hint = hint
        self.detail = detail
        self.height = height
        self.wrapped = wrapped
    }
}

public struct RowColumns: Equatable, Sendable {
    public var name: Double
    public var label: Double
    public var pct: Double
    public var time: Double
    public var out: Double

    public init(name: Double, label: Double, pct: Double, time: Double, out: Double) {
        self.name = name
        self.label = label
        self.pct = pct
        self.time = time
        self.out = out
    }

    public static let base = RowColumns(name: 68, label: 24, pct: 36, time: 40, out: 44)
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
    public static let toolCount = 6
    public static let quitSpacing: Double = 4
    public static let pillPad: Double = 12
    public static let pillGap: Double = 4
    public static let pillSep: Double = 1
    public static let pillIconGap: Double = 3
    public static let icon: Double = 10
    public static let detailGap: Double = 2
    public static let detailPad: Double = 6
    public static let detailSpacing: Double = 4
    public static let detailLine: Double = 14
    public static let detailChip: Double = 18
    public static let detailWindowLine: Double = 16
    public static let detailMeter: Double = 5
    public static let detailAmount: Double = 13
    public static let detailSpark: Double = 24
    public static let detailSparkGap: Double = 2
    public static let detailButton: Double = 20
    public static let detailPercent: Double = 36
    public static let detailTime: Double = 40
    public static let detailOut: Double = 44
    public static let detailColumnGap: Double = 4
    public static let detailBadge: Double = 13
    public static let detailIconGap: Double = 4
    public static let detailMaxLines = 3
    public static let rowOverhang: Double = 1
    public static let starWidth: Double = 12
    public static let urgentWidth: Double = 12

    public static func pad(native: Bool) -> Double { native ? 4 : 6 }
    public static func outerRadius(native: Bool) -> Double { native ? 8 : 14 }
    public static func innerRadius(native: Bool) -> Double { native ? 4 : 8 }

    public static func items(_ rows: [Row], detail: (provider: String, height: Double)? = nil) -> [HudItem] {
        guard !rows.isEmpty else { return [.hint] }
        var body: [HudItem] = rows.map { row in
            if let data = row.data { return .data(cont: data.cont) }
            return .note
        }
        if let detail, let last = rows.lastIndex(where: { $0.provider == detail.provider }) {
            body.insert(.detail(height: detail.height), at: last + 1)
        }
        return rows.contains { $0.data != nil } ? [.head] + body : body
    }

    public static func rowIndex(_ items: [HudItem], _ index: Int) -> Int? {
        guard items.indices.contains(index), items[index].isRow else { return nil }
        return items[..<index].filter(\.isRow).count
    }

    public static func detailWidth(native: Bool) -> Double {
        width - 2 * pad(native: native)
    }

    public static func detailInner(native: Bool) -> Double {
        detailWidth(native: native) - 2 * detailPad
    }

    public static func detailWindowHeight(_ window: DetailWindow, wrapped: Bool = false) -> Double {
        let trend = window.trend?.points.isEmpty == false ? detailSparkGap + detailSpark : 0
        let head = detailWindowLine + (wrapped ? detailBadge : 0)
        return head + detailMeter + trend + (window.amount == nil ? 0 : detailAmount)
    }

    public static func detailColumn(_ minimum: Double, _ content: Double) -> Double {
        max(minimum, content.rounded(.up))
    }

    public static func detailHeadWidth(_ window: DetailWindow, inner: Double, measure: DetailMeasure) -> Double {
        let outWeight: DetailWeight = window.outlook == .exhausted ? .bold : (window.outlook == .runsOut ? .medium : .regular)
        let columns = detailColumn(detailPercent, measure(formatPercent(window.percent), 12, .semibold))
            + detailColumn(detailTime, measure(window.reset, 11, .regular))
            + detailColumn(detailOut, measure(window.outlookText, 11, outWeight))
        return inner - columns - 3 * detailColumnGap
    }

    public static func detailBadgeWraps(_ window: DetailWindow, inner: Double, measure: DetailMeasure) -> Bool {
        guard let trend = window.trend, !trend.badge.isEmpty else { return false }
        let name = measure(window.label, 11, .semibold).rounded(.up)
        let badge = measure(trend.badge, 10, trend.over ? .medium : .regular).rounded(.up)
        return name + detailColumnGap + badge > detailHeadWidth(window, inner: inner, measure: measure)
    }

    public static func sparkPoint(_ point: CGPoint, _ size: CGSize) -> CGPoint {
        CGPoint(
            x: 1 + point.x / 100 * (size.width - 2),
            y: size.height - 2 - point.y / 100 * (size.height - 4)
        )
    }

    public static func detail(
        _ d: Detail,
        feedback: Bool,
        native: Bool,
        lines: (String, Double) -> Int = { _, _ in 1 },
        measure: DetailMeasure = { _, _, _ in 0 }
    ) -> DetailLayout {
        let inner = detailInner(native: native)
        func count(_ s: String, _ w: Double) -> Int {
            s.isEmpty ? 0 : min(max(lines(s, w), 1), detailMaxLines)
        }
        let blocked = count(d.blocked, inner - icon - detailIconGap)
        let hint = d.trouble.map { count($0.hint, inner) } ?? 0
        let raw = d.trouble.map { count($0.detail, inner) } ?? 0
        var sections: [Double] = []
        if blocked > 0 { sections.append(Double(blocked) * detailLine) }
        if !d.chips.isEmpty { sections.append(detailChip) }
        let wrapped = Set(d.windows.indices.filter { detailBadgeWraps(d.windows[$0], inner: inner, measure: measure) })
        sections += d.windows.indices.map { detailWindowHeight(d.windows[$0], wrapped: wrapped.contains($0)) }
        if !d.observed.isEmpty { sections.append(detailAmount) }
        if d.trouble != nil { sections.append(Double(1 + hint + raw) * detailLine) }
        sections.append(detailButton)
        if feedback { sections.append(detailLine) }
        let body = sections.reduce(0, +) + detailSpacing * Double(sections.count - 1)
        return DetailLayout(blocked: blocked, hint: hint, detail: raw, height: 2 * detailPad + body, wrapped: wrapped)
    }

    public static func rowColumns(_ content: RowColumns) -> RowColumns {
        let base = RowColumns.base
        func grown(_ minimum: Double, _ content: Double) -> Double { max(minimum, (content - rowOverhang).rounded(.up)) }
        func spare(_ minimum: Double, _ content: Double) -> Double { max(0, minimum - content.rounded(.up)) }
        let pct = grown(base.pct, content.pct)
        let time = grown(base.time, content.time)
        let out = grown(base.out, content.out)
        let need = pct + time + out - (base.pct + base.time + base.out)
        let fromName = min(need, spare(base.name, content.name))
        let fromLabel = min(need - fromName, spare(base.label, content.label))
        return RowColumns(name: base.name - (need - fromLabel), label: base.label - fromLabel, pct: pct, time: time, out: out)
    }

    public static func rowColumns(
        _ lang: Lang,
        _ rows: [Row],
        _ display: DisplayMode,
        _ format: ResetFormat,
        _ now: Int64,
        measure: DetailMeasure
    ) -> RowColumns {
        var widest = RowColumns(name: 0, label: 0, pct: 0, time: 0, out: 0)
        for row in rows {
            guard let data = row.data else {
                widest.name = max(widest.name, measure(row.name, 12, .medium))
                continue
            }
            if !data.cont {
                widest.name = max(widest.name, measure(data.name, 12, .medium) + (data.recommendedNext ? starWidth : 0))
            }
            widest.label = max(widest.label, measure(data.label, 11, .semibold))
            widest.pct = max(widest.pct, measure(formatPercent(shownPercent(data.percent, display)), 13, .semibold))
            widest.time = max(widest.time, measure(rowTime(lang, data, format, now), 11, .regular))
            guard hasOutlook(data.window) else { continue }
            let outlook = liveOutlook(data.outlook, data.runsOutAt, now)
            let urgent = isUrgent(data.outlook, data.runsOutAt, data.urgentAt, now)
            let weight: DetailWeight = urgent || outlook == .exhausted ? .bold : (outlook == .runsOut ? .medium : .regular)
            let shown = measure(outlookCell(lang, data.outlook, data.runsOutAt, now), 11, weight)
            widest.out = max(widest.out, shown + (urgent ? urgentWidth : 0))
        }
        return rowColumns(widest)
    }

    public static func panel(_ items: [HudItem], native: Bool) -> PanelLayout {
        let pad = pad(native: native)
        var frames: [ItemFrame] = []
        var y = pad
        for (i, item) in items.enumerated() {
            var divider = false
            if i > 0 && item.isDetail {
                y += detailGap
            } else if i > 0 && !item.cont {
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
        Double(toolCount) * toolSize + Double(toolCount - 1) * toolGap + 2 * toolbarPad + quitSpacing
    }

    public static var toolbarHeight: Double { toolSize + 2 * toolbarPad }

    public static func toolbarTop(_ side: Side) -> Double {
        side == .below ? 2 : 0
    }

    public static func toolFrame(_ index: Int, _ side: Side) -> (x: Double, y: Double, w: Double, h: Double) {
        let left = width - toolbarWidth + toolbarPad + Double(index) * (toolSize + toolGap)
        return (left + (index > 0 ? quitSpacing : 0), toolbarTop(side) + toolbarPad, toolSize, toolSize)
    }

    public static func pillItemWidth(text: Double, icon: Bool, urgent: Bool) -> Double {
        (icon ? HudGeometry.icon + pillIconGap : 0) + text + (urgent ? pillIconGap + HudGeometry.icon : 0)
    }

    public static var pillJoin: Double { 2 * pillGap + pillSep }
    public static var pillEdge: Double { 2 * pillPad }
}
