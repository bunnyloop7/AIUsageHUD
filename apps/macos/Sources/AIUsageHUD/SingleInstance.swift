import Foundation

final class SingleInstance {
    static let showNotification = Notification.Name("com.aiusagehud.desktop.show")

    private var fd: Int32 = -1

    static var dataDir: URL {
        if let custom = ProcessInfo.processInfo.environment["AIUSAGEHUD_DATA_DIR"], !custom.isEmpty {
            return URL(fileURLWithPath: custom, isDirectory: true)
        }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/com.aiusagehud.desktop", isDirectory: true)
    }

    func acquire() -> Bool {
        let dir = Self.dataDir
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let path = dir.appendingPathComponent(".instance.lock").path
        let handle = open(path, O_CREAT | O_RDWR | O_CLOEXEC, 0o600)
        guard handle >= 0 else { return true }
        guard flock(handle, LOCK_EX | LOCK_NB) == 0 else {
            close(handle)
            return errno != EWOULDBLOCK
        }
        fd = handle
        return true
    }

    func announce() {
        DistributedNotificationCenter.default().postNotificationName(
            Self.showNotification,
            object: nil,
            userInfo: nil,
            deliverImmediately: true
        )
    }

    func release() {
        guard fd >= 0 else { return }
        flock(fd, LOCK_UN)
        close(fd)
        fd = -1
    }
}
