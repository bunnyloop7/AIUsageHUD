import AIUsageHUDCore
import AppKit
import SwiftUI

private func rgb(_ hex: UInt32, _ alpha: Double = 1) -> Color {
    Color(
        .sRGB,
        red: Double((hex >> 16) & 0xFF) / 255,
        green: Double((hex >> 8) & 0xFF) / 255,
        blue: Double(hex & 0xFF) / 255,
        opacity: alpha
    )
}

struct Palette {
    var text: Color
    var text2: Color
    var surface: Color
    var surfaceSolid: Color
    var hairline: Color
    var track: Color
    var hover: Color
    var active: Color
    var selected: Color? = nil
    var normal: Color
    var short: Color
    var long: Color
    var warn: Color
    var warnFill: Color
    var danger: Color
    var dangerFill: Color
    var blocked: Color
    var blockedFill: Color
    var reset: Color
    var resetFill: Color

    static let light = Palette(
        text: rgb(0x1D1D1F), text2: rgb(0x48484E), surface: rgb(0xF6F6F8, 0.92), surfaceSolid: rgb(0xF4F4F6),
        hairline: rgb(0x000000, 0.14), track: rgb(0x000000, 0.1), hover: rgb(0x000000, 0.07), active: rgb(0x000000, 0.12),
        normal: rgb(0x1D4ED8), short: rgb(0x0369A1), long: rgb(0xA21CAF), warn: rgb(0x8F4D00), warnFill: rgb(0xB45309),
        danger: rgb(0xB42318), dangerFill: rgb(0xD92D20), blocked: rgb(0x8B1414), blockedFill: rgb(0x991B1B),
        reset: rgb(0x17713A), resetFill: rgb(0x15803D)
    )

    static let dark = Palette(
        text: rgb(0xF5F5F7), text2: rgb(0xBDBDC4), surface: rgb(0x1E1E21, 0.92), surfaceSolid: rgb(0x1E1E21),
        hairline: rgb(0xFFFFFF, 0.16), track: rgb(0xFFFFFF, 0.14), hover: rgb(0xFFFFFF, 0.1), active: rgb(0xFFFFFF, 0.16),
        normal: rgb(0x6EA8FF), short: rgb(0x5CC8FF), long: rgb(0xD08BFF), warn: rgb(0xFBBF24), warnFill: rgb(0xF59E0B),
        danger: rgb(0xFF7A7A), dangerFill: rgb(0xF8645A), blocked: rgb(0xFF9B9B), blockedFill: rgb(0xEC4B4B),
        reset: rgb(0x4ADE80), resetFill: rgb(0x22C55E)
    )

    static func make(
        _ theme: Theme, _ a11y: AccessibilityState, native: Bool, tint: Double? = nil, strongInk: Bool = false
    ) -> Palette {
        var p = theme.dark ? dark : light
        if theme.contrast {
            p.surface = p.surfaceSolid
            p.hairline = p.text
            p.text2 = p.text
        }
        if a11y.reduceTransparency {
            p.surface = p.surfaceSolid
        } else if native {
            p.surface = .clear
        }
        if let tint {
            p.surface = p.surfaceSolid.opacity(tint / 100)
        }
        if strongInk {
            let ink = theme.dark ? StrongInk.dark : StrongInk.light
            p.text2 = rgb(ink.text2)
            p.short = rgb(ink.short)
            p.long = rgb(ink.long)
            p.warn = rgb(ink.warn)
            p.danger = rgb(ink.danger)
            p.blocked = rgb(ink.blocked)
            p.reset = rgb(ink.reset)
            p.selected = rgb(ink.selected, ink.selectedAlpha)
        }
        return p
    }

    func rowFill(hovered: Bool, expanded: Bool) -> Color? {
        if hovered { return hover }
        return expanded ? selected ?? hover : nil
    }

    func alert(_ alert: AlertKind) -> Color {
        alert == .limit ? dangerFill : resetFill
    }

    func span(_ span: Span) -> Color {
        span == .short ? short : long
    }

    func tone(_ tone: Tone) -> Color? {
        switch tone {
        case .normal: return nil
        case .warn: return warn
        case .danger: return danger
        case .blocked: return blocked
        case .reset: return reset
        }
    }

    func fill(_ tone: Tone, _ span: Span) -> Color {
        switch tone {
        case .normal: return self.span(span)
        case .warn: return warnFill
        case .danger: return dangerFill
        case .blocked: return blockedFill
        case .reset: return resetFill
        }
    }
}

enum Glyph {
    case warn, danger, blocked, reset, note, stale, urgent, star
    case quit, pin, pill, hide, refresh, settings, waiting

    init(_ tone: Tone) {
        switch tone {
        case .warn: self = .warn
        case .danger: self = .danger
        case .blocked: self = .blocked
        case .reset, .normal: self = .reset
        }
    }

    var box: CGFloat {
        switch self {
        case .quit, .pin, .pill, .hide, .refresh, .settings, .waiting: return 14
        default: return 10
        }
    }

    var filled: Bool { self == .star || self == .waiting }

