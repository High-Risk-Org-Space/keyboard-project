import AppKit
import Carbon.HIToolbox
import CKbFfi
import Foundation

public struct CandidateModel: Equatable {
    public let text: String
    public let reading: String
    public let comment: String
    public let score: Float
    public let kind: UInt8
}

public struct EngineResult: Equatable {
    public let consumed: Bool
    public let commitText: String?
    public let preeditText: String?
    public let preeditCursor: UInt32
    public let candidates: [CandidateModel]
    public let highlightedIndex: Int
    public let mode: KbInputMode

    public static let empty = EngineResult(
        consumed: false,
        commitText: nil,
        preeditText: nil,
        preeditCursor: 0,
        candidates: [],
        highlightedIndex: 0,
        mode: KB_MODE_ZH
    )
}

/// Safe Swift wrapper around `KbEngine*` (`kb_ime.h`).
public final class KbEngineBridge {
    private var engine: OpaquePointer?
    private var shiftPressedSolo = false
    private var shiftWasDown = false

    /// `UserDefaults` key (boolean) toggling the on-device heuristic reranker.
    /// Enable with `defaults write <bundle-id> enableRerank -bool true`. Default: off.
    public static let enableRerankDefaultsKey = "enableRerank"

    /// Reads the opt-in reranker flag from `defaults`; missing key => false (off).
    public static func rerankEnabled(in defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: enableRerankDefaultsKey)
    }

    public init(
        dictPath: String? = nil,
        userDbPath: String? = nil,
        maxCandidates: Int = 9,
        enableRerank: Bool = KbEngineBridge.rerankEnabled()
    ) {
        var config = kb_engine_default_config()
        config.max_candidates = maxCandidates
        config.enable_rerank = enableRerank
        config.enable_learning = (userDbPath != nil)

        let resolvedUserDb = userDbPath ?? Self.defaultUserDbPath()
        config.enable_learning = (resolvedUserDb != nil)

        func createEngine(dictPtr: UnsafePointer<CChar>?, dbPtr: UnsafePointer<CChar>?) -> OpaquePointer? {
            config.dict_path = dictPtr
            config.user_db_path = dbPtr
            return kb_engine_new(&config)
        }

        if let dictPath, let dbPath = resolvedUserDb {
            self.engine = dictPath.withCString { dPtr in
                dbPath.withCString { uPtr in createEngine(dictPtr: dPtr, dbPtr: uPtr) }
            }
        } else if let dictPath {
            self.engine = dictPath.withCString { dPtr in
                createEngine(dictPtr: dPtr, dbPtr: nil)
            }
        } else if let dbPath = resolvedUserDb {
            self.engine = dbPath.withCString { uPtr in
                createEngine(dictPtr: nil, dbPtr: uPtr)
            }
        } else {
            self.engine = createEngine(dictPtr: nil, dbPtr: nil)
        }
    }

    deinit {
        if let engine {
            _ = kb_engine_save_user_data(engine)
            kb_engine_free(engine)
        }
    }

    public static func defaultUserDbPath() -> String? {
        guard let appSupport = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        ).first else {
            return nil
        }
        let dir = appSupport.appendingPathComponent("KbIme", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("user_learning.kbl").path
    }

    /// True when the underlying Rust engine was created successfully.
    public var isEngineReady: Bool { engine != nil }

    public var currentMode: KbInputMode {
        guard let engine else { return KB_MODE_ZH }
        return kb_engine_get_mode(engine)
    }

    public func setSensitive(_ sensitive: Bool) {
        guard let engine else { return }
        kb_engine_set_sensitive(engine, sensitive)
    }

    public func reset() {
        shiftPressedSolo = false
        shiftWasDown = false
        guard let engine else { return }
        kb_engine_reset(engine)
    }

    public func saveUserData() {
        guard let engine else { return }
        _ = kb_engine_save_user_data(engine)
    }

    public func selectCandidate(at index: Int) -> EngineResult {
        guard let engine, index >= 0 else { return .empty }
        return convertOutput(kb_engine_select_candidate(engine, index))
    }

    public func commitRaw() -> EngineResult {
        guard let engine else { return .empty }
        return convertOutput(kb_engine_commit_raw(engine))
    }

    /// Handles macOS `flagsChanged` for solo-Shift EN/ZH toggle.
    public func handleFlagsChanged(modifierFlags: NSEvent.ModifierFlags) -> EngineResult {
        guard let engine else { return .empty }
        let shiftDown = modifierFlags.contains(.shift)
        let otherMods = !modifierFlags.intersection([.control, .option, .command]).isEmpty

        if shiftDown && !shiftWasDown {
            shiftWasDown = true
            shiftPressedSolo = !otherMods
            var ev = KbKeyEvent(
                key_code: KB_KEY_SHIFT.rawValue,
                codepoint: 0,
                modifiers: translateModifiers(modifierFlags),
                is_press: true
            )
            return convertOutput(kb_engine_process_key(engine, &ev))
        }

        if !shiftDown && shiftWasDown {
            shiftWasDown = false
            let wasSolo = shiftPressedSolo
            shiftPressedSolo = false
            guard wasSolo else { return .empty }
            var ev = KbKeyEvent(
                key_code: KB_KEY_SHIFT.rawValue,
                codepoint: 0,
                modifiers: translateModifiers(modifierFlags),
                is_press: false
            )
            return convertOutput(kb_engine_process_key(engine, &ev))
        }

        if otherMods {
            shiftPressedSolo = false
        }
        return .empty
    }

    public func handleKeyDown(
        keyCode: UInt16,
        characters: String?,
        modifierFlags: NSEvent.ModifierFlags
    ) -> EngineResult {
        guard let engine else { return .empty }
        shiftPressedSolo = false

        // Do not intercept Command/Control shortcuts.
        if modifierFlags.contains(.command) || modifierFlags.contains(.control) {
            return .empty
        }

        let mapped = Self.mapKeyCode(keyCode)
        var codepoint: UInt32 = 0
        if mapped == KB_KEY_SPACE.rawValue {
            codepoint = 0x20
        } else if mapped == KB_KEY_NONE.rawValue,
                  let scalar = characters?.unicodeScalars.first {
            codepoint = scalar.value
        }

        var ev = KbKeyEvent(
            key_code: mapped,
            codepoint: codepoint,
            modifiers: translateModifiers(modifierFlags),
            is_press: true
        )
        return convertOutput(kb_engine_process_key(engine, &ev))
    }

    public static func mapKeyCode(_ keyCode: UInt16) -> UInt32 {
        switch Int(keyCode) {
        case kVK_Delete:        return KB_KEY_BACKSPACE.rawValue
        case kVK_Tab:           return KB_KEY_TAB.rawValue
        case kVK_Return:        return KB_KEY_ENTER.rawValue
        case kVK_ANSI_KeypadEnter: return KB_KEY_ENTER.rawValue
        case kVK_Escape:        return KB_KEY_ESCAPE.rawValue
        case kVK_Space:         return KB_KEY_SPACE.rawValue
        case kVK_PageUp:        return KB_KEY_PAGE_UP.rawValue
        case kVK_PageDown:      return KB_KEY_PAGE_DOWN.rawValue
        case kVK_LeftArrow:     return KB_KEY_LEFT.rawValue
        case kVK_UpArrow:       return KB_KEY_UP.rawValue
        case kVK_RightArrow:    return KB_KEY_RIGHT.rawValue
        case kVK_DownArrow:     return KB_KEY_DOWN.rawValue
        case kVK_ForwardDelete: return KB_KEY_DELETE.rawValue
        case kVK_Shift, kVK_RightShift: return KB_KEY_SHIFT.rawValue
        default:                return KB_KEY_NONE.rawValue
        }
    }

    private func translateModifiers(_ flags: NSEvent.ModifierFlags) -> UInt32 {
        var mask: UInt32 = KB_MOD_NONE.rawValue
        if flags.contains(.shift) { mask |= KB_MOD_SHIFT.rawValue }
        if flags.contains(.control) { mask |= KB_MOD_CTRL.rawValue }
        if flags.contains(.option) { mask |= KB_MOD_ALT.rawValue }
        if flags.contains(.command) { mask |= KB_MOD_META.rawValue }
        return mask
    }

    private func convertOutput(_ rawPtr: UnsafeMutablePointer<KbEngineOutput>?) -> EngineResult {
        guard let rawPtr else { return .empty }
        defer { kb_engine_output_free(rawPtr) }
        let raw = rawPtr.pointee

        let commit = raw.commit_text.map { String(cString: $0) }
        let preedit = raw.preedit_text.map { String(cString: $0) }

        var cands: [CandidateModel] = []
        if let base = raw.candidates, raw.candidate_count > 0 {
            cands.reserveCapacity(raw.candidate_count)
            for i in 0..<raw.candidate_count {
                let c = base[i]
                cands.append(CandidateModel(
                    text: c.text.map { String(cString: $0) } ?? "",
                    reading: c.reading.map { String(cString: $0) } ?? "",
                    comment: c.comment.map { String(cString: $0) } ?? "",
                    score: c.score,
                    kind: c.kind
                ))
            }
        }

        return EngineResult(
            consumed: raw.consumed,
            commitText: commit,
            preeditText: preedit,
            preeditCursor: raw.preedit_cursor,
            candidates: cands,
            highlightedIndex: raw.highlighted_index,
            mode: raw.mode
        )
    }
}
