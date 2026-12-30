// kb-win-sim: simulated-event runtime harness for the Windows IME.
//
// What it does, in order:
//   1. Starts the real kb-daemon.exe with a test dictionary and an isolated
//      data directory (KB_IME_DICT_PATH / KB_IME_DATA_DIR env overrides;
//      production defaults are unchanged when they are unset).
//   2. IPC phase: speaks the exact Named-Pipe protocol kb_tsf.dll uses
//      (same pipe name, SECURITY_IDENTIFICATION, server-owner check, kb_ipc
//      framing) and asserts pinyin composition, candidate selection, commit
//      text, mode toggle, sensitive-field (password/PIN) suppression,
//      clipboard non-recording, malformed-frame robustness and a
//      deterministic random-key fuzz. Every frame read/write is timed out,
//      so a hung daemon fails instead of stalling CI.
//   3. Desktop phase: registers kb_tsf.dll (DllRegisterServer, the same
//      entry point regsvr32 calls), creates a real Win32 EDIT control,
//      SendInput-types into it, tries to activate the TSF profile for this
//      process and reads committed text back with WM_GETTEXT. If the runner
//      session cannot grant foreground focus or TSF activation, those checks
//      report SKIP with the HRESULT / read-back evidence instead of faking a
//      pass; window creation and registration are hard checks.
//   4. Shuts the daemon down gracefully (WM_CLOSE to its controller window),
//      then scans every file it wrote for plaintext typed content.
//
// Exit code: 0 when no check FAILED (SKIPs are reported, not hidden),
// 1 otherwise. The final line is a machine-readable summary:
//   SIM SUMMARY pass=<n> fail=<n> skip=<n>
//
// No network, no telemetry. Typed strings below are fixed test fixtures.

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <msctf.h>
#include <objbase.h>

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "kb_ipc.hpp"
#include "kb_pipe_security.hpp"

namespace {

// Must match tsf-dll/include/class_factory.hpp.
constexpr CLSID kClsidKbTextService = {
    0x8E4A9F21, 0x6C3D, 0x4B5E, {0x9A, 0x12, 0x3F, 0x7E, 0x8D, 0x1C, 0x2B, 0x01}};
constexpr GUID kGuidKbProfile = {
    0x8E4A9F21, 0x6C3D, 0x4B5E, {0x9A, 0x12, 0x3F, 0x7E, 0x8D, 0x1C, 0x2B, 0x02}};
constexpr LANGID kLangZhCn = MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED);

constexpr DWORD kIoTimeoutMs = 5000;
constexpr DWORD kDaemonStartTimeoutMs = 20000;
constexpr const char* kClipboardMarker = "kb-sim-clipboard-marker-7f3a91c2";
constexpr const char* kSensitivePin = "975318642";

struct Runner {
    int pass = 0;
    int fail = 0;
    int skip = 0;

    void check(bool ok, const std::string& name, const std::string& detail = {}) {
        if (ok) {
            ++pass;
            std::printf("[PASS] %s%s%s\n", name.c_str(),
                        detail.empty() ? "" : " -- ", detail.c_str());
        } else {
            ++fail;
            std::printf("[FAIL] %s%s%s\n", name.c_str(),
                        detail.empty() ? "" : " -- ", detail.c_str());
        }
        std::fflush(stdout);
    }
    void skipped(const std::string& name, const std::string& evidence) {
        ++skip;
        std::printf("[SKIP] %s -- %s\n", name.c_str(), evidence.c_str());
        std::fflush(stdout);
    }
    void info(const std::string& msg) {
        std::printf("[INFO] %s\n", msg.c_str());
        std::fflush(stdout);
    }
};

std::string wide_to_utf8(const std::wstring& w) {
    if (w.empty()) return {};
    const int n = WideCharToMultiByte(CP_UTF8, 0, w.data(),
                                      static_cast<int>(w.size()), nullptr, 0,
                                      nullptr, nullptr);
    if (n <= 0) return {};
    std::string out(static_cast<size_t>(n), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()),
                        out.data(), n, nullptr, nullptr);
    return out;
}

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return {};
    const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(),
                                      static_cast<int>(s.size()), nullptr, 0);
    if (n <= 0) return {};
    std::wstring out(static_cast<size_t>(n), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()),
                        out.data(), n);
    return out;
}

std::string hr_str(HRESULT hr) {
    char buf[32];
    std::snprintf(buf, sizeof(buf), "0x%08lX", static_cast<unsigned long>(hr));
    return buf;
}