    func path() -> Path {
        var p = Path()
        func line(_ points: [(CGFloat, CGFloat)], close: Bool = false) {
            guard let first = points.first else { return }
            p.move(to: CGPoint(x: first.0, y: first.1))
            for point in points.dropFirst() { p.addLine(to: CGPoint(x: point.0, y: point.1)) }
            if close { p.closeSubpath() }
        }
        func ring(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) {
            p.addEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
        }
        switch self {
        case .warn:
            line([(5, 1.4), (9, 8.6), (1, 8.6)], close: true)
            line([(5, 4.2), (5, 6.1)])
            line([(5, 7.3), (5, 7.35)])
        case .danger:
            ring(5, 5, 4)
            line([(5, 3), (5, 5.4)])
            line([(5, 7), (5, 7.05)])
        case .blocked:
            line([(2.25, 4.75), (7.75, 4.75), (7.75, 9), (2.25, 9)], close: true)
            p.move(to: CGPoint(x: 3.5, y: 4.75))
            p.addLine(to: CGPoint(x: 3.5, y: 3.4))
            p.addArc(center: CGPoint(x: 5, y: 3.4), radius: 1.5, startAngle: .degrees(180), endAngle: .degrees(360), clockwise: false)
            p.addLine(to: CGPoint(x: 6.5, y: 4.75))
        case .reset:
            line([(2.25, 5.25), (4.25, 7.25), (7.75, 3)])
        case .note:
            ring(5, 5, 4)
            line([(3.6, 3.6), (6.4, 6.4)])
            line([(6.4, 3.6), (3.6, 6.4)])
        case .stale:
            ring(5, 5, 4)
            line([(5, 2.9), (5, 5), (6.4, 6)])
        case .urgent:
            line([(5, 1.5), (5, 5.75)])
            line([(5, 8.25), (5, 8.3)])
        case .star:
            line([
                (5, 0.8), (6.12, 3.86), (9.37, 3.98), (6.81, 5.99), (7.7, 9.12),
                (5, 7.3), (2.3, 9.12), (3.19, 5.99), (0.63, 3.98), (3.88, 3.86),
            ], close: true)
        case .quit:
            p.addArc(center: CGPoint(x: 7, y: 7.5), radius: 4.75, startAngle: .degrees(-55), endAngle: .degrees(235), clockwise: false)
            line([(7, 1.25), (7, 6.5)])
        case .pin:
            line([(5, 1.75), (9, 1.75), (8.4, 5.35), (10.75, 8), (3.25, 8), (5.6, 5.35)], close: true)
            line([(7, 8), (7, 12.25)])
        case .pill:
            p.addRoundedRect(in: CGRect(x: 1.75, y: 4.75, width: 10.5, height: 4.5), cornerSize: CGSize(width: 2.25, height: 2.25))
        case .hide:
            line([(7, 1.75), (7, 8.25)])
            line([(4.5, 5.75), (7, 8.25), (9.5, 5.75)])
            p.move(to: CGPoint(x: 1.75, y: 9.5))
            p.addLine(to: CGPoint(x: 1.75, y: 10.75))
            p.addCurve(to: CGPoint(x: 3.25, y: 12.25), control1: CGPoint(x: 1.75, y: 11.58), control2: CGPoint(x: 2.42, y: 12.25))
            p.addLine(to: CGPoint(x: 10.75, y: 12.25))
            p.addCurve(to: CGPoint(x: 12.25, y: 10.75), control1: CGPoint(x: 11.58, y: 12.25), control2: CGPoint(x: 12.25, y: 11.58))
            p.addLine(to: CGPoint(x: 12.25, y: 9.5))
        case .refresh:
            p.addArc(center: CGPoint(x: 7, y: 7), radius: 4.75, startAngle: .degrees(0), endAngle: .degrees(315), clockwise: false)
            line([(11.75, 1.75), (11.75, 4.25), (9.25, 4.25)])
        case .waiting:
            ring(3, 7, 1.25)
            ring(7, 7, 1.25)
            ring(11, 7, 1.25)
        case .settings:
            ring(7, 7, 2)
            line([(7, 1.5), (7, 3.25)])
            line([(7, 10.75), (7, 12.5)])
            line([(1.5, 7), (3.25, 7)])
            line([(10.75, 7), (12.5, 7)])
            line([(3.1, 3.1), (4.35, 4.35)])
            line([(9.65, 9.65), (10.9, 10.9)])
            line([(3.1, 10.9), (4.35, 9.65)])
            line([(9.65, 4.35), (10.9, 3.1)])
        }
        return p
    }
}

struct GlyphView: View {
    let glyph: Glyph

    var body: some View {
        Group {
            if glyph.filled {
                glyph.path().fill()
            } else {
                glyph.path().stroke(style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round))
            }
        }
        .frame(width: glyph.box, height: glyph.box)
    }
}

struct BusyGlyph: View {
    let still: Bool

    var body: some View {
        if still {
            GlyphView(glyph: .waiting)
        } else {
            TimelineView(.animation(minimumInterval: 1.0 / 30)) { context in
                GlyphView(glyph: .refresh)
                    .rotationEffect(.degrees(context.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 0.9) / 0.9 * 360))
            }
        }
    }
}

enum HudFont {
    static func swiftUI(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        .system(size: size, weight: weight)
    }

    static let pill = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .semibold)
}

struct PillLayout {
    var items: [PillItem]
    var visible: Int
    var hidden: Int
    var width: Double
    var placeholder: Bool

    static func textWidth(_ s: String) -> Double {
        Double((s as NSString).size(withAttributes: [.font: HudFont.pill]).width)
    }

    static func itemWidth(_ item: PillItem) -> Double {
        HudGeometry.pillItemWidth(
            text: textWidth(item.text),
            icon: item.tone.map { $0 != .normal } ?? false,
            urgent: item.urgent
        )
    }

