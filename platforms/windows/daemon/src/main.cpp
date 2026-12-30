#include "candidate_window.hpp"
#include "d2d_ui.hpp"
#include "pipe_server.hpp"
#include "popup_panel.hpp"
#include "status_bar.hpp"

#include <cstdint>
#include <string>

namespace {

// Periodic user-data save so a daemon crash/kill does not lose a day of
// learning, snippets, or stats. Saving is cheap (small encrypted files).
constexpr UINT_PTR kSaveTimerId = 1;
constexpr UINT kSaveIntervalMs = 60 * 1000;

// Days since 1970-01-01 for a civil (proleptic Gregorian) date
// (Howard Hinnant's days-from-civil algorithm).
constexpr int64_t days_from_civil(int64_t y, unsigned m, unsigned d) {
    y -= m <= 2;
    const int64_t era = (y >= 0 ? y : y - 399) / 400;
    const unsigned yoe = static_cast<unsigned>(y - era * 400);
    const unsigned doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    const unsigned doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + static_cast<int64_t>(doe) - 719468;
}

// Local calendar date as an epoch day, for the engine's daily stats.
int64_t local_epoch_day() {
    SYSTEMTIME st{};
    GetLocalTime(&st);
    return days_from_civil(st.wYear, st.wMonth, st.wDay);
}

std::wstring env_var(const wchar_t* name) {
    const DWORD n = GetEnvironmentVariableW(name, nullptr, 0);
    if (n == 0) return {};
    std::wstring value(n, L'\0');
    const DWORD got = GetEnvironmentVariableW(name, value.data(), n);
    if (got == 0 || got >= n) return {};
    value.resize(got);
    return value;
}

std::wstring exe_dir() {
    wchar_t buf[MAX_PATH];
    const DWORD n = GetModuleFileNameW(nullptr, buf, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) return {};
    std::wstring path(buf, n);
    const size_t slash = path.find_last_of(L"\\/");
    return slash == std::wstring::npos ? std::wstring() : path.substr(0, slash);
}

bool file_exists(const std::wstring& path) {
    const DWORD attrs = GetFileAttributesW(path.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && !(attrs & FILE_ATTRIBUTE_DIRECTORY);
}

std::string wide_to_utf8(const std::wstring& w) {
    if (w.empty()) return {};
    const int n = WideCharToMultiByte(CP_UTF8, 0, w.data(),
                                      static_cast<int>(w.size()),
                                      nullptr, 0, nullptr, nullptr);
    if (n <= 0) return {};
    std::string out(static_cast<size_t>(n), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()),
                        out.data(), n, nullptr, nullptr);
    return out;
}

// User data directory, created if needed. KB_IME_DATA_DIR overrides it
// (test harness isolation; same trust level as the process environment).
// Default: %LOCALAPPDATA%\KbIme. Empty if LOCALAPPDATA is unset.
std::wstring user_data_dir() {
    const std::wstring override_dir = env_var(L"KB_IME_DATA_DIR");
    if (!override_dir.empty()) {
        CreateDirectoryW(override_dir.c_str(), nullptr);
        return override_dir;
    }
    const std::wstring local = env_var(L"LOCALAPPDATA");
    if (local.empty()) return {};
    const std::wstring dir = local + L"\\KbIme";
    CreateDirectoryW(dir.c_str(), nullptr);  // ok if it already exists
    return dir;
}

// Dictionary search order: KB_IME_DICT_PATH when set and the file exists
// (test harness / portable override), then beside the exe (portable
// install), then the per-user data dir, then the machine-wide data dir.
// Production default is unchanged when the env var is unset.
std::string resolve_dict_path(const std::wstring& data_dir) {
    const std::wstring override_path = env_var(L"KB_IME_DICT_PATH");
    if (!override_path.empty() && file_exists(override_path)) {
        return wide_to_utf8(override_path);
    }
    std::wstring candidates[3];
    const std::wstring exe = exe_dir();
    if (!exe.empty()) candidates[0] = exe + L"\\kb_dict.bin";
    if (!data_dir.empty()) candidates[1] = data_dir + L"\\kb_dict.bin";
    const std::wstring program_data = env_var(L"ProgramData");
    if (!program_data.empty()) {
        candidates[2] = program_data + L"\\KbIme\\kb_dict.bin";
    }
    for (const auto& path : candidates) {
        if (!path.empty() && file_exists(path)) {
            return wide_to_utf8(path);
        }
    }
    return {};  // empty lexicon: engine echoes raw ASCII (see README)
}

std::string sibling_path(const std::wstring& dir, const wchar_t* name) {
    return dir.empty() ? std::string() : wide_to_utf8(dir + L"\\" + name);
}

struct DaemonApp {
    KbEngine* engine = nullptr;
    kb::daemon::PipeServer* server = nullptr;
    kb::daemon::CandidateWindow* candidates = nullptr;
    kb::daemon::StatusBar* status_bar = nullptr;
    kb::daemon::PopupPanel* popup = nullptr;
};

LRESULT CALLBACK controller_wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto* app = reinterpret_cast<DaemonApp*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if (!app) return DefWindowProcW(hwnd, msg, wp, lp);