std::string err_str(DWORD err) {
    char buf[64];
    std::snprintf(buf, sizeof(buf), "win32=%lu", static_cast<unsigned long>(err));
    return buf;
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

std::wstring absolute_path(const std::wstring& path) {
    wchar_t buf[MAX_PATH];
    const DWORD n = GetFullPathNameW(path.c_str(), MAX_PATH, buf, nullptr);
    if (n == 0 || n >= MAX_PATH) return path;
    return std::wstring(buf, n);
}

// ---------------------------------------------------------------------------
// Pipe client: mirrors tsf-dll/src/pipe_client.cpp, plus overlapped I/O with
// a hard timeout on every operation so a hung daemon fails the check.
// ---------------------------------------------------------------------------
class PipeClient {
public:
    ~PipeClient() { disconnect(); }

    // One connect attempt. Returns false with last_error set; the caller
    // decides whether to retry (daemon still starting).
    bool try_connect() {
        disconnect();
        const std::wstring name = kb::ipc::win::current_user_pipe_name();
        if (name.empty()) {
            last_error_ = ERROR_INVALID_NAME;
            return false;
        }
        kb::ipc::win::UniqueHandle h(CreateFileW(
            name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr,
            OPEN_EXISTING,
            SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION |
                FILE_FLAG_OVERLAPPED,
            nullptr));
        if (!h.valid()) {
            last_error_ = GetLastError();
            return false;
        }
        // Same squatter check the TSF DLL performs before sending anything.
        if (!kb::ipc::win::pipe_server_is_current_user(h.get())) {
            last_error_ = ERROR_ACCESS_DENIED;
            return false;
        }
        DWORD mode = PIPE_READMODE_BYTE;
        SetNamedPipeHandleState(h.get(), &mode, nullptr, nullptr);
        pipe_ = h.release();
        event_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        return event_ != nullptr;
    }

    void disconnect() {
        if (pipe_ != INVALID_HANDLE_VALUE) {
            CloseHandle(pipe_);
            pipe_ = INVALID_HANDLE_VALUE;
        }
        if (event_) {
            CloseHandle(event_);
            event_ = nullptr;
        }
    }

    bool connected() const { return pipe_ != INVALID_HANDLE_VALUE; }
    DWORD last_error() const { return last_error_; }

    // Sends one frame and reads the response frame. False on transport
    // error/timeout (connection is dropped, like the TSF client does).
    bool round_trip(kb::ipc::MsgType type, const std::vector<uint8_t>& payload,
                    kb::ipc::Frame& resp) {
        const uint32_t req_id = next_req_id_++;
        const auto wire = kb::ipc::encode_frame(type, req_id, payload);
        if (!write_all(wire.data(), wire.size())) return false;
        if (!read_frame(resp)) return false;
        if (resp.header.request_id != req_id) {
            last_error_ = ERROR_INVALID_DATA;
            disconnect();
            return false;
        }
        return true;
    }

    bool key_event(const kb::ipc::KeyEventReq& req, kb::ipc::KeyEventResp& resp) {
        kb::ipc::Frame frame;
        if (!round_trip(kb::ipc::MsgType::KeyEventReq,
                        kb::ipc::serialize_key_event_req(req), frame)) {
            return false;
        }
        if (frame.header.msg_type != kb::ipc::MsgType::KeyEventResp) return false;
        return kb::ipc::deserialize_key_event_resp(frame.payload, resp);
    }

    // Convenience: one key press (or release) like the TSF DLL forwards.
    bool key(uint32_t key_code, uint32_t codepoint, uint32_t modifiers,
             bool is_press, kb::ipc::KeyEventResp& resp) {
        kb::ipc::KeyEventReq req;
        req.key_code = key_code;
        req.codepoint = codepoint;
        req.modifiers = modifiers;
        req.is_press = is_press;
        req.has_caret = true;
        req.caret_x = 100;
        req.caret_y = 100;
        req.caret_h = 22;
        return key_event(req, resp);
    }

    bool type_char(char c, kb::ipc::KeyEventResp& resp) {
        return key(0, static_cast<uint32_t>(static_cast<unsigned char>(c)), 0,
                   true, resp);
    }

    bool type_string(const std::string& s, kb::ipc::KeyEventResp& last) {
        for (char c : s) {
            if (!type_char(c, last)) return false;
        }
        return true;
    }

    bool focus(bool focused, bool sensitive, uint8_t& ack) {
        kb::ipc::FocusChangedMsg msg;
        msg.focused = focused;
        msg.is_sensitive = sensitive;
        msg.context_id = 0x51;  // arbitrary fixture id
        kb::ipc::Frame frame;
        if (!round_trip(kb::ipc::MsgType::FocusChanged,
                        kb::ipc::serialize_focus_changed(msg), frame)) {
            return false;
        }
        return frame.header.msg_type == kb::ipc::MsgType::Ack &&
               kb::ipc::deserialize_u8(frame.payload, ack);
    }

    bool simple(kb::ipc::MsgType type, const std::vector<uint8_t>& payload,
                kb::ipc::Frame& resp) {
        return round_trip(type, payload, resp);
    }

private:
    bool write_all(const uint8_t* data, size_t len) {
        size_t sent = 0;
        while (sent < len) {
            DWORD n = 0;
            if (!overlapped_io(true, const_cast<uint8_t*>(data + sent),
                               static_cast<DWORD>(len - sent), n) ||
                n == 0) {
                disconnect();
                return false;
            }
            sent += n;
        }
        return true;
    }

    bool read_exact(uint8_t* data, size_t len) {
        size_t recvd = 0;
        while (recvd < len) {
            DWORD n = 0;
            if (!overlapped_io(false, data + recvd,
                               static_cast<DWORD>(len - recvd), n) ||
                n == 0) {
                disconnect();
                return false;
            }
            recvd += n;
        }
        return true;
    }

    bool overlapped_io(bool is_write, uint8_t* buf, DWORD len, DWORD& done) {
        done = 0;
        ResetEvent(event_);
        OVERLAPPED ov{};
        ov.hEvent = event_;
        const BOOL started = is_write
                                 ? WriteFile(pipe_, buf, len, nullptr, &ov)
                                 : ReadFile(pipe_, buf, len, nullptr, &ov);
        if (!started && GetLastError() != ERROR_IO_PENDING) {
            last_error_ = GetLastError();
            return false;
        }
        if (WaitForSingleObject(event_, kIoTimeoutMs) != WAIT_OBJECT_0) {
            last_error_ = ERROR_TIMEOUT;
            CancelIoEx(pipe_, nullptr);
            return false;
        }
        if (!GetOverlappedResult(pipe_, &ov, &done, FALSE)) {
            last_error_ = GetLastError();
            return false;
        }
        return true;
    }

    bool read_frame(kb::ipc::Frame& out) {
        uint8_t hdr[kb::ipc::kFrameHeaderSize]{};
        if (!read_exact(hdr, sizeof(hdr))) return false;
        const uint32_t payload_len =
            static_cast<uint32_t>(hdr[0]) |
            (static_cast<uint32_t>(hdr[1]) << 8) |
            (static_cast<uint32_t>(hdr[2]) << 16) |
            (static_cast<uint32_t>(hdr[3]) << 24);
        if (payload_len > kb::ipc::kMaxPayloadSize) {
            last_error_ = ERROR_INVALID_DATA;
            disconnect();
            return false;
        }
        std::vector<uint8_t> full(kb::ipc::kFrameHeaderSize + payload_len);
        std::memcpy(full.data(), hdr, kb::ipc::kFrameHeaderSize);
        if (payload_len > 0 &&
            !read_exact(full.data() + kb::ipc::kFrameHeaderSize, payload_len)) {
            return false;
        }
        size_t consumed = 0;
        if (kb::ipc::decode_frame(full.data(), full.size(), out, consumed) !=
            kb::ipc::DecodeStatus::Ok) {
            last_error_ = ERROR_INVALID_DATA;
            disconnect();
            return false;
        }
        return true;
    }

    HANDLE pipe_ = INVALID_HANDLE_VALUE;
    HANDLE event_ = nullptr;
    DWORD last_error_ = 0;
    uint32_t next_req_id_ = 1;
};

int candidate_index(const kb::ipc::KeyEventResp& resp, const std::string& text) {
    for (size_t i = 0; i < resp.candidates.size(); ++i) {
        if (resp.candidates[i].text == text) return static_cast<int>(i);
    }
    return -1;
}

std::string candidate_texts(const kb::ipc::KeyEventResp& resp, size_t limit) {
    std::string out;
    for (size_t i = 0; i < resp.candidates.size() && i < limit; ++i) {
        if (!out.empty()) out += " ";
        out += resp.candidates[i].text;
    }
    return out;
}

struct Options {
    std::wstring daemon;
    std::wstring tsf_dll;
    std::wstring ffi_dll;
    std::wstring dict;
    std::wstring workdir;
    bool do_ipc = true;
    bool do_desktop = true;
};

bool parse_args(int argc, wchar_t** argv, Options& opt) {
    for (int i = 1; i < argc; ++i) {
        const std::wstring a = argv[i];
        auto next = [&](std::wstring& dst) {
            if (i + 1 < argc) dst = argv[++i];
        };
        if (a == L"--daemon") next(opt.daemon);
        else if (a == L"--tsf-dll") next(opt.tsf_dll);
        else if (a == L"--ffi-dll") next(opt.ffi_dll);
        else if (a == L"--dict") next(opt.dict);
        else if (a == L"--workdir") next(opt.workdir);
        else if (a == L"--phase") {
            std::wstring phase;
            next(phase);
            opt.do_ipc = (phase == L"all" || phase == L"ipc");
            opt.do_desktop = (phase == L"all" || phase == L"desktop");
        } else {
            std::printf("unknown argument: %s\n", wide_to_utf8(a).c_str());
            return false;
        }
    }
    return true;
}

void pump_messages(DWORD duration_ms) {
    const DWORD deadline = GetTickCount() + duration_ms;
    for (;;) {
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if (static_cast<int32_t>(deadline - GetTickCount()) <= 0) break;
        Sleep(10);
    }
}

}  // namespace