    @MainActor
    static func make(_ store: AppStore, room: Double) -> PillLayout {
        let rows = buildRows(Array(store.snapshots.values), store.providers)
        let items = pillItems(store.lang, rows, store.config.display, store.nowMs)
        let widths = items.isEmpty ? [textWidth("—")] : items.map(itemWidth)
        let more = textWidth("+\(max(1, widths.count - 1))")
        let fit = fitPill(widths, join: HudGeometry.pillJoin, more: more, edge: HudGeometry.pillEdge, room: room)
        return PillLayout(
            items: items,
            visible: fit.count,
            hidden: widths.count - fit.count,
            width: fit.width,
            placeholder: items.isEmpty
        )
    }
}

struct HudActions {
    var dragChanged: () -> Void
    var dragEnded: () -> Bool
    var expand: () -> Void
    var togglePin: () -> Void
    var collapse: () -> Void
    var hide: () -> Void
    var quit: () -> Void
    var refresh: () -> Void
    var settings: () -> Void
    var room: () -> Double
}

struct HudRootView: View {
    @ObservedObject var store: AppStore
    let actions: HudActions

    var body: some View {
        let tint = backgroundTint(store.config.backgroundOpacity, solid: store.solidBackground, hovered: store.hovering)
        let strongInk = needsStrongInk(store.config.backgroundOpacity, solid: store.solidBackground)
        let palette = Palette.make(store.theme, store.accessibility, native: store.native, tint: tint, strongInk: strongInk)
        Group {
            if store.config.pill {
                PillView(store: store, palette: palette, actions: actions)
            } else {
                VStack(spacing: 0) {
                    if store.hoverSide == .above { BandView(store: store, palette: palette, actions: actions, side: .above) }
                    PanelView(store: store, palette: palette, actions: actions)
                    if store.hoverSide == .below { BandView(store: store, palette: palette, actions: actions, side: .below) }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: store.config.pill ? .topTrailing : (store.bandSide == .above ? .bottom : .top))
        .opacity(hudOpacity(store.config, contrast: store.theme.contrast, reduceTransparency: store.accessibility.reduceTransparency))
        .environment(\.colorScheme, store.theme.dark ? .dark : .light)
        .transaction { if store.accessibility.reduceMotion { $0.animation = nil } }
    }
}

enum DetailText {
    static let font = NSFont.systemFont(ofSize: 11, weight: .medium)
    static let lineHeight = Double(NSLayoutManager().defaultLineHeight(for: font))

    static func lines(_ s: String, _ width: Double) -> Int {
        guard !s.isEmpty, width > 0 else { return 1 }
        let rect = (s as NSString).boundingRect(
            with: NSSize(width: width, height: .greatestFiniteMagnitude),
            options: [.usesLineFragmentOrigin, .usesFontLeading],
            attributes: [.font: font]
        )
        return max(1, Int((Double(rect.height) / lineHeight - 0.01).rounded(.up)))
    }

    static func width(_ s: String, _ size: Double, _ weight: DetailWeight) -> Double {
        let font: NSFont.Weight
        switch weight {
        case .regular: font = .regular
        case .medium: font = .medium
        case .semibold: font = .semibold
        case .bold: font = .bold
        }
        return cellWidth(s, size, font)
    }
}

@MainActor
struct PanelContent {
    var rows: [Row]
    var columns: RowColumns
    var items: [HudItem]
    var detail: Detail?
    var detailLayout: DetailLayout?

    static func make(_ store: AppStore) -> PanelContent {
        let config = store.config
        let rows = buildRows(Array(store.snapshots.values), store.providers, config.layout)
        let columns = HudGeometry.rowColumns(store.lang, rows, config.display, config.resetFormat, store.nowMs, measure: DetailText.width)
        guard !config.pill,
              let provider = store.expandedProvider,
              let snap = store.snapshots[provider],
              rows.contains(where: { $0.provider == provider })
        else { return PanelContent(rows: rows, columns: columns, items: HudGeometry.items(rows), detail: nil, detailLayout: nil) }
        let detail = detailOf(store.lang, snap, config.display, config.resetFormat, store.nowMs, config.antigravityGroup)
        let layout = HudGeometry.detail(
            detail,
            feedback: store.detailFeedback?.provider == provider,
            native: store.native,
            lines: DetailText.lines,
            measure: DetailText.width
        )
        return PanelContent(
            rows: rows,
            columns: columns,
            items: HudGeometry.items(rows, detail: (provider, layout.height)),
            detail: detail,
            detailLayout: layout
        )
    }
}

extension View {
    func alertEdge(_ color: Color?, radius: Double) -> some View {
        overlay {
            if let color {
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .fill(color)
                    .mask(alignment: .leading) { Rectangle().frame(width: 3) }
                    .allowsHitTesting(false)
            }
        }
    }

    func hudDrag(_ actions: HudActions, tap: (() -> Void)? = nil) -> some View {
        gesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .global)
                .onChanged { _ in actions.dragChanged() }
                .onEnded { _ in
                    if !actions.dragEnded() { tap?() }
                }
        )
    }
}

struct PanelView: View {
    @ObservedObject var store: AppStore
    let palette: Palette
    let actions: HudActions

