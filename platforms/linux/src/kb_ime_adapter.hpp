#ifndef KB_IME_ADAPTER_HPP
#define KB_IME_ADAPTER_HPP

#include "kb_ime.h"

#include <cstdint>
#include <memory>
#include <string>
#include <vector>

namespace kb_ime::linux_host {

struct CandidateItem {
    std::string text;
    std::string reading;
    std::string comment;
    float score = 0.0f;
    uint8_t kind = 0;
};

struct AdapterOutput {
    bool consumed = false;
    std::string commit_text;
    std::string preedit_text;
    uint32_t preedit_cursor = 0;
    std::vector<CandidateItem> candidates;
    size_t highlighted_index = 0;
    KbInputMode mode = KB_MODE_ZH;
};

/** Parsed contents of the kb-ime settings.conf file. */
struct AdapterSettings {
    bool enable_rerank = false;
    KbFuzzyConfig fuzzy{};
};

/**
 * Pure C++17 RAII adapter around KbEngine* (kb_ime.h).
 * Handles X11/Fcitx5 keysym translation, solo-Shift EN/ZH toggle tracking,
 * sensitive-field state, and output marshaling without Fcitx5 header coupling.
 */
class KbImeAdapter {
public:
    // max_candidates defaults to 5 to match kb-core's page_size (digits 1..=5
    // select on the current page); the FFI does not expose page_size, so
    // showing more candidates than that breaks digit selection and paging.
    KbImeAdapter(const std::string& dict_path = "",
                 const std::string& user_db_path = "",
                 size_t max_candidates = 5,
                 bool enable_rerank = false,
                 KbFuzzyConfig fuzzy = {},
                 const std::string& snippet_path = "",
                 const std::string& stats_path = "");
    ~KbImeAdapter();

    KbImeAdapter(const KbImeAdapter&) = delete;
    KbImeAdapter& operator=(const KbImeAdapter&) = delete;

    bool isValid() const { return engine_ != nullptr; }

    /**
     * Translates an Fcitx5/X11 key event into a KbKeyEvent and dispatches it.
     * @param keysym X11 keysym (e.g. 0xff08 BackSpace, 0xffe1 Shift_L, 'a').
     * @param unicode_cp Unicode codepoint if printable, or 0.
     * @param mod_mask Bitmask of KbKeyModifier.
     * @param is_release True on key release, false on key press.
     */
    AdapterOutput handleKey(uint32_t keysym,
                            uint32_t unicode_cp,
                            uint32_t mod_mask,
                            bool is_release);

    AdapterOutput selectCandidate(size_t index);
    AdapterOutput commitRaw();

    KbInputMode mode() const;
    KbInputMode toggleMode();
    void setMode(KbInputMode mode);
    void setSensitive(bool sensitive);
    /** Sets the engine's current local epoch day for daily aggregate stats. */
    void setCurrentDay();
    /** Pure helper: days since 1970-01-01 for a civil date (month 1-12). */
    static int64_t epochDayFromCivil(int64_t year, unsigned month, unsigned day);
    void reset();
    bool saveUserData() const;

    /**
     * Reads `enable_rerank` from a `key=value` settings file (lines starting with
     * `#` are comments; accepted true values: 1/true/yes/on, case-insensitive).
     * Returns false (the default: reranker off) if the file is missing or unset.
     */
    static bool readRerankSetting(const std::string& settings_path);

    /**
     * Reads the whole settings file: `enable_rerank` plus fuzzy-pinyin
     * toggles named `fuzzy_<flag>` (zh_z, ch_c, sh_s, n_l, f_h, r_l, in_ing,
     * en_eng, an_ang, ian_iang, uan_uang), same value syntax as
     * readRerankSetting. Missing file or keys => defaults (all off).
     */
    static AdapterSettings readSettings(const std::string& settings_path);

    /**
     * Pure helper: ordered kb_dict.bin candidate paths for resolveDictPath().
     * User locations first ($XDG_DATA_HOME/kb-ime, ~/.local/share/kb-ime),
     * then each $XDG_DATA_DIRS entry (kb-ime/ and fcitx5/kb-ime/ under it),
     * then /usr/local/share and /usr/share equivalents. Relative or empty
     * env values are skipped (never CWD-relative). Any argument may be null.
     */
    static std::vector<std::string> dictCandidatesFor(const char* xdg_data_home,
                                                      const char* home,
                                                      const char* xdg_data_dirs);

    /**
     * Pure helper for the settings file location: `$XDG_CONFIG_HOME` if set and
     * absolute (per the XDG spec), else `$HOME/.config` if HOME is set, non-empty
     * and absolute, else "" (never a CWD-relative path). Either argument may be null.
     */
    static std::string settingsPathFor(const char* xdg_config_home, const char* home);

    /** Maps an X11 keysym to a KbKeyCode (or KB_KEY_NONE if not a special key). */
    static uint32_t mapKeySym(uint32_t keysym);
    static bool isShiftKeySym(uint32_t keysym);

private:
    static AdapterOutput convertOutput(KbEngineOutput* raw);

    struct EngineDeleter {
        void operator()(KbEngine* ptr) const { kb_engine_free(ptr); }
    };

    std::unique_ptr<KbEngine, EngineDeleter> engine_;
    bool shift_pressed_solo_ = false;
};

} // namespace kb_ime::linux_host

#endif // KB_IME_ADAPTER_HPP
