import Foundation

public enum AlertKind: String, Codable, Sendable {
    case limit, recovered

    public init(from decoder: Decoder) throws {
        self = AlertKind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .limit
    }
}

public enum NotifyMode: String, Codable, CaseIterable, Sendable {
    case off, whenHidden, always

    public init(from decoder: Decoder) throws {
        self = NotifyMode(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .off
    }
}

public struct QuietHours: Codable, Equatable, Sendable {
    public var start: String
    public var end: String

    public init(start: String, end: String) {
        self.start = start
        self.end = end
    }

    public static let standard = QuietHours(start: "22:00", end: "07:00")

    public var patch: [String: Any] { ["start": start, "end": end] }
}

public enum QuietEdge: Sendable {
    case start, end
}

public enum QuietEdit: Equatable, Sendable {
    case next(QuietHours)
    case same
    case invalid
}

private func clockMinutes(_ value: String) -> Int? {
    let parts = value.split(separator: ":", omittingEmptySubsequences: false)
    guard parts.count == 2, parts.allSatisfy({ $0.count == 2 && $0.allSatisfy { ("0"..."9").contains($0) } }),
          let hour = Int(parts[0]), let minute = Int(parts[1]), hour < 24, minute < 60
    else { return nil }
    return hour * 60 + minute
}

public func clockDate(_ value: String) -> Date {
    Date(timeIntervalSinceReferenceDate: Double((clockMinutes(value) ?? 0) * 60))
}

public func clockText(_ date: Date) -> String {
    let day = 24 * 60
    let minutes = (Int((date.timeIntervalSinceReferenceDate / 60).rounded(.down)) % day + day) % day
    return String(format: "%02d:%02d", minutes / 60, minutes % 60)
}

public func quietEdit(_ current: QuietHours, _ edge: QuietEdge, _ value: String) -> QuietEdit {
    guard clockMinutes(value) != nil else { return .invalid }
    var next = current
    switch edge {
    case .start: next.start = value
    case .end: next.end = value
    }
    return next.start == next.end ? .same : .next(next)
}

public func alertNote(_ lang: Lang, _ alert: AlertKind?) -> String {
    alert.map { text(lang, "alert.\($0.rawValue)") } ?? ""
}

private func strongest(_ alerts: [AlertKind]) -> AlertKind? {
    alerts.contains(.limit) ? .limit : alerts.first
}

public func alertOf(_ rows: [Row]) -> AlertKind? {
    strongest(rows.compactMap(\.alert))
}

public func badgeOf(_ snaps: [Snapshot]) -> AlertKind? {
    strongest(snaps.compactMap(\.alert))
}

public func punchBadge(_ rgba: inout [UInt8], side: Int) {
    let dot = 6.0, clear = 9.0, samples = 4
    let cx = Double(side) - 7, cy = 7.0
    let total = Double(samples * samples)
    for i in 0..<(rgba.count / 4) {
        let x = i % side, y = i / side
        var inside = 0.0, outside = 0.0
        for sy in 0..<samples {
            for sx in 0..<samples {
                let dx = Double(x) + (Double(sx) + 0.5) / Double(samples) - cx
                let dy = Double(y) + (Double(sy) + 0.5) / Double(samples) - cy
                let r = hypot(dx, dy)
                if r <= dot { inside += 1 } else if r > clear { outside += 1 }
            }
        }
        if outside == total { continue }
        let alpha = inside / total * 255 + outside / total * Double(rgba[i * 4 + 3])
        for c in 0..<3 { rgba[i * 4 + c] = 0 }
        rgba[i * 4 + 3] = UInt8(min(255, alpha.rounded()))
    }
}

public struct NoticeText: Codable, Equatable, Sendable {
    public var title: String
    public var body: String
}

public protocol NoticeSink: AnyObject {
    func authorize()
    func post(title: String, body: String)
}

public struct Notices {
    private let sink: NoticeSink?

    public init(sink: NoticeSink? = nil) {
        self.sink = sink
    }

    public func chose(_ fields: [String: Any], before: NotifyMode, after: NotifyMode) {
        if fields["notifications"] != nil && before == .off && after != .off { sink?.authorize() }
    }

    public func deliver(_ event: HubEventPayload, _ lang: Lang, hudVisible: Bool) {
        guard event.kind == "notify", let notice = event.notice?[lang.rawValue],
              !(event.onlyHidden == true && hudVisible)
        else { return }
        sink?.post(title: notice.title, body: notice.body)
    }
}

public func canNotify(bundleIdentifier: String?, bundlePath: String, environment: [String: String]) -> Bool {
    environment["AIUSAGEHUD_FIXTURE"] == nil && bundleIdentifier?.isEmpty == false && bundlePath.hasSuffix(".app")
}
