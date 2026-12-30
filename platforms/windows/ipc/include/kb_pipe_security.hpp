#pragma once

// Named-pipe access control shared by kb-daemon (server) and kb_tsf.dll (client).
//
// The pipe carries every keystroke, so it must be reachable only by the user
// who owns the session, and the client must refuse to talk to a server that
// runs as anyone else (pipe-name squatting). The string builders below are
// platform-independent so they can be unit-tested on Linux; the Win32 part is
// compiled on Windows only.

#include <cstdint>
#include <string>

namespace kb::ipc {

inline constexpr const wchar_t* kPipeNamePrefix = L"\\\\.\\pipe\\kb-ime-";

// A string SID as produced by ConvertSidToStringSidW: "S-" followed by
// digits and '-' only. Anything else is rejected so it cannot inject extra
// ACEs into the SDDL string or path components into the pipe name.
inline bool is_plausible_string_sid(const std::wstring& sid) {
    if (sid.size() < 3 || sid[0] != L'S' || sid[1] != L'-') return false;
    for (size_t i = 2; i < sid.size(); ++i) {
        const wchar_t c = sid[i];
        if (!((c >= L'0' && c <= L'9') || c == L'-')) return false;
    }
    return true;
}

// "\\.\pipe\kb-ime-<sid>-<session id>", or empty if the SID is not valid.
// Scoped to the logon session as well as the user, so two sessions of the
// same user (e.g. console + RDP) each get their own daemon. There is
// deliberately no shared fallback name.
inline std::wstring pipe_name_for(const std::wstring& sid, std::uint32_t session_id) {
    if (!is_plausible_string_sid(sid)) return {};
    return std::wstring(kPipeNamePrefix) + sid + L"-" + std::to_wstring(session_id);
}

// Protected DACL ("D:P", no inherited ACEs) granting GENERIC_ALL to the given
// user only. Empty if the SID is not valid.
inline std::wstring owner_only_pipe_sddl(const std::wstring& sid) {
    if (!is_plausible_string_sid(sid)) return {};
    return L"D:P(A;;GA;;;" + sid + L")";
}

} // namespace kb::ipc

#ifdef _WIN32

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <sddl.h>

#include <vector>

namespace kb::ipc::win {

// Owns a kernel HANDLE (null and INVALID_HANDLE_VALUE both mean "none").
class UniqueHandle {
public:
    UniqueHandle() = default;
    explicit UniqueHandle(HANDLE h) : h_(h) {}
    ~UniqueHandle() { reset(); }
    UniqueHandle(const UniqueHandle&) = delete;
    UniqueHandle& operator=(const UniqueHandle&) = delete;

    HANDLE get() const { return h_; }
    bool valid() const { return h_ != nullptr && h_ != INVALID_HANDLE_VALUE; }
    HANDLE release() {
        HANDLE h = h_;
        h_ = nullptr;
        return h;
    }
    void reset(HANDLE h = nullptr) {
        if (valid()) CloseHandle(h_);
        h_ = h;
    }

private:
    HANDLE h_ = nullptr;
};

// String SID of the user of an open token (needs TOKEN_QUERY). False on any error.
inline bool token_handle_user_sid(HANDLE token, std::wstring& out) {
    out.clear();
    DWORD needed = 0;
    GetTokenInformation(token, TokenUser, nullptr, 0, &needed);
    if (needed == 0) return false;
    // uint64_t backing keeps TOKEN_USER (which holds a pointer) aligned.
    std::vector<std::uint64_t> buf((needed + sizeof(std::uint64_t) - 1) / sizeof(std::uint64_t));
    if (!GetTokenInformation(token, TokenUser, buf.data(), needed, &needed)) return false;

    const auto* user = reinterpret_cast<const TOKEN_USER*>(buf.data());
    LPWSTR sid_str = nullptr;
    if (!ConvertSidToStringSidW(user->User.Sid, &sid_str) || !sid_str) return false;
    out = sid_str;
    LocalFree(sid_str);
    return !out.empty();
}

// String SID of the user owning `process`'s primary token. False on any error.
inline bool token_user_sid(HANDLE process, std::wstring& out) {
    out.clear();
    HANDLE raw = nullptr;
    if (!OpenProcessToken(process, TOKEN_QUERY, &raw)) return false;
    UniqueHandle token(raw);
    return token_handle_user_sid(token.get(), out);
}

inline bool current_user_sid(std::wstring& out) {
    // GetCurrentProcess() is a pseudo-handle; it must not be closed.
    return token_user_sid(GetCurrentProcess(), out);
}

inline bool process_user_sid(DWORD pid, std::wstring& out) {
    out.clear();
    UniqueHandle process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid));
    if (!process.valid()) return false;
    return token_user_sid(process.get(), out);
}

