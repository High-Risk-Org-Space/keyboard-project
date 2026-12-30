#include "pipe_client.hpp"

#include <vector>

namespace kb::tsf {

PipeClient::~PipeClient() {
    disconnect();
}

bool PipeClient::ensure_connected() {
    if (pipe_ != INVALID_HANDLE_VALUE) {
        return true;
    }

    // No fallback name: without the user's SID there is no private pipe.
    const std::wstring pipe_name = kb::ipc::win::current_user_pipe_name();
    if (pipe_name.empty()) {
        return false;
    }

    // SECURITY_IDENTIFICATION: the server may identify us but never
    // impersonate this (possibly elevated) process.
    kb::ipc::win::UniqueHandle h(CreateFileW(
        pipe_name.c_str(),
        GENERIC_READ | GENERIC_WRITE,
        0,
        nullptr,
        OPEN_EXISTING,
        SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
        nullptr));

    if (!h.valid()) {
        // Includes ERROR_PIPE_BUSY / ERROR_FILE_NOT_FOUND: report not connected;
        // the next call retries.
        return false;
    }

    // Before sending anything, make sure the server end belongs to a process
    // running as this user; otherwise it could be a squatter harvesting keys.
    if (!kb::ipc::win::pipe_server_is_current_user(h.get())) {
        return false;  // `h` closes the handle
    }

    DWORD mode = PIPE_READMODE_BYTE;
    SetNamedPipeHandleState(h.get(), &mode, nullptr, nullptr);
    pipe_ = h.release();
    return true;
}

void PipeClient::disconnect() {
    if (pipe_ != INVALID_HANDLE_VALUE) {
        CloseHandle(pipe_);
        pipe_ = INVALID_HANDLE_VALUE;
    }
}

bool PipeClient::write_all(const uint8_t* data, size_t len) {
    size_t sent = 0;
    while (sent < len) {
        DWORD written = 0;
        const DWORD chunk = static_cast<DWORD>(len - sent);
        if (!WriteFile(pipe_, data + sent, chunk, &written, nullptr) || written == 0) {
            return false;
        }
        sent += written;
    }
    return true;
}

bool PipeClient::read_exact(uint8_t* data, size_t len) {
    size_t recvd = 0;
    while (recvd < len) {
        DWORD read_bytes = 0;
        const DWORD chunk = static_cast<DWORD>(len - recvd);
        if (!ReadFile(pipe_, data + recvd, chunk, &read_bytes, nullptr) || read_bytes == 0) {
            return false;
        }
        recvd += read_bytes;
    }
    return true;
}

bool PipeClient::send_frame(kb::ipc::MsgType type, const std::vector<uint8_t>& payload, uint32_t& out_req_id) {
    out_req_id = next_req_id_.fetch_add(1, std::memory_order_relaxed);
    auto wire = kb::ipc::encode_frame(type, out_req_id, payload);
    if (!write_all(wire.data(), wire.size())) {
        disconnect();
        return false;
    }
    return true;
}

bool PipeClient::read_frame(kb::ipc::Frame& out_frame) {
    uint8_t hdr_buf[kb::ipc::kFrameHeaderSize]{};
    if (!read_exact(hdr_buf, sizeof(hdr_buf))) {
        disconnect();
        return false;
    }

    size_t consumed = 0;
    kb::ipc::Frame probe;
    // Decode header first by passing a buffer of header size; NeedMoreData is expected if payload_len > 0.
    auto status = kb::ipc::decode_frame(hdr_buf, sizeof(hdr_buf), probe, consumed);
    if (status == kb::ipc::DecodeStatus::InvalidMagic ||
        status == kb::ipc::DecodeStatus::UnsupportedVersion ||
        status == kb::ipc::DecodeStatus::PayloadTooLarge) {
        disconnect();
        return false;
    }

    const uint32_t payload_len = static_cast<uint32_t>(hdr_buf[0]) |
                                 (static_cast<uint32_t>(hdr_buf[1]) << 8) |
                                 (static_cast<uint32_t>(hdr_buf[2]) << 16) |
                                 (static_cast<uint32_t>(hdr_buf[3]) << 24);
    if (payload_len > kb::ipc::kMaxPayloadSize) {
        disconnect();
        return false;
    }

    std::vector<uint8_t> full(kb::ipc::kFrameHeaderSize + payload_len);
    std::memcpy(full.data(), hdr_buf, kb::ipc::kFrameHeaderSize);
    if (payload_len > 0 && !read_exact(full.data() + kb::ipc::kFrameHeaderSize, payload_len)) {
        disconnect();
        return false;
    }

    status = kb::ipc::decode_frame(full.data(), full.size(), out_frame, consumed);
    if (status != kb::ipc::DecodeStatus::Ok) {
        disconnect();
        return false;
    }
    return true;
}

bool PipeClient::send_key_event(const kb::ipc::KeyEventReq& req, kb::ipc::KeyEventResp& resp) {
    std::lock_guard<std::mutex> lock(mu_);
    if (!ensure_connected()) {
        return false;
    }

    uint32_t req_id = 0;
    if (!send_frame(kb::ipc::MsgType::KeyEventReq, kb::ipc::serialize_key_event_req(req), req_id)) {
        return false;
    }

    kb::ipc::Frame frame;
    if (!read_frame(frame) || frame.header.msg_type != kb::ipc::MsgType::KeyEventResp) {
        return false;
    }
    return kb::ipc::deserialize_key_event_resp(frame.payload, resp);
}

bool PipeClient::send_focus_changed(const kb::ipc::FocusChangedMsg& msg) {
    std::lock_guard<std::mutex> lock(mu_);
    if (!ensure_connected()) {
        return false;
    }
    uint32_t req_id = 0;
    if (!send_frame(kb::ipc::MsgType::FocusChanged, kb::ipc::serialize_focus_changed(msg), req_id)) {
        return false;
    }
    kb::ipc::Frame frame;
    return read_frame(frame);
}

bool PipeClient::send_caret_update(const kb::ipc::CaretUpdateMsg& msg) {
    std::lock_guard<std::mutex> lock(mu_);
    if (!ensure_connected()) {
        return false;
    }
    uint32_t req_id = 0;
    if (!send_frame(kb::ipc::MsgType::CaretUpdate, kb::ipc::serialize_caret_update(msg), req_id)) {
        return false;
    }
    kb::ipc::Frame frame;
    return read_frame(frame);
}

bool PipeClient::send_reset() {
    std::lock_guard<std::mutex> lock(mu_);
    if (!ensure_connected()) {
        return false;
    }
    uint32_t req_id = 0;
    if (!send_frame(kb::ipc::MsgType::ResetReq, {}, req_id)) {
        return false;
    }
    kb::ipc::Frame frame;
    return read_frame(frame);
}

} // namespace kb::tsf
