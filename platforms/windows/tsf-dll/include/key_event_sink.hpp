#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <msctf.h>

#include "kb_ipc.hpp"

namespace kb::tsf {

class KbTextService;

uint32_t vk_to_kb_keycode(WPARAM wparam);
uint32_t extract_modifiers();
uint32_t vk_to_unicode(WPARAM wparam, LPARAM lparam);

} // namespace kb::tsf
