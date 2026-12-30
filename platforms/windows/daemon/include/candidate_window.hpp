#pragma once

#include "d2d_ui.hpp"
#include "pipe_server.hpp"

#include <vector>

namespace kb::daemon {

class CandidateWindow {
public:
    explicit CandidateWindow(D2DContext& d2d, PipeServer& server);
    ~CandidateWindow();

    bool create(HINSTANCE hinst);
    void update(const UiSnapshot& snap);
    HWND hwnd() const { return hwnd_; }

private:
    static LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp);
    LRESULT handle_message(UINT msg, WPARAM wp, LPARAM lp);
    void render();
    void ensure_resources();
    void discard_resources();
    void reposition(int32_t caret_x, int32_t caret_y, int32_t caret_h, int width, int height);

    D2DContext& d2d_;
    PipeServer& server_;
    HWND hwnd_ = nullptr;
    UiSnapshot snap_;

    ID2D1HwndRenderTarget* rt_ = nullptr;
    IDWriteTextFormat* fmt_cand_ = nullptr;
    IDWriteTextFormat* fmt_meta_ = nullptr;
    std::vector<D2D1_RECT_F> item_rects_;
};

} // namespace kb::daemon
