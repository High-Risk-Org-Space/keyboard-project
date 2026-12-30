#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include <atomic>
#include <functional>
#include <mutex>
#include <string>
#include <thread>

#include "kb_ime.h"
#include "kb_ipc.hpp"
#include "kb_pipe_security.hpp"

namespace kb::daemon {

inline constexpr UINT WM_KB_UPDATE_CANDIDATES = WM_APP + 1;
inline constexpr UINT WM_KB_UPDATE_MODE       = WM_APP + 2;
inline constexpr UINT WM_KB_UPDATE_CARET      = WM_APP + 3;
inline constexpr UINT WM_KB_SELECT_CANDIDATE  = WM_APP + 4;
inline constexpr UINT WM_KB_TOGGLE_MODE       = WM_APP + 5;

struct UiSnapshot {
    bool visible = false;
    uint8_t mode = KB_MODE_ZH;
    std::string preedit_text;
    uint32_t highlighted_index = 0;
    std::vector<kb::ipc::CandidateItem> candidates;
    int32_t caret_x = 100;
    int32_t caret_y = 100;
    int32_t caret_h = 22;
};

class PipeServer {
public:
    explicit PipeServer(HWND ui_hwnd, KbEngine* engine);
    ~PipeServer();

    PipeServer(const PipeServer&) = delete;
    PipeServer& operator=(const PipeServer&) = delete;

    // Creates the first pipe instance synchronously and starts serving.
    // Returns false (and serves nothing) if the per-user pipe name or its
    // security descriptor cannot be built, or if the name is still taken
    // after a few seconds of retrying (another daemon instance or a squatter).
    bool start();
    void stop();

    UiSnapshot snapshot() const;
    bool is_sensitive() const { return sensitive_.load(std::memory_order_relaxed); }
    // Serializes all engine access; UI code that calls the engine directly
    // (popup snippet/emoji lists) must hold this.
    std::mutex& engine_mutex() { return engine_mu_; }

    void select_candidate_from_ui(size_t index);
    void toggle_mode_from_ui();

private:
    HANDLE create_instance(bool first);
    void accept_loop(HANDLE first_instance);
    void handle_client(HANDLE pipe);
    kb::ipc::Frame dispatch_frame(const kb::ipc::Frame& req);
    void update_snapshot_from_output(const KbEngineOutput* out, const kb::ipc::KeyEventReq* req);

    HWND ui_hwnd_;
    KbEngine* engine_;
    mutable std::mutex engine_mu_;
    mutable std::mutex snap_mu_;
    UiSnapshot snapshot_;
    std::atomic<bool> sensitive_{false};
    std::atomic<bool> running_{false};
    std::thread accept_thread_;
    std::wstring pipe_name_;
    kb::ipc::win::OwnerOnlySecurity security_;
};

} // namespace kb::daemon
