#include "kb_ipc.hpp"

#include <cassert>
#include <iostream>
#include <vector>

using namespace kb::ipc;

namespace {

void test_key_event_req_roundtrip() {
    KeyEventReq req;
    req.key_code = 0x41;
    req.codepoint = 'a';
    req.modifiers = 1;
    req.is_press = true;
    req.has_caret = true;
    req.caret_x = 1280;
    req.caret_y = -40;
    req.caret_h = 22;

    auto payload = serialize_key_event_req(req);
    auto wire = encode_frame(MsgType::KeyEventReq, 42, payload);

    Frame frame;
    size_t consumed = 0;
    assert(decode_frame(wire.data(), wire.size(), frame, consumed) == DecodeStatus::Ok);
    assert(consumed == wire.size());
    assert(frame.header.magic == kFrameMagic);
    assert(frame.header.version == kProtocolVersion);
    assert(frame.header.msg_type == MsgType::KeyEventReq);
    assert(frame.header.request_id == 42);

    KeyEventReq decoded;
    assert(deserialize_key_event_req(frame.payload, decoded));
    assert(decoded == req);
}

void test_key_event_resp_roundtrip_utf8() {
    KeyEventResp resp;
    resp.consumed = true;
    resp.mode = 0;
    resp.preedit_cursor = 8;
    resp.highlighted_index = 1;
    resp.commit_text = "";
    resp.preedit_text = "zhong'guo";
    resp.candidates = {
        CandidateItem{"中国", "zhong guo", "", 12.5f, 0},
        CandidateItem{"忠国", "zhong guo", "rare", 4.25f, 0},
        CandidateItem{"🇨🇳", "cn", "emoji", 1.0f, 2},
    };

    auto payload = serialize_key_event_resp(resp);
    auto wire = encode_frame(MsgType::KeyEventResp, 99, payload);

    Frame frame;
    size_t consumed = 0;
    assert(decode_frame(wire.data(), wire.size(), frame, consumed) == DecodeStatus::Ok);
    assert(consumed == wire.size());

    KeyEventResp decoded;
    assert(deserialize_key_event_resp(frame.payload, decoded));
    assert(decoded == resp);
}

void test_focus_and_caret_roundtrip() {
    FocusChangedMsg focus{true, true, 0xDEADBEEFCAFEBABEULL};
    auto f_wire = encode_frame(MsgType::FocusChanged, 7, serialize_focus_changed(focus));

    CaretUpdateMsg caret{500, 320, 18};
    auto c_wire = encode_frame(MsgType::CaretUpdate, 8, serialize_caret_update(caret));

    // Concatenate two frames in one stream buffer to test framing boundaries.
    std::vector<uint8_t> stream;
    stream.insert(stream.end(), f_wire.begin(), f_wire.end());
    stream.insert(stream.end(), c_wire.begin(), c_wire.end());

    Frame f1, f2;
    size_t n1 = 0, n2 = 0;
    assert(decode_frame(stream.data(), stream.size(), f1, n1) == DecodeStatus::Ok);
    assert(n1 == f_wire.size());
    FocusChangedMsg focus_out;
    assert(deserialize_focus_changed(f1.payload, focus_out));
    assert(focus_out == focus);

    assert(decode_frame(stream.data() + n1, stream.size() - n1, f2, n2) == DecodeStatus::Ok);
    assert(n2 == c_wire.size());
    CaretUpdateMsg caret_out;
    assert(deserialize_caret_update(f2.payload, caret_out));
    assert(caret_out == caret);
}

void test_partial_and_corrupt_frames() {
    KeyEventReq req;
    req.key_code = 0x20;
    auto wire = encode_frame(MsgType::KeyEventReq, 1, serialize_key_event_req(req));

    Frame frame;
    size_t consumed = 0;

    // Truncated header
    assert(decode_frame(wire.data(), kFrameHeaderSize - 1, frame, consumed) == DecodeStatus::NeedMoreData);
    assert(consumed == 0);

    // Truncated payload
    assert(decode_frame(wire.data(), wire.size() - 1, frame, consumed) == DecodeStatus::NeedMoreData);

    // Bad magic
    auto bad_magic = wire;
    bad_magic[4] = 0x00;
    assert(decode_frame(bad_magic.data(), bad_magic.size(), frame, consumed) == DecodeStatus::InvalidMagic);

    // Bad version
    auto bad_ver = wire;
    bad_ver[6] = 99;
    assert(decode_frame(bad_ver.data(), bad_ver.size(), frame, consumed) == DecodeStatus::UnsupportedVersion);

    // Oversized payload
    auto oversized = wire;
    oversized[0] = 0x01;
    oversized[1] = 0x00;
    oversized[2] = 0x10; // 0x00100001 > 1 MiB
    oversized[3] = 0x00;
    assert(decode_frame(oversized.data(), oversized.size(), frame, consumed) == DecodeStatus::PayloadTooLarge);

    // Truncated candidate payload
    KeyEventResp resp;
    resp.candidates.push_back(CandidateItem{"你好", "ni hao", "", 1.0f, 0});
    auto resp_payload = serialize_key_event_resp(resp);
    resp_payload.pop_back();
    KeyEventResp bad_resp;
    assert(!deserialize_key_event_resp(resp_payload, bad_resp));
}

void test_scalar_payloads() {
    uint32_t idx = 0;
    auto p32 = serialize_u32(4);
    assert(deserialize_u32(p32, idx) && idx == 4);

    uint8_t mode = 0;
    auto p8 = serialize_u8(1);
    assert(deserialize_u8(p8, mode) && mode == 1);
}

} // namespace

int main() {
    test_key_event_req_roundtrip();
    test_key_event_resp_roundtrip_utf8();
    test_focus_and_caret_roundtrip();
    test_partial_and_corrupt_frames();
    test_scalar_payloads();
    std::cout << "All kb_ipc framing tests passed.\n";
    return 0;
}
