import AIUsageHUDCore
import Carbon

private let hotKeyHandler: EventHandlerUPP = { _, _, userData in
    guard let userData else { return OSStatus(eventNotHandledErr) }
    let hotKey = Unmanaged<GlobalHotKey>.fromOpaque(userData).takeUnretainedValue()
    DispatchQueue.main.async { hotKey.onPress?() }
    return noErr
}

final class GlobalHotKey {
    var onPress: (() -> Void)?
    private var ref: EventHotKeyRef?
    private var handler: EventHandlerRef?
    private static let signature: OSType = 0x4149_5548

    init() {
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), hotKeyHandler, 1, &spec, Unmanaged.passUnretained(self).toOpaque(), &handler)
    }

    func register(_ shortcut: String?) -> String? {
        unregister()
        guard let shortcut else { return nil }
        guard let key = ShortcutParser.parse(shortcut) else { return "\(shortcut) (unsupported key)" }
        var next: EventHotKeyRef?
        let status = RegisterEventHotKey(
            key.keyCode,
            key.carbonModifiers,
            EventHotKeyID(signature: Self.signature, id: 1),
            GetApplicationEventTarget(),
            0,
            &next
        )
        guard status == noErr, let next else {
            return status == eventHotKeyExistsErr ? "\(shortcut) is already registered" : "\(shortcut) (OSStatus \(status))"
        }
        ref = next
        return nil
    }

    func unregister() {
        if let ref { UnregisterEventHotKey(ref) }
        ref = nil
    }

    func shutdown() {
        unregister()
        if let handler { RemoveEventHandler(handler) }
        handler = nil
        onPress = nil
    }
}