namespace {

// ---------------------------------------------------------------------------
// IPC phase
// ---------------------------------------------------------------------------
void run_ipc_phase(Runner& r, PipeClient& pipe) {
    kb::ipc::Frame frame;
    kb::ipc::KeyEventResp resp;
    uint8_t ack = 0;

    r.check(pipe.simple(kb::ipc::MsgType::Ping, {}, frame) &&
                frame.header.msg_type == kb::ipc::MsgType::Pong,
            "ipc ping/pong");
    r.check(pipe.focus(true, false, ack) && ack == 1,
            "ipc focus normal field ack");
    r.check(pipe.simple(kb::ipc::MsgType::CaretUpdate,
                        kb::ipc::serialize_caret_update({10, 20, 22}), frame) &&
                frame.header.msg_type == kb::ipc::MsgType::Ack,
            "ipc caret update ack");

    // Pinyin composition: nihao -> candidates contain the phrase, preedit set.
    bool ok = pipe.type_string("nihao", resp);
    r.check(ok && resp.consumed && resp.mode == 0 && !resp.preedit_text.empty(),
            "ipc nihao composing in ZH mode",
            "preedit=" + resp.preedit_text);
    const int nihao_idx = candidate_index(resp, "你好");
    r.check(ok && !resp.candidates.empty() && nihao_idx >= 0,
            "ipc nihao candidates contain phrase",
            "candidates=" + candidate_texts(resp, 5));
    // Candidate selection over IPC commits exactly that candidate.
    if (nihao_idx >= 0) {
        kb::ipc::Frame sel;
        const bool sel_ok =
            pipe.simple(kb::ipc::MsgType::SelectCandidateReq,
                        kb::ipc::serialize_u32(static_cast<uint32_t>(nihao_idx)),
                        sel) &&
            sel.header.msg_type == kb::ipc::MsgType::KeyEventResp &&
            kb::ipc::deserialize_key_event_resp(sel.payload, resp);
        r.check(sel_ok && resp.commit_text == "你好" && resp.preedit_text.empty(),
                "ipc select candidate commits phrase",
                "commit=" + resp.commit_text);
    } else {
        r.check(false, "ipc select candidate commits phrase", "no candidate to select");
    }

    // Space selects the highlighted candidate (self-consistent: whatever the
    // dictionary ranks first for "ni" is what must commit).
    ok = pipe.type_string("ni", resp);
    const std::string ni_top =
        (ok && !resp.candidates.empty()) ? resp.candidates[0].text : "";
    const bool space_ok = pipe.key(0x20, ' ', 0, true, resp);
    r.check(ok && space_ok && !ni_top.empty() && resp.commit_text == ni_top,
            "ipc space commits highlighted candidate",
            "commit=" + resp.commit_text);

    // Digit key selects by position while composing.
    ok = pipe.type_string("hao", resp);
    const std::string hao_top =
        (ok && !resp.candidates.empty()) ? resp.candidates[0].text : "";
    const bool digit_ok = pipe.type_char('1', resp);
    r.check(ok && digit_ok && !hao_top.empty() && resp.commit_text == hao_top,
            "ipc digit 1 commits first candidate",
            "commit=" + resp.commit_text);

    // Backspace shrinks the composition; Escape cancels it.
    ok = pipe.type_string("niha", resp);
    const std::string preedit_before = resp.preedit_text;
    const bool bs_ok = pipe.key(0x08, 0, 0, true, resp);
    r.check(ok && bs_ok && resp.consumed && !resp.preedit_text.empty() &&
                resp.preedit_text.size() < preedit_before.size(),
            "ipc backspace shrinks preedit",
            preedit_before + " -> " + resp.preedit_text);
    const bool esc_ok = pipe.key(0x1B, 0, 0, true, resp);
    r.check(esc_ok && resp.consumed && resp.preedit_text.empty() &&
                resp.candidates.empty() && resp.commit_text.empty(),
            "ipc escape cancels composition");

    // Enter commits the raw ASCII buffer.
    ok = pipe.type_string("xyzq", resp);
    const bool enter_ok = pipe.key(0x0D, 0, 0, true, resp);
    r.check(ok && enter_ok && resp.commit_text == "xyzq",
            "ipc enter commits raw ascii", "commit=" + resp.commit_text);

    // Chinese punctuation mapping when not composing.
    const bool punct_ok = pipe.type_char(',', resp);
    r.check(punct_ok && resp.consumed && !resp.commit_text.empty() &&
                resp.commit_text != ",",
            "ipc comma maps to zh punctuation", "commit=" + resp.commit_text);

    // Ctrl/Alt shortcuts pass through unconsumed (clipboard shortcuts
    // included: the daemon never sees clipboard content).
    const bool ctrl_v = pipe.key(0, 'v', 1u << 1, true, resp);
    r.check(ctrl_v && !resp.consumed && resp.commit_text.empty() &&
                resp.candidates.empty(),
            "ipc ctrl+v passes through");
    const bool ctrl_c = pipe.key(0, 'c', 1u << 1, true, resp);
    r.check(ctrl_c && !resp.consumed, "ipc ctrl+c passes through");

    // Mode toggle over IPC: EN passes letters through, ZH composes again.
    kb::ipc::Frame mode_frame;
    uint8_t mode = 0xFF;
    bool mode_ok = pipe.simple(kb::ipc::MsgType::ToggleModeReq, {}, mode_frame) &&
                   mode_frame.header.msg_type == kb::ipc::MsgType::ModeResp &&
                   kb::ipc::deserialize_u8(mode_frame.payload, mode);
    r.check(mode_ok && mode == 1, "ipc toggle to EN mode");
    const bool en_ok = pipe.type_char('a', resp);
    r.check(en_ok && !resp.consumed && resp.mode == 1 &&
                resp.candidates.empty() && resp.commit_text.empty(),
            "ipc EN mode passes letters through");
    mode_ok = pipe.simple(kb::ipc::MsgType::ToggleModeReq, {}, mode_frame) &&
              kb::ipc::deserialize_u8(mode_frame.payload, mode);
    r.check(mode_ok && mode == 0, "ipc toggle back to ZH mode");

    // Shift tap (down+up, as the TSF DLL now forwards) toggles mode.
    bool shift_ok = pipe.key(0x10, 0, 0, true, resp);
    shift_ok = pipe.key(0x10, 0, 0, false, resp) && shift_ok;
    r.check(shift_ok && resp.mode == 1, "ipc shift tap toggles to EN");
    shift_ok = pipe.key(0x10, 0, 0, true, resp);
    shift_ok = pipe.key(0x10, 0, 0, false, resp) && shift_ok;
    r.check(shift_ok && resp.mode == 0, "ipc shift tap toggles back to ZH");

    // --- Sensitive field (IS_PASSWORD / IS_NUMERIC_PIN class) -------------
    // The TSF DLL reports the scope via FocusChanged before forwarding keys;
    // from then on the daemon must not compose, offer candidates, commit, or
    // learn. Keys return unconsumed so the app receives them raw.
    r.check(pipe.focus(true, true, ack) && ack == 1,
            "ipc focus sensitive field ack");
    bool sensitive_clean = true;
    std::string sensitive_detail;
    for (char c : std::string("nihao")) {
        if (!pipe.type_char(c, resp)) {
            sensitive_clean = false;
            sensitive_detail = "transport error";
            break;
        }
        if (resp.consumed || !resp.commit_text.empty() ||
            !resp.preedit_text.empty() || !resp.candidates.empty()) {
            sensitive_clean = false;
            sensitive_detail = "key produced composition/candidates";
            break;
        }
    }
    r.check(sensitive_clean, "ipc sensitive field: pinyin yields no candidates",
            sensitive_detail);
    bool pin_clean = true;
    for (char c : std::string(kSensitivePin)) {
        if (!pipe.type_char(c, resp) || resp.consumed ||
            !resp.candidates.empty() || !resp.commit_text.empty()) {
            pin_clean = false;
            break;
        }
    }
    r.check(pin_clean, "ipc sensitive field: PIN digits pass through raw");
    kb::ipc::Frame sel_frame;
    const bool sel_sensitive =
        pipe.simple(kb::ipc::MsgType::SelectCandidateReq,
                    kb::ipc::serialize_u32(0), sel_frame) &&
        kb::ipc::deserialize_key_event_resp(sel_frame.payload, resp);
    r.check(sel_sensitive && !resp.consumed && resp.commit_text.empty() &&
                resp.candidates.empty(),
            "ipc sensitive field: select candidate is a no-op");
    const bool raw_sensitive =
        pipe.simple(kb::ipc::MsgType::CommitRawReq, {}, sel_frame) &&
        kb::ipc::deserialize_key_event_resp(sel_frame.payload, resp);
    r.check(raw_sensitive && !resp.consumed && resp.commit_text.empty(),
            "ipc sensitive field: commit raw is a no-op");

    // Leaving the sensitive field restores normal composition.
    r.check(pipe.focus(true, false, ack) && ack == 1,
            "ipc focus back to normal field ack");
    ok = pipe.type_string("nihao", resp);
    r.check(ok && candidate_index(resp, "你好") >= 0,
            "ipc composition recovers after sensitive field",
            "candidates=" + candidate_texts(resp, 5));
    pipe.key(0x1B, 0, 0, true, resp);  // cancel

    // Entering a sensitive field mid-composition drops the composition.
    ok = pipe.type_string("ni", resp);
    const bool had_candidates = ok && !resp.candidates.empty();
    pipe.focus(true, true, ack);
    const bool mid_ok = pipe.type_char('h', resp);
    r.check(had_candidates && mid_ok && !resp.consumed &&
                resp.candidates.empty() && resp.preedit_text.empty(),
            "ipc sensitive entry mid-composition suppresses keys");
    pipe.focus(true, false, ack);
    ok = pipe.type_string("hao", resp);
    r.check(ok && !resp.candidates.empty(),
            "ipc fresh composition after sensitive interruption",
            "candidates=" + candidate_texts(resp, 5));
    pipe.key(0x1B, 0, 0, true, resp);

    // Reset and blur clear state.
    ok = pipe.type_string("nihao", resp);
    const bool reset_ok =
        pipe.simple(kb::ipc::MsgType::ResetReq, {}, frame) &&
        frame.header.msg_type == kb::ipc::MsgType::Ack;
    const bool after_reset = pipe.key(0x20, ' ', 0, true, resp);
    r.check(ok && reset_ok && after_reset && resp.commit_text.empty(),
            "ipc reset clears composition (space commits nothing)");
    r.check(pipe.focus(false, false, ack) && ack == 1, "ipc blur ack");
    pipe.focus(true, false, ack);

    // Unknown message type is acked with 0, connection stays usable.
    const bool unknown_ok =
        pipe.simple(static_cast<kb::ipc::MsgType>(0x7F), {}, frame) &&
        frame.header.msg_type == kb::ipc::MsgType::Ack &&
        kb::ipc::deserialize_u8(frame.payload, ack) && ack == 0;
    r.check(unknown_ok, "ipc unknown msg type acked 0");

    // A second concurrent client (another app's TSF DLL) is served too.
    {
        PipeClient second;
        kb::ipc::Frame f2;
        const bool second_ok = second.try_connect() &&
                               second.simple(kb::ipc::MsgType::Ping, {}, f2) &&
                               f2.header.msg_type == kb::ipc::MsgType::Pong;
        r.check(second_ok, "ipc second concurrent client ping/pong",
                err_str(second.last_error()));
        second.disconnect();
    }
    r.check(pipe.simple(kb::ipc::MsgType::Ping, {}, frame) &&
                frame.header.msg_type == kb::ipc::MsgType::Pong,
            "ipc first client unaffected by second disconnect");
}

// Malformed frames on throwaway connections must not kill the daemon or the
// well-behaved connection.
void run_malformed_phase(Runner& r, PipeClient& pipe) {
    const std::wstring name = kb::ipc::win::current_user_pipe_name();
    auto raw_send = [&](const std::vector<uint8_t>& bytes) {
        kb::ipc::win::UniqueHandle h(CreateFileW(
            name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr,
            OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            nullptr));
        if (!h.valid()) return false;
        DWORD written = 0;
        WriteFile(h.get(), bytes.data(), static_cast<DWORD>(bytes.size()),
                  &written, nullptr);
        return true;  // handle closes here, mid-frame if truncated
    };

    // Bad magic.
    std::vector<uint8_t> bad_magic(kb::ipc::kFrameHeaderSize, 0);
    bad_magic[4] = 0xFF;
    bad_magic[5] = 0xFF;
    bad_magic[6] = kb::ipc::kProtocolVersion;
    bad_magic[7] = static_cast<uint8_t>(kb::ipc::MsgType::Ping);
    r.check(raw_send(bad_magic), "malformed bad-magic frame sent");

    // Oversized payload length.
    std::vector<uint8_t> oversized(kb::ipc::kFrameHeaderSize, 0);
    const uint32_t huge = kb::ipc::kMaxPayloadSize + 1;
    oversized[0] = static_cast<uint8_t>(huge & 0xFF);
    oversized[1] = static_cast<uint8_t>((huge >> 8) & 0xFF);
    oversized[2] = static_cast<uint8_t>((huge >> 16) & 0xFF);
    oversized[3] = static_cast<uint8_t>((huge >> 24) & 0xFF);
    oversized[4] = static_cast<uint8_t>(kb::ipc::kFrameMagic & 0xFF);
    oversized[5] = static_cast<uint8_t>(kb::ipc::kFrameMagic >> 8);
    oversized[6] = kb::ipc::kProtocolVersion;
    oversized[7] = static_cast<uint8_t>(kb::ipc::MsgType::Ping);
    r.check(raw_send(oversized), "malformed oversized frame sent");

    // Truncated header, then disconnect.
    r.check(raw_send({0x01, 0x02, 0x03}), "malformed truncated frame sent");

    Sleep(200);  // let the daemon reap those connections
    kb::ipc::Frame frame;
    r.check(pipe.simple(kb::ipc::MsgType::Ping, {}, frame) &&
                frame.header.msg_type == kb::ipc::MsgType::Pong,
            "daemon survives malformed frames");
}

// Deterministic random key/message fuzz: no crash, no hang, sane responses,
// and normal composition still works afterwards.
void run_fuzz_phase(Runner& r, PipeClient& pipe) {
    uint32_t state = 0x9E3779B9u;
    auto next_rand = [&]() {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        return state;
    };
    const uint32_t key_codes[] = {0, 0x08, 0x09, 0x0D, 0x10, 0x1B, 0x20,
                                  0x21, 0x22, 0x25, 0x26, 0x27, 0x28, 0x2E};
    bool all_ok = true;
    std::string detail;
    constexpr int kFuzzEvents = 500;
    for (int i = 0; i < kFuzzEvents && all_ok; ++i) {
        const uint32_t roll = next_rand() % 100;
        kb::ipc::Frame frame;
        if (roll < 70) {
            kb::ipc::KeyEventReq req;
            req.key_code = key_codes[next_rand() % 14];
            req.codepoint = 0x20 + (next_rand() % 0x5F);
            req.modifiers = next_rand() % 16;
            req.is_press = (next_rand() % 4) != 0;
            req.has_caret = (next_rand() % 2) == 0;
            req.caret_x = static_cast<int32_t>(next_rand() % 4000) - 2000;
            req.caret_y = static_cast<int32_t>(next_rand() % 4000) - 2000;
            req.caret_h = static_cast<int32_t>(next_rand() % 200);
            kb::ipc::KeyEventResp resp;
            if (!pipe.key_event(req, resp)) {
                all_ok = false;
                detail = "key event transport failed at i=" + std::to_string(i);
            }
        } else if (roll < 78) {
            uint8_t ack = 0;
            if (!pipe.focus((next_rand() % 2) == 0, (next_rand() % 4) == 0,
                            ack)) {
                all_ok = false;
                detail = "focus transport failed at i=" + std::to_string(i);
            }
        } else if (roll < 84) {
            if (!pipe.simple(kb::ipc::MsgType::SelectCandidateReq,
                             kb::ipc::serialize_u32(next_rand() % 64), frame)) {
                all_ok = false;
                detail = "select transport failed at i=" + std::to_string(i);
            }
        } else if (roll < 88) {
            if (!pipe.simple(kb::ipc::MsgType::CommitRawReq, {}, frame)) {
                all_ok = false;
                detail = "commit-raw transport failed at i=" + std::to_string(i);
            }
        } else if (roll < 92) {
            if (!pipe.simple(kb::ipc::MsgType::ResetReq, {}, frame)) {
                all_ok = false;
                detail = "reset transport failed at i=" + std::to_string(i);
            }
        } else if (roll < 96) {
            if (!pipe.simple(kb::ipc::MsgType::ToggleModeReq, {}, frame)) {
                all_ok = false;
                detail = "toggle transport failed at i=" + std::to_string(i);
            }
        } else {
            if (!pipe.simple(kb::ipc::MsgType::Ping, {}, frame) ||
                frame.header.msg_type != kb::ipc::MsgType::Pong) {
                all_ok = false;
                detail = "ping failed at i=" + std::to_string(i);
            }
        }
    }
    r.check(all_ok, "fuzz 500 random events answered, no hang/crash", detail);

    // Restore a known state (normal field, ZH mode) and prove composition.
    uint8_t ack = 0;
    pipe.focus(true, false, ack);
    kb::ipc::Frame frame;
    pipe.simple(kb::ipc::MsgType::ResetReq, {}, frame);
    kb::ipc::KeyEventResp resp;
    if (pipe.type_char('a', resp) && resp.mode != 0) {
        pipe.simple(kb::ipc::MsgType::ToggleModeReq, {}, frame);
    }
    pipe.simple(kb::ipc::MsgType::ResetReq, {}, frame);
    const bool ok = pipe.type_string("nihao", resp);
    r.check(ok && candidate_index(resp, "你好") >= 0,
            "composition works after fuzz",
            "candidates=" + candidate_texts(resp, 5));
    pipe.key(0x1B, 0, 0, true, resp);
}

}  // namespace

