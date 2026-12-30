#include "candidate_window.hpp"

#include <algorithm>
#include <string>

namespace kb::daemon {
namespace {

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return {};
    const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    if (n <= 0) return {};
    std::wstring w(static_cast<size_t>(n), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), n);
    return w;
}

constexpr wchar_t kCandidateClassName[] = L"KbCandidateWindow";

} // namespace

CandidateWindow::CandidateWindow(D2DContext& d2d, PipeServer& server)
    : d2d_(d2d), server_(server) {}

CandidateWindow::~CandidateWindow() {
    discard_resources();
    if (hwnd_) {
        DestroyWindow(hwnd_);
        hwnd_ = nullptr;
    }
}

bool CandidateWindow::create(HINSTANCE hinst) {
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = &CandidateWindow::wnd_proc;
    wc.hInstance = hinst;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = kCandidateClassName;
    RegisterClassExW(&wc);

    hwnd_ = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        kCandidateClassName,
        L"",
        WS_POPUP,
        100, 100, 420, 72,
        nullptr, nullptr, hinst, this);
    return hwnd_ != nullptr;
}

void CandidateWindow::ensure_resources() {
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
    if (!fmt_cand_) {
        d2d_.create_text_format(16.0f, false, &fmt_cand_);
    }
    if (!fmt_meta_) {
        d2d_.create_text_format(14.0f, false, &fmt_meta_);
    }
}

void CandidateWindow::discard_resources() {
    safe_release(rt_);
    safe_release(fmt_cand_);
    safe_release(fmt_meta_);
}

void CandidateWindow::reposition(int32_t caret_x, int32_t caret_y, int32_t caret_h, int width, int height) {
    POINT pt{caret_x, caret_y + caret_h + 6};
    HMONITOR mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi{};
    mi.cbSize = sizeof(mi);
    if (GetMonitorInfoW(mon, &mi)) {
        if (pt.x + width > mi.rcWork.right) pt.x = mi.rcWork.right - width - 8;
        if (pt.x < mi.rcWork.left) pt.x = mi.rcWork.left + 8;
        if (pt.y + height > mi.rcWork.bottom) pt.y = caret_y - height - 6;
        if (pt.y < mi.rcWork.top) pt.y = mi.rcWork.top + 8;
    }
    SetWindowPos(hwnd_, HWND_TOPMOST, pt.x, pt.y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    if (rt_) {
        const float scale = get_window_dpi_scale(hwnd_);
        rt_->Resize(D2D1::SizeU(
            static_cast<UINT32>(width * scale),
            static_cast<UINT32>(height * scale)));
    }
}

void CandidateWindow::update(const UiSnapshot& snap) {
    snap_ = snap;
    if (!hwnd_) return;

    if (!snap_.visible || (snap_.candidates.empty() && snap_.preedit_text.empty())) {
        ShowWindow(hwnd_, SW_HIDE);
        return;
    }

    const int count = static_cast<int>(std::min<size_t>(snap_.candidates.size(), 9));
    const int width = std::max(260, std::min(760, 48 + count * 88));
    const int height = 74;
    reposition(snap_.caret_x, snap_.caret_y, snap_.caret_h, width, height);
    InvalidateRect(hwnd_, nullptr, FALSE);
}

void CandidateWindow::render() {
    ensure_resources();
    if (!rt_) return;

    rt_->BeginDraw();
    rt_->Clear(color_bg());

    const D2D1_SIZE_F sz = rt_->GetSize();
    ID2D1SolidColorBrush* border_brush = nullptr;
    ID2D1SolidColorBrush* accent_soft_brush = nullptr;
    ID2D1SolidColorBrush* text_brush = nullptr;
    ID2D1SolidColorBrush* muted_brush = nullptr;

    rt_->CreateSolidColorBrush(color_accent(), &border_brush);
    rt_->CreateSolidColorBrush(color_accent_soft(), &accent_soft_brush);
    rt_->CreateSolidColorBrush(color_text(), &text_brush);
    rt_->CreateSolidColorBrush(color_text_muted(), &muted_brush);

    // Subtle #99aebb focus border
    const D2D1_ROUNDED_RECT frame = D2D1::RoundedRect(
        D2D1::RectF(1.0f, 1.0f, sz.width - 1.0f, sz.height - 1.0f), 8.0f, 8.0f);
    rt_->DrawRoundedRectangle(frame, border_brush, 1.5f);

    // Preedit row (>= 14px)
    const std::wstring preedit = utf8_to_wide(snap_.preedit_text);
    const D2D1_RECT_F preedit_rc = D2D1::RectF(12.0f, 6.0f, sz.width - 12.0f, 28.0f);
    if (!preedit.empty()) {
        rt_->DrawText(preedit.c_str(), static_cast<UINT32>(preedit.size()), fmt_meta_, preedit_rc, border_brush);
    }

    // Horizontal candidate strip (>= 16px text)
    item_rects_.clear();
    float x = 10.0f;
    const float y_top = 32.0f;
    const float y_bot = sz.height - 8.0f;
    const size_t max_items = std::min<size_t>(snap_.candidates.size(), 9);
    for (size_t i = 0; i < max_items; ++i) {
        const std::wstring label = std::to_wstring(i + 1) + L". " + utf8_to_wide(snap_.candidates[i].text);
        const float item_w = std::max(64.0f, static_cast<float>(label.size()) * 16.0f + 18.0f);
        const D2D1_RECT_F rc = D2D1::RectF(x, y_top, std::min(x + item_w, sz.width - 10.0f), y_bot);
        item_rects_.push_back(rc);

        if (i == snap_.highlighted_index) {
            const D2D1_ROUNDED_RECT pill = D2D1::RoundedRect(rc, 6.0f, 6.0f);
            rt_->FillRoundedRectangle(pill, accent_soft_brush);
            rt_->DrawRoundedRectangle(pill, border_brush, 1.2f);
        }

        const D2D1_RECT_F text_rc = D2D1::RectF(rc.left + 8.0f, rc.top + 4.0f, rc.right - 6.0f, rc.bottom - 2.0f);
        rt_->DrawText(label.c_str(), static_cast<UINT32>(label.size()), fmt_cand_, text_rc, text_brush);

        x += item_w + 6.0f;
        if (x >= sz.width - 20.0f) break;
    }

    safe_release(border_brush);
    safe_release(accent_soft_brush);
    safe_release(text_brush);
    safe_release(muted_brush);

    if (rt_->EndDraw() == D2DERR_RECREATE_TARGET) {
        discard_resources();
    }
}

LRESULT CALLBACK CandidateWindow::wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    CandidateWindow* self = nullptr;
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
        self = static_cast<CandidateWindow*>(cs->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        self->hwnd_ = hwnd;
    } else {
        self = reinterpret_cast<CandidateWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }
    return self ? self->handle_message(msg, wp, lp) : DefWindowProcW(hwnd, msg, wp, lp);
}

LRESULT CandidateWindow::handle_message(UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
        case WM_PAINT: {
            PAINTSTRUCT ps{};
            BeginPaint(hwnd_, &ps);
            render();
            EndPaint(hwnd_, &ps);
            return 0;
        }
        case WM_LBUTTONUP: {
            const float mx = static_cast<float>(static_cast<short>(LOWORD(lp)));
            const float my = static_cast<float>(static_cast<short>(HIWORD(lp)));
            for (size_t i = 0; i < item_rects_.size(); ++i) {
                const auto& r = item_rects_[i];
                if (mx >= r.left && mx <= r.right && my >= r.top && my <= r.bottom) {
                    server_.select_candidate_from_ui(i);
                    break;
                }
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
