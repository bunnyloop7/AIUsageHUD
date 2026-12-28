import Foundation

enum Autostart {
    static let label = "AIUsageHUD"

    static var plistURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/LaunchAgents", isDirectory: true)
            .appendingPathComponent("\(label).plist")
    }

    static func isEnabled() -> Bool? {
        let path = plistURL.path
        let manager = FileManager.default
        if manager.fileExists(atPath: path) { return true }
        let dir = plistURL.deletingLastPathComponent().path
        return !manager.fileExists(atPath: dir) || manager.isReadableFile(atPath: dir) ? false : nil
    }

    static func set(_ enabled: Bool) throws {
        let url = plistURL
        guard enabled else {
            if FileManager.default.fileExists(atPath: url.path) {
                try FileManager.default.removeItem(at: url)
            }
            return
        }
        guard let program = Bundle.main.executablePath else {
            throw CocoaError(.fileNoSuchFile)
        }
        let plist: [String: Any] = [
            "Label": label,
            "ProgramArguments": [program],
            "RunAtLoad": true,
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url, options: .atomic)
    }
}
