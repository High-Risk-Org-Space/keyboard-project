#pragma once

#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

namespace kb::ipc {

inline constexpr uint16_t kFrameMagic = 0x4B42; // "KB"
inline constexpr uint8_t kProtocolVersion = 1;
inline constexpr uint32_t kMaxPayloadSize = 1024u * 1024u; // 1 MiB
inline constexpr size_t kFrameHeaderSize = 12;

enum class MsgType : uint8_t {
    KeyEventReq = 0x01,
    KeyEventResp = 0x02,
    FocusChanged = 0x03,
    CaretUpdate = 0x04,
    SelectCandidateReq = 0x05,
    CommitRawReq = 0x06,
    ResetReq = 0x07,
    ToggleModeReq = 0x08,
    ModeResp = 0x09,
    Ack = 0x0A,
    Ping = 0x0B,
    Pong = 0x0C,
};

struct CandidateItem {
    std::string text;
    std::string reading;
    std::string comment;
    float score = 0.0f;
    uint8_t kind = 0; // Matches KbCandidateKind

    bool operator==(const CandidateItem& other) const {
        return text == other.text && reading == other.reading &&
               comment == other.comment && score == other.score &&
               kind == other.kind;
    }
};

struct KeyEventReq {
    uint32_t key_code = 0;
    uint32_t codepoint = 0;
    uint32_t modifiers = 0;
    bool is_press = true;
    bool has_caret = false;
    int32_t caret_x = 0;
    int32_t caret_y = 0;
    int32_t caret_h = 0;

    bool operator==(const KeyEventReq& other) const {
        return key_code == other.key_code && codepoint == other.codepoint &&
               modifiers == other.modifiers && is_press == other.is_press &&
               has_caret == other.has_caret && caret_x == other.caret_x &&
               caret_y == other.caret_y && caret_h == other.caret_h;
    }
};

struct KeyEventResp {
    bool consumed = false;
    uint8_t mode = 0; // 0 = ZH, 1 = EN
    uint32_t preedit_cursor = 0;
    uint32_t highlighted_index = 0;
    std::string commit_text;
    std::string preedit_text;
    std::vector<CandidateItem> candidates;

    bool operator==(const KeyEventResp& other) const {
        return consumed == other.consumed && mode == other.mode &&
               preedit_cursor == other.preedit_cursor &&
               highlighted_index == other.highlighted_index &&
               commit_text == other.commit_text &&
               preedit_text == other.preedit_text &&
               candidates == other.candidates;
    }
};

struct FocusChangedMsg {
    bool focused = false;
    bool is_sensitive = false;
    uint64_t context_id = 0;

    bool operator==(const FocusChangedMsg& other) const {
        return focused == other.focused && is_sensitive == other.is_sensitive &&
               context_id == other.context_id;
    }
};

struct CaretUpdateMsg {
    int32_t x = 0;
    int32_t y = 0;
    int32_t height = 0;

    bool operator==(const CaretUpdateMsg& other) const {
        return x == other.x && y == other.y && height == other.height;
    }
};

struct FrameHeader {
    uint32_t payload_len = 0;
    uint16_t magic = kFrameMagic;
    uint8_t version = kProtocolVersion;
    MsgType msg_type = MsgType::Ping;
    uint32_t request_id = 0;
};

struct Frame {
    FrameHeader header;
    std::vector<uint8_t> payload;
};

enum class DecodeStatus : uint8_t {
    Ok = 0,
    NeedMoreData = 1,
    InvalidMagic = 2,
    UnsupportedVersion = 3,
    PayloadTooLarge = 4,
    MalformedPayload = 5,
};

// Frame envelope encoding / decoding
std::vector<uint8_t> encode_frame(MsgType type, uint32_t request_id, const std::vector<uint8_t>& payload);
DecodeStatus decode_frame(const uint8_t* data, size_t len, Frame& out_frame, size_t& bytes_consumed);

// Payload serializers
std::vector<uint8_t> serialize_key_event_req(const KeyEventReq& req);
bool deserialize_key_event_req(const std::vector<uint8_t>& payload, KeyEventReq& out);

std::vector<uint8_t> serialize_key_event_resp(const KeyEventResp& resp);
bool deserialize_key_event_resp(const std::vector<uint8_t>& payload, KeyEventResp& out);

std::vector<uint8_t> serialize_focus_changed(const FocusChangedMsg& msg);
bool deserialize_focus_changed(const std::vector<uint8_t>& payload, FocusChangedMsg& out);

std::vector<uint8_t> serialize_caret_update(const CaretUpdateMsg& msg);
bool deserialize_caret_update(const std::vector<uint8_t>& payload, CaretUpdateMsg& out);

std::vector<uint8_t> serialize_u32(uint32_t value);
bool deserialize_u32(const std::vector<uint8_t>& payload, uint32_t& out);

std::vector<uint8_t> serialize_u8(uint8_t value);
bool deserialize_u8(const std::vector<uint8_t>& payload, uint8_t& out);

} // namespace kb::ipc
