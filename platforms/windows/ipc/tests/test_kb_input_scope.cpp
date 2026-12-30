#include "kb_input_scope.hpp"

#include <cstdlib>
#include <iostream>

using namespace kb::ipc;

#define CHECK(c) do { if (!(c)) { std::cerr << "FAILED: " #c " line " << __LINE__ << "\n"; std::exit(1); } } while (0)

namespace {

void test_sensitive_scopes() {
    for (int s : {31, 61, 63, 64, 65, 66}) CHECK(is_sensitive_scope(s));
    for (int s : {0, 1, 7, 30, 32, 62, 67, -1}) CHECK(!is_sensitive_scope(s));
}

void test_fail_closed() {
    CHECK(scope_read_is_sensitive(ScopeRead::Failed, nullptr, 0));
    CHECK(!scope_read_is_sensitive(ScopeRead::Unset, nullptr, 0));
    const int normal[] = {0, 1};
    CHECK(!scope_read_is_sensitive(ScopeRead::Value, normal, 2));
    CHECK(!scope_read_is_sensitive(ScopeRead::Value, nullptr, 0));
    const int mixed[] = {1, kIsNumericPin};
    CHECK(scope_read_is_sensitive(ScopeRead::Value, mixed, 2));
    // Failed read stays sensitive even if a stale list says otherwise.
    CHECK(scope_read_is_sensitive(ScopeRead::Failed, normal, 2));
}

void test_sync() {
    SensitiveSync s;
    // Never synced: must send even for a normal field.
    CHECK(s.should_send(false));
    s.record(false, true);
    CHECK(!s.should_send(false));
    CHECK(s.should_send(true));
    // Failed delivery is retried even if the state is unchanged.
    s.record(true, false);
    CHECK(s.should_send(true));
    s.record(false, false);
    CHECK(s.should_send(false));
    s.record(false, true);
    CHECK(!s.should_send(false));
    // Sensitive fields always resend (daemon flag is global across processes).
    s.record(true, true);
    CHECK(s.should_send(true));
    s.reset();
    CHECK(s.should_send(false));
    // Fail closed: sensitive key + undelivered flag => do not send the key.
    CHECK(!key_send_allowed(true, false));
    CHECK(key_send_allowed(true, true));
    CHECK(key_send_allowed(false, false));
    CHECK(key_send_allowed(false, true));
}

} // namespace

int main() {
    test_sensitive_scopes();
    test_fail_closed();
    test_sync();
    std::cout << "All kb_input_scope tests passed.\n";
    return 0;
}