    var body: some View {
        let native = store.native
        let content = PanelContent.make(store)
        let items = content.items
        let layout = HudGeometry.panel(items, native: native)
        let radius = HudGeometry.outerRadius(native: native)
        let inner = HudGeometry.pad(native: native)
        let rowWidth = HudGeometry.width - 2 * inner
        ZStack(alignment: .topLeading) {
            ZStack {
                RoundedRectangle(cornerRadius: radius, style: .continuous).fill(palette.surface)
                if !native {
                    RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(palette.hairline, lineWidth: 1)
                }
            }
            .frame(width: HudGeometry.width, height: layout.height)
            .contentShape(Rectangle())
            .hudDrag(actions)
            ForEach(Array(layout.frames.enumerated()), id: \.offset) { index, frame in
                if frame.divider {
                    Rectangle()
                        .fill(palette.hairline)
                        .frame(width: rowWidth, height: 1)
                        .offset(x: inner, y: frame.top - HudGeometry.dividerOffset)
                        .allowsHitTesting(false)
                }
                if items[index].isDetail, let detail = content.detail, let detailLayout = content.detailLayout {
                    DetailCardView(detail: detail, layout: detailLayout, store: store, palette: palette, actions: actions)
                        .frame(width: rowWidth, height: frame.height)
                        .offset(x: inner, y: frame.top)
                } else {
                    let provider = HudGeometry.rowIndex(items, index).map { content.rows[$0].provider }
                    item(index: index, items: items, rows: content.rows, columns: content.columns)
                        .frame(width: rowWidth, height: frame.height)
                        .contentShape(Rectangle())
                        .hudDrag(actions, tap: provider.map { p in { store.toggleExpanded(p) } })
                        .accessibilityAddTraits(provider == nil ? [] : .isButton)
                        .accessibilityAction { if let provider { store.toggleExpanded(provider) } }
                        .offset(x: inner, y: frame.top)
                }
            }
        }
        .frame(width: HudGeometry.width, height: layout.height)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(store.t("ui.table"))
    }

    @ViewBuilder
    private func item(index: Int, items: [HudItem], rows: [Row], columns: RowColumns) -> some View {
        let hovered = store.hover == .row(index)
        switch items[index] {
        case .head:
            HeadRow(columns: columns, cells: headerCells(store.lang, store.config.display), palette: palette, width: HudGeometry.width - 2 * HudGeometry.pad(native: store.native))
        case .hint:
            HintRow(text: store.t(emptyHint(store.providers, store.snapshots)), palette: palette, hovered: hovered, native: store.native)
        case .data, .note:
            if let i = HudGeometry.rowIndex(items, index) {
                let row = rows[i]
                let expanded = store.expandedProvider == row.provider
                if let data = row.data {
                    DataRowView(columns: columns, row: data, store: store, palette: palette,
                                fill: palette.rowFill(hovered: hovered, expanded: expanded))
                } else if let note = row.note {
                    NoteRowView(columns: columns, row: note, store: store, palette: palette,
                                fill: palette.rowFill(hovered: hovered, expanded: expanded))
                }
            }
        case .detail:
            EmptyView()
        }
    }
}

struct DetailButtonStyle: ButtonStyle {
    let palette: Palette
    let height: Double
    let size: CGFloat
    var chip = false
    var active = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(HudFont.swiftUI(size, active ? .semibold : .regular))
            .lineLimit(1)
            .truncationMode(.tail)
            .padding(.horizontal, 8)
            .frame(height: height)
            .foregroundStyle(chip && !active && !configuration.isPressed ? palette.text2 : palette.text)
            .background(Capsule().fill(configuration.isPressed ? palette.active : (active ? palette.selected ?? palette.active : Color.clear)))
            .overlay(Capsule().strokeBorder(active ? palette.text : palette.hairline, lineWidth: 1))
            .contentShape(Capsule())
    }
}

struct SparklineView: View {
    let trend: DetailTrend
    let color: Color
    let guide: Color
    let width: Double

    var body: some View {
        let size = CGSize(width: width, height: HudGeometry.detailSpark)
        let points = trend.points.map { HudGeometry.sparkPoint($0, size) }
        let ends = [CGPoint(x: 0, y: trend.evenFrom), CGPoint(x: 100, y: trend.evenTo)].map { HudGeometry.sparkPoint($0, size) }
        ZStack(alignment: .topLeading) {
            Path { $0.addLines(ends) }
                .stroke(guide, style: StrokeStyle(lineWidth: 1, lineCap: .butt, dash: [2, 3]))
            Path { $0.addLines(points) }
                .stroke(color, style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round))
            if let last = points.last {
                Circle().fill(color).frame(width: 4, height: 4).offset(x: last.x - 2, y: last.y - 2)
            }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }
}

struct DetailWindowView: View {
    let window: DetailWindow
    let palette: Palette
    let width: Double
    let reduceMotion: Bool
    let wrapped: Bool

