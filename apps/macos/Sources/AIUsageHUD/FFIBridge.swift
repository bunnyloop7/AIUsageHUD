import AIUsageHUDCore
import AppKit
import CAiusageFFI

final class BridgeBox {
    var handler: ((String) -> Void)?
}

private let hubCallback: AiusageCallback = { userdata, json in
    guard let userdata, let json else { return }
    let body = String(cString: json)
    let box = Unmanaged<BridgeBox>.fromOpaque(userdata).takeUnretainedValue()
    DispatchQueue.main.async { box.handler?(body) }
}

enum PowerCause {
    case sleep, lock, display

    var code: UInt8 {
        switch self {
        case .sleep: return UInt8(AIUSAGE_CAUSE_SLEEP)
        case .lock: return UInt8(AIUSAGE_CAUSE_LOCK)
        case .display: return UInt8(AIUSAGE_CAUSE_DISPLAY)
        }
    }
}

final class FFIBridge {
    private var hub: OpaquePointer?
    private let box = BridgeBox()
    private var retained: Unmanaged<BridgeBox>?

    static var compatible: Bool {
        aiusage_abi_version() == UInt32(AIUSAGE_ABI_VERSION)
    }

    init?(onEvent: @escaping (String) -> Void) {
        guard Self.compatible else { return nil }
        box.handler = onEvent
        let unmanaged = Unmanaged.passRetained(box)
        guard let created = aiusage_hub_create(nil, hubCallback, unmanaged.toOpaque()) else {
            box.handler = nil
            unmanaged.release()
            return nil
        }
        hub = created
        retained = unmanaged
    }

    deinit {
        shutdown()
    }

    private func take(_ pointer: UnsafeMutablePointer<CChar>?) -> String? {
        guard let pointer else { return nil }
        defer { aiusage_string_free(pointer) }
        return String(cString: pointer)
    }

    func state() -> HubStatePayload? {
        guard let hub, let json = take(aiusage_hub_state_json(hub)) else { return nil }
        return try? JSONDecoder().decode(HubStatePayload.self, from: Data(json.utf8))
    }

    func patch(_ fields: [String: Any]) -> PatchResult {
        guard let hub else { return PatchResult(ok: false, error: "the usage hub is not running") }
        guard JSONSerialization.isValidJSONObject(fields),
              let data = try? JSONSerialization.data(withJSONObject: fields),
              let body = String(data: data, encoding: .utf8)
        else { return PatchResult(ok: false, error: "the change could not be encoded") }
        let reply = body.withCString { take(aiusage_hub_patch_config(hub, $0)) }
        guard let reply, let result = try? JSONDecoder().decode(PatchResult.self, from: Data(reply.utf8)) else {
            return PatchResult(ok: false, error: "the usage hub did not answer")
        }
        return result
    }

    func rememberPosition(_ key: String, right: Double, top: Double) {
        guard let hub else { return }
        key.withCString { aiusage_hub_remember_position(hub, $0, right, top) }
    }

    func resetPosition(_ key: String) {
        guard let hub else { return }
        key.withCString { aiusage_hub_reset_position(hub, $0) }
    }

    func setPill(_ pill: Bool) {
        guard let hub else { return }
        aiusage_hub_set_pill(hub, pill)
    }

    func refresh() {
        guard let hub else { return }
        aiusage_hub_refresh(hub)
    }

    func retry(_ provider: String) {
        guard let hub else { return }
        provider.withCString { aiusage_hub_retry(hub, $0) }
    }

    func summary(provider: String, lang: Lang) -> String? {
        guard let hub else { return nil }
        return provider.withCString { name in
            lang.rawValue.withCString { code in take(aiusage_hub_summary(hub, name, code)) }
        }
    }

    func login(provider: String) -> (ok: Bool, error: String?) {
        guard let hub else { return (false, "the usage hub is not running") }
        let reply = provider.withCString { take(aiusage_hub_login(hub, $0)) }
        guard let reply,
              let object = try? JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any]
        else { return (false, "the usage hub did not answer") }
        if object["ok"] as? Bool == true { return (true, nil) }
        return (false, object["error"] as? String ?? "sign-in could not start")
    }

    func setPower(_ cause: PowerCause, _ on: Bool) {
        guard let hub else { return }
        aiusage_hub_set_power(hub, cause.code, on)
    }

    func shutdown() {
        guard let hub else { return }
        self.hub = nil
        aiusage_hub_destroy(hub)
        box.handler = nil
        retained?.release()
        retained = nil
    }

    static func renderDonutImage(percent: Double?, badge: Bool = false) -> NSImage {
        let side = Int(AIUSAGE_DONUT_SIZE)
        var rgba = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = rgba.withUnsafeMutableBufferPointer { aiusage_render_donut(percent ?? -1, $0.baseAddress, $0.count) }
        let size = NSSize(width: 16, height: 16)
        if drawn && badge { punchBadge(&rgba, side: side) }
        guard drawn,
              let provider = CGDataProvider(data: Data(rgba) as CFData),
              let cg = CGImage(
                  width: side,
                  height: side,
                  bitsPerComponent: 8,
                  bitsPerPixel: 32,
                  bytesPerRow: side * 4,
                  space: CGColorSpaceCreateDeviceRGB(),
                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                  provider: provider,
                  decode: nil,
                  shouldInterpolate: true,
                  intent: .defaultIntent
              )
        else {
            let empty = NSImage(size: size)
            empty.isTemplate = true
            return empty
        }
        let image = NSImage(cgImage: cg, size: size)
        image.isTemplate = true
        return image
    }
}
