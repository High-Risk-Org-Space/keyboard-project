#include "report_dialog.hpp"

#include <shellapi.h>
#include <winhttp.h>

#include <cstdio>
#include <fstream>
#include <string>

namespace kb::daemon {
namespace {

constexpr wchar_t kDialogClass[] = L"KbReportDialog";
constexpr int kIdNote = 101;
constexpr int kIdIncludeStats = 102;
constexpr int kIdSend = 103;
constexpr int kIdCancel = 104;

struct ReportSettings {
    std::string endpoint;
    std::string route;
    std::string client_key;
    bool configured() const {
        return !endpoint.empty() && !route.empty() && !client_key.empty();
    }
};

std::wstring diag_env_path() {
    wchar_t local[MAX_PATH]{};
    if (GetEnvironmentVariableW(L"LOCALAPPDATA", local, MAX_PATH) == 0) return {};
    const std::wstring dir = std::wstring(local) + L"\\KbIme";
    CreateDirectoryW(dir.c_str(), nullptr);
    return dir + L"\\diag.env";
}

std::string trim(const std::string& s) {
    const size_t a = s.find_first_not_of(" \t\r\n\"'");
    if (a == std::string::npos) return {};
    const size_t b = s.find_last_not_of(" \t\r\n\"'");
    return s.substr(a, b - a + 1);
}

ReportSettings load_settings() {
    ReportSettings out;
    std::ifstream in(diag_env_path());
    std::string line;
    while (std::getline(in, line)) {
        const size_t eq = line.find('=');
        if (eq == std::string::npos) continue;
        const std::string key = trim(line.substr(0, eq));
        const std::string value = trim(line.substr(eq + 1));
        if (key == "DIAG_ENDPOINT") out.endpoint = value;
        if (key == "DIAG_ROUTE") out.route = value;
        if (key == "CF_INCIDENT_CLIENT_KEY" || key == "DIAG_KEY") out.client_key = value;
    }
    return out;
}

std::string wide_to_utf8(const std::wstring& w) {
    if (w.empty()) return {};
    const int n = WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()),
                                      nullptr, 0, nullptr, nullptr);
    if (n <= 0) return {};
    std::string s(static_cast<size_t>(n), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), s.data(), n,
                        nullptr, nullptr);
    return s;
}

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return {};
    const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()),
                                      nullptr, 0);
    if (n <= 0) return {};
    std::wstring w(static_cast<size_t>(n), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), n);
    return w;
}

std::string utc_timestamp() {
    SYSTEMTIME st{};
    GetSystemTime(&st);
    char buf[32];
    std::snprintf(buf, sizeof(buf), "%04d-%02d-%02dT%02d:%02d:%02dZ", st.wYear, st.wMonth,
                  st.wDay, st.wHour, st.wMinute, st.wSecond);
    return buf;
}

// POST the bundle; true only on the inbox's 204. The destination and key
// are never logged or shown.
bool send_bundle(const ReportSettings& settings, const std::string& bundle) {
    std::string base = settings.endpoint;
    while (!base.empty() && base.back() == '/') base.pop_back();
    if (base.rfind("https://", 0) != 0) return false;
    const std::string host_port = base.substr(8);
    const size_t slash = host_port.find('/');
    std::string host = host_port.substr(0, slash);
    std::string path = slash == std::string::npos ? "" : host_port.substr(slash);
    INTERNET_PORT port = INTERNET_DEFAULT_HTTPS_PORT;
    if (const size_t colon = host.rfind(':'); colon != std::string::npos) {
        port = static_cast<INTERNET_PORT>(std::stoi(host.substr(colon + 1)));
        host = host.substr(0, colon);
    }
    std::string route = settings.route;
    while (!route.empty() && route.front() == '/') route.erase(route.begin());
    path += "/" + route;

    HINTERNET session = WinHttpOpen(L"kb-ime", WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                                    WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) return false;
    WinHttpSetTimeouts(session, 5000, 5000, 5000, 5000);
    HINTERNET connect = WinHttpConnect(session, utf8_to_wide(host).c_str(), port, 0);
    HINTERNET request =
        connect ? WinHttpOpenRequest(connect, L"POST", utf8_to_wide(path).c_str(), nullptr,
                                     WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES,
                                     WINHTTP_FLAG_SECURE)
                : nullptr;
    bool ok = false;
    if (request) {
        const std::wstring headers = L"Content-Type: application/json\r\nx-client-key: " +
                                     utf8_to_wide(settings.client_key);
        if (WinHttpSendRequest(request, headers.c_str(), static_cast<DWORD>(headers.size()),
                               const_cast<char*>(bundle.data()),
                               static_cast<DWORD>(bundle.size()),
                               static_cast<DWORD>(bundle.size()), 0) &&
            WinHttpReceiveResponse(request, nullptr)) {
            DWORD status = 0;
            DWORD size = sizeof(status);
            if (WinHttpQueryHeaders(request,
                                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                                    WINHTTP_HEADER_NAME_BY_INDEX, &status, &size,
                                    WINHTTP_NO_HEADER_INDEX)) {
                ok = status == 204;
            }
        }
    }
    if (request) WinHttpCloseHandle(request);
    if (connect) WinHttpCloseHandle(connect);
    WinHttpCloseHandle(session);
    return ok;
}

struct DialogState {
    KbEngine* engine = nullptr;
    std::mutex* engine_mu = nullptr;
    HWND note = nullptr;
    HWND include_stats = nullptr;
    bool done = false;
};