    var body: some View {
        let spanColor = palette.span(window.span)
        let toneColor = palette.tone(window.tone)
        let outColor: Color = window.outlook == .runsOut ? palette.warn : (window.outlook == .exhausted ? palette.blocked : palette.text2)
        let outWeight: Font.Weight = window.outlook == .exhausted ? .bold : (window.outlook == .runsOut ? .medium : .regular)
        let parts = [window.label, formatPercent(window.percent), window.reset == "—" ? "" : window.reset, window.outlookText == "—" ? "" : window.outlookText, window.amount ?? "", window.trend?.note ?? "", window.trend?.label ?? ""]
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: HudGeometry.detailColumnGap) {
                head(spanColor)
                    .frame(maxWidth: .infinity, alignment: .leading)
                cell(Text(formatPercent(window.percent)).font(HudFont.swiftUI(12, .semibold)).foregroundStyle(toneColor ?? palette.text),
                     HudGeometry.detailPercent)
                cell(Text(window.reset).font(HudFont.swiftUI(11)).foregroundStyle(palette.text2), HudGeometry.detailTime)
                cell(Text(window.outlookText).font(HudFont.swiftUI(11, outWeight)).foregroundStyle(outColor), HudGeometry.detailOut)
            }
            .lineLimit(1)
            .frame(width: width, height: HudGeometry.detailWindowLine + (wrapped ? HudGeometry.detailBadge : 0), alignment: .top)
            ZStack(alignment: .topLeading) {
                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 1.5).fill(palette.track)
                    RoundedRectangle(cornerRadius: 1.5)
                        .fill(palette.fill(window.tone, window.span))
                        .frame(width: width * window.percent / 100)
                        .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: window.percent)
                }
                .frame(width: width, height: 3)
                .clipShape(RoundedRectangle(cornerRadius: 1.5))
                .offset(y: 1)
                if let pace = window.pace {
                    ZStack {
                        RoundedRectangle(cornerRadius: 1.5).fill(palette.surfaceSolid).frame(width: 3, height: 5)
                        RoundedRectangle(cornerRadius: 1).fill(palette.text).frame(width: 2, height: 5)
                    }
                    .frame(width: 3, height: 5)
                    .offset(x: width * pace / 100 - 1.5)
                }
            }
            .frame(width: width, height: HudGeometry.detailMeter, alignment: .topLeading)
            if let trend = window.trend, !trend.points.isEmpty {
                SparklineView(trend: trend, color: palette.fill(window.tone, window.span), guide: palette.text2, width: width)
                    .padding(.top, HudGeometry.detailSparkGap)
            }
            if let amount = window.amount {
                Text(amount).font(HudFont.swiftUI(10)).foregroundStyle(palette.text2).lineLimit(1)
                    .frame(width: width, height: HudGeometry.detailAmount, alignment: .leading)
            }
        }
        .monospacedDigit()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(parts.filter { !$0.isEmpty }.joined(separator: " "))
    }

    private func cell(_ text: some View, _ minimum: Double) -> some View {
        text.fixedSize().frame(minWidth: minimum, alignment: .trailing).frame(height: HudGeometry.detailWindowLine)
    }

    @ViewBuilder private func head(_ spanColor: Color) -> some View {
        let name = Text(window.label).font(HudFont.swiftUI(11, .semibold)).foregroundStyle(spanColor)
            .truncationMode(.tail)
        let badge = window.trend.flatMap { trend in
            trend.badge.isEmpty ? nil : Text(trend.badge).font(HudFont.swiftUI(10, trend.over ? .medium : .regular))
                .foregroundStyle(trend.over ? palette.warn : palette.text2)
        }
        if wrapped {
            VStack(alignment: .leading, spacing: 0) {
                name.frame(height: HudGeometry.detailWindowLine)
                badge.fixedSize().frame(height: HudGeometry.detailBadge)
            }
        } else {
            HStack(alignment: .firstTextBaseline, spacing: HudGeometry.detailColumnGap) {
                name
                badge.fixedSize()
            }
            .frame(height: HudGeometry.detailWindowLine)
        }
    }
}

struct DetailCardView: View {
    let detail: Detail
    let layout: DetailLayout
    @ObservedObject var store: AppStore
    let palette: Palette
    let actions: HudActions

