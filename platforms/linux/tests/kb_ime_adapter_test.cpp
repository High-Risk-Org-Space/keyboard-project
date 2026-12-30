#include "kb_ime_adapter.hpp"

#include <cassert>
#include <cstdlib>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>

#include <unistd.h>

// Lightweight mock implementation of kb_ime.h for standalone C++ adapter tests
// when libkb_ffi or Fcitx5Core is not linked.
namespace {

struct MockState {
    KbInputMode mode = KB_MODE_ZH;
    bool sensitive = false;
    std::string buffer;
    int process_key_calls = 0;
    int shift_release_calls = 0;
    int select_calls = 0;
    size_t last_selected = 0;
    bool saved = false;
    bool rerank = false;
    int64_t current_day = -1;
};

} // namespace

struct KbEngine {
    MockState state;
};

static bool g_last_new_rerank = false;
static std::string g_last_dict_path;
static std::string g_last_snippet_path;
static std::string g_last_stats_path;
static size_t g_last_max_candidates = 0;
static KbFuzzyConfig g_last_fuzzy{};
static int64_t g_last_current_day = -1;

extern "C" {

KbEngineConfig kb_engine_default_config(void) {
    KbEngineConfig cfg{};
    cfg.max_candidates = 9;
    return cfg;
}

KbEngine* kb_engine_new(const KbEngineConfig* cfg) {
    auto* e = new KbEngine{};
    e->state.rerank = cfg && cfg->enable_rerank;
    g_last_new_rerank = e->state.rerank;
    g_last_dict_path = (cfg && cfg->dict_path) ? cfg->dict_path : "";
    g_last_snippet_path = (cfg && cfg->snippet_path) ? cfg->snippet_path : "";
    g_last_stats_path = (cfg && cfg->stats_path) ? cfg->stats_path : "";
    g_last_max_candidates = cfg ? cfg->max_candidates : 0;
    g_last_fuzzy = cfg ? cfg->fuzzy : KbFuzzyConfig{};
    return e;
}

void kb_engine_free(KbEngine* engine) {
    delete engine;
}

KbInputMode kb_engine_get_mode(const KbEngine* engine) {
    return engine ? engine->state.mode : KB_MODE_ZH;
}

void kb_engine_set_mode(KbEngine* engine, KbInputMode mode) {
    if (engine) {
        engine->state.mode = mode;
    }
}

KbInputMode kb_engine_toggle_mode(KbEngine* engine) {
    if (!engine) {
        return KB_MODE_ZH;
    }
    engine->state.mode = (engine->state.mode == KB_MODE_ZH) ? KB_MODE_EN : KB_MODE_ZH;
    return engine->state.mode;
}

void kb_engine_set_sensitive(KbEngine* engine, bool sensitive) {
    if (engine) {
        engine->state.sensitive = sensitive;
    }
}

void kb_engine_reset(KbEngine* engine) {
    if (engine) {
        engine->state.buffer.clear();
    }
}

static char* dup_str(const std::string& s) {
    char* p = static_cast<char*>(std::malloc(s.size() + 1));
    std::memcpy(p, s.c_str(), s.size() + 1);
    return p;
}

KbEngineOutput* kb_engine_process_key(KbEngine* engine, const KbKeyEvent* event) {
    auto* out = new KbEngineOutput{};
    if (!engine || !event) {
        return out;
    }
    ++engine->state.process_key_calls;

    if (event->key_code == KB_KEY_SHIFT && !event->is_press) {
        ++engine->state.shift_release_calls;
        engine->state.mode = (engine->state.mode == KB_MODE_ZH) ? KB_MODE_EN : KB_MODE_ZH;
        out->consumed = true;
        out->mode = engine->state.mode;
        return out;
    }

    if (event->is_press && event->codepoint >= 'a' && event->codepoint <= 'z') {
        engine->state.buffer.push_back(static_cast<char>(event->codepoint));
        out->consumed = true;
        out->preedit_text = dup_str(engine->state.buffer);
        out->preedit_cursor = static_cast<uint32_t>(engine->state.buffer.size());
        auto* cand = new KbCandidate[1]{};
        cand[0].text = dup_str("测试");
        cand[0].reading = dup_str(engine->state.buffer);
        cand[0].comment = nullptr;
        cand[0].score = 1.0f;
        cand[0].kind = KB_CAND_ZH;
        out->candidates = cand;
        out->candidate_count = 1;
        out->highlighted_index = 0;
        out->mode = engine->state.mode;
        return out;
    }

    if (event->is_press && event->key_code == KB_KEY_ENTER && !engine->state.buffer.empty()) {
        out->consumed = true;
        out->commit_text = dup_str(engine->state.buffer);
        engine->state.buffer.clear();
        out->mode = engine->state.mode;
        return out;
    }

    out->mode = engine->state.mode;
    return out;
}

KbEngineOutput* kb_engine_select_candidate(KbEngine* engine, size_t index) {
    auto* out = new KbEngineOutput{};
    if (!engine) {
        return out;
    }
    ++engine->state.select_calls;
    engine->state.last_selected = index;
    engine->state.buffer.clear();
    out->consumed = true;
    out->commit_text = dup_str("测试");
    out->mode = engine->state.mode;
    return out;
}

KbEngineOutput* kb_engine_commit_raw(KbEngine* engine) {
    auto* out = new KbEngineOutput{};
    if (!engine) {
        return out;
    }
    out->consumed = true;
    out->commit_text = dup_str(engine->state.buffer);
    engine->state.buffer.clear();
    out->mode = engine->state.mode;
    return out;
}

void kb_engine_output_free(KbEngineOutput* output) {
    if (!output) {
        return;
    }
    std::free(const_cast<char*>(output->commit_text));
    std::free(const_cast<char*>(output->preedit_text));
    for (size_t i = 0; i < output->candidate_count; ++i) {
        std::free(const_cast<char*>(output->candidates[i].text));
        std::free(const_cast<char*>(output->candidates[i].reading));
        std::free(const_cast<char*>(output->candidates[i].comment));
    }
    delete[] output->candidates;
    delete output;
}

void kb_engine_set_current_day(KbEngine* engine, int64_t day) {
    if (engine) {
        engine->state.current_day = day;
        g_last_current_day = day;
    }
}

bool kb_engine_save_user_data(const KbEngine* engine) {
    if (engine) {
        const_cast<KbEngine*>(engine)->state.saved = true;
        return true;
    }
    return false;
}

} // extern "C"

