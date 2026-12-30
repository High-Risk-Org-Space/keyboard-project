#include "kb_pipe_security.hpp"

#include <cassert>
#include <iostream>
#include <string>

using namespace kb::ipc;

namespace {

const std::wstring kSid = L"S-1-5-21-1004336348-1177238915-682003330-1001";

void test_sid_validation() {
    assert(is_plausible_string_sid(kSid));
    assert(is_plausible_string_sid(L"S-1-5-18"));
    assert(!is_plausible_string_sid(L""));
    assert(!is_plausible_string_sid(L"S-"));
    assert(!is_plausible_string_sid(L"s-1-5-18"));
    assert(!is_plausible_string_sid(L"default"));
    // SDDL injection attempt: closing the ACE and granting Everyone.
    assert(!is_plausible_string_sid(L"S-1-5-18)(A;;GA;;;WD"));
    // Path components must not leak into the pipe name.
    assert(!is_plausible_string_sid(L"S-1-5\\..\\x"));
}

void test_pipe_name() {
    assert(pipe_name_for(kSid, 1) == L"\\\\.\\pipe\\kb-ime-" + kSid + L"-1");
    assert(pipe_name_for(kSid, 0) == L"\\\\.\\pipe\\kb-ime-" + kSid + L"-0");
    // Different logon sessions of the same user get different pipes.
    assert(pipe_name_for(kSid, 1) != pipe_name_for(kSid, 2));
    assert(pipe_name_for(kSid, 4294967295u) == L"\\\\.\\pipe\\kb-ime-" + kSid + L"-4294967295");
    // No shared fallback name when the SID is missing or malformed.
    assert(pipe_name_for(L"", 1).empty());
    assert(pipe_name_for(L"default", 1).empty());
}

void test_owner_only_sddl() {
    assert(owner_only_pipe_sddl(kSid) == L"D:P(A;;GA;;;" + kSid + L")");
    assert(owner_only_pipe_sddl(L"").empty());
    assert(owner_only_pipe_sddl(L"S-1-5-18)(A;;GA;;;WD").empty());
}

} // namespace

int main() {
    test_sid_validation();
    test_pipe_name();
    test_owner_only_sddl();
    std::cout << "All kb_pipe_security tests passed.\n";
    return 0;
}