// Pipe name for the current user and logon session; empty on failure
// (callers must fail closed). Daemon and TSF client both use this.
inline std::wstring current_user_pipe_name() {
    std::wstring sid;
    if (!current_user_sid(sid)) return {};
    DWORD session_id = 0;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session_id)) return {};
    return pipe_name_for(sid, session_id);
}

// Server side: does the connected client of `pipe` run as the current user?
//
// Impersonates the client (it connects with SECURITY_IDENTIFICATION, which is
// enough to query its token), reads the token user SID, and reverts. This
// checks the identity the client actually opened the pipe with, accepts
// elevated processes of the same user, and needs no OpenProcess on the
// client. Any error yields false (fail closed).
//
// `revert_failed` is set if RevertToSelf() failed: the calling thread may
// still carry the client's token, so the caller must treat that as fatal.
inline bool pipe_client_is_current_user(HANDLE pipe, bool& revert_failed) {
    revert_failed = false;

    std::wstring self;
    if (!current_user_sid(self)) return false;

    if (!ImpersonateNamedPipeClient(pipe)) return false;
    std::wstring peer;
    {
        // Always revert, whatever happens below.
        struct RevertGuard {
            bool& failed;
            ~RevertGuard() {
                if (!RevertToSelf()) failed = true;
            }
        } guard{revert_failed};

        HANDLE raw = nullptr;
        // OpenAsSelf = TRUE: access check against the daemon's own token, not
        // the identification-level client token.
        if (!OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &raw)) return false;
        UniqueHandle token(raw);
        if (!token_handle_user_sid(token.get(), peer)) return false;
    }
    if (revert_failed) return false;
    return !peer.empty() && self == peer;
}

// Client side: does the server end of `pipe` run as the current user?
// Uses GetNamedPipeServerProcessId and the server's process token.
// Any error yields false (fail closed).
inline bool pipe_server_is_current_user(HANDLE pipe) {
    ULONG pid = 0;
    if (!GetNamedPipeServerProcessId(pipe, &pid) || pid == 0) return false;

    std::wstring self;
    std::wstring peer;
    if (!current_user_sid(self) || !process_user_sid(pid, peer)) return false;
    return self == peer;
}

// SECURITY_ATTRIBUTES whose DACL admits only the current user. The default
// named-pipe DACL grants read access to Everyone and Anonymous, so passing
// NULL is not acceptable.
class OwnerOnlySecurity {
public:
    OwnerOnlySecurity() = default;
    ~OwnerOnlySecurity() { reset(); }
    OwnerOnlySecurity(const OwnerOnlySecurity&) = delete;
    OwnerOnlySecurity& operator=(const OwnerOnlySecurity&) = delete;

    bool init() {
        reset();
        std::wstring sid;
        if (!current_user_sid(sid)) return false;
        const std::wstring sddl = owner_only_pipe_sddl(sid);
        if (sddl.empty()) return false;
        PSECURITY_DESCRIPTOR sd = nullptr;
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.c_str(), SDDL_REVISION_1, &sd, nullptr) || !sd) {
            return false;
        }
        attrs_.nLength = sizeof(attrs_);
        attrs_.lpSecurityDescriptor = sd;
        attrs_.bInheritHandle = FALSE;
        return true;
    }

    // Null until init() succeeded. Valid while *this is alive.
    SECURITY_ATTRIBUTES* get() { return attrs_.lpSecurityDescriptor ? &attrs_ : nullptr; }

private:
    void reset() {
        if (attrs_.lpSecurityDescriptor) {
            LocalFree(attrs_.lpSecurityDescriptor);
            attrs_.lpSecurityDescriptor = nullptr;
        }
    }

    SECURITY_ATTRIBUTES attrs_{};
};

} // namespace kb::ipc::win

#endif // _WIN32
