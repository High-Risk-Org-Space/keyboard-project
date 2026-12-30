#include "d2d_ui.hpp"

#include <algorithm>

namespace kb::daemon {

D2DContext::~D2DContext() {
    shutdown();
}

bool D2DContext::init() {
    HRESULT hr = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &d2d_factory_);
    if (FAILED(hr)) return false;

    hr = DWriteCreateFactory(
        DWRITE_FACTORY_TYPE_SHARED,
        __uuidof(IDWriteFactory),
        reinterpret_cast<IUnknown**>(&dwrite_factory_));
    return SUCCEEDED(hr);
}

void D2DContext::shutdown() {
    safe_release(dwrite_factory_);
    safe_release(d2d_factory_);
}

HRESULT D2DContext::create_text_format(float size_px, bool bold, IDWriteTextFormat** out_fmt) {
    if (!dwrite_factory_ || !out_fmt) return E_INVALIDARG;
    const float clamped = std::max(size_px, kMinDesktopFontPx);
    return dwrite_factory_->CreateTextFormat(
        L"Segoe UI",
        nullptr,
        bold ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        clamped,
        L"",
        out_fmt);
}

float get_window_dpi_scale(HWND hwnd) {
    if (!hwnd) return 1.0f;
    const UINT dpi = GetDpiForWindow(hwnd);
    return (dpi > 0) ? (static_cast<float>(dpi) / 96.0f) : 1.0f;
}

} // namespace kb::daemon
