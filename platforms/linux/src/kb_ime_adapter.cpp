#include "kb_ime_adapter.hpp"

#include <cctype>
#include <ctime>
#include <filesystem>
#include <fstream>

namespace kb_ime::linux_host {

namespace {

// Standard X11 keysym constants (avoids requiring X11/keysym.h in pure adapter).
constexpr uint32_t kSymBackSpace = 0xff08;
constexpr uint32_t kSymTab       = 0xff09;
constexpr uint32_t kSymReturn    = 0xff0d;
constexpr uint32_t kSymEscape    = 0xff1b;
constexpr uint32_t kSymDelete    = 0xffff;
constexpr uint32_t kSymLeft      = 0xff51;
constexpr uint32_t kSymUp        = 0xff52;
constexpr uint32_t kSymRight     = 0xff53;
constexpr uint32_t kSymDown      = 0xff54;
constexpr uint32_t kSymPageUp    = 0xff55;
constexpr uint32_t kSymPageDown  = 0xff56;
constexpr uint32_t kSymShiftL    = 0xffe1;
constexpr uint32_t kSymShiftR    = 0xffe2;
constexpr uint32_t kSymSpace     = 0x0020;

} // namespace

KbImeAdapter::KbImeAdapter(const std::string& dict_path,
                           const std::string& user_db_path,
                           size_t max_candidates,
                           bool enable_rerank,
                           KbFuzzyConfig fuzzy,
                           const std::string& snippet_path,
                           const std::string& stats_path)
    : engine_(nullptr, EngineDeleter{}) {
    KbEngineConfig cfg = kb_engine_default_config();
    cfg.dict_path = dict_path.empty() ? nullptr : dict_path.c_str();
    cfg.user_db_path = user_db_path.empty() ? nullptr : user_db_path.c_str();
    cfg.snippet_path = snippet_path.empty() ? nullptr : snippet_path.c_str();
    cfg.stats_path = stats_path.empty() ? nullptr : stats_path.c_str();
    cfg.fuzzy = fuzzy;
    cfg.max_candidates = max_candidates;
    cfg.enable_learning = !user_db_path.empty();
    cfg.enable_rerank = enable_rerank;
    engine_.reset(kb_engine_new(&cfg));
}

KbImeAdapter::~KbImeAdapter() {
    if (engine_) {
        kb_engine_save_user_data(engine_.get());
    }
}

bool KbImeAdapter::readRerankSetting(const std::string& settings_path) {
    return readSettings(settings_path).enable_rerank;
}

AdapterSettings KbImeAdapter::readSettings(const std::string& settings_path) {
    AdapterSettings settings;
    std::ifstream in(settings_path);
    if (!in) {
        return settings;
    }
    auto trim = [](std::string v) {
        const char* ws = " \t\r\n";
        const auto b = v.find_first_not_of(ws);
        if (b == std::string::npos) {
            return std::string();
        }
        return v.substr(b, v.find_last_not_of(ws) - b + 1);
    };
    // Settings-file key -> fuzzy flag. Keys are "fuzzy_" + the KbFuzzyConfig
    // field name, matching kb-sim's :fuzzy flag names.
    const struct {
        const char* key;
        bool KbFuzzyConfig::*flag;
    } kFuzzyKeys[] = {
        {"fuzzy_zh_z", &KbFuzzyConfig::zh_z},
        {"fuzzy_ch_c", &KbFuzzyConfig::ch_c},
        {"fuzzy_sh_s", &KbFuzzyConfig::sh_s},
        {"fuzzy_n_l", &KbFuzzyConfig::n_l},
        {"fuzzy_f_h", &KbFuzzyConfig::f_h},
        {"fuzzy_r_l", &KbFuzzyConfig::r_l},
        {"fuzzy_in_ing", &KbFuzzyConfig::in_ing},
        {"fuzzy_en_eng", &KbFuzzyConfig::en_eng},
        {"fuzzy_an_ang", &KbFuzzyConfig::an_ang},
        {"fuzzy_ian_iang", &KbFuzzyConfig::ian_iang},
        {"fuzzy_uan_uang", &KbFuzzyConfig::uan_uang},
    };
    std::string line;
    while (std::getline(in, line)) {
        line = trim(line);
        if (line.empty() || line[0] == '#') {
            continue;
        }
        const auto eq = line.find('=');
        if (eq == std::string::npos) {
            continue;
        }
        const std::string key = trim(line.substr(0, eq));
        std::string v = trim(line.substr(eq + 1));
        for (auto& c : v) {
            c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
        }
        const bool value = (v == "1" || v == "true" || v == "yes" || v == "on");
        if (key == "enable_rerank") {
            settings.enable_rerank = value;
            continue;
        }
        for (const auto& fk : kFuzzyKeys) {
            if (key == fk.key) {
                settings.fuzzy.*(fk.flag) = value;
                break;
            }
        }
    }
    return settings;
}

std::vector<std::string> KbImeAdapter::dictCandidatesFor(const char* xdg_data_home,
                                                         const char* home,
                                                         const char* xdg_data_dirs) {
    namespace fs = std::filesystem;
    std::vector<std::string> out;
    auto add = [&out](const fs::path& p) {
        const std::string s = p.string();
        for (const auto& existing : out) {
            if (existing == s) {
                return;
            }
        }
        out.push_back(s);
    };
    auto add_base = [&add](const fs::path& base) {
        add(base / "kb-ime" / "kb_dict.bin");
        add(base / "fcitx5" / "kb-ime" / "kb_dict.bin");
    };
    if (xdg_data_home && *xdg_data_home != '\0' &&
        fs::path(xdg_data_home).is_absolute()) {
        add(fs::path(xdg_data_home) / "kb-ime" / "kb_dict.bin");
    }
    if (home && *home != '\0' && fs::path(home).is_absolute()) {
        add(fs::path(home) / ".local" / "share" / "kb-ime" / "kb_dict.bin");
    }
    if (xdg_data_dirs && *xdg_data_dirs != '\0') {
        const std::string dirs(xdg_data_dirs);
        size_t start = 0;
        while (start <= dirs.size()) {
            const size_t colon = dirs.find(':', start);
            const std::string part = dirs.substr(
                start, colon == std::string::npos ? std::string::npos : colon - start);
            if (!part.empty() && fs::path(part).is_absolute()) {
                add_base(fs::path(part));
            }
            if (colon == std::string::npos) {
                break;
            }
            start = colon + 1;
        }
    }
    add_base(fs::path("/usr/local/share"));
    add_base(fs::path("/usr/share"));
    return out;
}

std::string KbImeAdapter::settingsPathFor(const char* xdg_config_home, const char* home) {
    namespace fs = std::filesystem;
    fs::path base;
    if (xdg_config_home && *xdg_config_home != '\0' &&
        fs::path(xdg_config_home).is_absolute()) {
        base = xdg_config_home;
    } else if (home && *home != '\0' && fs::path(home).is_absolute()) {
        base = fs::path(home) / ".config";
    } else {
        return "";
    }
    return (base / "kb-ime" / "settings.conf").string();
}

bool KbImeAdapter::isShiftKeySym(uint32_t keysym) {
    return keysym == kSymShiftL || keysym == kSymShiftR;
}

uint32_t KbImeAdapter::mapKeySym(uint32_t keysym) {
    switch (keysym) {
        case kSymBackSpace: return KB_KEY_BACKSPACE;
        case kSymTab:       return KB_KEY_TAB;
        case kSymReturn:    return KB_KEY_ENTER;
        case kSymEscape:    return KB_KEY_ESCAPE;
        case kSymSpace:     return KB_KEY_SPACE;
        case kSymPageUp:    return KB_KEY_PAGE_UP;
        case kSymPageDown:  return KB_KEY_PAGE_DOWN;
        case kSymLeft:      return KB_KEY_LEFT;
        case kSymUp:        return KB_KEY_UP;
        case kSymRight:     return KB_KEY_RIGHT;
        case kSymDown:      return KB_KEY_DOWN;
        case kSymDelete:    return KB_KEY_DELETE;
        case kSymShiftL:
        case kSymShiftR:    return KB_KEY_SHIFT;
        default:            return KB_KEY_NONE;
    }
}

AdapterOutput KbImeAdapter::handleKey(uint32_t keysym,
                                      uint32_t unicode_cp,
                                      uint32_t mod_mask,
                                      bool is_release) {
    if (!engine_) {
        return {};
    }

    // Track solo Shift tap (press Shift without any other key intervening, then release).
    if (isShiftKeySym(keysym)) {
        if (!is_release) {
            // Only arm solo-Shift if no other non-Shift modifiers are held.
            const uint32_t non_shift_mods = mod_mask & ~KB_MOD_SHIFT;
            shift_pressed_solo_ = (non_shift_mods == 0);
            KbKeyEvent ev{KB_KEY_SHIFT, 0, mod_mask, true};
            return convertOutput(kb_engine_process_key(engine_.get(), &ev));
        }
        const bool was_solo = shift_pressed_solo_;
        shift_pressed_solo_ = false;
        if (!was_solo) {
            return {};
        }
        KbKeyEvent ev{KB_KEY_SHIFT, 0, mod_mask, false};
        return convertOutput(kb_engine_process_key(engine_.get(), &ev));
    }

    // Any other key press cancels a pending solo-Shift tap.
    if (!is_release) {
        shift_pressed_solo_ = false;
    } else {
        // Non-Shift key releases are not consumed by the IME engine.
        return {};
    }

    const uint32_t mapped = mapKeySym(keysym);
    uint32_t cp = unicode_cp;
    if (mapped == KB_KEY_SPACE && cp == 0) {
        cp = ' ';
    } else if (mapped != KB_KEY_NONE) {
        cp = 0;
    }

    KbKeyEvent ev{mapped, cp, mod_mask, true};
    return convertOutput(kb_engine_process_key(engine_.get(), &ev));
}

AdapterOutput KbImeAdapter::selectCandidate(size_t index) {
    if (!engine_) {
        return {};
    }
    return convertOutput(kb_engine_select_candidate(engine_.get(), index));
}

AdapterOutput KbImeAdapter::commitRaw() {
    if (!engine_) {
        return {};
    }
    return convertOutput(kb_engine_commit_raw(engine_.get()));
}

KbInputMode KbImeAdapter::mode() const {
    return engine_ ? kb_engine_get_mode(engine_.get()) : KB_MODE_ZH;
}

KbInputMode KbImeAdapter::toggleMode() {
    return engine_ ? kb_engine_toggle_mode(engine_.get()) : KB_MODE_ZH;
}

void KbImeAdapter::setMode(KbInputMode mode) {
    if (engine_) {
        kb_engine_set_mode(engine_.get(), mode);
    }
}

void KbImeAdapter::setSensitive(bool sensitive) {
    if (engine_) {
        kb_engine_set_sensitive(engine_.get(), sensitive);
    }
}

int64_t KbImeAdapter::epochDayFromCivil(int64_t y, unsigned m, unsigned d) {
    // Howard Hinnant's days-from-civil algorithm.
    y -= m <= 2;
    const int64_t era = (y >= 0 ? y : y - 399) / 400;
    const unsigned yoe = static_cast<unsigned>(y - era * 400);
    const unsigned doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    const unsigned doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + static_cast<int64_t>(doe) - 719468;
}

void KbImeAdapter::setCurrentDay() {
    if (!engine_) {
        return;
    }
    const std::time_t now = std::time(nullptr);
    std::tm local{};
    if (localtime_r(&now, &local)) {
        kb_engine_set_current_day(
            engine_.get(),
            epochDayFromCivil(local.tm_year + 1900,
                              static_cast<unsigned>(local.tm_mon + 1),
                              static_cast<unsigned>(local.tm_mday)));
    }
}

void KbImeAdapter::reset() {
    shift_pressed_solo_ = false;
    if (engine_) {
        kb_engine_reset(engine_.get());
    }
}

bool KbImeAdapter::saveUserData() const {
    return engine_ ? kb_engine_save_user_data(engine_.get()) : false;
}

AdapterOutput KbImeAdapter::convertOutput(KbEngineOutput* raw) {
    AdapterOutput out;
    if (!raw) {
        return out;
    }
    out.consumed = raw->consumed;
    if (raw->commit_text) {
        out.commit_text = raw->commit_text;
    }
    if (raw->preedit_text) {
        out.preedit_text = raw->preedit_text;
    }
    out.preedit_cursor = raw->preedit_cursor;
    out.highlighted_index = raw->highlighted_index;
    out.mode = raw->mode;
    out.candidates.reserve(raw->candidate_count);
    for (size_t i = 0; i < raw->candidate_count; ++i) {
        const KbCandidate& c = raw->candidates[i];
        CandidateItem item;
        item.text = c.text ? c.text : "";
        item.reading = c.reading ? c.reading : "";
        item.comment = c.comment ? c.comment : "";
        item.score = c.score;
        item.kind = c.kind;
        out.candidates.push_back(std::move(item));
    }
    kb_engine_output_free(raw);
    return out;
}

} // namespace kb_ime::linux_host
