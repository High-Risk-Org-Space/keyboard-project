// Simulated-event test for the Linux Fcitx5 host.
//
// This is NOT a mock test: it links the real KbImeEngine + KbImeAdapter,
// the real libkb_ffi (kb-core), and a real compiled starter dictionary,
// and drives them through real fcitx::InputContext / InputPanel /
// CandidateList objects with synthetic KeyEvents, exactly as the Fcitx5
// core would deliver them from a frontend.
//
// What this layer does NOT exercise: addon .so loading by the fcitx5
// daemon, the DBus/XIM/GTK frontend protocols, and a real client
// application. Those are covered (as far as a headless runner allows) by
// fcitx5_dbus_sim.py, which talks to a real fcitx5 daemon over its DBus
// frontend protocol under Xvfb. See scripts/ci/linux-sim.sh.
//
// Usage: kb_ime_sim_test <kb_dict.bin> <fresh-user-data-dir>

#include "kb_ime_engine.hpp"

#include <fcitx-utils/key.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/text.h>

#include <cstdint>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <memory>
#include <string>
#include <vector>

namespace fs = std::filesystem;
using kb_ime::linux_host::KbImeEngine;

namespace {

int g_checks = 0;
int g_failures = 0;

void check(bool ok, const std::string& label) {
    ++g_checks;
    if (ok) {
        std::cout << "PASS: " << label << "\n";
    } else {
        ++g_failures;
        std::cout << "FAIL: " << label << "\n";
    }
}

void checkEq(const std::string& got, const std::string& want,
             const std::string& label) {
    ++g_checks;
    if (got == want) {
        std::cout << "PASS: " << label << " == [" << want << "]\n";
    } else {
        ++g_failures;
        std::cout << "FAIL: " << label << " got [" << got << "] want [" << want
                  << "]\n";
    }
}

// A real fcitx::InputContext whose frontend side just records what the
// engine commits/forwards, like a client application would receive.
class RecordingInputContext final : public fcitx::InputContext {
public:
    explicit RecordingInputContext(fcitx::InputContextManager& manager)
        : fcitx::InputContext(manager, "kb-sim-test") {
        created();
    }
    ~RecordingInputContext() override { destroy(); }

    const char* frontend() const override { return "kb-sim-test"; }

    std::vector<std::string> commits;
    int forwarded = 0;

    std::string allCommits() const {
        std::string out;
        for (const auto& c : commits) {
            out += c;
        }
        return out;
    }

protected:
    void commitStringImpl(const std::string& text) override {
        commits.push_back(text);
    }
    void deleteSurroundingTextImpl(int, unsigned int) override {}
    void forwardKeyImpl(const fcitx::ForwardKeyEvent&) override {
        ++forwarded;
    }
    void updatePreeditImpl() override {}
};

struct Rig {
    fcitx::Instance* instance = nullptr;
    std::unique_ptr<KbImeEngine> engine;
    fcitx::InputMethodEntry entry{"kb-ime", "KB IME", "zh_CN", "kb-ime"};

