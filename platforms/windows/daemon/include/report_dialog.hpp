#pragma once

#include "d2d_ui.hpp"
#include "kb_ime.h"

#include <mutex>

namespace kb::daemon {

// User-initiated incident report dialog. The endpoint, route and client
// key are read from %LOCALAPPDATA%\KbIme\diag.env, entered by the user
// after install; nothing is baked into the (public) build and nothing is
// sent automatically. The bundle is built and scrubbed by kb-core.
void show_report_dialog(HWND owner, KbEngine* engine, std::mutex* engine_mu);

// Creates diag.env with a template if missing, then opens it for editing.
void open_report_settings();

} // namespace kb::daemon
