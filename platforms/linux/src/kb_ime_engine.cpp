#include "kb_ime_engine.hpp"

#include <fcitx-utils/key.h>
#include <fcitx-utils/standardpath.h>
#include <fcitx/inputpanel.h>
#include <fcitx/text.h>

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <utility>
#include <vector>

namespace kb_ime::linux_host {

namespace {

class KbCandidateWord final : public fcitx::CandidateWord {
public:
    KbCandidateWord(KbImeEngine* engine, size_t index, std::string text, std::string comment)
        : fcitx::CandidateWord(makeText(std::move(text), comment)),
          engine_(engine),
          index_(index) {}

private:
    // fcitx5 CandidateWord has no comment API; show the annotation (e.g.
    // snippet label) as a second, unformatted Text segment.
    static fcitx::Text makeText(std::string text, const std::string& comment) {
        fcitx::Text result(std::move(text));
        if (!comment.empty()) {
            result.append(" " + comment);
        }
        return result;
    }

public:
    void select(fcitx::InputContext* inputContext) const override {
        if (!engine_ || !inputContext) {
            return;
        }
        if (inputContext->capabilityFlags().test(
                fcitx::CapabilityFlag::Password)) {
            return;  // No candidate selection in password fields.
        }
        AdapterOutput out = engine_->adapter().selectCandidate(index_);
        engine_->applyOutput(inputContext, out);
    }

private:
    KbImeEngine* engine_;
    size_t index_;
};

class KbCandidateList final : public fcitx::CandidateList,
                              public fcitx::CursorMovableCandidateList,
                              public fcitx::PageableCandidateList {
public:
    KbCandidateList(KbImeEngine* engine,
                    const std::vector<CandidateItem>& items,
                    size_t highlighted_index) {
        words_.reserve(items.size());
        for (size_t i = 0; i < items.size(); ++i) {
            words_.push_back(std::make_unique<KbCandidateWord>(
                engine, i, items[i].text, items[i].comment));
        }
        if (!words_.empty()) {
            cursor_ = static_cast<int>(
                highlighted_index < words_.size() ? highlighted_index : 0);
        }
        setLabels();
    }

    const fcitx::Text& label(int idx) const override {
        static const fcitx::Text empty;
        if (idx < 0 || idx >= static_cast<int>(labels_.size())) {
            return empty;
        }
        return labels_[idx];
    }

    const fcitx::CandidateWord& candidate(int idx) const override {
        return *words_.at(static_cast<size_t>(idx));
    }

    int size() const override { return static_cast<int>(words_.size()); }
    int cursorIndex() const override { return cursor_; }
    fcitx::CandidateLayoutHint layoutHint() const override {
        return fcitx::CandidateLayoutHint::Horizontal;
    }

    void prevCandidate() override {
        if (words_.empty()) {
            return;
        }
        cursor_ = (cursor_ > 0) ? (cursor_ - 1) : static_cast<int>(words_.size() - 1);
    }

    void nextCandidate() override {
        if (words_.empty()) {
            return;
        }
        cursor_ = (cursor_ + 1) % static_cast<int>(words_.size());
    }

    bool hasPrev() const override { return page_ > 0; }
    bool hasNext() const override { return false; }
    void prev() override {
        if (page_ > 0) {
            --page_;
        }
    }
    void next() override {}
    bool usedNextBefore() const override { return false; }

private:
    void setLabels() {
        labels_.clear();
        labels_.reserve(words_.size());
        for (size_t i = 0; i < words_.size(); ++i) {
            labels_.emplace_back(std::to_string(i + 1) + ". ");
        }
    }

    std::vector<std::unique_ptr<fcitx::CandidateWord>> words_;
    std::vector<fcitx::Text> labels_;
    int cursor_ = -1;
    int page_ = 0;
};

} // namespace

KbImeEngine::KbImeEngine(fcitx::Instance* instance)
    : instance_(instance), adapter_(nullptr) {
    const AdapterSettings settings =
        KbImeAdapter::readSettings(resolveSettingsPath());
    const std::string data_dir = resolveUserDataDir();
    auto sibling = [&data_dir](const char* name) {
        return data_dir.empty()
                   ? std::string()
                   : (std::filesystem::path(data_dir) / name).string();
    };
    // max_candidates = 5 matches kb-core's page_size (see adapter header).
    adapter_ = std::make_unique<KbImeAdapter>(
        resolveDictPath(), sibling("user_learning.kbl"), 5,
        settings.enable_rerank, settings.fuzzy, sibling("snippets.dat"),
        sibling("stats.dat"));
}

std::vector<fcitx::InputMethodEntry> KbImeEngine::listInputMethods() {
    // Without this override the base class returns no entries and the
    // input method can never be selected (the inputmethod/*.conf file
    // alone is only honoured for OnDemand addons). Keep in sync with
    // data/kb-ime-im.conf.
    std::vector<fcitx::InputMethodEntry> entries;
    entries.emplace_back("kb-ime", "KB IME (Pinyin/EN)", "zh_CN", "kb-ime");
    entries.back().setLabel("中").setIcon("fcitx-pinyin").setConfigurable(true);
    return entries;
}

std::string KbImeEngine::resolveSettingsPath() {
    return KbImeAdapter::settingsPathFor(std::getenv("XDG_CONFIG_HOME"), std::getenv("HOME"));
}

std::string KbImeEngine::resolveDictPath() {
    // Explicit override (tests / non-standard installs). When set it is
    // honoured exclusively: a missing file means an empty lexicon rather
    // than silently falling back to some other dictionary, so automated
    // tests always know which dictionary is in use. Unset in production.
    if (const char* override_path = std::getenv("KB_IME_DICT_PATH");
        override_path && *override_path != '\0') {
        std::error_code ec;
        return std::filesystem::is_regular_file(override_path, ec)
                   ? std::string(override_path)
                   : std::string();
    }
    const auto candidates = KbImeAdapter::dictCandidatesFor(
        std::getenv("XDG_DATA_HOME"), std::getenv("HOME"),
        std::getenv("XDG_DATA_DIRS"));
    for (const auto& path : candidates) {
        std::error_code ec;
        if (std::filesystem::is_regular_file(path, ec)) {
            return path;
        }
    }
    // No dictionary found: engine starts with an empty lexicon (raw ASCII
    // echo). See README for where to install kb_dict.bin.
    return "";
}

std::string KbImeEngine::resolveUserDataDir() {
    // Explicit override (tests): user learning/snippets/stats live directly
    // in this directory instead of $XDG_DATA_HOME/kb-ime, so automated tests
    // never touch a real user's data. Must be absolute; unset in production.
    if (const char* override_dir = std::getenv("KB_IME_USER_DATA_DIR");
        override_dir && *override_dir != '\0' &&
        std::filesystem::path(override_dir).is_absolute()) {
        std::error_code ec;
        std::filesystem::create_directories(override_dir, ec);
        return override_dir;
    }
    const char* xdg_data = std::getenv("XDG_DATA_HOME");
    std::filesystem::path base;
    if (xdg_data && *xdg_data != '\0' &&
        std::filesystem::path(xdg_data).is_absolute()) {
        base = std::filesystem::path(xdg_data);
    } else if (const char* home = std::getenv("HOME");
               home && *home != '\0' &&
               std::filesystem::path(home).is_absolute()) {
        base = std::filesystem::path(home) / ".local" / "share";
    } else {
        return "";
    }
    std::filesystem::path dir = base / "kb-ime";
    std::error_code ec;
    std::filesystem::create_directories(dir, ec);
    return dir.string();
}

std::string KbImeEngine::resolveUserDbPath() {
    const std::string dir = resolveUserDataDir();
    return dir.empty()
               ? std::string()
               : (std::filesystem::path(dir) / "user_learning.kbl").string();
}

uint32_t KbImeEngine::translateModifiers(const fcitx::Key& key) {
    uint32_t mask = KB_MOD_NONE;
    const auto states = key.states();
    if (states.test(fcitx::KeyState::Shift)) {
        mask |= KB_MOD_SHIFT;
    }
    if (states.test(fcitx::KeyState::Ctrl)) {
        mask |= KB_MOD_CTRL;
    }
    if (states.test(fcitx::KeyState::Alt)) {
        mask |= KB_MOD_ALT;
    }
    if (states.test(fcitx::KeyState::Super)) {
        mask |= KB_MOD_META;
    }
    return mask;
}

void KbImeEngine::activate(const fcitx::InputMethodEntry&,
                           fcitx::InputContextEvent& event) {
    auto* ic = event.inputContext();
    if (!ic) {
        return;
    }
    const bool sensitive = ic->capabilityFlags().test(fcitx::CapabilityFlag::Password);
    adapter_->setSensitive(sensitive);
    if (sensitive) {
        // Never show a composition or candidates in a password field.
        ic->inputPanel().reset();
        ic->updatePreedit();
        ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    }
    adapter_->setCurrentDay();
}

void KbImeEngine::deactivate(const fcitx::InputMethodEntry& entry,
                             fcitx::InputContextEvent& event) {
    reset(entry, event);
    adapter_->saveUserData();
}

void KbImeEngine::reset(const fcitx::InputMethodEntry&,
                        fcitx::InputContextEvent& event) {
    adapter_->reset();
    if (auto* ic = event.inputContext()) {
        ic->inputPanel().reset();
        ic->updatePreedit();
        ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    }
}

void KbImeEngine::keyEvent(const fcitx::InputMethodEntry&,
                           fcitx::KeyEvent& keyEvent) {
    auto* ic = keyEvent.inputContext();
    if (!ic) {
        return;
    }

    const bool sensitive = ic->capabilityFlags().test(fcitx::CapabilityFlag::Password);
    adapter_->setSensitive(sensitive);
    if (sensitive) {
        // Password field: keys pass straight through to the application.
        // No composition, no preedit, no candidates, no mode toggle, and
        // (via setSensitive) no learning/snippets/stats/context recording.
        // The core engine alone would still compose and offer candidates,
        // so suppression is enforced here at the host layer.
        auto& panel = ic->inputPanel();
        if (panel.candidateList() || !panel.preedit().empty() ||
            !panel.clientPreedit().empty()) {
            panel.reset();
            ic->updatePreedit();
            ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
        }
        return;
    }

    const auto& key = keyEvent.rawKey();
    const uint32_t sym = static_cast<uint32_t>(key.sym());
    const uint32_t cp = fcitx::Key::keySymToUnicode(key.sym());
    const uint32_t mods = translateModifiers(key);
    const bool is_release = keyEvent.isRelease();

    AdapterOutput out = adapter_->handleKey(sym, cp, mods, is_release);
    if (out.consumed) {
        keyEvent.filterAndAccept();
        applyOutput(ic, out);
    }
}

void KbImeEngine::applyOutput(fcitx::InputContext* ic, const AdapterOutput& out) {
    if (!ic) {
        return;
    }
    if (ic->capabilityFlags().test(fcitx::CapabilityFlag::Password)) {
        // Defense in depth: never commit or show preedit/candidates into a
        // password field, even if capability flags flipped mid-composition.
        ic->inputPanel().reset();
        ic->updatePreedit();
        ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
        return;
    }

    if (!out.commit_text.empty()) {
        ic->commitString(out.commit_text);
    }

    auto& panel = ic->inputPanel();
    panel.reset();

    if (!out.preedit_text.empty()) {
        fcitx::Text preedit(out.preedit_text, fcitx::TextFormatFlag::Underline);
        const int cursor = static_cast<int>(out.preedit_cursor);
        preedit.setCursor(cursor);
        if (ic->capabilityFlags().test(fcitx::CapabilityFlag::Preedit)) {
            panel.setClientPreedit(preedit);
        } else {
            panel.setPreedit(preedit);
        }
    }

    if (!out.candidates.empty()) {
        // Cap the panel at kb-core's page size (5): the core can return
        // more (e.g. an emoji inserted into the page), but digit
        // selection only covers 1-5, so extra labels would be dead ends.
        constexpr size_t kMaxPanelCandidates = 5;
        const size_t shown =
            std::min(out.candidates.size(), kMaxPanelCandidates);
        const std::vector<CandidateItem> page(
            out.candidates.begin(), out.candidates.begin() + shown);
        panel.setCandidateList(std::make_unique<KbCandidateList>(
            this, page, out.highlighted_index));
    }

    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
}

std::string KbImeEngine::subMode(const fcitx::InputMethodEntry&,
                                 fcitx::InputContext&) {
    return (adapter_->mode() == KB_MODE_ZH) ? "中" : "EN";
}

} // namespace kb_ime::linux_host

FCITX_ADDON_FACTORY(kb_ime::linux_host::KbImeEngineFactory);
