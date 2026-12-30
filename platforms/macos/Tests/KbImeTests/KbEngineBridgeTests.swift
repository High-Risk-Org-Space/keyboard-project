import AppKit
import Carbon.HIToolbox
import CKbFfi
import XCTest
@testable import KbImeApp

final class KbEngineBridgeTests: XCTestCase {
    func testKeyCodeMapping() {
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_Delete)), KB_KEY_BACKSPACE.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_Return)), KB_KEY_ENTER.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_Space)), KB_KEY_SPACE.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_Escape)), KB_KEY_ESCAPE.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_Tab)), KB_KEY_TAB.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_LeftArrow)), KB_KEY_LEFT.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_RightArrow)), KB_KEY_RIGHT.rawValue)
        XCTAssertEqual(KbEngineBridge.mapKeyCode(UInt16(kVK_ANSI_A)), KB_KEY_NONE.rawValue)
    }

    func testThemeCompliance() {
        // Signature color #99aebb (153, 174, 187)
        XCTAssertEqual(CandidateTheme.accentRed, 153.0 / 255.0, accuracy: 0.0001)
        XCTAssertEqual(CandidateTheme.accentGreen, 174.0 / 255.0, accuracy: 0.0001)
        XCTAssertEqual(CandidateTheme.accentBlue, 187.0 / 255.0, accuracy: 0.0001)

        // Desktop minimum font size >= 14pt
        XCTAssertGreaterThanOrEqual(CandidateTheme.minimumFontSize, 14.0)
        XCTAssertGreaterThanOrEqual(CandidateTheme.candidateFontSize, 14.0)
        XCTAssertGreaterThanOrEqual(CandidateTheme.preeditFontSize, 14.0)
    }

    func testEnableRerankDefaultsOffAndBridgeCreates() {
        XCTAssertFalse(kb_engine_default_config().enable_rerank)

        let suite = "kb-ime-test-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        XCTAssertFalse(KbEngineBridge.rerankEnabled(in: defaults), "unset key must mean off")
        defaults.set(true, forKey: KbEngineBridge.enableRerankDefaultsKey)
        XCTAssertTrue(KbEngineBridge.rerankEnabled(in: defaults))

        XCTAssertTrue(KbEngineBridge(enableRerank: false).isEngineReady)
        XCTAssertTrue(KbEngineBridge(enableRerank: true).isEngineReady)
    }
}