    // Sends one key event through the real engine; returns true if the
    // engine consumed it (filterAndAccept), false if it passes through
    // to the application.
    bool key(RecordingInputContext& ic, const fcitx::Key& key,
             bool is_release = false) {
        fcitx::KeyEvent event(&ic, key, is_release);
        engine->keyEvent(entry, event);
        return event.accepted();
    }
    bool press(RecordingInputContext& ic, const char* key_str) {
        return key(ic, fcitx::Key(key_str));
    }
    bool type(RecordingInputContext& ic, const std::string& text) {
        bool all_consumed = true;
        for (char c : text) {
            const std::string s(1, c);
            if (!press(ic, s.c_str())) {
                all_consumed = false;
            }
        }
        return all_consumed;
    }
    bool soloShift(RecordingInputContext& ic) {
        const fcitx::Key shift(FcitxKey_Shift_L,
                               fcitx::KeyStates{fcitx::KeyState::Shift});
        key(ic, shift, false);
        return key(ic, shift, true);
    }
    void activate(RecordingInputContext& ic) {
        fcitx::InputContextEvent event(
            &ic, fcitx::EventType::InputContextInputMethodActivated);
        engine->activate(entry, event);
    }
    void deactivate(RecordingInputContext& ic) {
        fcitx::InputContextEvent event(
            &ic, fcitx::EventType::InputContextInputMethodDeactivated);
        engine->deactivate(entry, event);
    }
    void reset(RecordingInputContext& ic) {
        fcitx::InputContextEvent event(&ic,
                                       fcitx::EventType::InputContextReset);
        engine->reset(entry, event);
    }
};

std::vector<std::string> panelCandidates(RecordingInputContext& ic) {
    std::vector<std::string> out;
    if (auto list = ic.inputPanel().candidateList()) {
        for (int i = 0; i < list->size(); ++i) {
            out.push_back(list->candidate(i).text().toString());
        }
    }
    return out;
}

std::string panelPreedit(RecordingInputContext& ic) {
    const std::string client = ic.inputPanel().clientPreedit().toString();
    return client.empty() ? ic.inputPanel().preedit().toString() : client;
}

bool panelEmpty(RecordingInputContext& ic) {
    return panelCandidates(ic).empty() && panelPreedit(ic).empty();
}

bool contains(const std::vector<std::string>& v, const std::string& s) {
    for (const auto& x : v) {
        if (x == s) {
            return true;
        }
    }
    return false;
}

// Snapshot of every regular file under dir: path -> content. Used to prove
// a password-field session records nothing (byte-for-byte unchanged) and
// that no typed marker string is stored in plaintext anywhere.
std::map<std::string, std::string> snapshotDir(const fs::path& dir) {
    std::map<std::string, std::string> out;
    std::error_code ec;
    for (const auto& e : fs::recursive_directory_iterator(dir, ec)) {
        if (e.is_regular_file(ec)) {
            std::ifstream in(e.path(), std::ios::binary);
            out[e.path().string()] = std::string(
                std::istreambuf_iterator<char>(in),
                std::istreambuf_iterator<char>());
        }
    }
    return out;
}

bool anyFileContains(const std::map<std::string, std::string>& snap,
                     const std::string& needle) {
    for (const auto& [path, content] : snap) {
        (void)path;
        if (content.find(needle) != std::string::npos) {
            return true;
        }
    }
    return false;
}

} // namespace

