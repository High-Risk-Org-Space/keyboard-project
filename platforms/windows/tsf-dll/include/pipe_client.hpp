#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include <atomic>
#include <mutex>
#include <string>

#include "kb_ipc.hpp"
#include "kb_pipe_security.hpp"

namespace kb::tsf {

class PipeClient {
public:
    PipeClient() = default;
    ~PipeClient();

    PipeClient(const PipeClient&) = delete;
    PipeClient& operator=(const PipeClient&) = delete;

    bool ensure_connected();
    void disconnect();

    bool send_key_event(const kb::ipc::KeyEventReq& req, kb::ipc::KeyEventResp& resp);
    bool send_focus_changed(const kb::ipc::FocusChangedMsg& msg);
    bool send_caret_update(const kb::ipc::CaretUpdateMsg& msg);
    bool send_reset();

private:
    bool send_frame(kb::ipc::MsgType type, const std::vector<uint8_t>& payload, uint32_t& out_req_id);
    bool read_frame(kb::ipc::Frame& out_frame);
    bool write_all(const uint8_t* data, size_t len);
    bool read_exact(uint8_t* data, size_t len);

    std::mutex mu_;
    HANDLE pipe_ = INVALID_HANDLE_VALUE;
    std::atomic<uint32_t> next_req_id_{1};
};

} // namespace kb::tsf
