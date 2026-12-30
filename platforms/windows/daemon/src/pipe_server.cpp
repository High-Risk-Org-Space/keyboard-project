#include "pipe_server.hpp"

#include <vector>

namespace kb::daemon {
namespace {

// Unlimited instances (one per connected TSF client plus the listening one), as before;
// the owner-only DACL already restricts who can connect.
constexpr DWORD kMaxPipeInstances = PIPE_UNLIMITED_INSTANCES;

// Startup: if the name is still held (typically the previous daemon shutting
// down), retry the FIRST_PIPE_INSTANCE create for this long before giving up.
constexpr DWORD kFirstInstanceRetryMs = 4000;
constexpr DWORD kFirstInstanceRetryStepMs = 100;

bool name_in_use_error(DWORD err) {
    return err == ERROR_ACCESS_DENIED || err == ERROR_ALREADY_EXISTS || err == ERROR_PIPE_BUSY;
}

bool read_exact(HANDLE pipe, uint8_t* dst, size_t len) {
    size_t recvd = 0;
    while (recvd < len) {
        DWORD n = 0;
        if (!ReadFile(pipe, dst + recvd, static_cast<DWORD>(len - recvd), &n, nullptr) || n == 0) {
            return false;
        }
        recvd += n;
    }
    return true;
}

bool write_all(HANDLE pipe, const uint8_t* src, size_t len) {
    size_t sent = 0;
    while (sent < len) {
        DWORD n = 0;
        if (!WriteFile(pipe, src + sent, static_cast<DWORD>(len - sent), &n, nullptr) || n == 0) {
            return false;
        }
        sent += n;
    }
    return true;
}

kb::ipc::KeyEventResp convert_output(const KbEngineOutput* out) {
    kb::ipc::KeyEventResp resp;
    if (!out) return resp;
    resp.consumed = out->consumed;
    resp.mode = static_cast<uint8_t>(out->mode);
    resp.preedit_cursor = out->preedit_cursor;
    resp.highlighted_index = static_cast<uint32_t>(out->highlighted_index);
    if (out->commit_text) resp.commit_text = out->commit_text;
    if (out->preedit_text) resp.preedit_text = out->preedit_text;
    if (out->candidates && out->candidate_count > 0) {
        resp.candidates.reserve(out->candidate_count);
        for (size_t i = 0; i < out->candidate_count; ++i) {
            const auto& c = out->candidates[i];
            kb::ipc::CandidateItem item;
            if (c.text) item.text = c.text;
            if (c.reading) item.reading = c.reading;
            if (c.comment) item.comment = c.comment;
            item.score = c.score;
            item.kind = c.kind;
            resp.candidates.push_back(std::move(item));
        }
    }
    return resp;
}

} // namespace

PipeServer::PipeServer(HWND ui_hwnd, KbEngine* engine)
    : ui_hwnd_(ui_hwnd), engine_(engine) {}

PipeServer::~PipeServer() {
    stop();
}

bool PipeServer::start() {
    if (running_.load()) return true;

    pipe_name_ = kb::ipc::win::current_user_pipe_name();
    if (pipe_name_.empty()) {
        OutputDebugStringW(L"kb-daemon: cannot determine current user SID; not serving IPC\n");
        return false;
    }
    if (!security_.init()) {
        OutputDebugStringW(L"kb-daemon: cannot build pipe security descriptor; not serving IPC\n");
        return false;
    }

    // Every attempt uses FILE_FLAG_FIRST_PIPE_INSTANCE: we wait for the name
    // to be released, we never join an existing pipe.
    HANDLE first = INVALID_HANDLE_VALUE;
    for (DWORD waited = 0;; waited += kFirstInstanceRetryStepMs) {
        first = create_instance(true);
        if (first != INVALID_HANDLE_VALUE) break;
        const DWORD err = GetLastError();
        if (!name_in_use_error(err)) {
            OutputDebugStringW(L"kb-daemon: CreateNamedPipeW failed; not serving IPC\n");
            return false;
        }
        if (waited >= kFirstInstanceRetryMs) {
            // Still owned by another process: a second kb-daemon or a squatter
            // trying to impersonate us. Never share it.
            OutputDebugStringW(L"kb-daemon: IPC pipe name still in use (another daemon or a squatter); not serving\n");
            return false;
        }
        Sleep(kFirstInstanceRetryStepMs);
    }

    running_.store(true);
    accept_thread_ = std::thread(&PipeServer::accept_loop, this, first);
    return true;
}

void PipeServer::stop() {
    if (!running_.exchange(false)) return;
    // Wake ConnectNamedPipe by connecting briefly as a client.
    HANDLE wake = CreateFileW(pipe_name_.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
                              SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, nullptr);
    if (wake != INVALID_HANDLE_VALUE) {
        CloseHandle(wake);
    }
    if (accept_thread_.joinable()) {
        accept_thread_.join();
    }
}

UiSnapshot PipeServer::snapshot() const {
    std::lock_guard<std::mutex> lock(snap_mu_);
    return snapshot_;
}

void PipeServer::update_snapshot_from_output(const KbEngineOutput* out, const kb::ipc::KeyEventReq* req) {
    {
        std::lock_guard<std::mutex> lock(snap_mu_);
        if (req && req->has_caret) {
            snapshot_.caret_x = req->caret_x;
            snapshot_.caret_y = req->caret_y;
            snapshot_.caret_h = req->caret_h;
        }
        if (out) {
            snapshot_.mode = static_cast<uint8_t>(out->mode);
            snapshot_.preedit_text = out->preedit_text ? out->preedit_text : "";
            snapshot_.highlighted_index = static_cast<uint32_t>(out->highlighted_index);
            snapshot_.candidates.clear();
            if (out->candidates && out->candidate_count > 0) {
                for (size_t i = 0; i < out->candidate_count; ++i) {
                    const auto& c = out->candidates[i];
                    snapshot_.candidates.push_back({
                        c.text ? c.text : "",
                        c.reading ? c.reading : "",
                        c.comment ? c.comment : "",
                        c.score,
                        c.kind,
                    });
                }
            }
            snapshot_.visible = !snapshot_.candidates.empty() || !snapshot_.preedit_text.empty();
        }
    }
    if (ui_hwnd_) {
        PostMessageW(ui_hwnd_, WM_KB_UPDATE_CANDIDATES, 0, 0);
        PostMessageW(ui_hwnd_, WM_KB_UPDATE_MODE, 0, 0);
    }
}

void PipeServer::select_candidate_from_ui(size_t index) {
    KbEngineOutput* out = nullptr;
    {
        std::lock_guard<std::mutex> lock(engine_mu_);
        if (engine_) {
            out = kb_engine_select_candidate(engine_, index);
        }
    }
    update_snapshot_from_output(out, nullptr);
    kb_engine_output_free(out);
}

void PipeServer::toggle_mode_from_ui() {
    uint8_t mode = KB_MODE_ZH;
    {
        std::lock_guard<std::mutex> lock(engine_mu_);
        if (engine_) {
            mode = static_cast<uint8_t>(kb_engine_toggle_mode(engine_));
        }
    }
    {
        std::lock_guard<std::mutex> lock(snap_mu_);
        snapshot_.mode = mode;
        snapshot_.visible = false;
        snapshot_.candidates.clear();
        snapshot_.preedit_text.clear();
    }
    if (ui_hwnd_) {
        PostMessageW(ui_hwnd_, WM_KB_UPDATE_MODE, 0, 0);
        PostMessageW(ui_hwnd_, WM_KB_UPDATE_CANDIDATES, 0, 0);
    }
}

HANDLE PipeServer::create_instance(bool first) {
    // FILE_FLAG_FIRST_PIPE_INSTANCE only on the very first instance: it makes
    // creation fail if anyone already owns the name. Later instances must not
    // set it (they would always fail); other users cannot add instances
    // because the owner-only DACL withholds FILE_CREATE_PIPE_INSTANCE.
    const DWORD open_mode = PIPE_ACCESS_DUPLEX | (first ? FILE_FLAG_FIRST_PIPE_INSTANCE : 0);
    return CreateNamedPipeW(
        pipe_name_.c_str(),
        open_mode,
        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
        kMaxPipeInstances,
        64 * 1024,
        64 * 1024,
        0,
        security_.get());
}

void PipeServer::accept_loop(HANDLE first_instance) {
    kb::ipc::win::UniqueHandle listening(first_instance);

    bool create_failure_logged = false;
    while (running_.load(std::memory_order_relaxed)) {
        if (!listening.valid()) {
            listening.reset(create_instance(false));
            if (!listening.valid()) {
                // Only reachable after a connection was handed off (or a failed
                // DisconnectNamedPipe below). Connected clients still hold
                // instances, but if they all go away the name has zero
                // instances until this succeeds. Unavoidable; log and retry.
                if (!create_failure_logged) {
                    OutputDebugStringW(L"kb-daemon: cannot create listening pipe instance; retrying\n");
                    create_failure_logged = true;
                }
                Sleep(50);
                continue;
            }
            create_failure_logged = false;
        }

        const BOOL connected =
            ConnectNamedPipe(listening.get(), nullptr) ? TRUE : (GetLastError() == ERROR_PIPE_CONNECTED);
        if (!running_.load(std::memory_order_relaxed)) {
            break;
        }
        if (!connected) {
            // E.g. ERROR_NO_DATA (client came and went). Reset and reuse this
            // same instance instead of closing it, so the name never drops to
            // zero instances. Only if that fails, close it and recreate.
            if (!DisconnectNamedPipe(listening.get())) {
                listening.reset();
            }
            Sleep(10);  // avoid a hot loop on a persistent error
            continue;
        }

        // Take the connected instance and create the next listener while we
        // still hold it, so the pipe name never drops to zero instances (which
        // would let another process re-create it). The client identity check
        // runs on the connection thread (see handle_client).
        kb::ipc::win::UniqueHandle client(listening.release());
        listening.reset(create_instance(false));
        std::thread(&PipeServer::handle_client, this, client.release()).detach();
    }
}

void PipeServer::handle_client(HANDLE pipe) {
    // The owner check impersonates the client, which Windows only allows once
    // the server has read data from the pipe (ERROR_CANNOT_IMPERSONATE
    // otherwise). So it runs after the first frame header is read, before any
    // payload is parsed or dispatched. It runs on this per-connection thread so
    // that, if RevertToSelf() ever failed, only this thread (which then exits
    // without serving) would be affected.
    bool client_verified = false;

    while (running_.load(std::memory_order_relaxed)) {
        uint8_t hdr_buf[kb::ipc::kFrameHeaderSize]{};
        if (!read_exact(pipe, hdr_buf, sizeof(hdr_buf))) {
            break;
        }

        if (!client_verified) {
            bool revert_failed = false;
            if (!kb::ipc::win::pipe_client_is_current_user(pipe, revert_failed)) {
                OutputDebugStringW(revert_failed
                                       ? L"kb-daemon: RevertToSelf failed after client check; dropping connection\n"
                                       : L"kb-daemon: rejected IPC client not running as the current user\n");
                break;  // nothing has been parsed or answered yet
            }
            client_verified = true;
        }

        const uint32_t payload_len = static_cast<uint32_t>(hdr_buf[0]) |
                                     (static_cast<uint32_t>(hdr_buf[1]) << 8) |
                                     (static_cast<uint32_t>(hdr_buf[2]) << 16) |
                                     (static_cast<uint32_t>(hdr_buf[3]) << 24);
        if (payload_len > kb::ipc::kMaxPayloadSize) {
            break;
        }

        std::vector<uint8_t> raw(kb::ipc::kFrameHeaderSize + payload_len);
        std::memcpy(raw.data(), hdr_buf, kb::ipc::kFrameHeaderSize);
        if (payload_len > 0 && !read_exact(pipe, raw.data() + kb::ipc::kFrameHeaderSize, payload_len)) {
            break;
        }

        kb::ipc::Frame req;
        size_t consumed = 0;
        if (kb::ipc::decode_frame(raw.data(), raw.size(), req, consumed) != kb::ipc::DecodeStatus::Ok) {
            break;
        }

        const kb::ipc::Frame resp = dispatch_frame(req);
        auto wire = kb::ipc::encode_frame(resp.header.msg_type, resp.header.request_id, resp.payload);
        if (!write_all(pipe, wire.data(), wire.size())) {
            break;
        }
    }
    DisconnectNamedPipe(pipe);
    CloseHandle(pipe);
}

kb::ipc::Frame PipeServer::dispatch_frame(const kb::ipc::Frame& req) {
    kb::ipc::Frame resp;
    resp.header.request_id = req.header.request_id;

    // Sensitive field (password/PIN/private input scope, reported by the
    // TSF DLL via FocusChanged before it forwards keys): keystrokes never
    // reach the engine, so nothing composes, no candidates are offered,
    // and nothing can be learned or recorded. The unconsumed response lets
    // the host app receive the raw key. Select/commit are likewise no-ops.
    // The engine's own sensitive flag (set on FocusChanged) remains as a
    // second layer for learning/stats/snippets/context.
    if (sensitive_.load(std::memory_order_relaxed) &&
        (req.header.msg_type == kb::ipc::MsgType::KeyEventReq ||
         req.header.msg_type == kb::ipc::MsgType::SelectCandidateReq ||
         req.header.msg_type == kb::ipc::MsgType::CommitRawReq)) {
        kb::ipc::KeyEventResp empty;
        empty.consumed = false;
        empty.mode = snapshot().mode;
        resp.header.msg_type = kb::ipc::MsgType::KeyEventResp;
        resp.payload = kb::ipc::serialize_key_event_resp(empty);
        return resp;
    }

    switch (req.header.msg_type) {
        case kb::ipc::MsgType::KeyEventReq: {
            kb::ipc::KeyEventReq kreq;
            if (!kb::ipc::deserialize_key_event_req(req.payload, kreq)) {
                resp.header.msg_type = kb::ipc::MsgType::Ack;
                resp.payload = kb::ipc::serialize_u8(0);
                return resp;
            }
            KbKeyEvent ev{};
            ev.key_code = kreq.key_code;
            ev.codepoint = kreq.codepoint;
            ev.modifiers = kreq.modifiers;
            ev.is_press = kreq.is_press;

            KbEngineOutput* out = nullptr;
            {
                std::lock_guard<std::mutex> lock(engine_mu_);
                if (engine_) {
                    out = kb_engine_process_key(engine_, &ev);
                }
            }
            update_snapshot_from_output(out, &kreq);
            resp.header.msg_type = kb::ipc::MsgType::KeyEventResp;
            resp.payload = kb::ipc::serialize_key_event_resp(convert_output(out));
            kb_engine_output_free(out);
            return resp;
        }
        case kb::ipc::MsgType::SelectCandidateReq: {
            uint32_t idx = 0;
            kb::ipc::deserialize_u32(req.payload, idx);
            KbEngineOutput* out = nullptr;
            {
                std::lock_guard<std::mutex> lock(engine_mu_);
                if (engine_) {
                    out = kb_engine_select_candidate(engine_, idx);
                }
            }
            update_snapshot_from_output(out, nullptr);
            resp.header.msg_type = kb::ipc::MsgType::KeyEventResp;
            resp.payload = kb::ipc::serialize_key_event_resp(convert_output(out));
            kb_engine_output_free(out);
            return resp;
        }
        case kb::ipc::MsgType::CommitRawReq: {
            KbEngineOutput* out = nullptr;
            {
                std::lock_guard<std::mutex> lock(engine_mu_);
                if (engine_) {
                    out = kb_engine_commit_raw(engine_);
                }
            }
            update_snapshot_from_output(out, nullptr);
            resp.header.msg_type = kb::ipc::MsgType::KeyEventResp;
            resp.payload = kb::ipc::serialize_key_event_resp(convert_output(out));
            kb_engine_output_free(out);
            return resp;
        }
        case kb::ipc::MsgType::FocusChanged: {
            kb::ipc::FocusChangedMsg msg;
            if (kb::ipc::deserialize_focus_changed(req.payload, msg)) {
                sensitive_.store(msg.is_sensitive, std::memory_order_relaxed);
                {
                    std::lock_guard<std::mutex> lock(engine_mu_);
                    if (engine_) {
                        kb_engine_set_sensitive(engine_, msg.is_sensitive);
                        if (!msg.focused) {
                            kb_engine_reset(engine_);
                        }
                    }
                }
                if (!msg.focused || msg.is_sensitive) {
                    std::lock_guard<std::mutex> lock(snap_mu_);
                    snapshot_.visible = false;
                    snapshot_.candidates.clear();
                    snapshot_.preedit_text.clear();
                }
                if (ui_hwnd_) {
                    PostMessageW(ui_hwnd_, WM_KB_UPDATE_CANDIDATES, 0, 0);
                }
            }
            resp.header.msg_type = kb::ipc::MsgType::Ack;
            resp.payload = kb::ipc::serialize_u8(1);
            return resp;
        }
        case kb::ipc::MsgType::CaretUpdate: {
            kb::ipc::CaretUpdateMsg msg;
            if (kb::ipc::deserialize_caret_update(req.payload, msg)) {
                {
                    std::lock_guard<std::mutex> lock(snap_mu_);
                    snapshot_.caret_x = msg.x;
                    snapshot_.caret_y = msg.y;
                    snapshot_.caret_h = msg.height;
                }
                if (ui_hwnd_) {
                    PostMessageW(ui_hwnd_, WM_KB_UPDATE_CARET, 0, 0);
                }
            }
            resp.header.msg_type = kb::ipc::MsgType::Ack;
            resp.payload = kb::ipc::serialize_u8(1);
            return resp;
        }
        case kb::ipc::MsgType::ResetReq: {
            {
                std::lock_guard<std::mutex> lock(engine_mu_);
                if (engine_) kb_engine_reset(engine_);
            }
            {
                std::lock_guard<std::mutex> lock(snap_mu_);
                snapshot_.visible = false;
                snapshot_.candidates.clear();
                snapshot_.preedit_text.clear();
            }
            if (ui_hwnd_) {
                PostMessageW(ui_hwnd_, WM_KB_UPDATE_CANDIDATES, 0, 0);
            }
            resp.header.msg_type = kb::ipc::MsgType::Ack;
            resp.payload = kb::ipc::serialize_u8(1);
            return resp;
        }
        case kb::ipc::MsgType::ToggleModeReq: {
            toggle_mode_from_ui();
            resp.header.msg_type = kb::ipc::MsgType::ModeResp;
            resp.payload = kb::ipc::serialize_u8(snapshot().mode);
            return resp;
        }
        case kb::ipc::MsgType::Ping: {
            resp.header.msg_type = kb::ipc::MsgType::Pong;
            return resp;
        }
        default: {
            resp.header.msg_type = kb::ipc::MsgType::Ack;
            resp.payload = kb::ipc::serialize_u8(0);
            return resp;
        }
    }
}

} // namespace kb::daemon
