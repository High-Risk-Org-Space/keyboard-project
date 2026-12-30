#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <d2d1.h>
#include <dwrite.h>

// Note: with UNICODE, the Win32 DrawText macro renames both the
// ID2D1RenderTarget declaration and our calls to DrawTextW consistently.

namespace kb::daemon {

// AGENTS.md signature color: #99aebb (RGB: 153, 174, 187)
inline D2D1_COLOR_F color_accent()      { return D2D1::ColorF(0x99aebb, 1.0f); }
inline D2D1_COLOR_F color_accent_soft() { return D2D1::ColorF(0x99aebb, 0.24f); }
inline D2D1_COLOR_F color_bg()          { return D2D1::ColorF(0x1b1e23, 0.96f); }
inline D2D1_COLOR_F color_surface()     { return D2D1::ColorF(0x252a31, 1.0f); }
inline D2D1_COLOR_F color_text()        { return D2D1::ColorF(0xf2f4f7, 1.0f); }
inline D2D1_COLOR_F color_text_muted()  { return D2D1::ColorF(0x9aa4b2, 1.0f); }

// Desktop minimum font size >= 14px per AGENTS.md
inline constexpr float kMinDesktopFontPx = 14.0f;

class D2DContext {
public:
    D2DContext() = default;
    ~D2DContext();

    bool init();
    void shutdown();

    ID2D1Factory* d2d_factory() const { return d2d_factory_; }
    IDWriteFactory* dwrite_factory() const { return dwrite_factory_; }

    HRESULT create_text_format(float size_px, bool bold, IDWriteTextFormat** out_fmt);

private:
    ID2D1Factory* d2d_factory_ = nullptr;
    IDWriteFactory* dwrite_factory_ = nullptr;
};

template <typename T>
inline void safe_release(T*& ptr) {
    if (ptr) {
        ptr->Release();
        ptr = nullptr;
    }
}

float get_window_dpi_scale(HWND hwnd);

} // namespace kb::daemon