int main() {
    using kb_ime::linux_host::KbImeAdapter;

    // epoch-day helper + setCurrentDay forwards a plausible local day
    assert(KbImeAdapter::epochDayFromCivil(1970, 1, 1) == 0);
    assert(KbImeAdapter::epochDayFromCivil(2026, 12, 13) == 20800);
    assert(KbImeAdapter::epochDayFromCivil(2000, 2, 29) == 11016);
    {
        KbImeAdapter a("", "", 9);
        a.setCurrentDay();
        // Mock recorded today's local epoch day (well past 2020-01-01 = 18262).
        assert(g_last_current_day > 18262);
    }

    // 0. enable_rerank: default off, forwarded when set, parsed from settings file
    assert(!kb_engine_default_config().enable_rerank);
    {
        KbEngine* off = kb_engine_new(nullptr);
        assert(!off->state.rerank);
        kb_engine_free(off);
        { KbImeAdapter a("", "", 9, true); assert(a.isValid()); assert(g_last_new_rerank); }
        { KbImeAdapter a("", "", 9); assert(a.isValid()); assert(!g_last_new_rerank); }
        const std::string path =
            (std::filesystem::temp_directory_path() /
             ("kb_adapter_test_settings_" + std::to_string(::getpid()) + ".conf")).string();
        std::remove(path.c_str());  // pre-clean leftovers from an aborted run
        assert(!KbImeAdapter::readRerankSetting(path));  // missing file => off
        auto write = [&](const char* body) {
            std::ofstream(path, std::ios::trunc) << body;
        };
        write("# comment\nenable_rerank = TRUE\n");
        assert(KbImeAdapter::readRerankSetting(path));
        write("enable_rerank=0\n");
        assert(!KbImeAdapter::readRerankSetting(path));
        write("other=1\n");
        assert(!KbImeAdapter::readRerankSetting(path));
        for (const char* on : {"1", "yes", "on", "On", "  true  "}) {
            write((std::string("enable_rerank = ") + on + "\n").c_str());
            assert(KbImeAdapter::readRerankSetting(path));
        }
        write("enable_rerank=maybe\n");
        assert(!KbImeAdapter::readRerankSetting(path));
        write("enable_rerank=0\nenable_rerank=1\n");  // last duplicate wins
        assert(KbImeAdapter::readRerankSetting(path));
        write("enable_rerank=1\nenable_rerank=off\n");
        assert(!KbImeAdapter::readRerankSetting(path));
        std::remove(path.c_str());

        // settingsPathFor(): absolute XDG wins; relative/empty XDG and empty/relative HOME never yield CWD paths
        assert(KbImeAdapter::settingsPathFor("/x/cfg", "/home/u") == "/x/cfg/kb-ime/settings.conf");
        assert(KbImeAdapter::settingsPathFor(nullptr, "/home/u") == "/home/u/.config/kb-ime/settings.conf");
        assert(KbImeAdapter::settingsPathFor("", "/home/u") == "/home/u/.config/kb-ime/settings.conf");
        assert(KbImeAdapter::settingsPathFor("rel/cfg", "/home/u") == "/home/u/.config/kb-ime/settings.conf");
        assert(KbImeAdapter::settingsPathFor(nullptr, "").empty());
        assert(KbImeAdapter::settingsPathFor("", "").empty());
        assert(KbImeAdapter::settingsPathFor("rel", "relhome").empty());
        assert(KbImeAdapter::settingsPathFor(nullptr, nullptr).empty());

        // readSettings(): fuzzy toggles parse alongside enable_rerank
        write("enable_rerank=1\nfuzzy_zh_z=yes\nfuzzy_in_ing=on\nfuzzy_n_l=0\nunknown_key=1\n");
        const auto parsed = KbImeAdapter::readSettings(path);
        assert(parsed.enable_rerank);
        assert(parsed.fuzzy.zh_z);
        assert(parsed.fuzzy.in_ing);
        assert(!parsed.fuzzy.n_l);
        assert(!parsed.fuzzy.ch_c);
        assert(!parsed.fuzzy.uan_uang);
        write("fuzzy_zh_z=1\nfuzzy_zh_z=off\n");  // last duplicate wins
        assert(!KbImeAdapter::readSettings(path).fuzzy.zh_z);
        std::remove(path.c_str());
        const auto missing = KbImeAdapter::readSettings(path);
        assert(!missing.enable_rerank && !missing.fuzzy.zh_z);

        // dictCandidatesFor(): user dirs first, then XDG_DATA_DIRS, then system
        const auto cands = KbImeAdapter::dictCandidatesFor(
            "/x/data", "/home/u", "/opt/share:/usr/share");
        assert(cands.size() >= 6);
        assert(cands[0] == "/x/data/kb-ime/kb_dict.bin");
        assert(cands[1] == "/home/u/.local/share/kb-ime/kb_dict.bin");
        assert(cands[2] == "/opt/share/kb-ime/kb_dict.bin");
        assert(cands[3] == "/opt/share/fcitx5/kb-ime/kb_dict.bin");
        // /usr/share appears once despite being in XDG_DATA_DIRS and the defaults
        int usr_share_count = 0;
        for (const auto& c : cands) {
            if (c == "/usr/share/kb-ime/kb_dict.bin") ++usr_share_count;
        }
        assert(usr_share_count == 1);
        // Relative/empty env values never yield CWD-relative candidates
        const auto rel = KbImeAdapter::dictCandidatesFor("rel", "", "also/rel");
        for (const auto& c : rel) {
            assert(!c.empty() && c[0] == '/');
        }

        // Adapter forwards dict/snippet/stats paths, fuzzy, and page-size cap
        KbFuzzyConfig fuzzy{};
        fuzzy.zh_z = true;
        {
            KbImeAdapter a("/d/kb_dict.bin", "/d/user_learning.kbl", 5, false,
                           fuzzy, "/d/snippets.dat", "/d/stats.dat");
            assert(a.isValid());
        }
        assert(g_last_dict_path == "/d/kb_dict.bin");
        assert(g_last_snippet_path == "/d/snippets.dat");
        assert(g_last_stats_path == "/d/stats.dat");
        assert(g_last_max_candidates == 5);
        assert(g_last_fuzzy.zh_z && !g_last_fuzzy.ch_c);
        { KbImeAdapter a; assert(a.isValid()); }
        assert(g_last_max_candidates == 5);  // default matches core page_size
        assert(g_last_dict_path.empty());
    }

    // 1. Keysym mapping checks
    assert(KbImeAdapter::mapKeySym(0xff08) == KB_KEY_BACKSPACE);
    assert(KbImeAdapter::mapKeySym(0xff0d) == KB_KEY_ENTER);
    assert(KbImeAdapter::mapKeySym(0x0020) == KB_KEY_SPACE);
    assert(KbImeAdapter::mapKeySym(0xffe1) == KB_KEY_SHIFT);
    assert(KbImeAdapter::mapKeySym('a') == KB_KEY_NONE);

    // 2. Adapter lifecycle, typing, candidate selection
    KbImeAdapter adapter("", "", 9);
    assert(adapter.isValid());
    assert(adapter.mode() == KB_MODE_ZH);

    auto out1 = adapter.handleKey('n', 'n', KB_MOD_NONE, false);
    assert(out1.consumed);
    assert(out1.preedit_text == "n");
    assert(out1.candidates.size() == 1);
    assert(out1.candidates[0].text == "测试");

    auto out2 = adapter.selectCandidate(0);
    assert(out2.consumed);
    assert(out2.commit_text == "测试");

    // 3. Solo Shift tap toggles mode (press Shift_L, release Shift_L)
    adapter.handleKey(0xffe1, 0, KB_MOD_SHIFT, false);
    auto shift_rel = adapter.handleKey(0xffe1, 0, KB_MOD_SHIFT, true);
    assert(shift_rel.consumed);
    assert(adapter.mode() == KB_MODE_EN);

    // 4. Shift + key chord must NOT trigger solo-Shift toggle on release
    adapter.handleKey(0xffe1, 0, KB_MOD_SHIFT, false);
    adapter.handleKey('A', 'A', KB_MOD_SHIFT, false);
    auto chord_rel = adapter.handleKey(0xffe1, 0, KB_MOD_SHIFT, true);
    assert(!chord_rel.consumed);
    assert(adapter.mode() == KB_MODE_EN);

    // 5. Enter commits raw buffer
    adapter.handleKey('a', 'a', KB_MOD_NONE, false);
    auto enter_out = adapter.handleKey(0xff0d, 0, KB_MOD_NONE, false);
    assert(enter_out.consumed);
    assert(enter_out.commit_text == "a");

    std::cout << "kb_ime_adapter_test: all assertions passed\n";
    return 0;
}
