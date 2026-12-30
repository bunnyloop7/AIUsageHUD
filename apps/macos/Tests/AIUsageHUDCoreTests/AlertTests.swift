import Foundation
import Testing
@testable import AIUsageHUDCore

private final class MockSink: NoticeSink {
    var asked = 0
    var posted: [String] = []

    func authorize() { asked += 1 }
    func post(title: String, body: String) { posted.append("\(title)|\(body)") }
}

private func stateJson(_ extra: String) -> Data {
    Data("""
    {"providers":[],"layout":"compact1Line","compactWindows":{},"display":"used","resetFormat":"countdown",\
    "appearance":"auto","highContrast":false,"contentProtection":false,"warnAt":70,"critAt":90,"language":"auto",\
    "topOffset":112,"cliPaths":{},"pinned":true,"pill":false,"positions":{}\(extra)}
    """.utf8)
}

private func notify(onlyHidden: Bool) throws -> HubEventPayload {
    try JSONDecoder().decode(HubEventPayload.self, from: Data("""
    {"kind":"notify","snapshot":null,"providers":["codex"],"snapshots":[],"onlyHidden":\(onlyHidden),\
    "notice":{"ko":{"title":"T","body":"한도"},"en":{"title":"T","body":"limit"}}}
    """.utf8))
}

private func alerted(_ provider: String, _ alert: AlertKind?) -> Snapshot {
    Snapshot(provider: provider, name: provider, headline: head(provider, "Xx", 95), alert: alert)
}

@Test func configWithoutAlertKeysKeepsNotificationsOff() throws {
    let old = try JSONDecoder().decode(Config.self, from: stateJson(""))
    #expect(old.notifications == .off && old.quietHours == nil)
    let set = try JSONDecoder().decode(
        Config.self,
        from: stateJson(#","notifications":"whenHidden","quietHours":{"start":"22:00","end":"07:00"}"#)
    )
    #expect(set.notifications == .whenHidden)
    #expect(set.quietHours == QuietHours(start: "22:00", end: "07:00"))
    let unknown = try JSONDecoder().decode(Config.self, from: stateJson(#","notifications":"loud","quietHours":null"#))
    #expect(unknown.notifications == .off && unknown.quietHours == nil)
}

@Test func alertsReachRowsPillAndMenuBar() throws {
    _ = stringsLoaded
    let decoded = try JSONDecoder().decode(
        Snapshot.self,
        from: Data(#"{"provider":"codex","status":"ok","installed":true,"stale":false,"alert":"recovered"}"#.utf8)
    )
    #expect(decoded.alert == .recovered)
    let snaps = [alerted("claude", .recovered), alerted("codex", .limit), alerted("kiro", nil)]
    let rows = buildRows(snaps, order)
    #expect(rows.map(\.alert) == [.recovered, .limit, nil])
    #expect(alertOf(rows) == .limit)
    #expect(alertOf([rows[0], rows[2]]) == .recovered)
    #expect(alertOf([rows[2]]) == nil)
    #expect(badgeOf(snaps) == .limit)
    #expect(badgeOf([snaps[0]]) == .recovered)
    #expect(badgeOf([snaps[2]]) == nil)
    let note = buildRows([Snapshot(provider: "kiro", status: "error", alert: .limit)], order)
    #expect(note[0].alert == .limit)
    #expect(noteTitle(.en, note[0].note!).contains(alertNote(.en, .limit)))

    let pill = pillItems(.en, rows, .used, 0)
    #expect(pill.map(\.alert) == [.recovered, .limit, nil])
    #expect(pill[1].title.contains("click to dismiss"))
    #expect(!pill[2].title.contains("click to dismiss"))
    #expect(rowTitle(.ko, rows[1].data!, .used, .countdown, 0).contains("위험 기준에 도달함"))
    #expect(alertNote(.en, nil) == "")
    #expect(traySummary(.en, snaps).tip == "AIUsageHUD\nclaude 5h 95% · reset\ncodex 5h 95% · limit warning\nkiro 5h 95%")
}

@Test func badgeDotSitsOnAClearRingInTheTopRightCorner() {
    let side = 32
    var rgba = [UInt8](repeating: 200, count: side * side * 4)
    punchBadge(&rgba, side: side)
    let alpha = { (x: Int, y: Int) in rgba[(y * side + x) * 4 + 3] }
    #expect(alpha(25, 6) == 255)
    #expect(alpha(17, 6) == 0)
    #expect(alpha(3, 16) == 200)
    #expect(alpha(16, 28) == 200)
}

@Test func quietHoursEditsNeedDistinctValidTimes() {
    let base = QuietHours(start: "22:00", end: "07:00")
    #expect(QuietHours.standard == base)
    #expect(quietEdit(base, .start, "23:30") == .next(QuietHours(start: "23:30", end: "07:00")))
    #expect(quietEdit(base, .end, "22:00") == .same)
    #expect(quietEdit(base, .end, "7:00") == .invalid)
    #expect(quietEdit(base, .end, "24:00") == .invalid)
    #expect(clockText(clockDate("00:05")) == "00:05")
    #expect(clockText(clockDate("23:59")) == "23:59")
}

@Test func permissionIsAskedOnlyWhenTheUserTurnsNotificationsOn() {
    let sink = MockSink()
    let notices = Notices(sink: sink)
    notices.chose(["pinned": true], before: .off, after: .always)
    notices.chose(["notifications": "off"], before: .always, after: .off)
    notices.chose(["notifications": "always"], before: .whenHidden, after: .always)
    notices.chose(["notifications": "always"], before: .off, after: .off)
    #expect(sink.asked == 0)
    notices.chose(["notifications": "whenHidden"], before: .off, after: .whenHidden)
    #expect(sink.asked == 1)
}

@Test func noticesFollowTheEventAndTheHud() throws {
    let sink = MockSink()
    let notices = Notices(sink: sink)
    let hidden = try notify(onlyHidden: true)
    notices.deliver(hidden, .en, hudVisible: true)
    #expect(sink.posted.isEmpty)
    notices.deliver(hidden, .en, hudVisible: false)
    notices.deliver(try notify(onlyHidden: false), .ko, hudVisible: true)
    #expect(sink.posted == ["T|limit", "T|한도"])
    #expect(sink.asked == 0)
    Notices().deliver(hidden, .en, hudVisible: false)
}

@Test func notificationsNeedAnAppBundleAndNoTestData() {
    #expect(canNotify(bundleIdentifier: "a.b", bundlePath: "/x/Y.app", environment: [:]))
    #expect(!canNotify(bundleIdentifier: nil, bundlePath: "/x/Y.app", environment: [:]))
    #expect(!canNotify(bundleIdentifier: "a.b", bundlePath: "/x/debug", environment: [:]))
    #expect(!canNotify(bundleIdentifier: "a.b", bundlePath: "/x/Y.app", environment: ["AIUSAGEHUD_FIXTURE": "f.json"]))
}
