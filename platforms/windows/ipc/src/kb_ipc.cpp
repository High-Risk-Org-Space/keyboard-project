#include "kb_ipc.hpp"

#include <limits>

namespace kb::ipc {
namespace {

void write_u8(std::vector<uint8_t>& buf, uint8_t v) {
    buf.push_back(v);
}

void write_u16_le(std::vector<uint8_t>& buf, uint16_t v) {
    buf.push_back(static_cast<uint8_t>(v & 0xFFu));
    buf.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
}

void write_u32_le(std::vector<uint8_t>& buf, uint32_t v) {
    buf.push_back(static_cast<uint8_t>(v & 0xFFu));
    buf.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
    buf.push_back(static_cast<uint8_t>((v >> 16) & 0xFFu));
    buf.push_back(static_cast<uint8_t>((v >> 24) & 0xFFu));
}

void write_u64_le(std::vector<uint8_t>& buf, uint64_t v) {
    for (int i = 0; i < 8; ++i) {
        buf.push_back(static_cast<uint8_t>((v >> (i * 8)) & 0xFFu));
    }
}

void write_i32_le(std::vector<uint8_t>& buf, int32_t v) {
    write_u32_le(buf, static_cast<uint32_t>(v));
}

void write_f32_le(std::vector<uint8_t>& buf, float v) {
    uint32_t bits = 0;
    static_assert(sizeof(float) == sizeof(uint32_t));
    std::memcpy(&bits, &v, sizeof(bits));
    write_u32_le(buf, bits);
}

void write_string(std::vector<uint8_t>& buf, const std::string& s) {
    const uint32_t len = static_cast<uint32_t>(s.size());
    write_u32_le(buf, len);
    buf.insert(buf.end(), s.begin(), s.end());
}

class Reader {
public:
    Reader(const uint8_t* data, size_t len) : data_(data), len_(len), pos_(0) {}

    bool read_u8(uint8_t& out) {
        if (pos_ + 1 > len_) return false;
        out = data_[pos_++];
        return true;
    }

    bool read_u16_le(uint16_t& out) {
        if (pos_ + 2 > len_) return false;
        out = static_cast<uint16_t>(data_[pos_]) |
              (static_cast<uint16_t>(data_[pos_ + 1]) << 8);
        pos_ += 2;
        return true;
    }

    bool read_u32_le(uint32_t& out) {
        if (pos_ + 4 > len_) return false;
        out = static_cast<uint32_t>(data_[pos_]) |
              (static_cast<uint32_t>(data_[pos_ + 1]) << 8) |
              (static_cast<uint32_t>(data_[pos_ + 2]) << 16) |
              (static_cast<uint32_t>(data_[pos_ + 3]) << 24);
        pos_ += 4;
        return true;
    }

    bool read_u64_le(uint64_t& out) {
        if (pos_ + 8 > len_) return false;
        out = 0;
        for (int i = 0; i < 8; ++i) {
            out |= static_cast<uint64_t>(data_[pos_ + i]) << (i * 8);
        }
        pos_ += 8;
        return true;
    }

    bool read_i32_le(int32_t& out) {
        uint32_t u = 0;
        if (!read_u32_le(u)) return false;
        out = static_cast<int32_t>(u);
        return true;
    }

    bool read_f32_le(float& out) {
        uint32_t bits = 0;
        if (!read_u32_le(bits)) return false;
        std::memcpy(&out, &bits, sizeof(out));
        return true;
    }

    bool read_string(std::string& out) {
        uint32_t len = 0;
        if (!read_u32_le(len)) return false;
        if (len > kMaxPayloadSize || pos_ + len > len_) return false;
        out.assign(reinterpret_cast<const char*>(data_ + pos_), len);
        pos_ += len;
        return true;
    }

