import AppKit
import Testing
@testable import BudCompanion

@MainActor
struct ChatInputTests {
    @Test(arguments: [UInt16(36), 76], [NSEvent.ModifierFlags.shift, .option])
    func modifiedReturnInsertsAtTheNativeSelection(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) throws {
        let editor = NSTextView()
        editor.string = "🐶First replace this Last"
        editor.setSelectedRange((editor.string as NSString).range(of: " replace this "))
        let action = try #require(ChatInputReturn.action(keyCode: keyCode, modifiers: modifiers))
        action.perform(in: editor) { Issue.record("Newline must not submit") }

        #expect(editor.string == "🐶First\nLast")
        #expect(editor.selectedRange() == NSRange(location: 8, length: 0))
    }

    @Test(arguments: [NSEvent.ModifierFlags(), .command])
    func plainAndCommandReturnSubmit(modifiers: NSEvent.ModifierFlags) throws {
        let editor = NSTextView()
        editor.string = "Draft"
        var count = 0
        let action = try #require(ChatInputReturn.action(keyCode: 36, modifiers: modifiers))
        action.perform(in: editor) { count += 1 }

        #expect(count == 1)
        #expect(editor.string == "Draft")
    }
}
