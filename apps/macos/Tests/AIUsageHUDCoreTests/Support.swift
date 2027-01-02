import Foundation
@testable import AIUsageHUDCore

let repoRoot: URL = {
    var url = URL(fileURLWithPath: #filePath)
    for _ in 0..<5 { url.deleteLastPathComponent() }
    return url
}()

let stringsLoaded: Void = {
    let data = try! Data(contentsOf: repoRoot.appendingPathComponent("apps/desktop/src/strings.json"))
    Strings.table = try! JSONDecoder().decode(StringsTable.self, from: data)
}()

func fixture() -> [Snapshot] {
    _ = stringsLoaded
    let data = try! Data(contentsOf: repoRoot.appendingPathComponent("tests/fixtures/hud_snapshots.json"))
    return try! JSONDecoder().decode([Snapshot].self, from: data)
}

func utc(_ y: Int, _ mo: Int, _ d: Int, _ h: Int, _ mi: Int) -> Int64 {
    var c = DateComponents()
    (c.year, c.month, c.day, c.hour, c.minute) = (y, mo, d, h, mi)
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    return Int64(cal.date(from: c)!.timeIntervalSince1970 * 1000)
}

let order = ["claude", "codex", "antigravity", "kiro", "opencode"]
let shorts = ["claude": "Cl", "codex": "Cx", "kiro": "Ki"]

func head(_ name: String, _ short: String, _ percent: Double) -> Headline {
    Headline(name: name, short: short, percent: percent)
}