    var body: some View {
        let native = store.native
        let inner = HudGeometry.detailInner(native: native)
        let line = HudGeometry.detailLine
        let provider = detail.provider
        let feedback = store.detailFeedback.flatMap { $0.provider == provider ? $0 : nil }
        var buttons: [(String, () -> Void)] = [
            ("ui.detail.copy", { store.copySummary(provider) }),
            ("ui.detail.retry", { store.retry(provider) }),
        ]
        if detail.signIn { buttons.append(("ui.detail.signIn", { store.triggerLogin(provider) })) }
        if detail.copyCmd { buttons.append(("ui.detail.copyCmd", { store.copyLoginCommand(provider) })) }
        if detail.settings { buttons.append(("ui.detail.settings", actions.settings)) }
        return ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: HudGeometry.innerRadius(native: native), style: .continuous)
                .strokeBorder(palette.hairline, lineWidth: 1)
                .contentShape(Rectangle())
                .hudDrag(actions)
            VStack(alignment: .leading, spacing: HudGeometry.detailSpacing) {
                if layout.blocked > 0 {
                    HStack(alignment: .top, spacing: HudGeometry.detailIconGap) {
                        GlyphView(glyph: .blocked).frame(height: line)
                        Text(detail.blocked).font(HudFont.swiftUI(11, .medium)).lineLimit(layout.blocked)
                            .frame(
                                width: inner - HudGeometry.icon - HudGeometry.detailIconGap,
                                height: Double(layout.blocked) * line,
                                alignment: .topLeading
                            )
                    }
                    .foregroundStyle(palette.blocked)
                    .allowsHitTesting(false)
                }
                if !detail.chips.isEmpty {
                    HStack(spacing: 4) {
                        ForEach(Array(detail.chips.enumerated()), id: \.offset) { _, chip in
                            Button { store.setAntigravityGroup(chip.group) } label: { Text(chip.label) }
                                .buttonStyle(DetailButtonStyle(palette: palette, height: HudGeometry.detailChip, size: 10, chip: true, active: chip.active))
                                .help(chip.title)
                                .accessibilityLabel(chip.title)
                                .accessibilityAddTraits(chip.active ? .isSelected : [])
                        }
                    }
                    .frame(width: inner, height: HudGeometry.detailChip, alignment: .leading)
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel(store.t("ui.detail.groups"))
                }
                ForEach(Array(detail.windows.enumerated()), id: \.offset) { index, window in
                    DetailWindowView(window: window, palette: palette, width: inner, reduceMotion: store.accessibility.reduceMotion,
                                     wrapped: layout.wrapped.contains(index))
                        .allowsHitTesting(false)
                }
                if !detail.observed.isEmpty {
                    Text(detail.observed).font(HudFont.swiftUI(10)).foregroundStyle(palette.text2).lineLimit(1)
                        .monospacedDigit()
                        .frame(width: inner, height: HudGeometry.detailAmount, alignment: .leading)
                        .allowsHitTesting(false)
                }
                if let trouble = detail.trouble {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(trouble.reason).font(HudFont.swiftUI(11, .semibold)).foregroundStyle(palette.text).lineLimit(1)
                            .frame(width: inner, height: line, alignment: .leading)
                        if layout.hint > 0 {
                            Text(trouble.hint).font(HudFont.swiftUI(11)).foregroundStyle(palette.text2).lineLimit(layout.hint)
                                .frame(width: inner, height: Double(layout.hint) * line, alignment: .topLeading)
                        }
                        if layout.detail > 0 {
                            Text(trouble.detail).font(HudFont.swiftUI(11)).foregroundStyle(palette.text2).lineLimit(layout.detail)
                                .frame(width: inner, height: Double(layout.detail) * line, alignment: .topLeading)
                        }
                    }
                    .allowsHitTesting(false)
                    .accessibilityElement(children: .combine)
                }
                HStack(spacing: 4) {
                    ForEach(Array(buttons.enumerated()), id: \.offset) { _, button in
                        Button(action: button.1) { Text(store.t(button.0)) }
                            .buttonStyle(DetailButtonStyle(palette: palette, height: HudGeometry.detailButton, size: 11))
                            .fixedSize()
                    }
                }
                .frame(width: inner, height: HudGeometry.detailButton, alignment: .leading)
                if let feedback {
                    Text(feedback.text).font(HudFont.swiftUI(11)).foregroundStyle(feedback.error ? palette.danger : palette.text2)
                        .lineLimit(1).truncationMode(.tail)
                        .frame(width: inner, height: line, alignment: .leading)
                        .allowsHitTesting(false)
                        .accessibilityAddTraits(.updatesFrequently)
                }
            }
            .padding(HudGeometry.detailPad)
        }
        .frame(width: HudGeometry.detailWidth(native: native), height: layout.height, alignment: .topLeading)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(store.t("ui.detail", detail.name))
    }
}

private func cellWidth(_ s: String, _ size: CGFloat, _ weight: NSFont.Weight) -> Double {
    Double((s as NSString).size(withAttributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight)]).width)
}

private extension View {
    func anchored(_ width: Double) -> some View {
        fixedSize().frame(width: width, alignment: .trailing)
    }
}

private struct Columns<A: View, B: View, C: View, D: View, E: View, F: View>: View {
    let columns: RowColumns
    let mark: A, name: B, label: C, pct: D, time: E, out: F

    var body: some View {
        HStack(spacing: 4) {
            mark.frame(width: 10, height: 10)
            name.frame(width: columns.name, alignment: .leading)
            label.frame(width: columns.label, alignment: .leading)
            pct.anchored(columns.pct)
            time.anchored(columns.time)
            out.anchored(columns.out)
        }
        .padding(.leading, 4)
        .padding(.trailing, 6)
        .lineLimit(1)
    }
}

struct HeadRow: View {
    let columns: RowColumns
    let cells: [String]
    let palette: Palette
    let width: Double

    var body: some View {
        let cell = { (i: Int) in Text(cells[i]).font(HudFont.swiftUI(10)).foregroundStyle(palette.text2).truncationMode(.tail) }
        ZStack(alignment: .bottom) {
            Columns(columns: columns, mark: Color.clear, name: cell(0), label: cell(1).fixedSize(), pct: cell(2), time: cell(3), out: cell(4))
                .frame(width: width, height: HudGeometry.headHeight - 1)
                .frame(maxHeight: .infinity, alignment: .top)
            Rectangle().fill(palette.hairline).frame(width: width, height: 1)
        }
        .accessibilityElement(children: .combine)
    }
}

struct DataRowView: View {
    let columns: RowColumns
    let row: DataRow
    @ObservedObject var store: AppStore
    let palette: Palette
    let fill: Color?

