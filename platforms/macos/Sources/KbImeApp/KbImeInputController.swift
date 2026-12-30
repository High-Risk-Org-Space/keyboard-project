import AppKit
import Carbon.HIToolbox
import CKbFfi
import InputMethodKit

@objc(KbImeInputController)
public final class KbImeInputController: IMKInputController {
    private let bridge = KbEngineBridge()
    private let candidatePanel = CandidatePanel()
    private weak var activeClient: (IMKTextInput & NSObjectProtocol)?

    public override init!(server: IMKServer!, delegate: Any!, client inputClient: Any!) {
        super.init(server: server, delegate: delegate, client: inputClient)
        candidatePanel.onSelectCandidate = { [weak self] index in
            guard let self, let client = self.activeClient else { return }
            let result = self.bridge.selectCandidate(at: index)
            self.apply(result: result, to: client)
        }
    }

    public override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        activeClient = sender as? (IMKTextInput & NSObjectProtocol)
        bridge.setSensitive(IsSecureEventInputEnabled())
    }

    public override func deactivateServer(_ sender: Any!) {
        bridge.reset()
        bridge.saveUserData()
        candidatePanel.orderOut(nil)
        activeClient = nil
        super.deactivateServer(sender)
    }

    public override func commitComposition(_ sender: Any!) {
        guard let client = (sender as? (IMKTextInput & NSObjectProtocol)) ?? activeClient else {
            return
        }
        let result = bridge.commitRaw()
        apply(result: result, to: client)
        super.commitComposition(sender)
    }

    public override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event,
              let client = (sender as? (IMKTextInput & NSObjectProtocol)) ?? activeClient else {
            return false
        }
        activeClient = client
        bridge.setSensitive(IsSecureEventInputEnabled())

        switch event.type {
        case .flagsChanged:
            let result = bridge.handleFlagsChanged(modifierFlags: event.modifierFlags)
            if result.consumed {
                apply(result: result, to: client)
            }
            return false

        case .keyDown:
            let result = bridge.handleKeyDown(
                keyCode: event.keyCode,
                characters: event.characters,
                modifierFlags: event.modifierFlags
            )
            if result.consumed {
                apply(result: result, to: client)
                return true
            }
            return false

        default:
            return false
        }
    }

    private func apply(result: EngineResult, to client: IMKTextInput) {
        if let commit = result.commitText, !commit.isEmpty {
            client.insertText(
                commit,
                replacementRange: NSRange(location: NSNotFound, length: NSNotFound)
            )
        }

        if let preedit = result.preeditText, !preedit.isEmpty {
            let attrs = mark(
                forStyle: kTSMHiliteSelectedRawText,
                at: NSRange(location: 0, length: preedit.utf16.count)
            ) as? [NSAttributedString.Key: Any] ?? [:]
            let attrStr = NSAttributedString(string: preedit, attributes: attrs)
            let cursorLoc = min(Int(result.preeditCursor), preedit.utf16.count)
            client.setMarkedText(
                attrStr,
                selectionRange: NSRange(location: cursorLoc, length: 0),
                replacementRange: NSRange(location: NSNotFound, length: NSNotFound)
            )
        } else {
            client.setMarkedText(
                "",
                selectionRange: NSRange(location: 0, length: 0),
                replacementRange: NSRange(location: NSNotFound, length: NSNotFound)
            )
        }

        var caretRect = NSRect(x: 200, y: 400, width: 1, height: 20)
        _ = client.attributes(forCharacterIndex: 0, lineHeightRectangle: &caretRect)
        candidatePanel.update(result: result, caretRect: caretRect)
    }
}