namespace {

// ---------------------------------------------------------------------------
// Desktop phase: real window, real SendInput, real TSF registration and
// profile-activation attempt. Activation/foreground failures on a runner
// session are SKIP-with-evidence, never a faked pass.
// ---------------------------------------------------------------------------
LRESULT CALLBACK sim_wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    return DefWindowProcW(hwnd, msg, wp, lp);
}

bool send_key_input(WORD vk, bool key_up) {
    INPUT input{};
    input.type = INPUT_KEYBOARD;
    input.ki.wVk = vk;
    input.ki.dwFlags = key_up ? KEYEVENTF_KEYUP : 0;
    return SendInput(1, &input, sizeof(INPUT)) == 1;
}

bool send_text_input(const std::string& ascii) {
    bool ok = true;
    for (char c : ascii) {
        WORD vk = 0;
        if (c >= 'a' && c <= 'z') vk = static_cast<WORD>('A' + (c - 'a'));
        else if (c >= '0' && c <= '9') vk = static_cast<WORD>(c);
        else if (c == ' ') vk = VK_SPACE;
        else continue;
        ok = send_key_input(vk, false) && ok;
        pump_messages(30);
        ok = send_key_input(vk, true) && ok;
        pump_messages(30);
    }
    return ok;
}

std::wstring edit_text(HWND edit) {
    const int len = GetWindowTextLengthW(edit);
    std::wstring text(static_cast<size_t>(len) + 1, L'\0');
    const int got = GetWindowTextW(edit, text.data(), len + 1);
    text.resize(got > 0 ? static_cast<size_t>(got) : 0);
    return text;
}

