import Foundation

public struct Hotkey: Equatable, Sendable {
    public var keyCode: UInt32
    public var carbonModifiers: UInt32

    public init(keyCode: UInt32, carbonModifiers: UInt32) {
        self.keyCode = keyCode
        self.carbonModifiers = carbonModifiers
    }
}

public enum ShortcutParser {
    public static let command: UInt32 = 1 << 8
    public static let shift: UInt32 = 1 << 9
    public static let option: UInt32 = 1 << 11
    public static let control: UInt32 = 1 << 12

    private static let modifiers: [String: UInt32] = [
        "CTRL": control, "CONTROL": control,
        "ALT": option, "OPTION": option,
        "SHIFT": shift,
        "CMD": command, "COMMAND": command, "SUPER": command, "META": command,
        "CMDORCTRL": command, "CMDORCONTROL": command, "COMMANDORCTRL": command, "COMMANDORCONTROL": command,
    ]

    private static let keys: [(name: String, code: UInt32, aliases: [String])] = [
        ("A", 0x00, ["KEYA"]), ("S", 0x01, ["KEYS"]), ("D", 0x02, ["KEYD"]), ("F", 0x03, ["KEYF"]),
        ("H", 0x04, ["KEYH"]), ("G", 0x05, ["KEYG"]), ("Z", 0x06, ["KEYZ"]), ("X", 0x07, ["KEYX"]),
        ("C", 0x08, ["KEYC"]), ("V", 0x09, ["KEYV"]), ("B", 0x0B, ["KEYB"]), ("Q", 0x0C, ["KEYQ"]),
        ("W", 0x0D, ["KEYW"]), ("E", 0x0E, ["KEYE"]), ("R", 0x0F, ["KEYR"]), ("Y", 0x10, ["KEYY"]),
        ("T", 0x11, ["KEYT"]), ("1", 0x12, ["DIGIT1"]), ("2", 0x13, ["DIGIT2"]), ("3", 0x14, ["DIGIT3"]),
        ("4", 0x15, ["DIGIT4"]), ("6", 0x16, ["DIGIT6"]), ("5", 0x17, ["DIGIT5"]), ("Equal", 0x18, ["="]),
        ("9", 0x19, ["DIGIT9"]), ("7", 0x1A, ["DIGIT7"]), ("Minus", 0x1B, ["-"]), ("8", 0x1C, ["DIGIT8"]),
        ("0", 0x1D, ["DIGIT0"]), ("BracketRight", 0x1E, ["]"]), ("O", 0x1F, ["KEYO"]), ("U", 0x20, ["KEYU"]),
        ("BracketLeft", 0x21, ["["]), ("I", 0x22, ["KEYI"]), ("P", 0x23, ["KEYP"]), ("Enter", 0x24, ["RETURN"]),
        ("L", 0x25, ["KEYL"]), ("J", 0x26, ["KEYJ"]), ("Quote", 0x27, ["'"]), ("K", 0x28, ["KEYK"]),
        ("Semicolon", 0x29, [";"]), ("Backslash", 0x2A, ["\\"]), ("Comma", 0x2B, [","]), ("Slash", 0x2C, ["/"]),
        ("N", 0x2D, ["KEYN"]), ("M", 0x2E, ["KEYM"]), ("Period", 0x2F, ["."]), ("Tab", 0x30, []),
        ("Space", 0x31, []), ("Backquote", 0x32, ["`"]), ("Backspace", 0x33, []), ("Escape", 0x35, ["ESC"]),
        ("NumpadDecimal", 0x41, []), ("NumpadMultiply", 0x43, []), ("NumpadAdd", 0x45, []),
        ("NumpadDivide", 0x4B, []), ("NumpadEnter", 0x4C, []), ("NumpadSubtract", 0x4E, []),
        ("NumpadEqual", 0x51, []), ("Numpad0", 0x52, []), ("Numpad1", 0x53, []), ("Numpad2", 0x54, []),
        ("Numpad3", 0x55, []), ("Numpad4", 0x56, []), ("Numpad5", 0x57, []), ("Numpad6", 0x58, []),
        ("Numpad7", 0x59, []), ("Numpad8", 0x5B, []), ("Numpad9", 0x5C, []),
        ("F5", 0x60, []), ("F6", 0x61, []), ("F7", 0x62, []), ("F3", 0x63, []), ("F8", 0x64, []),
        ("F9", 0x65, []), ("F11", 0x67, []), ("F13", 0x69, []), ("F16", 0x6A, []), ("F14", 0x6B, []),
        ("F10", 0x6D, []), ("F12", 0x6F, []), ("F15", 0x71, []), ("Insert", 0x72, ["HELP"]),
        ("Home", 0x73, []), ("PageUp", 0x74, []), ("Delete", 0x75, []), ("F4", 0x76, []), ("End", 0x77, []),
        ("F2", 0x78, []), ("PageDown", 0x79, []), ("F1", 0x7A, []), ("ArrowLeft", 0x7B, ["LEFT"]),
        ("ArrowRight", 0x7C, ["RIGHT"]), ("ArrowDown", 0x7D, ["DOWN"]), ("ArrowUp", 0x7E, ["UP"]),
        ("F17", 0x40, []), ("F18", 0x4F, []), ("F19", 0x50, []), ("F20", 0x5A, []),
    ]

    private static let byName: [String: UInt32] = {
        var map: [String: UInt32] = [:]
        for key in keys {
            map[key.name.uppercased()] = key.code
            for alias in key.aliases { map[alias] = key.code }
        }
        return map
    }()

    private static let nameOf: [UInt32: String] = {
        var map: [UInt32: String] = [:]
        for key in keys { map[key.code] = key.name }
        return map
    }()

    private static let modifierCodes: Set<UInt16> = [0x36, 0x37, 0x38, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F]

    public static func parse(_ shortcut: String) -> Hotkey? {
        let tokens = shortcut.split(separator: "+", omittingEmptySubsequences: false)
            .map { $0.trimmingCharacters(in: .whitespaces).uppercased() }
        guard let last = tokens.last, tokens.count <= 5, !tokens.contains(where: \.isEmpty) else { return nil }
        var mods: UInt32 = 0
        for token in tokens.dropLast() {
            guard let mod = modifiers[token], mods & mod == 0 else { return nil }
            mods |= mod
        }
        guard let code = byName[last] else { return nil }
        return Hotkey(keyCode: code, carbonModifiers: mods)
    }

    public static func isValid(_ shortcut: String) -> Bool {
        parse(shortcut) != nil
    }

    public static func format(keyCode: UInt16, control: Bool, option: Bool, shift: Bool, command: Bool) -> String? {
        guard !modifierCodes.contains(keyCode), let key = nameOf[UInt32(keyCode)] else { return nil }
        var parts: [String] = []
        if control { parts.append("Ctrl") }
        if option { parts.append("Option") }
        if shift { parts.append("Shift") }
        if command { parts.append("Cmd") }
        guard !parts.isEmpty else { return nil }
        return (parts + [key]).joined(separator: "+")
    }

    public static let escapeKeyCode: UInt16 = 0x35
}
