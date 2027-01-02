import Testing
@testable import AIUsageHUDCore

@Test func parsesTauriShortcutStrings() {
    let control = ShortcutParser.control, option = ShortcutParser.option
    let shift = ShortcutParser.shift, command = ShortcutParser.command
    #expect(ShortcutParser.parse("Ctrl+Alt+U") == Hotkey(keyCode: 0x20, carbonModifiers: control | option))
    #expect(ShortcutParser.parse("Ctrl+Option+U") == ShortcutParser.parse("Ctrl+Alt+U"))
    #expect(ShortcutParser.parse("CmdOrCtrl+Shift+F12") == Hotkey(keyCode: 0x6F, carbonModifiers: command | shift))
    #expect(ShortcutParser.parse("Option+Shift+A") == Hotkey(keyCode: 0x00, carbonModifiers: option | shift))
    #expect(ShortcutParser.parse(" ctrl + shift + k ") == Hotkey(keyCode: 0x28, carbonModifiers: control | shift))
    #expect(ShortcutParser.parse("Super+Digit1") == Hotkey(keyCode: 0x12, carbonModifiers: command))
    #expect(ShortcutParser.parse("Cmd+KeyQ") == Hotkey(keyCode: 0x0C, carbonModifiers: command))
    #expect(ShortcutParser.parse("Ctrl+Space")?.keyCode == 0x31)
    #expect(ShortcutParser.parse("Ctrl+ArrowUp") == ShortcutParser.parse("Ctrl+Up"))
    #expect(ShortcutParser.parse("Ctrl+Comma")?.keyCode == 0x2B)
    #expect(ShortcutParser.parse("F5") == Hotkey(keyCode: 0x60, carbonModifiers: 0))
}

@Test func rejectsInvalidShortcuts() {
    for bad in ["", "Ctrl", "Ctrl+", "Ctrl+Nope", "Ctrl+A+B", "Ctrl+Ctrl+A", "++A", "Ctrl+F24", "Hyper+A", "Ctrl+Alt+Shift+Cmd+Ctrl+A"] {
        #expect(ShortcutParser.parse(bad) == nil, "\(bad)")
        #expect(!ShortcutParser.isValid(bad))
    }
}

@Test func formatsCapturedKeysInCanonicalOrder() {
    #expect(ShortcutParser.format(keyCode: 0x20, control: true, option: true, shift: false, command: false) == "Ctrl+Option+U")
    #expect(ShortcutParser.format(keyCode: 0x20, control: false, option: true, shift: false, command: true) == "Option+Cmd+U")
    #expect(ShortcutParser.format(keyCode: 0x04, control: true, option: false, shift: true, command: false) == "Ctrl+Shift+H")
    #expect(ShortcutParser.format(keyCode: 0x12, control: false, option: true, shift: false, command: false) == "Option+1")
    #expect(ShortcutParser.format(keyCode: 0x60, control: false, option: false, shift: false, command: true) == "Cmd+F5")
    #expect(ShortcutParser.format(keyCode: 0x7E, control: true, option: false, shift: false, command: false) == "Ctrl+ArrowUp")
    #expect(ShortcutParser.format(keyCode: 0x04, control: false, option: false, shift: false, command: false) == nil)
    #expect(ShortcutParser.format(keyCode: 0x38, control: false, option: false, shift: true, command: false) == nil)
    #expect(ShortcutParser.format(keyCode: 0x3B, control: true, option: false, shift: false, command: false) == nil)
    for code: UInt16 in [0x00, 0x12, 0x2B, 0x31, 0x6F, 0x7B] {
        let combo = ShortcutParser.format(keyCode: code, control: true, option: false, shift: true, command: false)!
        #expect(ShortcutParser.parse(combo) == Hotkey(keyCode: UInt32(code), carbonModifiers: ShortcutParser.control | ShortcutParser.shift))
    }
}