void on_send(HWND hwnd, DialogState* state) {
    const ReportSettings settings = load_settings();
    if (!settings.configured()) {
        MessageBoxW(hwnd,
                    L"Set DIAG_ENDPOINT, DIAG_ROUTE and CF_INCIDENT_CLIENT_KEY in "
                    L"%LOCALAPPDATA%\\KbIme\\diag.env first (Stats panel → Report settings).",
                    L"KB IME report", MB_OK | MB_ICONINFORMATION);
        return;
    }
    const int len = GetWindowTextLengthW(state->note);
    std::wstring note_w(static_cast<size_t>(len) + 1, L'\0');
    GetWindowTextW(state->note, note_w.data(), len + 1);
    note_w.resize(static_cast<size_t>(len));
    const std::string note = wide_to_utf8(note_w);
    const bool include_stats = SendMessageW(state->include_stats, BM_GETCHECK, 0, 0) == BST_CHECKED;

    std::string bundle;
    {
        std::unique_lock<std::mutex> lock;
        if (state->engine_mu) lock = std::unique_lock<std::mutex>(*state->engine_mu);
        char* raw = kb_engine_user_report_json(
            state->engine, "kb-ime-windows", "0.1.0", "windows", utc_timestamp().c_str(),
            "windows-x64", note.c_str(), include_stats, settings.client_key.c_str(),
            settings.endpoint.c_str(), settings.route.c_str());
        bundle = raw ? raw : "";
        if (raw) kb_string_free(raw);
    }
    SetCursor(LoadCursorW(nullptr, IDC_WAIT));
    const bool ok = !bundle.empty() && send_bundle(settings, bundle);
    SetCursor(LoadCursorW(nullptr, IDC_ARROW));
    MessageBoxW(hwnd, ok ? L"Report sent." : L"Report not accepted — check settings.",
                L"KB IME report", MB_OK | (ok ? MB_ICONINFORMATION : MB_ICONWARNING));
    if (ok) {
        state->done = true;
        DestroyWindow(hwnd);
    }
}

LRESULT CALLBACK dialog_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto* state = reinterpret_cast<DialogState*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    switch (msg) {
        case WM_NCCREATE: {
            auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA,
                              reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        case WM_COMMAND:
            if (LOWORD(wp) == kIdSend && state) on_send(hwnd, state);
            if (LOWORD(wp) == kIdCancel) DestroyWindow(hwnd);
            return 0;
        case WM_CLOSE:
            DestroyWindow(hwnd);
            return 0;
        case WM_DESTROY:
            if (state) state->done = true;
            return 0;
        default:
            return DefWindowProcW(hwnd, msg, wp, lp);
    }
}

} // namespace

void open_report_settings() {
    const std::wstring path = diag_env_path();
    if (path.empty()) return;
    if (GetFileAttributesW(path.c_str()) == INVALID_FILE_ATTRIBUTES) {
        std::ofstream out(path, std::ios::binary | std::ios::trunc);
        out << "# KB IME incident report destination. Entered by you after install;\n"
               "# never commit this file. Reports are sent only when you press\n"
               "# Send in the report dialog, scrubbed on-device first.\n"
               "DIAG_ENDPOINT=\n"
               "DIAG_ROUTE=\n"
               "CF_INCIDENT_CLIENT_KEY=\n";
    }
    ShellExecuteW(nullptr, L"open", path.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
}

void show_report_dialog(HWND owner, KbEngine* engine, std::mutex* engine_mu) {
    if (!engine) return;
    static bool registered = false;
    HINSTANCE hinst = GetModuleHandleW(nullptr);
    if (!registered) {
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = &dialog_proc;
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hbrBackground = reinterpret_cast<HBRUSH>(COLOR_WINDOW + 1);
        wc.lpszClassName = kDialogClass;
        RegisterClassExW(&wc);
        registered = true;
    }
    DialogState state{engine, engine_mu, nullptr, nullptr, false};
    const int width = 460;
    const int height = 330;
    const int x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
    const int y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;
    HWND hwnd = CreateWindowExW(WS_EX_TOPMOST, kDialogClass, L"KB IME — report a problem",
                                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, x, y, width, height,
                                owner, nullptr, hinst, &state);
    if (!hwnd) return;
    CreateWindowExW(0, L"STATIC",
                    L"What went wrong? The report is scrubbed on-device and sent only "
                    L"when you press Send. Typed text is never included.",
                    WS_CHILD | WS_VISIBLE, 12, 10, width - 36, 36, hwnd, nullptr, hinst, nullptr);
    state.note = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"",
                                 WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE |
                                     ES_AUTOVSCROLL | ES_WANTRETURN,
                                 12, 52, width - 36, 150, hwnd,
                                 reinterpret_cast<HMENU>(static_cast<INT_PTR>(kIdNote)), hinst,
                                 nullptr);
    state.include_stats = CreateWindowExW(
        0, L"BUTTON", L"Include aggregate stats", WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX, 12,
        212, 220, 24, hwnd, reinterpret_cast<HMENU>(static_cast<INT_PTR>(kIdIncludeStats)),
        hinst, nullptr);
    SendMessageW(state.include_stats, BM_SETCHECK, BST_CHECKED, 0);
    CreateWindowExW(0, L"BUTTON", L"Send report", WS_CHILD | WS_VISIBLE | BS_DEFPUSHBUTTON,
                    width - 236, 248, 104, 32, hwnd,
                    reinterpret_cast<HMENU>(static_cast<INT_PTR>(kIdSend)), hinst, nullptr);
    CreateWindowExW(0, L"BUTTON", L"Cancel", WS_CHILD | WS_VISIBLE, width - 124, 248, 104, 32,
                    hwnd, reinterpret_cast<HMENU>(static_cast<INT_PTR>(kIdCancel)), hinst, nullptr);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(state.note);
    MSG msg{};
    while (!state.done && GetMessageW(&msg, nullptr, 0, 0) > 0) {
        if (!IsDialogMessageW(hwnd, &msg)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

} // namespace kb::daemon