    var body: some View {
        let now = store.nowMs
        let config = store.config
        let lang = store.lang
        let tone = toneOf(row.level, row.resetSeenAt, now)
        let span = spanOf(row.window)
        let shows = hasOutlook(row.window)
        let outlook = liveOutlook(row.outlook, row.runsOutAt, now)
        let urgent = shows && isUrgent(row.outlook, row.runsOutAt, row.urgentAt, now)
        let shown = shownPercent(row.percent, config.display)
        let title = rowTitle(lang, row, config.display, config.resetFormat, now, blocked: store.snapshots[row.provider]?.blockedBy)
        let markColor = row.stale ? palette.text2 : (palette.tone(tone) ?? palette.span(span))
        let outColor: Color = urgent ? palette.danger : (shows && outlook == .runsOut ? palette.warn : (shows && outlook == .exhausted ? palette.blocked : palette.text2))
        let outWeight: Font.Weight = urgent || (shows && outlook == .exhausted) ? .bold : (shows && outlook == .runsOut ? .medium : .regular)
        let barWidth = HudGeometry.width - 2 * HudGeometry.pad(native: store.native) - 18 - 6
        let pctText = formatPercent(shown)
        let timeText = rowTime(lang, row, config.resetFormat, now)
        let outText = shows ? outlookCell(lang, row.outlook, row.runsOutAt, now) : ""
        ZStack(alignment: .topLeading) {
            if let fill {
                RoundedRectangle(cornerRadius: HudGeometry.innerRadius(native: store.native), style: .continuous).fill(fill)
            }
            Columns(
                columns: columns,
                mark: Group {
                    if tone != .normal {
                        GlyphView(glyph: Glyph(tone))
                    } else if row.stale && !row.cont {
                        GlyphView(glyph: .stale)
                    } else {
                        Circle().frame(width: 6, height: 6)
                    }
                }.foregroundStyle(markColor),
                name: HStack(spacing: 2) {
                    Text(row.cont ? "" : row.name).font(HudFont.swiftUI(12, .medium)).truncationMode(.tail)
                    if row.recommendedNext && !row.cont {
                        GlyphView(glyph: .star).fixedSize()
                    }
                }.foregroundStyle(palette.text),
                label: Text(row.label).font(HudFont.swiftUI(11, .semibold)).foregroundStyle(palette.span(span)),
                pct: Text(pctText).font(HudFont.swiftUI(13, .semibold)).foregroundStyle(palette.tone(tone) ?? palette.text),
                time: Text(timeText).font(HudFont.swiftUI(11)).foregroundStyle(palette.text2),
                out: HStack(spacing: 2) {
                    if urgent { GlyphView(glyph: .urgent) }
                    if shows { Text(outText).font(HudFont.swiftUI(11, outWeight)) }
                }.foregroundStyle(outColor)
            )
            .frame(height: HudGeometry.rowHeight - 5)
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: 1.5).fill(palette.track)
                RoundedRectangle(cornerRadius: 1.5)
                    .fill(palette.fill(tone, span))
                    .frame(width: barWidth * shown / 100)
                    .animation(store.accessibility.reduceMotion ? nil : .easeOut(duration: 0.2), value: shown)
            }
            .frame(width: barWidth, height: 3)
            .clipShape(RoundedRectangle(cornerRadius: 1.5))
            .offset(x: 18, y: HudGeometry.rowHeight - 5)
            if let pace = shownPaceMark(row.paceExpectedPercent, config.display) {
                ZStack {
                    RoundedRectangle(cornerRadius: 1.5).fill(palette.surfaceSolid).frame(width: 3, height: 6)
                    RoundedRectangle(cornerRadius: 1).fill(palette.text).frame(width: 2, height: 5)
                }
                .frame(width: 3, height: 6)
                .offset(x: 18 + barWidth * pace / 100 - 1.5, y: HudGeometry.rowHeight - 6.5)
                .allowsHitTesting(false)
            }
        }
        .monospacedDigit()
        .saturation(row.stale && !store.theme.contrast ? 0.25 : 1)
        .alertEdge(row.alert.map(palette.alert), radius: HudGeometry.innerRadius(native: store.native))
        .help(title)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
    }
}

struct NoteRowView: View {
    let columns: RowColumns
    let row: NoteRow
    @ObservedObject var store: AppStore
    let palette: Palette
    let fill: Color?

    var body: some View {
        let title = noteTitle(store.lang, row)
        ZStack(alignment: .topLeading) {
            if let fill {
                RoundedRectangle(cornerRadius: HudGeometry.innerRadius(native: store.native), style: .continuous).fill(fill)
            }
            HStack(spacing: 4) {
                GlyphView(glyph: .note).foregroundStyle(palette.text2).frame(width: 10, height: 10)
                Text(row.name).font(HudFont.swiftUI(12, .medium)).foregroundStyle(palette.text)
                    .truncationMode(.tail).frame(width: columns.name, alignment: .leading)
                Text(store.t(row.reason)).font(HudFont.swiftUI(11)).foregroundStyle(palette.text2)
                    .truncationMode(.tail).frame(maxWidth: .infinity, alignment: .leading)
            }
            .lineLimit(1)
            .padding(.leading, 4)
            .padding(.trailing, 6)
            .frame(height: HudGeometry.rowHeight)
        }
        .alertEdge(row.alert.map(palette.alert), radius: HudGeometry.innerRadius(native: store.native))
        .help(title)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
    }
}

struct HintRow: View {
    let text: String
    let palette: Palette
    let hovered: Bool
    let native: Bool

    var body: some View {
        ZStack(alignment: .leading) {
            if hovered {
                RoundedRectangle(cornerRadius: HudGeometry.innerRadius(native: native), style: .continuous).fill(palette.hover)
            }
            Text(text).font(HudFont.swiftUI(11)).foregroundStyle(palette.text2).lineLimit(1).truncationMode(.tail)
                .padding(.horizontal, 6)
        }
        .accessibilityElement(children: .combine)
    }
}

struct ToolButtonStyle: ButtonStyle {
    let palette: Palette
    let hovered: Bool
    let on: Bool
    let busy: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .frame(width: HudGeometry.toolSize, height: HudGeometry.toolSize)
            .foregroundStyle(hovered || configuration.isPressed ? palette.text : (on ? palette.normal : palette.text2))
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(configuration.isPressed || busy ? palette.active : (hovered ? palette.hover : Color.clear))
            )
            .contentShape(Rectangle())
    }
}

