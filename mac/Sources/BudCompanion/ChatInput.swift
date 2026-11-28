import AppKit
import SwiftUI

@MainActor
struct ChatInput: View {
    let title: String
    @Binding var text: String
    let focus: FocusState<Bool>.Binding
    let submit: () -> Void
    var onPasteImage: ((Data) -> Bool)? = nil

    var body: some View {
        TextField(title, text: $text, axis: .vertical)
            .textFieldStyle(.plain)
            .focused(focus)
            .onSubmit { submit() }
            .submitScope()
            .background {
                ChatInputShortcuts(focus: focus, submit: submit, paste: onPasteImage)
            }
    }
}

enum ChatInputReturn: Equatable {
    case submit, newline

    static func action(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> Self? {
        guard keyCode == 36 || keyCode == 76 else { return nil }
        return modifiers.intersection([.shift, .option]).isEmpty ? .submit : .newline
    }

    @MainActor
    func perform(in editor: NSTextView?, submit: () -> Void) {
        switch self {
        case .newline: editor?.insertNewlineIgnoringFieldEditor(nil)
        case .submit: submit()
        }
    }
}

private struct ChatInputShortcuts: NSViewRepresentable {
    let focus: FocusState<Bool>.Binding
    let submit: () -> Void
    let paste: ((Data) -> Bool)?

    func makeNSView(context: Context) -> Monitor { Monitor() }

    func updateNSView(_ view: Monitor, context: Context) {
        view.handle = { event, window in
            guard focus.wrappedValue else { return false }
            let modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift])
            if let action = ChatInputReturn.action(keyCode: event.keyCode, modifiers: modifiers) {
                let editor = window.firstResponder as? NSTextView
                if action == .newline || (modifiers.contains(.command) && editor?.hasMarkedText() != true) {
                    action.perform(in: editor, submit: submit)
                    return true
                }
            }
            if modifiers == .command, event.charactersIgnoringModifiers?.lowercased() == "v",
               let paste, let png = DraftAttachment.clipboardPNG(from: .general) {
                return paste(png)
            }
            return false
        }
    }

    final class Monitor: NSView {
        var handle: ((NSEvent, NSWindow) -> Bool)?
        private var eventMonitor: Any?

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            if let eventMonitor {
                NSEvent.removeMonitor(eventMonitor)
                self.eventMonitor = nil
            }
            super.viewWillMove(toWindow: newWindow)
            guard newWindow != nil else { return }
            eventMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window, event.window === window, window.isKeyWindow,
                      handle?(event, window) == true else { return event }
                return nil
            }
        }
    }
}
