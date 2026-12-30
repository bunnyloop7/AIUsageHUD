import AIUsageHUDCore
import Foundation
import UserNotifications

final class SystemNotifier: NSObject, NoticeSink, UNUserNotificationCenterDelegate {
    var onOpen: (@MainActor () -> Void)?
    private let center: UNUserNotificationCenter

    override private init() {
        center = .current()
        super.init()
        center.delegate = self
    }

    static func available() -> SystemNotifier? {
        let bundle = Bundle.main
        guard canNotify(
            bundleIdentifier: bundle.bundleIdentifier,
            bundlePath: bundle.bundlePath,
            environment: ProcessInfo.processInfo.environment
        ) else { return nil }
        return SystemNotifier()
    }

    func authorize() {
        center.requestAuthorization(options: [.alert]) { _, error in
            if let error { NSLog("notifications are unavailable: %@", error.localizedDescription) }
        }
    }

    func post(title: String, body: String) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)) { error in
            if let error { NSLog("the notification could not be sent: %@", error.localizedDescription) }
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list])
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier {
            let open = onOpen
            DispatchQueue.main.async { open?() }
        }
        completionHandler()
    }
}
