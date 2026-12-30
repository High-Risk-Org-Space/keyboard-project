#pragma once
// Pure (no Windows headers) policy for "is this text field sensitive?" so it can be
// unit-tested on Linux. The TSF DLL feeds it the raw TSF results.
#include <cstddef>

namespace kb::ipc {

// InputScope enum values from the Windows SDK (inputscope.h). The TSF DLL
// static_asserts that these match the real header.
constexpr int kIsPassword = 31;
constexpr int kIsPrivate = 61;
constexpr int kIsNumericPassword = 63;
constexpr int kIsNumericPin = 64;
constexpr int kIsAlphanumericPin = 65;
constexpr int kIsAlphanumericPinSet = 66;

inline bool is_sensitive_scope(int scope) {
    switch (scope) {
        case kIsPassword:
        case kIsPrivate:
        case kIsNumericPassword:
        case kIsNumericPin:
        case kIsAlphanumericPin:
        case kIsAlphanumericPinSet:
            return true;
        default:
            return false;
    }
}

// Outcome of reading GUID_PROP_INPUTSCOPE.
enum class ScopeRead {
    Failed,  // any HRESULT failure, unexpected variant type, missing interface, ...
    Unset,   // TSF reported no scope (GetValue S_FALSE / VT_EMPTY): a normal field
    Value,   // scopes[] holds the field's input scopes
};

// Fail closed: only an explicit Unset or a Value with no sensitive scope is "normal".
inline bool scope_read_is_sensitive(ScopeRead status, const int* scopes, std::size_t count) {
    switch (status) {
        case ScopeRead::Unset:
            return false;
        case ScopeRead::Value:
            for (std::size_t i = 0; scopes && i < count; ++i) {
                if (is_sensitive_scope(scopes[i])) return true;
            }
            return false;
        case ScopeRead::Failed:
        default:
            return true;
    }
}

// Tracks what the daemon (which holds ONE global sensitive flag shared by all
// processes) was last told by this process.
class SensitiveSync {
public:
    // Whether FocusChanged must be (re)sent before forwarding a key.
    // Sensitive fields always resend: another process's delayed blur may have
    // cleared the daemon's flag. A failed earlier send is retried.
    bool should_send(bool sensitive) const {
        return sensitive || !synced_ || sensitive != last_;
    }
    // Record the state we attempted to send and whether delivery succeeded.
    void record(bool sensitive, bool delivered) {
        last_ = sensitive;
        synced_ = delivered;
    }
    void reset() { last_ = false; synced_ = false; }
    bool last() const { return last_; }

private:
    bool last_ = false;
    bool synced_ = false;
};

// A key may be sent to the daemon only if the field is not sensitive, or the
// sensitive flag was delivered first (fail closed on pipe reconnect).
inline bool key_send_allowed(bool sensitive, bool sync_delivered) {
    return !sensitive || sync_delivered;
}

} // namespace kb::ipc