    size_t remaining() const { return len_ - pos_; }

private:
    const uint8_t* data_;
    size_t len_;
    size_t pos_;
};

} // namespace

std::vector<uint8_t> encode_frame(MsgType type, uint32_t request_id, const std::vector<uint8_t>& payload) {
    std::vector<uint8_t> out;
    out.reserve(kFrameHeaderSize + payload.size());
    const uint32_t payload_len = static_cast<uint32_t>(payload.size());
    write_u32_le(out, payload_len);
    write_u16_le(out, kFrameMagic);
    write_u8(out, kProtocolVersion);
    write_u8(out, static_cast<uint8_t>(type));
    write_u32_le(out, request_id);
    out.insert(out.end(), payload.begin(), payload.end());
    return out;
}

DecodeStatus decode_frame(const uint8_t* data, size_t len, Frame& out_frame, size_t& bytes_consumed) {
    bytes_consumed = 0;
    if (len < kFrameHeaderSize) {
        return DecodeStatus::NeedMoreData;
    }

    Reader r(data, len);
    uint32_t payload_len = 0;
    uint16_t magic = 0;
    uint8_t version = 0;
    uint8_t msg_type = 0;
    uint32_t request_id = 0;

    if (!r.read_u32_le(payload_len) || !r.read_u16_le(magic) ||
        !r.read_u8(version) || !r.read_u8(msg_type) || !r.read_u32_le(request_id)) {
        return DecodeStatus::NeedMoreData;
    }

    if (magic != kFrameMagic) {
        return DecodeStatus::InvalidMagic;
    }
    if (version != kProtocolVersion) {
        return DecodeStatus::UnsupportedVersion;
    }
    if (payload_len > kMaxPayloadSize) {
        return DecodeStatus::PayloadTooLarge;
    }
    if (len - kFrameHeaderSize < payload_len) {
        return DecodeStatus::NeedMoreData;
    }

    out_frame.header.payload_len = payload_len;
    out_frame.header.magic = magic;
    out_frame.header.version = version;
    out_frame.header.msg_type = static_cast<MsgType>(msg_type);
    out_frame.header.request_id = request_id;
    out_frame.payload.assign(data + kFrameHeaderSize, data + kFrameHeaderSize + payload_len);

    bytes_consumed = kFrameHeaderSize + payload_len;
    return DecodeStatus::Ok;
}

std::vector<uint8_t> serialize_key_event_req(const KeyEventReq& req) {
    std::vector<uint8_t> buf;
    buf.reserve(26);
    write_u32_le(buf, req.key_code);
    write_u32_le(buf, req.codepoint);
    write_u32_le(buf, req.modifiers);
    write_u8(buf, req.is_press ? 1 : 0);
    write_u8(buf, req.has_caret ? 1 : 0);
    write_i32_le(buf, req.caret_x);
    write_i32_le(buf, req.caret_y);
    write_i32_le(buf, req.caret_h);
    return buf;
}

bool deserialize_key_event_req(const std::vector<uint8_t>& payload, KeyEventReq& out) {
    Reader r(payload.data(), payload.size());
    uint8_t is_press = 0;
    uint8_t has_caret = 0;
    if (!r.read_u32_le(out.key_code) || !r.read_u32_le(out.codepoint) ||
        !r.read_u32_le(out.modifiers) || !r.read_u8(is_press) ||
        !r.read_u8(has_caret) || !r.read_i32_le(out.caret_x) ||
        !r.read_i32_le(out.caret_y) || !r.read_i32_le(out.caret_h)) {
        return false;
    }
    out.is_press = (is_press != 0);
    out.has_caret = (has_caret != 0);
    return r.remaining() == 0;
}

std::vector<uint8_t> serialize_key_event_resp(const KeyEventResp& resp) {
    std::vector<uint8_t> buf;
    write_u8(buf, resp.consumed ? 1 : 0);
    write_u8(buf, resp.mode);
    write_u32_le(buf, resp.preedit_cursor);
    write_u32_le(buf, resp.highlighted_index);
    write_string(buf, resp.commit_text);
    write_string(buf, resp.preedit_text);
    const uint32_t count = static_cast<uint32_t>(resp.candidates.size());
    write_u32_le(buf, count);
    for (const auto& c : resp.candidates) {
        write_string(buf, c.text);
        write_string(buf, c.reading);
        write_string(buf, c.comment);
        write_f32_le(buf, c.score);
        write_u8(buf, c.kind);
    }
    return buf;
}

bool deserialize_key_event_resp(const std::vector<uint8_t>& payload, KeyEventResp& out) {
    Reader r(payload.data(), payload.size());
    uint8_t consumed = 0;
    uint32_t count = 0;
    if (!r.read_u8(consumed) || !r.read_u8(out.mode) ||
        !r.read_u32_le(out.preedit_cursor) || !r.read_u32_le(out.highlighted_index) ||
        !r.read_string(out.commit_text) || !r.read_string(out.preedit_text) ||
        !r.read_u32_le(count)) {
        return false;
    }
    if (count > 256) {
        return false;
    }
    out.consumed = (consumed != 0);
    out.candidates.clear();
    out.candidates.reserve(count);
    for (uint32_t i = 0; i < count; ++i) {
        CandidateItem item;
        if (!r.read_string(item.text) || !r.read_string(item.reading) ||
            !r.read_string(item.comment) || !r.read_f32_le(item.score) ||
            !r.read_u8(item.kind)) {
            return false;
        }
        out.candidates.push_back(std::move(item));
    }
    return r.remaining() == 0;
}

std::vector<uint8_t> serialize_focus_changed(const FocusChangedMsg& msg) {
    std::vector<uint8_t> buf;
    buf.reserve(10);
    write_u8(buf, msg.focused ? 1 : 0);
    write_u8(buf, msg.is_sensitive ? 1 : 0);
    write_u64_le(buf, msg.context_id);
    return buf;
}

bool deserialize_focus_changed(const std::vector<uint8_t>& payload, FocusChangedMsg& out) {
    Reader r(payload.data(), payload.size());
    uint8_t focused = 0;
    uint8_t is_sensitive = 0;
    if (!r.read_u8(focused) || !r.read_u8(is_sensitive) || !r.read_u64_le(out.context_id)) {
        return false;
    }
    out.focused = (focused != 0);
    out.is_sensitive = (is_sensitive != 0);
    return r.remaining() == 0;
}

std::vector<uint8_t> serialize_caret_update(const CaretUpdateMsg& msg) {
    std::vector<uint8_t> buf;
    buf.reserve(12);
    write_i32_le(buf, msg.x);
    write_i32_le(buf, msg.y);
    write_i32_le(buf, msg.height);
    return buf;
}

bool deserialize_caret_update(const std::vector<uint8_t>& payload, CaretUpdateMsg& out) {
    Reader r(payload.data(), payload.size());
    if (!r.read_i32_le(out.x) || !r.read_i32_le(out.y) || !r.read_i32_le(out.height)) {
        return false;
    }
    return r.remaining() == 0;
}

std::vector<uint8_t> serialize_u32(uint32_t value) {
    std::vector<uint8_t> buf;
    write_u32_le(buf, value);
    return buf;
}

bool deserialize_u32(const std::vector<uint8_t>& payload, uint32_t& out) {
    Reader r(payload.data(), payload.size());
    return r.read_u32_le(out) && r.remaining() == 0;
}

std::vector<uint8_t> serialize_u8(uint8_t value) {
    return {value};
}

bool deserialize_u8(const std::vector<uint8_t>& payload, uint8_t& out) {
    if (payload.size() != 1) return false;
    out = payload[0];
    return true;
}

} // namespace kb::ipc
