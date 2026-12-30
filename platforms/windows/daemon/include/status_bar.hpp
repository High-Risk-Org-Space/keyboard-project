#pragma once

#include "d2d_ui.hpp"
#include "pipe_server.hpp"

namespace kb::daemon {

class PopupPanel;

class StatusBar {
public:
    StatusBar(D2DContext& d2d, PipeServer& server, PopupPanel& popup);
    ~StatusBar();

    bool create(HINSTANCE hinst);
    void set_mode(uint8_t mode);
    HWND hwnd() const { return hwnd_; }

private:
    static LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp);
    LRESULT handle_message(UINT msg, WPARAM wp, LPARAM lp);
    void render();
    void ensure_resources();
    void discard_resources();

    D2DContext& d2d_;
    PipeServer& server_;
    PopupPanel& popup_;
    HWND hwnd_ = nullptr;
    uint8_t mode_ = KB_MODE_ZH;

    ID2D1HwndRenderTarget* rt_ = nullptr;
    IDWriteTextFormat* fmt_label_ = nullptr;
};

} // namespace kb::daemon