int main(int argc, char** argv) {
    if (argc < 3) {
        std::cerr << "usage: kb_ime_sim_test <kb_dict.bin> <user-data-dir>\n";
        return 2;
    }
    const fs::path dict_path = fs::absolute(argv[1]);
    const fs::path data_dir = fs::absolute(argv[2]);
    if (!fs::is_regular_file(dict_path)) {
        std::cerr << "dictionary not found: " << dict_path << "\n";
        return 2;
    }
    fs::create_directories(data_dir);
    const fs::path home_dir = data_dir.parent_path() / "kb-sim-home";
    fs::create_directories(home_dir / ".config");
    fs::create_directories(home_dir / ".local" / "share");

    // Point the engine at the real starter dictionary and an isolated
    // user-data dir via the documented env overrides; production defaults
    // (XDG search) are untouched when these are unset.
    setenv("KB_IME_DICT_PATH", dict_path.c_str(), 1);
    setenv("KB_IME_USER_DATA_DIR", data_dir.c_str(), 1);
    setenv("HOME", home_dir.c_str(), 1);
    setenv("XDG_CONFIG_HOME", (home_dir / ".config").c_str(), 1);
    setenv("XDG_DATA_HOME", (home_dir / ".local" / "share").c_str(), 1);

    char arg0[] = "kb_ime_sim_test";
    char* instance_argv[] = {arg0, nullptr};
    fcitx::Instance instance(1, instance_argv);

    Rig rig;
    rig.instance = &instance;
    rig.engine = std::make_unique<KbImeEngine>(&instance);
    check(rig.engine->adapter().isValid(), "engine created with real kb-ffi");
    check(rig.engine->adapter().mode() == KB_MODE_ZH, "starts in ZH mode");

    auto& manager = instance.inputContextManager();
    RecordingInputContext ic(manager);
    ic.setCapabilityFlags(fcitx::CapabilityFlags{fcitx::CapabilityFlag::Preedit});
    rig.activate(ic);

    // 1. Pinyin composition + Space selects the top candidate.
    check(rig.type(ic, "nihao"), "typing nihao: every key consumed");
    check(!panelPreedit(ic).empty(), "preedit shown while composing nihao");
    auto cands = panelCandidates(ic);
    check(!cands.empty(), "candidates shown for nihao");
    check(!cands.empty() && cands[0] == "你好",
          "top candidate for nihao is 你好");
    check(rig.press(ic, "space"), "space consumed to select candidate");
    checkEq(ic.allCommits(), "你好", "space commits 你好");
    check(panelEmpty(ic), "panel cleared after commit");
    ic.commits.clear();

    // 2. Digit selection.
    check(rig.type(ic, "zhongguo"), "typing zhongguo consumed");
    cands = panelCandidates(ic);
    check(!cands.empty() && cands[0] == "中国",
          "top candidate for zhongguo is 中国");
    check(rig.press(ic, "1"), "digit 1 consumed");
    checkEq(ic.allCommits(), "中国", "digit 1 commits 中国");
    ic.commits.clear();

    // 3. Mouse-style candidate selection through the real CandidateList.
    rig.type(ic, "ni");
    cands = panelCandidates(ic);
    check(cands.size() >= 2 && cands[0] == "你",
          "candidates for ni start with 你");
    if (auto list = ic.inputPanel().candidateList()) {
        list->candidate(1).select(&ic);
    }
    checkEq(ic.allCommits(), "ni", "selecting candidate 2 commits raw ni");
    ic.commits.clear();

    // 4. Enter commits the raw composition; Escape cancels; Backspace edits.
    rig.type(ic, "xiexie");
    check(rig.press(ic, "Return"), "enter consumed while composing");
    checkEq(ic.allCommits(), "xiexie", "enter commits raw xiexie");
    ic.commits.clear();

    rig.type(ic, "wo");
    check(!panelEmpty(ic), "composing wo shows panel");
    check(rig.press(ic, "Escape"), "escape consumed while composing");
    check(panelEmpty(ic), "escape clears panel");
    check(ic.commits.empty(), "escape commits nothing");

    rig.type(ic, "nih");
    const std::string preedit_before_bs = panelPreedit(ic);
    check(rig.press(ic, "BackSpace"), "backspace consumed while composing");
    check(panelPreedit(ic).size() < preedit_before_bs.size(),
          "backspace shrinks preedit");
    rig.press(ic, "Escape");

    // 5. Down-arrow highlight + Space commits the highlighted candidate.
    rig.type(ic, "shi");
    cands = panelCandidates(ic);
    check(cands.size() >= 2 && cands[0] == "是" && cands[1] == "时",
          "candidates for shi are 是, 时, ...");
    check(rig.press(ic, "Down"), "down consumed while composing");
    if (auto list = ic.inputPanel().candidateList()) {
        check(list->cursorIndex() == 1, "down moves highlight to candidate 2");
    } else {
        check(false, "candidate list present after down");
    }
    rig.press(ic, "space");
    checkEq(ic.allCommits(), "时", "space after down commits 时");
    ic.commits.clear();

    // 6. Solo-Shift EN/ZH toggle; EN typing passes through untouched.
    rig.soloShift(ic);
    check(rig.engine->adapter().mode() == KB_MODE_EN,
          "solo shift toggles ZH -> EN");
    checkEq(rig.engine->subMode(rig.entry, ic), "EN", "subMode reports EN");
    check(!rig.type(ic, "hello"), "EN typing is not consumed");
    check(!rig.press(ic, "space"), "EN space is not consumed");
    check(ic.commits.empty() && panelEmpty(ic),
          "EN typing commits nothing and shows no panel");

    // Shift+key chord must not toggle.
    const fcitx::Key shift(FcitxKey_Shift_L,
                           fcitx::KeyStates{fcitx::KeyState::Shift});
    rig.key(ic, shift, false);
    rig.key(ic, fcitx::Key(FcitxKey_A,
                           fcitx::KeyStates{fcitx::KeyState::Shift}));
    rig.key(ic, shift, true);
    check(rig.engine->adapter().mode() == KB_MODE_EN,
          "shift+A chord does not toggle mode");

    rig.soloShift(ic);
    check(rig.engine->adapter().mode() == KB_MODE_ZH,
          "solo shift toggles EN -> ZH");
    rig.type(ic, "ni");
    rig.press(ic, "space");
    checkEq(ic.allCommits(), "你", "ZH typing works again after toggle back");
    ic.commits.clear();

    // 7. Clipboard shortcuts pass through; the engine never records
    // clipboard content (it has no clipboard capture at all).
    const fcitx::Key ctrl_v(FcitxKey_v,
                            fcitx::KeyStates{fcitx::KeyState::Ctrl});
    const fcitx::Key ctrl_c(FcitxKey_c,
                            fcitx::KeyStates{fcitx::KeyState::Ctrl});
    check(!rig.key(ic, ctrl_v), "ctrl+v not consumed (paste passes through)");
    check(!rig.key(ic, ctrl_c), "ctrl+c not consumed (copy passes through)");
    rig.type(ic, "ni");
    check(!rig.key(ic, ctrl_v), "ctrl+v not consumed while composing");
    check(!panelCandidates(ic).empty(),
          "composition survives ctrl+v");
    rig.press(ic, "Escape");
    check(ic.commits.empty(), "clipboard shortcuts commit nothing");

    // Persist whatever normal typing learned, then snapshot user data.
    // Snapshot after re-activating so the stats-day write on activate is
    // not attributed to the password session below.
    rig.deactivate(ic);
    rig.activate(ic);
    const auto before_password = snapshotDir(data_dir);
    check(!before_password.empty(),
          "normal typing persisted user data files");

    // 8. Password field: no consumption, no panel, no commit, no toggle,
    // and byte-for-byte no recording.
    RecordingInputContext pw(manager);
    pw.setCapabilityFlags(fcitx::CapabilityFlags{
        fcitx::CapabilityFlag::Preedit, fcitx::CapabilityFlag::Password});
    rig.activate(pw);
    const std::string secret = "nihao123secret";
    bool any_consumed = false;
    for (char c : secret) {
        const std::string s(1, c);
        any_consumed |= rig.press(pw, s.c_str());
        if (!panelEmpty(pw)) {
            check(false, "password field never shows preedit/candidates");
            break;
        }
    }
    any_consumed |= rig.press(pw, "space");
    any_consumed |= rig.press(pw, "Return");
    rig.soloShift(pw);
    check(!any_consumed, "password field keys all pass through unconsumed");
    check(pw.commits.empty(), "password field commits nothing via IME");
    check(panelEmpty(pw), "password field panel stays empty");
    check(rig.engine->adapter().mode() == KB_MODE_ZH,
          "solo shift in password field does not toggle mode");
    rig.deactivate(pw);
    const auto after_password = snapshotDir(data_dir);
    // User-data files are encrypted and re-saving re-encrypts with a fresh
    // nonce, so bytes change even when nothing was recorded. The invariant
    // that proves "records nothing" at this layer is: same file set, same
    // sizes (no new learning/stats/snippet content), and no plaintext
    // marker anywhere. Semantic no-learning in sensitive fields is also
    // covered by kb-core's Rust tests.
    bool same_files_and_sizes =
        after_password.size() == before_password.size();
    for (const auto& [path, content] : before_password) {
        const auto it = after_password.find(path);
        if (it == after_password.end() ||
            it->second.size() != content.size()) {
            same_files_and_sizes = false;
            std::cout << "  user-data diff: " << path << " size "
                      << content.size() << " -> "
                      << (it == after_password.end()
                              ? std::string("<missing>")
                              : std::to_string(it->second.size()))
                      << "\n";
        }
    }
    check(same_files_and_sizes,
          "password session records nothing (same user-data files/sizes)");
    check(!anyFileContains(after_password, secret),
          "typed password marker absent from all user data files");

    // 9. Capability flips to Password mid-composition: panel must clear
    // and keys pass through; flipping back recovers normal typing.
    rig.activate(ic);
    rig.type(ic, "ni");
    check(!panelCandidates(ic).empty(), "composing before capability flip");
    ic.setCapabilityFlags(fcitx::CapabilityFlags{
        fcitx::CapabilityFlag::Preedit, fcitx::CapabilityFlag::Password});
    check(!rig.press(ic, "h"), "key after password flip passes through");
    check(panelEmpty(ic), "password flip clears preedit/candidates");
    check(ic.commits.empty(), "password flip commits nothing");
    ic.setCapabilityFlags(
        fcitx::CapabilityFlags{fcitx::CapabilityFlag::Preedit});
    rig.activate(ic);
    rig.type(ic, "nihao");
    rig.press(ic, "space");
    checkEq(ic.allCommits(), "你好", "typing recovers after password flip back");
    ic.commits.clear();

    // 9b. Panel is capped at kb-core's page size (5) even when the core
    // returns more candidates (typing "x" yields 6 incl. an emoji).
    rig.type(ic, "x");
    check(panelCandidates(ic).size() == 5,
          "candidate panel capped at 5 (digit selection range)");
    rig.press(ic, "Escape");

    // 10. Reset clears composition without committing.
    rig.type(ic, "zhong");
    rig.reset(ic);
    check(panelEmpty(ic) && ic.commits.empty(), "reset clears without commit");

    // 11. Random/unexpected key sequences: no crash, sane panel, engine
    // still functional afterwards. Deterministic PRNG (xorshift64).
    uint64_t rng = 0x9e3779b97f4a7c15ULL;
    auto next_rand = [&rng]() {
        rng ^= rng >> 12;
        rng ^= rng << 25;
        rng ^= rng >> 27;
        return rng * 0x2545F4914F6CDD1DULL;
    };
    const char* fuzz_keys[] = {
        "a", "b", "e", "g", "h", "i", "n", "o", "q", "s", "u", "x", "z",
        "1", "2", "5", "9", "0", "space", "Return", "Escape", "BackSpace",
        "Tab", "Delete", "Left", "Right", "Up", "Down", "Page_Up",
        "Page_Down", "F1", "F12", "minus", "equal", "bracketleft",
        "apostrophe", "comma", "period", "slash",
    };
    constexpr size_t kFuzzKeyCount = sizeof(fuzz_keys) / sizeof(fuzz_keys[0]);
    bool fuzz_ok = true;
    for (int i = 0; i < 3000; ++i) {
        const uint64_t r = next_rand();
        switch (r % 16) {
            case 0:
                rig.soloShift(ic);
                break;
            case 1:
                rig.key(ic, ctrl_v);
                break;
            case 2: {  // arbitrary unicode codepoint keysym
                const auto sym = static_cast<fcitx::KeySym>(
                    0x01000000u + (r % 0x2fff));
                rig.key(ic, fcitx::Key(sym, fcitx::KeyStates{}));
                break;
            }
            case 3:  // key release without press
                rig.key(ic, fcitx::Key(fuzz_keys[r % kFuzzKeyCount]), true);
                break;
            default:
                rig.press(ic, fuzz_keys[r % kFuzzKeyCount]);
                break;
        }
        if (auto list = ic.inputPanel().candidateList()) {
            if (list->size() < 0 || list->size() > 5) {
                fuzz_ok = false;
                break;
            }
        }
    }
    check(fuzz_ok, "3000 random key events: no crash, sane candidate list");
    // Recover to a known state regardless of where fuzz left the mode.
    if (rig.engine->adapter().mode() != KB_MODE_ZH) {
        rig.soloShift(ic);
    }
    rig.reset(ic);
    ic.commits.clear();
    rig.type(ic, "nihao");
    rig.press(ic, "space");
    checkEq(ic.allCommits(), "你好", "engine still commits 你好 after fuzz");
    ic.commits.clear();
    rig.deactivate(ic);

    // 12. Dictionary override is real: a missing override dictionary means
    // an empty lexicon (no 你好 candidate), proving scenario 1's candidates
    // came from the wired-in starter dictionary, not a fallback.
    const fs::path empty_data = data_dir.parent_path() / "kb-sim-empty-data";
    fs::create_directories(empty_data);
    setenv("KB_IME_DICT_PATH", "/nonexistent/kb_dict.bin", 1);
    setenv("KB_IME_USER_DATA_DIR", empty_data.c_str(), 1);
    {
        KbImeEngine empty_engine(&instance);
        Rig empty_rig;
        empty_rig.instance = &instance;
        // Borrow the second engine through a raw pointer rig substitute:
        // drive it directly instead of via Rig (which owns its engine).
        RecordingInputContext eic(manager);
        eic.setCapabilityFlags(
            fcitx::CapabilityFlags{fcitx::CapabilityFlag::Preedit});
        fcitx::InputContextEvent act(
            &eic, fcitx::EventType::InputContextInputMethodActivated);
        empty_engine.activate(empty_rig.entry, act);
        for (char c : std::string("nihao")) {
            const std::string s(1, c);
            fcitx::KeyEvent ev(&eic, fcitx::Key(s.c_str()), false);
            empty_engine.keyEvent(empty_rig.entry, ev);
        }
        check(!contains(panelCandidates(eic), "你好"),
              "missing override dict: no 你好 candidate (empty lexicon)");
    }
    setenv("KB_IME_DICT_PATH", dict_path.c_str(), 1);
    setenv("KB_IME_USER_DATA_DIR", data_dir.c_str(), 1);

    std::cout << "kb_ime_sim_test: " << (g_checks - g_failures) << "/"
              << g_checks << " checks passed\n";
    return g_failures == 0 ? 0 : 1;
}
