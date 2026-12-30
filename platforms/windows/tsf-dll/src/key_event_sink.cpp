#include "key_event_sink.hpp"

namespace kb::tsf {

uint32_t vk_to_kb_keycode(WPARAM wparam) {
    switch (wparam) {
        case VK_BACK:   return 0x08; // KB_KEY_BACKSPACE
        case VK_TAB:    return 0x09; // KB_KEY_TAB
        case VK_RETURN: return 0x0D; // KB_KEY_ENTER
        case VK_SHIFT:
        case VK_LSHIFT:
        case VK_RSHIFT: return 0x10; // KB_KEY_SHIFT
        case VK_ESCAPE: return 0x1B; // KB_KEY_ESCAPE
        case VK_SPACE:  return 0x20; // KB_KEY_SPACE
        case VK_PRIOR:  return 0x21; // KB_KEY_PAGE_UP
        case VK_NEXT:   return 0x22; // KB_KEY_PAGE_DOWN
        case VK_LEFT:   return 0x25; // KB_KEY_LEFT
        case VK_UP:     return 0x26; // KB_KEY_UP
        case VK_RIGHT:  return 0x27; // KB_KEY_RIGHT
        case VK_DOWN:   return 0x28; // KB_KEY_DOWN
        case VK_DELETE: return 0x2E; // KB_KEY_DELETE
        default:        return 0;
    }
}

uint32_t extract_modifiers() {
    uint32_t mods = 0;
    if ((GetKeyState(VK_SHIFT) & 0x8000) != 0)   mods |= (1u << 0); // KB_MOD_SHIFT
    if ((GetKeyState(VK_CONTROL) & 0x8000) != 0) mods |= (1u << 1); // KB_MOD_CTRL
    if ((GetKeyState(VK_MENU) & 0x8000) != 0)    mods |= (1u << 2); // KB_MOD_ALT
    if ((GetKeyState(VK_LWIN) & 0x8000) != 0 ||
        (GetKeyState(VK_RWIN) & 0x8000) != 0)    mods |= (1u << 3); // KB_MOD_META
    return mods;
}

uint32_t vk_to_unicode(WPARAM wparam, LPARAM lparam) {
    BYTE kbd_state[256]{};
    if (!GetKeyboardState(kbd_state)) {
        return 0;
    }
    wchar_t buf[4]{};
    const UINT scan_code = static_cast<UINT>((lparam >> 16) & 0xFF);
    const int count = ToUnicode(static_cast<UINT>(wparam), scan_code, kbd_state, buf, 4, 0);
    if (count == 1 && buf[0] >= 0x20) {
        return static_cast<uint32_t>(buf[0]);
    }
    return 0;
}

} // namespace kb::tsf