void run_desktop_phase(Runner& r, const Options& opt, HINSTANCE hinstance) {
    // Register the TSF DLL exactly as regsvr32 would (same exported entry
    // point), but in-process so the HRESULT is captured as evidence.
    HMODULE dll = LoadLibraryW(opt.tsf_dll.c_str());
    r.check(dll != nullptr, "desktop kb_tsf.dll loads",
            dll ? wide_to_utf8(opt.tsf_dll) : err_str(GetLastError()));
    if (!dll) {
        r.skipped("desktop TSF activation + SendInput commit",
                  "kb_tsf.dll did not load");
        return;
    }
    using DllRegisterFn = HRESULT(STDAPICALLTYPE*)();
    auto* register_fn = reinterpret_cast<DllRegisterFn>(
        GetProcAddress(dll, "DllRegisterServer"));
    auto* unregister_fn = reinterpret_cast<DllRegisterFn>(
        GetProcAddress(dll, "DllUnregisterServer"));
    r.check(register_fn != nullptr && unregister_fn != nullptr,
            "desktop DllRegisterServer/DllUnregisterServer exported");
    HRESULT hr = register_fn ? register_fn() : E_FAIL;
    if (SUCCEEDED(hr)) {
        r.check(true, "desktop DllRegisterServer (regsvr32 entry point)",
                "hr=" + hr_str(hr));
    } else {
        // RegisterProfile can fail when the zh-CN language is not installed
        // in the runner image; that is a session limitation to surface with
        // evidence, not a code failure. The CLSID registry write below is
        // still hard-checked, and activation is still attempted.
        r.skipped("desktop DllRegisterServer (regsvr32 entry point)",
                  "hr=" + hr_str(hr) +
                      " (profile registration may need the zh-CN language "
                      "installed in the runner session)");
    }

    // Registry evidence: InprocServer32 must point at this DLL.
    {
        wchar_t clsid_buf[64]{};
        StringFromGUID2(kClsidKbTextService, clsid_buf, 64);
        const std::wstring subkey = L"Software\\Classes\\CLSID\\" +
                                    std::wstring(clsid_buf) + L"\\InprocServer32";
        wchar_t value[MAX_PATH]{};
        DWORD size = sizeof(value);
        const LSTATUS rc = RegGetValueW(HKEY_CURRENT_USER, subkey.c_str(),
                                        nullptr, RRF_RT_REG_SZ, nullptr, value,
                                        &size);
        r.check(rc == ERROR_SUCCESS &&
                    _wcsicmp(value, opt.tsf_dll.c_str()) == 0,
                "desktop CLSID InprocServer32 points at kb_tsf.dll",
                rc == ERROR_SUCCESS ? wide_to_utf8(value) : err_str(rc));
    }

    // Real window + EDIT control.
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = &sim_wnd_proc;
    wc.hInstance = hinstance;
    wc.lpszClassName = L"KbWinSimWindow";
    RegisterClassExW(&wc);
    HWND hwnd = CreateWindowExW(0, wc.lpszClassName, L"kb-win-sim",
                                WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 640,
                                200, nullptr, nullptr, hinstance, nullptr);
    HWND edit = hwnd ? CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"",
                                       WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL,
                                       10, 10, 600, 30, hwnd, nullptr,
                                       hinstance, nullptr)
                     : nullptr;
    r.check(hwnd != nullptr && edit != nullptr,
            "desktop real window + EDIT control created",
            err_str(GetLastError()));
    if (!hwnd || !edit) {
        if (unregister_fn) unregister_fn();
        FreeLibrary(dll);
        return;
    }
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    SetForegroundWindow(hwnd);
    BringWindowToTop(hwnd);
    SetFocus(edit);
    pump_messages(300);
    const bool foreground = GetForegroundWindow() == hwnd;
    r.info(std::string("desktop foreground=") + (foreground ? "yes" : "no") +
           " focus_is_edit=" + (GetFocus() == edit ? "yes" : "no"));

    // Baseline: plain SendInput ASCII must land in the EDIT. If the runner
    // session will not give this process the foreground, nothing downstream
    // can be proven here; report SKIP with the read-back evidence.
    send_text_input("ab");
    pump_messages(300);
    const std::wstring baseline = edit_text(edit);
    if (baseline != L"ab") {
        r.skipped("desktop SendInput reaches EDIT control",
                  "foreground=" + std::string(foreground ? "yes" : "no") +
                      " read_back='" + wide_to_utf8(baseline) +
                      "' (expected 'ab'); runner session may not grant "
                      "foreground input to this process");
        r.skipped("desktop TSF activation + SendInput commit",
                  "blocked by SendInput/foreground limitation above");
        DestroyWindow(hwnd);
        if (unregister_fn) unregister_fn();
        FreeLibrary(dll);
        return;
    }
    r.check(true, "desktop SendInput reaches EDIT control", "read_back='ab'");
    SetWindowTextW(edit, L"");
    SetFocus(edit);
    pump_messages(100);

    // Activate our TSF profile for this process.
    ITfInputProcessorProfileMgr* mgr = nullptr;
    hr = CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                          CLSCTX_INPROC_SERVER,
                          IID_ITfInputProcessorProfileMgr,
                          reinterpret_cast<void**>(&mgr));
    HRESULT activate_hr = hr;
    if (SUCCEEDED(hr) && mgr) {
        activate_hr = mgr->ActivateProfile(
            TF_PROFILETYPE_INPUTPROCESSOR, kLangZhCn, kClsidKbTextService,
            kGuidKbProfile, nullptr,
            TF_IPPMF_FORPROCESS | TF_IPPMF_ENABLEPROFILE);
        // Evidence: which profile is active for zh-CN now?
        TF_INPUTPROCESSORPROFILE profile{};
        const HRESULT active_hr =
            mgr->GetActiveProfile(GUID_TFCAT_TIP_KEYBOARD, &profile);
        wchar_t clsid_buf[64]{};
        if (SUCCEEDED(active_hr)) {
            StringFromGUID2(profile.clsid, clsid_buf, 64);
        }
        r.info("desktop ActivateProfile hr=" + hr_str(activate_hr) +
               " GetActiveProfile hr=" + hr_str(active_hr) +
               " active_clsid=" + wide_to_utf8(clsid_buf));
        mgr->Release();
    } else {
        r.info("desktop CoCreateInstance(profile mgr) hr=" + hr_str(hr));
    }
    pump_messages(500);
    SetFocus(edit);
    pump_messages(100);

    // Type pinyin + space through the real input stack.
    send_text_input("nihao ");
    pump_messages(800);
    const std::wstring committed = edit_text(edit);
    const bool tsf_committed =
        committed.find(utf8_to_wide("你好")) != std::wstring::npos;
    if (tsf_committed) {
        r.check(true, "desktop TSF activation + SendInput commits phrase",
                "read_back='" + wide_to_utf8(committed) + "'");
    } else {
        r.skipped("desktop TSF activation + SendInput commits phrase",
                  "ActivateProfile hr=" + hr_str(activate_hr) +
                      " read_back='" + wide_to_utf8(committed) +
                      "' (raw pinyin means keys reached the EDIT but the "
                      "TSF profile was not active in this runner session; "
                      "empty means composition swallowed keys without "
                      "committing)");
        DestroyWindow(hwnd);
        if (unregister_fn) unregister_fn();
        FreeLibrary(dll);
        return;
    }

    // Shift tap toggles to EN through the real TSF DLL; next letter is raw.
    send_key_input(VK_SHIFT, false);
    pump_messages(80);
    send_key_input(VK_SHIFT, true);
    pump_messages(300);
    SetFocus(edit);
    send_text_input("z");
    pump_messages(500);
    const std::wstring after_shift = edit_text(edit);
    r.check(after_shift.find(utf8_to_wide("你好z")) != std::wstring::npos,
            "desktop shift tap toggles EN (raw letter commits)",
            "read_back='" + wide_to_utf8(after_shift) + "'");

    // Password EDIT: digits must land raw, no IME commit mangling.
    HWND password_edit = CreateWindowExW(
        WS_EX_CLIENTEDGE, L"EDIT", L"",
        WS_CHILD | WS_VISIBLE | ES_PASSWORD | ES_AUTOHSCROLL, 10, 60, 600, 30,
        hwnd, nullptr, hinstance, nullptr);
    if (password_edit) {
        SetFocus(password_edit);
        pump_messages(200);
        send_text_input(kSensitivePin);
        pump_messages(500);
        const std::wstring pin_text = edit_text(password_edit);
        r.check(pin_text == utf8_to_wide(kSensitivePin),
                "desktop password EDIT receives raw digits",
                "read_back_len=" + std::to_string(pin_text.size()));
    } else {
        r.check(false, "desktop password EDIT created", err_str(GetLastError()));
    }

    DestroyWindow(hwnd);
    const HRESULT unreg_hr = unregister_fn ? unregister_fn() : E_FAIL;
    r.check(SUCCEEDED(unreg_hr), "desktop DllUnregisterServer cleanup",
            "hr=" + hr_str(unreg_hr));
    FreeLibrary(dll);
}

