#include "status_bar.hpp"
#include "popup_panel.hpp"

#include <algorithm>

namespace kb::daemon {
namespace {
constexpr wchar_t kStatusClassName[] = L"KbStatusBarWindow";
constexpr int kBarWidth = 204;
constexpr int kBarHeight = 36;
} // namespace

StatusBar::StatusBar(D2DContext& d2d, PipeServer& server, PopupPanel& popup)
    : d2d_(d2d), server_(server), popup_(popup) {}

StatusBar::~StatusBar() {
    discard_resources();
    if (hwnd_) {
        DestroyWindow(hwnd_);
        hwnd_ = nullptr;
    }
}

bool StatusBar::create(HINSTANCE hinst) {
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = &StatusBar::wnd_proc;
    wc.hInstance = hinst;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = kStatusClassName;
    RegisterClassExW(&wc);

    const int sw = GetSystemMetrics(SM_CXSCREEN);
    const int sh = GetSystemMetrics(SM_CYSCREEN);
    hwnd_ = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        kStatusClassName,
        L"",
        WS_POPUP | WS_VISIBLE,
        sw - kBarWidth - 28,
        sh - kBarHeight - 64,
        kBarWidth,
        kBarHeight,
        nullptr, nullptr, hinst, this);
    return hwnd_ != nullptr;
}

void StatusBar::set_mode(uint8_t mode) {
    mode_ = mode;
    if (hwnd_) InvalidateRect(hwnd_, nullptr, FALSE);
}

void StatusBar::ensure_resources() {
    if (!hwnd_) return;
    if (!rt_) {
        RECT rc{};
        GetClientRect(hwnd_, &rc);
        D2D1_SIZE_U sz = D2D1::SizeU(
            static_cast<UINT32>(std::max<LONG>(1, rc.right - rc.left)),
            static_cast<UINT32>(std::max<LONG>(1, rc.bottom - rc.top)));
        d2d_.d2d_factory()->CreateHwndRenderTarget(
            D2D1::RenderTargetProperties(),
            D2D1::HwndRenderTargetProperties(hwnd_, sz),
            &rt_);
    }
    if (!fmt_label_) {
        d2d_.create_text_format(14.0f, true, &fmt_label_);
        if (fmt_label_) {
            fmt_label_->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            fmt_label_->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
    }
}

void StatusBar::discard_resources() {
    safe_release(rt_);
    safe_release(fmt_label_);
}

void StatusBar::render() {
    ensure_resources();
    if (!rt_) return;

    rt_->BeginDraw();
    rt_->Clear(color_bg());

    const D2D1_SIZE_F sz = rt_->GetSize();
    ID2D1SolidColorBrush* accent_brush = nullptr;
    ID2D1SolidColorBrush* soft_brush = nullptr;
    ID2D1SolidColorBrush* text_brush = nullptr;
    rt_->CreateSolidColorBrush(color_accent(), &accent_brush);
    rt_->CreateSolidColorBrush(color_accent_soft(), &soft_brush);
    rt_->CreateSolidColorBrush(color_text(), &text_brush);

    rt_->DrawRoundedRectangle(
        D2D1::RoundedRect(D2D1::RectF(1.0f, 1.0f, sz.width - 1.0f, sz.height - 1.0f), 8.0f, 8.0f),
        accent_brush, 1.5f);

    // Four compact buttons: [中/EN] [☺] [⚡ snippets] [∑ stats]
    const D2D1_RECT_F mode_rc  = D2D1::RectF(6.0f, 4.0f, 54.0f, sz.height - 4.0f);
    const D2D1_RECT_F emoji_rc = D2D1::RectF(58.0f, 4.0f, 102.0f, sz.height - 4.0f);
    const D2D1_RECT_F snip_rc  = D2D1::RectF(106.0f, 4.0f, 150.0f, sz.height - 4.0f);
    const D2D1_RECT_F stats_rc = D2D1::RectF(154.0f, 4.0f, 198.0f, sz.height - 4.0f);

    rt_->FillRoundedRectangle(D2D1::RoundedRect(mode_rc, 5.0f, 5.0f), soft_brush);
    const wchar_t* mode_txt = (mode_ == KB_MODE_ZH) ? L"中" : L"EN";
    rt_->DrawText(mode_txt, static_cast<UINT32>(wcslen(mode_txt)), fmt_label_, mode_rc, accent_brush);

    const wchar_t* emoji_txt = L"☺";
    rt_->DrawText(emoji_txt, 1, fmt_label_, emoji_rc, text_brush);

    const wchar_t* snip_txt = L"⚡";
    rt_->DrawText(snip_txt, static_cast<UINT32>(wcslen(snip_txt)), fmt_label_, snip_rc, text_brush);

    const wchar_t* stats_txt = L"∑";
    rt_->DrawText(stats_txt, static_cast<UINT32>(wcslen(stats_txt)), fmt_label_, stats_rc, text_brush);

    safe_release(accent_brush);
    safe_release(soft_brush);
    safe_release(text_brush);

    if (rt_->EndDraw() == D2DERR_RECREATE_TARGET) {
        discard_resources();
    }
}

LRESULT CALLBACK StatusBar::wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    StatusBar* self = nullptr;
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
        self = static_cast<StatusBar*>(cs->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        self->hwnd_ = hwnd;
    } else {
        self = reinterpret_cast<StatusBar*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }
    return self ? self->handle_message(msg, wp, lp) : DefWindowProcW(hwnd, msg, wp, lp);
}

LRESULT StatusBar::handle_message(UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
        case WM_PAINT: {
            PAINTSTRUCT ps{};
            BeginPaint(hwnd_, &ps);
            render();
            EndPaint(hwnd_, &ps);
            return 0;
        }
        case WM_LBUTTONUP: {
            const int x = static_cast<short>(LOWORD(lp));
            RECT rc{};
            GetWindowRect(hwnd_, &rc);
            if (x < 56) {
                server_.toggle_mode_from_ui();
            } else if (x < 104) {
                popup_.toggle(PopupTab::Emoji, rc.left, rc.top);
            } else if (x < 152) {
                popup_.toggle(PopupTab::Snippets, rc.left, rc.top);
            } else {
                popup_.toggle(PopupTab::Stats, rc.left, rc.top);
            }
            return 0;
        }
        case WM_ERASEBKGND:
            return 1;
        default:
            return DefWindowProcW(hwnd_, msg, wp, lp);
    }
}

} // namespace kb::daemon
