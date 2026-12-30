#ifndef KB_IME_ENGINE_HPP
#define KB_IME_ENGINE_HPP

#include "kb_ime_adapter.hpp"

#include <fcitx/addonfactory.h>
#include <fcitx/addonmanager.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/instance.h>

#include <memory>
#include <string>
#include <vector>

namespace kb_ime::linux_host {

class KbImeEngine final : public fcitx::InputMethodEngineV2 {
public:
    explicit KbImeEngine(fcitx::Instance* instance);
    ~KbImeEngine() override = default;

    std::vector<fcitx::InputMethodEntry> listInputMethods() override;

    void activate(const fcitx::InputMethodEntry& entry,
                  fcitx::InputContextEvent& event) override;
    void deactivate(const fcitx::InputMethodEntry& entry,
                    fcitx::InputContextEvent& event) override;
    void reset(const fcitx::InputMethodEntry& entry,
               fcitx::InputContextEvent& event) override;
    void keyEvent(const fcitx::InputMethodEntry& entry,
                  fcitx::KeyEvent& keyEvent) override;

    std::string subMode(const fcitx::InputMethodEntry& entry,
                        fcitx::InputContext& inputContext) override;

    void applyOutput(fcitx::InputContext* ic, const AdapterOutput& out);
    KbImeAdapter& adapter() { return *adapter_; }

private:
    static uint32_t translateModifiers(const fcitx::Key& key);
    static std::string resolveDictPath();
    static std::string resolveUserDataDir();
    static std::string resolveUserDbPath();
    static std::string resolveSettingsPath();

    fcitx::Instance* instance_;
    std::unique_ptr<KbImeAdapter> adapter_;
};

class KbImeEngineFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance* create(fcitx::AddonManager* manager) override {
        return new KbImeEngine(manager->instance());
    }
};

} // namespace kb_ime::linux_host

#endif // KB_IME_ENGINE_HPP