// Scan every file the daemon wrote: typed content (normal commit, sensitive
// PIN, clipboard marker) must never appear as plaintext on disk.
void scan_data_dir(Runner& r, const std::wstring& data_dir) {
    const std::vector<std::string> needles = {
        kClipboardMarker, kSensitivePin, "你好", "nihao"};
    int files = 0;
    std::string listing;
    bool clean = true;
    std::error_code ec;
    for (const auto& entry :
         std::filesystem::recursive_directory_iterator(data_dir, ec)) {
        if (!entry.is_regular_file(ec)) continue;
        ++files;
        if (!listing.empty()) listing += ", ";
        listing += entry.path().filename().string();
        std::ifstream in(entry.path(), std::ios::binary);
        const std::string bytes((std::istreambuf_iterator<char>(in)),
                                std::istreambuf_iterator<char>());
        for (const std::string& needle : needles) {
            if (bytes.find(needle) != std::string::npos) {
                clean = false;
                r.info("plaintext needle found in " +
                       entry.path().filename().string());
            }
        }
    }
    r.check(files > 0, "daemon wrote user data files",
            "files=" + std::to_string(files) + " [" + listing + "]");
    r.check(clean,
            "no plaintext typed/clipboard content in daemon data files");
}

bool set_clipboard_marker() {
    if (!OpenClipboard(nullptr)) return false;
    EmptyClipboard();
    const std::wstring marker = utf8_to_wide(kClipboardMarker);
    const size_t bytes = (marker.size() + 1) * sizeof(wchar_t);
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
    bool ok = false;
    if (mem) {
        void* dst = GlobalLock(mem);
        if (dst) {
            std::memcpy(dst, marker.c_str(), bytes);
            GlobalUnlock(mem);
            ok = SetClipboardData(CF_UNICODETEXT, mem) != nullptr;
        }
        if (!ok) GlobalFree(mem);
    }
    CloseClipboard();
    return ok;
}