struct BandView: View {
    @ObservedObject var store: AppStore
    let palette: Palette
    let actions: HudActions
    let side: Side

    var body: some View {
        let native = store.native
        let tools: [(Glyph, String, () -> Void)] = [
            (.quit, "tray.quit", actions.quit),
            (.pin, "ui.pin", actions.togglePin),
            (.pill, "ui.pill", actions.collapse),
            (.hide, "ui.hide.menubar", actions.hide),
            (.refresh, "ui.refresh", actions.refresh),
            (.settings, "ui.settings", actions.settings),
        ]
        ZStack(alignment: side == .below ? .topTrailing : .bottomTrailing) {
            if native {
                Text(updatedText(store.lang, store.orderedSnapshots, store.nowMs))
                    .font(HudFont.swiftUI(10))
                    .foregroundStyle(palette.text2)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                    .padding(.leading, 8)
            }
            HStack(spacing: HudGeometry.toolGap) {
                ForEach(Array(tools.enumerated()), id: \.offset) { index, tool in
                    let busy = tool.0 == .refresh && store.refreshing
                    let label = store.t(tool.0 == .refresh ? refreshKey(busy) : tool.1)
                    Button(action: tool.2) {
                        if busy {
                            BusyGlyph(still: store.accessibility.reduceMotion)
                        } else {
                            GlyphView(glyph: tool.0)
                        }
                    }
                        .buttonStyle(ToolButtonStyle(palette: palette, hovered: !busy && store.hover == .tool(index), on: tool.0 == .pin && store.config.pinned, busy: busy))
                        .disabled(busy)
                        .help(label)
                        .accessibilityLabel(label)
                        .accessibilityValue(tool.0 == .pin ? (store.config.pinned ? "1" : "0") : "")
                        .padding(.trailing, tool.0 == .quit ? HudGeometry.quitSpacing : 0)
                }
            }
            .padding(HudGeometry.toolbarPad)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous).fill(native ? Color.clear : palette.surface)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(native ? Color.clear : palette.hairline, lineWidth: 1)
            )
            .padding(side == .below ? .top : .bottom, 2)
            .accessibilityElement(children: .contain)
            .transition(.opacity)
        }
        .frame(width: HudGeometry.width, height: Placement.band, alignment: side == .below ? .topTrailing : .bottomTrailing)
    }
}

struct PillView: View {
    @ObservedObject var store: AppStore
    let palette: Palette
    let actions: HudActions

    var body: some View {
        let layout = PillLayout.make(store, room: actions.room())
        let shown = Array(layout.items.prefix(layout.visible))
        let title = ([store.t("ui.expand")] + layout.items.map(\.title)).joined(separator: " · ")
        let overlay = store.pressed ? palette.active : (store.hover == .pill ? palette.hover : Color.clear)
        HStack(spacing: HudGeometry.pillGap) {
            if layout.placeholder {
                Text("—").foregroundStyle(palette.text2)
            }
            ForEach(Array(shown.enumerated()), id: \.offset) { index, item in
                if index > 0 { separator }
                PillItemView(item: item, palette: palette, contrast: store.theme.contrast)
            }
            if layout.hidden > 0 {
                separator
                Text("+\(layout.hidden)").foregroundStyle(palette.text2)
            }
        }
        .font(Font(HudFont.pill))
        .lineLimit(1)
        .fixedSize()
        .padding(.horizontal, HudGeometry.pillPad)
        .frame(width: layout.width, height: HudGeometry.pillHeight, alignment: .leading)
        .background(Capsule().fill(palette.surface))
        .overlay(Capsule().fill(overlay))
        .overlay(Capsule().strokeBorder(store.native ? Color.clear : palette.hairline, lineWidth: 1))
        .overlay {
            if let alert = alertOf(buildRows(Array(store.snapshots.values), store.providers)) {
                Capsule().strokeBorder(palette.alert(alert), lineWidth: 1.5)
            }
        }
        .clipShape(Capsule())
        .contentShape(Capsule())
        .gesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .global)
                .onChanged { _ in actions.dragChanged() }
                .onEnded { _ in
                    if !actions.dragEnded() { actions.expand() }
                }
        )
        .help(title)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { actions.expand() }
    }

    private var separator: some View {
        Rectangle().fill(palette.text2).frame(width: HudGeometry.pillSep, height: 12)
    }
}

struct PillItemView: View {
    let item: PillItem
    let palette: Palette
    let contrast: Bool

    var body: some View {
        let color = item.tone.map { palette.tone($0) ?? palette.text } ?? palette.text2
        HStack(spacing: HudGeometry.pillIconGap) {
            if let tone = item.tone, tone != .normal {
                GlyphView(glyph: Glyph(tone))
            }
            if let span = item.span {
                let rest = String(item.text.dropFirst(item.short.count))
                if item.tone == .normal {
                    Text(item.short).foregroundStyle(palette.span(span)) + Text(rest)
                } else {
                    Text(item.short) + Text(rest)
                }
            } else {
                Text(item.text)
            }
            if item.urgent {
                GlyphView(glyph: .urgent).foregroundStyle(palette.danger)
            }
        }
        .foregroundStyle(color)
        .saturation(item.stale && !contrast ? 0.25 : 1)
    }
}