    switch (msg) {
        case kb::daemon::WM_KB_UPDATE_CANDIDATES:
        case kb::daemon::WM_KB_UPDATE_CARET: {
            if (app->candidates && app->server) {
                app->candidates->update(app->server->snapshot());
            }
            return 0;
        }
        case kb::daemon::WM_KB_UPDATE_MODE: {
            if (app->status_bar && app->server) {
                app->status_bar->set_mode(app->server->snapshot().mode);
            }
            return 0;
        }
        case WM_TIMER: {
            if (wp == kSaveTimerId && app->engine && app->server) {
                std::lock_guard<std::mutex> lock(app->server->engine_mutex());
                kb_engine_set_current_day(app->engine, local_epoch_day());
                kb_engine_save_user_data(app->engine);
            }
            return 0;
        }
        // Clipboard content is never recorded: no clipboard format listener
        // is registered. Paste/clear actions live in the popup panel and act
        // only on explicit clicks.
        case WM_DESTROY:
            PostQuitMessage(0);
            return 0;
        default:
            return DefWindowProcW(hwnd, msg, wp, lp);
    }
}

// Reads HKCU\Software\KbIme\EnableRerank (REG_DWORD, non-zero = on). Missing or
// unreadable => off, matching kb_engine_default_config().
bool read_enable_rerank_setting() {
    DWORD value = 0;
    DWORD size = sizeof(value);
    const LSTATUS rc = RegGetValueW(HKEY_CURRENT_USER, L"Software\\KbIme", L"EnableRerank",
                                    RRF_RT_REG_DWORD, nullptr, &value, &size);
    return rc == ERROR_SUCCESS && value != 0;
}

} // namespace

int WINAPI wWinMain(HINSTANCE hInstance, HINSTANCE, PWSTR, int) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

    kb::daemon::D2DContext d2d;
    if (!d2d.init()) {
        return 1;
    }

    const std::wstring data_dir = user_data_dir();
    const std::string dict_path = resolve_dict_path(data_dir);
    const std::string user_db_path = sibling_path(data_dir, L"user_learning.kbl");
    const std::string snippet_path = sibling_path(data_dir, L"snippets.dat");
    const std::string stats_path = sibling_path(data_dir, L"stats.dat");

    KbEngineConfig cfg = kb_engine_default_config();
    cfg.dict_path = dict_path.empty() ? nullptr : dict_path.c_str();
    cfg.user_db_path = user_db_path.empty() ? nullptr : user_db_path.c_str();
    cfg.snippet_path = snippet_path.empty() ? nullptr : snippet_path.c_str();
    cfg.stats_path = stats_path.empty() ? nullptr : stats_path.c_str();
    cfg.enable_learning = !user_db_path.empty();
    cfg.enable_rerank = read_enable_rerank_setting();
    KbEngine* engine = kb_engine_new(&cfg);
    if (!engine) {
        return 1;
    }
    kb_engine_set_current_day(engine, local_epoch_day());

    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = &controller_wnd_proc;
    wc.hInstance = hInstance;
    wc.lpszClassName = L"KbDaemonController";
    RegisterClassExW(&wc);

    DaemonApp app;
    app.engine = engine;

    HWND ctrl_hwnd = CreateWindowExW(
        0, L"KbDaemonController", L"kb-daemon", 0,
        0, 0, 0, 0, HWND_MESSAGE, nullptr, hInstance, &app);
    if (!ctrl_hwnd) {
        kb_engine_free(engine);
        return 1;
    }

    kb::daemon::PipeServer server(ctrl_hwnd, engine);
    kb::daemon::PopupPanel popup(d2d, engine, &server.engine_mutex());
    kb::daemon::CandidateWindow candidates(d2d, server);
    kb::daemon::StatusBar status_bar(d2d, server, popup);

    app.server = &server;
    app.candidates = &candidates;
    app.status_bar = &status_bar;
    app.popup = &popup;

    popup.create(hInstance);
    candidates.create(hInstance);
    status_bar.create(hInstance);

    // Refuse to run without the per-user, owner-only pipe: if its name is
    // already taken (another daemon or a squatter) or the SID is unreadable,
    // there is no safe way to serve the IME.
    if (!server.start()) {
        DestroyWindow(ctrl_hwnd);
        kb_engine_free(engine);
        return 1;
    }
    SetTimer(ctrl_hwnd, kSaveTimerId, kSaveIntervalMs, nullptr);

    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    KillTimer(ctrl_hwnd, kSaveTimerId);
    server.stop();
    kb_engine_save_user_data(engine);
    kb_engine_free(engine);
    return 0;
}