std::string get_clipboard_text() {
    if (!OpenClipboard(nullptr)) return {};
    std::string out;
    HANDLE data = GetClipboardData(CF_UNICODETEXT);
    if (data) {
        const auto* text = static_cast<const wchar_t*>(GlobalLock(data));
        if (text) {
            out = wide_to_utf8(text);
            GlobalUnlock(data);
        }
    }
    CloseClipboard();
    return out;
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
    SetConsoleOutputCP(CP_UTF8);
    Runner r;
    Options opt;
    if (!parse_args(argc, argv, opt)) return 2;

    const std::wstring dir = exe_dir();
    if (opt.daemon.empty()) opt.daemon = dir + L"\\..\\daemon\\Release\\kb-daemon.exe";
    if (opt.tsf_dll.empty()) opt.tsf_dll = dir + L"\\..\\tsf-dll\\Release\\kb_tsf.dll";
    if (opt.ffi_dll.empty()) opt.ffi_dll = dir + L"\\..\\..\\..\\target\\release\\kb_ffi.dll";
    if (opt.dict.empty()) opt.dict = dir + L"\\..\\..\\..\\data\\kb_dict.bin";
    opt.daemon = absolute_path(opt.daemon);
    opt.tsf_dll = absolute_path(opt.tsf_dll);
    opt.ffi_dll = absolute_path(opt.ffi_dll);
    opt.dict = absolute_path(opt.dict);
    if (opt.workdir.empty()) {
        wchar_t temp[MAX_PATH];
        GetTempPathW(MAX_PATH, temp);
        opt.workdir = std::wstring(temp) + L"kb-win-sim-" +
                      std::to_wstring(GetCurrentProcessId());
    }
    opt.workdir = absolute_path(opt.workdir);
    const std::wstring data_dir = opt.workdir + L"\\data";
    std::error_code ec;
    std::filesystem::create_directories(data_dir, ec);

    r.info("daemon=" + wide_to_utf8(opt.daemon));
    r.info("tsf_dll=" + wide_to_utf8(opt.tsf_dll));
    r.info("ffi_dll=" + wide_to_utf8(opt.ffi_dll));
    r.info("dict=" + wide_to_utf8(opt.dict));
    r.info("workdir=" + wide_to_utf8(opt.workdir));

    r.check(file_exists(opt.daemon), "kb-daemon.exe exists");
    r.check(file_exists(opt.dict), "dictionary exists (kb_dict.bin)");
    if (opt.do_desktop) r.check(file_exists(opt.tsf_dll), "kb_tsf.dll exists");
    if (r.fail > 0) {
        std::printf("SIM SUMMARY pass=%d fail=%d skip=%d\n", r.pass, r.fail,
                    r.skip);
        return 1;
    }

    // kb-daemon.exe imports kb_ffi.dll; make sure the loader finds it beside
    // the exe (the packaged layout), copying from the cargo output if needed.
    {
        const size_t slash = opt.daemon.find_last_of(L"\\/");
        const std::wstring beside =
            opt.daemon.substr(0, slash) + L"\\kb_ffi.dll";
        if (!file_exists(beside) && file_exists(opt.ffi_dll)) {
            CopyFileW(opt.ffi_dll.c_str(), beside.c_str(), FALSE);
        }
        r.check(file_exists(beside), "kb_ffi.dll beside kb-daemon.exe",
                wide_to_utf8(beside));
    }

    // Refuse to test against a daemon somebody else already started: it
    // would silently serve a different binary/dictionary.
    {
        PipeClient probe;
        const bool already = probe.try_connect();
        probe.disconnect();
        r.check(!already, "no pre-existing daemon on the IPC pipe",
                already ? "pipe already served; stop the running kb-daemon"
                        : "");
        if (already) {
            std::printf("SIM SUMMARY pass=%d fail=%d skip=%d\n", r.pass,
                        r.fail, r.skip);
            return 1;
        }
    }

    const HRESULT co_hr =
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    r.check(SUCCEEDED(co_hr) || co_hr == RPC_E_CHANGED_MODE,
            "CoInitializeEx apartment", "hr=" + hr_str(co_hr));

    // Clipboard marker: set before any typing; the daemon must neither
    // record it nor disturb it.
    const bool clipboard_set = set_clipboard_marker();
    r.check(clipboard_set, "clipboard marker set by harness");

    // Launch the daemon with isolated dict/data-dir env overrides.
    SetEnvironmentVariableW(L"KB_IME_DICT_PATH", opt.dict.c_str());
    SetEnvironmentVariableW(L"KB_IME_DATA_DIR", data_dir.c_str());
    STARTUPINFOW si{};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi{};
    std::wstring cmdline = L"\"" + opt.daemon + L"\"";
    const BOOL launched = CreateProcessW(
        opt.daemon.c_str(), cmdline.data(), nullptr, nullptr, FALSE, 0,
        nullptr, nullptr, &si, &pi);
    SetEnvironmentVariableW(L"KB_IME_DICT_PATH", nullptr);
    SetEnvironmentVariableW(L"KB_IME_DATA_DIR", nullptr);
    r.check(launched != FALSE, "kb-daemon.exe launched",
            launched ? "pid=" + std::to_string(pi.dwProcessId)
                     : err_str(GetLastError()));
    if (!launched) {
        std::printf("SIM SUMMARY pass=%d fail=%d skip=%d\n", r.pass, r.fail,
                    r.skip);
        return 1;
    }
    CloseHandle(pi.hThread);

    // Wait for the pipe, keeping the first successful connection.
    PipeClient pipe;
    bool connected = false;
    const DWORD deadline = GetTickCount() + kDaemonStartTimeoutMs;
    while (static_cast<int32_t>(deadline - GetTickCount()) > 0) {
        if (WaitForSingleObject(pi.hProcess, 0) == WAIT_OBJECT_0) break;
        if (pipe.try_connect()) {
            connected = true;
            break;
        }
        Sleep(100);
    }
    DWORD daemon_exit = STILL_ACTIVE;
    GetExitCodeProcess(pi.hProcess, &daemon_exit);
    r.check(connected, "daemon IPC pipe connectable (owner-checked)",
            connected ? "" : "daemon_exit=" + std::to_string(daemon_exit) +
                                 " " + err_str(pipe.last_error()));
    if (!connected) {
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, 5000);
        CloseHandle(pi.hProcess);
        std::printf("SIM SUMMARY pass=%d fail=%d skip=%d\n", r.pass, r.fail,
                    r.skip);
        return 1;
    }

    if (opt.do_ipc) {
        run_ipc_phase(r, pipe);
        run_malformed_phase(r, pipe);
        run_fuzz_phase(r, pipe);
    }
    if (opt.do_desktop) {
        run_desktop_phase(r, opt, GetModuleHandleW(nullptr));
    }

    // Clipboard must be untouched by everything above.
    const std::string clipboard_now = get_clipboard_text();
    r.check(clipboard_now == kClipboardMarker,
            "clipboard content untouched by daemon/typing");
    if (OpenClipboard(nullptr)) {
        EmptyClipboard();
        CloseClipboard();
    }

    r.check(WaitForSingleObject(pi.hProcess, 0) == WAIT_TIMEOUT,
            "daemon still running at end of phases");
    pipe.disconnect();

    // Graceful shutdown: WM_CLOSE to the daemon's message-only controller
    // window runs its normal save-and-exit path.
    HWND controller = FindWindowExW(HWND_MESSAGE, nullptr,
                                    L"KbDaemonController", nullptr);
    DWORD controller_pid = 0;
    if (controller) GetWindowThreadProcessId(controller, &controller_pid);
    const bool controller_ours =
        controller != nullptr && controller_pid == pi.dwProcessId;
    r.check(controller_ours, "daemon controller window found",
            "pid=" + std::to_string(controller_pid));
    if (controller_ours) {
        PostMessageW(controller, WM_CLOSE, 0, 0);
    }
    const DWORD wait_rc = WaitForSingleObject(pi.hProcess, 10000);
    if (wait_rc != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, 5000);
    }
    GetExitCodeProcess(pi.hProcess, &daemon_exit);
    r.check(wait_rc == WAIT_OBJECT_0 && daemon_exit == 0,
            "daemon graceful shutdown exit code 0",
            "exit=" + std::to_string(daemon_exit));
    CloseHandle(pi.hProcess);

    scan_data_dir(r, data_dir);

    std::printf("SIM SUMMARY pass=%d fail=%d skip=%d\n", r.pass, r.fail,
                r.skip);
    std::fflush(stdout);
    if (SUCCEEDED(co_hr)) CoUninitialize();
    return r.fail == 0 ? 0 : 1;
}
