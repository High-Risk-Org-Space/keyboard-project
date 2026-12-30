#include "popup_panel.hpp"

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <fstream>

#include <shellapi.h>

#include "report_dialog.hpp"

namespace kb::daemon {
namespace {

constexpr wchar_t kPopupClassName[] = L"KbPopupPanelWindow";
constexpr int kPanelWidth = 320;
constexpr int kPanelHeight = 280;
constexpr int kStatsPanelWidth = 400;
constexpr int kStatsPanelHeight = 610;

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return {};
    const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    if (n <= 0) return {};
    std::wstring w(static_cast<size_t>(n), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), n);
    return w;
}

// Minimal extractors for kb-core's fixed-shape stats summary JSON. This is
// our own engine's output (counters only), not untrusted input; a full JSON
// parser would be dead weight in the daemon.
std::string json_window(const std::string& json, const char* label) {
    const std::string needle = std::string("\"label\":\"") + label + "\"";
    const size_t at = json.find(needle);
    if (at == std::string::npos) return {};
    const size_t next = json.find("\"label\":", at + needle.size());
    return json.substr(at, next == std::string::npos ? std::string::npos : next - at);
}

long long json_long(const std::string& obj, const char* key) {
    const std::string needle = std::string("\"") + key + "\":";
    const size_t at = obj.find(needle);
    if (at == std::string::npos) return 0;
    return std::strtoll(obj.c_str() + at + needle.size(), nullptr, 10);
}

std::vector<long long> json_long_array(const std::string& obj, const char* key) {
    std::vector<long long> out;
    const std::string needle = std::string("\"") + key + "\":[";
    size_t at = obj.find(needle);
    if (at == std::string::npos) return out;
    at += needle.size();
    while (at < obj.size() && obj[at] != ']') {
        char* end = nullptr;
        const long long v = std::strtoll(obj.c_str() + at, &end, 10);
        if (end == obj.c_str() + at) break;
        out.push_back(v);
        at = static_cast<size_t>(end - obj.c_str());
        if (at < obj.size() && obj[at] == ',') ++at;
    }
    return out;
}

std::string fmt_pct(double numerator, double denominator) {
    if (denominator <= 0) return "-";
    char buf[32];
    std::snprintf(buf, sizeof(buf), "%.1f%%", numerator * 100.0 / denominator);
    return buf;
}

std::string fmt_per100(double numerator, double denominator) {
    if (denominator <= 0) return "-";
    char buf[32];
    std::snprintf(buf, sizeof(buf), "%.1f", numerator * 100.0 / denominator);
    return buf;
}

} // namespace

PopupPanel::PopupPanel(D2DContext& d2d, KbEngine* engine, std::mutex* engine_mu)
    : d2d_(d2d), engine_(engine), engine_mu_(engine_mu) {}

PopupPanel::~PopupPanel() {
    discard_resources();
    if (hwnd_) {
        DestroyWindow(hwnd_);
        hwnd_ = nullptr;
    }
}

bool PopupPanel::create(HINSTANCE hinst) {
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = &PopupPanel::wnd_proc;
    wc.hInstance = hinst;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = kPopupClassName;
    RegisterClassExW(&wc);

    hwnd_ = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        kPopupClassName,
        L"",
        WS_POPUP,
        0, 0, kPanelWidth, kPanelHeight,
        nullptr, nullptr, hinst, this);
    return hwnd_ != nullptr;
}

bool PopupPanel::is_visible() const {
    return hwnd_ && IsWindowVisible(hwnd_);
}

void PopupPanel::hide() {
    if (hwnd_) ShowWindow(hwnd_, SW_HIDE);
}

void PopupPanel::toggle(PopupTab tab, int anchor_x, int anchor_y) {
    if (!hwnd_) return;
    if (is_visible() && tab_ == tab) {
        hide();
        return;
    }
    tab_ = tab;
    reload_items();

    const int width = tab_ == PopupTab::Stats ? kStatsPanelWidth : kPanelWidth;
    const int height = tab_ == PopupTab::Stats ? kStatsPanelHeight : kPanelHeight;
    const int x = std::max(8, anchor_x - width + 204);
    const int y = std::max(8, anchor_y - height - 8);
    SetWindowPos(hwnd_, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(hwnd_, nullptr, FALSE);
}

void PopupPanel::reload_items() {
    items_.clear();
    if (!engine_) return;
    std::unique_lock<std::mutex> lock;
    if (engine_mu_) lock = std::unique_lock<std::mutex>(*engine_mu_);

    if (tab_ == PopupTab::Emoji) {
        KbEmojiList* list = kb_engine_get_emoji(engine_, nullptr, nullptr);
        if (list) {
            const size_t n = std::min<size_t>(list->count, 24);
            for (size_t i = 0; i < n; ++i) {
                const auto& e = list->items[i];
                std::string g = e.glyph ? e.glyph : "";
                std::string name = e.name ? e.name : "";
                items_.push_back({g + "  " + name, g, Item::Action::Insert, 0});
            }
            kb_emoji_list_free(list);
        }
    } else if (tab_ == PopupTab::Stats) {
        // Stats tab: derived usefulness metrics from the local aggregate
        // counters. No typed text exists in this data; export is explicit.
        items_.push_back({"Report a problem", "", Item::Action::ReportProblem, 0});
        items_.push_back({"Report settings (diag.env)", "", Item::Action::ReportSettings, 0});
        items_.push_back({"Copy stats JSON", "", Item::Action::CopyStats, 0});
        items_.push_back({"Save stats JSON to Documents", "", Item::Action::SaveStats, 0});
        char* raw = kb_engine_stats_summary_json(engine_);
        const std::string json = raw ? raw : "";
        if (raw) kb_string_free(raw);
        const struct { const char* label; const char* title; } windows[] = {
            {"today", "Today"}, {"last7", "Last 7 days"}, {"last30", "Last 30 days"}};
        for (const auto& w : windows) {
            const std::string obj = json_window(json, w.label);
            if (obj.empty()) continue;
            const long long zh = json_long(obj, "commitsZh");
            const long long en = json_long(obj, "commitsEn");
            const auto ranks = json_long_array(obj, "rankBuckets");
            long long ranked = 0;
            for (long long r : ranks) ranked += r;
            const long long top1 = ranks.empty() ? 0 : ranks[0];
            const long long corrections =
                json_long(obj, "backspacesInComposition") + json_long(obj, "externalBackspaces");
            items_.push_back({std::string("-- ") + w.title + " (" +
                                  std::to_string(json_long(obj, "daysWithData")) + "d) --",
                              "", Item::Action::None, 0});
            items_.push_back({"Commits ZH/EN: " + std::to_string(zh) + " / " +
                                  std::to_string(en),
                              "", Item::Action::None, 0});
            std::string rank_str;
            for (size_t i = 0; i < ranks.size(); ++i) {
                if (i) rank_str += "/";
                rank_str += std::to_string(ranks[i]);
            }
            items_.push_back({"Top-1: " + fmt_pct(static_cast<double>(top1),
                                                  static_cast<double>(ranked)) +
                                  "  ranks " + rank_str,
                              "", Item::Action::None, 0});
            items_.push_back({"Corrections/100: " +
                                  fmt_per100(static_cast<double>(corrections),
                                             static_cast<double>(zh + en)) +
                                  "  cancelled: " +
                                  fmt_pct(static_cast<double>(json_long(obj, "compositionsCancelled")),
                                          static_cast<double>(json_long(obj, "compositionsStarted"))),
                              "", Item::Action::None, 0});
            items_.push_back({"Raw ASCII: " +
                                  fmt_pct(static_cast<double>(json_long(obj, "rawCommits")),
                                          static_cast<double>(zh)) +
                                  "  paging/100: " +
                                  fmt_per100(static_cast<double>(json_long(obj, "pagingEvents")),
                                             static_cast<double>(zh)) +
                                  "  fuzzy: " +
                                  fmt_pct(static_cast<double>(json_long(obj, "fuzzyCommits")),
                                          static_cast<double>(zh)),
                              "", Item::Action::None, 0});
        }
        if (items_.size() == 4) {
            items_.push_back({"No stats yet", "", Item::Action::None, 0});
        }
    } else {
        // Snippets tab: clipboard actions first, then explicitly saved
        // snippets. Clipboard content is never recorded or listed here.
        items_.push_back({"Paste current clipboard", "", Item::Action::PasteCurrent, 0});
        items_.push_back({"Clear clipboard", "", Item::Action::ClearClipboard, 0});
        KbSnippetList* list = kb_engine_snippet_list(engine_, 0);  // 0 = all snippets
        if (list) {
            for (size_t i = 0; i < list->count; ++i) {
                const auto& s = list->items[i];
                std::string text = s.text ? s.text : "";
                std::string label = s.label ? s.label : "";
                if (label.empty()) label = text;
                if (s.trigger && *s.trigger) {
                    label += "  (" + std::string(s.trigger) + ")";
                }
                if (label.size() > 40) label = label.substr(0, 37) + "...";
                items_.push_back({label, text, Item::Action::Insert, s.id});
            }
            kb_snippet_list_free(list);
        }
    }
}

void PopupPanel::copy_to_clipboard(const std::string& utf8) {
    const std::wstring w = utf8_to_wide(utf8);
    if (w.empty() || !OpenClipboard(hwnd_)) return;
    EmptyClipboard();
    const size_t bytes = (w.size() + 1) * sizeof(wchar_t);
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if (mem) {
        void* dst = GlobalLock(mem);
        if (dst) {
            std::memcpy(dst, w.c_str(), bytes);
            GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, mem);
        } else {
            GlobalFree(mem);
        }
    }
    CloseClipboard();
}

void PopupPanel::paste_current() {
    // Ctrl+V only: the clipboard is never read, so paste-current cannot
    // leak clipboard content into the daemon. Focus is still on the target
    // app because the popup never activates.
    INPUT inputs[4]{};
    inputs[0].type = INPUT_KEYBOARD;
    inputs[0].ki.wVk = VK_CONTROL;
    inputs[1].type = INPUT_KEYBOARD;
    inputs[1].ki.wVk = 'V';
    inputs[2].type = INPUT_KEYBOARD;
    inputs[2].ki.wVk = 'V';
    inputs[2].ki.dwFlags = KEYEVENTF_KEYUP;
    inputs[3].type = INPUT_KEYBOARD;
    inputs[3].ki.wVk = VK_CONTROL;
    inputs[3].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(4, inputs, sizeof(INPUT));
}

void PopupPanel::insert_text(const std::string& utf8) {
    if (utf8.empty()) return;
    copy_to_clipboard(utf8);
    paste_current();
}

void PopupPanel::clear_clipboard() {
    if (!OpenClipboard(hwnd_)) return;
    EmptyClipboard();
    CloseClipboard();
}

std::string PopupPanel::stats_snapshot_json() {
    if (!engine_) return "[]";
    std::unique_lock<std::mutex> lock;
    if (engine_mu_) lock = std::unique_lock<std::mutex>(*engine_mu_);
    char* raw = kb_engine_stats_snapshot_json(engine_);
    std::string json = raw ? raw : "[]";
    if (raw) kb_string_free(raw);
    return json;
}

void PopupPanel::export_stats_copy() {
    copy_to_clipboard(stats_snapshot_json());
}

void PopupPanel::export_stats_save() {
    wchar_t profile[MAX_PATH]{};
    if (GetEnvironmentVariableW(L"USERPROFILE", profile, MAX_PATH) == 0) return;
    SYSTEMTIME st{};
    GetLocalTime(&st);
    wchar_t name[64]{};
    std::swprintf(name, sizeof(name) / sizeof(name[0]),
                  L"kb-stats-%04d%02d%02d-%02d%02d%02d.json",
                  st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    const std::wstring path = std::wstring(profile) + L"\\Documents\\" + name;
    {
        std::ofstream out(path, std::ios::binary | std::ios::trunc);
        if (!out) return;
        out << stats_snapshot_json();
    }
    // Show the exported file; the user decides where it goes from here.
    const std::wstring args = L"/select,\"" + path + L"\"";
    ShellExecuteW(nullptr, L"open", L"explorer.exe", args.c_str(), nullptr, SW_SHOWNORMAL);
}

void PopupPanel::ensure_resources() {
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
    if (!fmt_item_) {
        d2d_.create_text_format(14.0f, false, &fmt_item_);
    }
}

void PopupPanel::discard_resources() {
    safe_release(rt_);
    safe_release(fmt_item_);
}

void PopupPanel::render() {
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

    item_rects_.clear();
    float y = 10.0f;
    const float row_h = tab_ == PopupTab::Stats ? 24.0f : 30.0f;
    for (size_t i = 0; i < items_.size() && y + row_h <= sz.height - 8.0f; ++i) {
        const D2D1_RECT_F rc = D2D1::RectF(10.0f, y, sz.width - 10.0f, y + row_h);
        item_rects_.push_back(rc);
        if (static_cast<int>(i) == hovered_index_) {
            rt_->FillRoundedRectangle(D2D1::RoundedRect(rc, 5.0f, 5.0f), soft_brush);
        }
        const std::wstring w = utf8_to_wide(items_[i].label);
        const D2D1_RECT_F trc = D2D1::RectF(rc.left + 8.0f, rc.top + 4.0f, rc.right - 8.0f, rc.bottom - 2.0f);
        rt_->DrawText(w.c_str(), static_cast<UINT32>(w.size()), fmt_item_, trc, text_brush);
        y += row_h + 2.0f;
    }

    safe_release(accent_brush);
    safe_release(soft_brush);
    safe_release(text_brush);

    if (rt_->EndDraw() == D2DERR_RECREATE_TARGET) {
        discard_resources();
    }
}

LRESULT CALLBACK PopupPanel::wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    PopupPanel* self = nullptr;
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
        self = static_cast<PopupPanel*>(cs->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        self->hwnd_ = hwnd;
    } else {
        self = reinterpret_cast<PopupPanel*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }
    return self ? self->handle_message(msg, wp, lp) : DefWindowProcW(hwnd, msg, wp, lp);
}

LRESULT PopupPanel::handle_message(UINT msg, WPARAM wp, LPARAM lp) {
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
            for (size_t i = 0; i < item_rects_.size() && i < items_.size(); ++i) {
                const auto& r = item_rects_[i];
                if (mx >= r.left && mx <= r.right && my >= r.top && my <= r.bottom) {
                    const Item item = items_[i];
                    if (item.action == Item::Action::None) break;
                    hide();
                    switch (item.action) {
                        case Item::Action::Insert:
                            insert_text(item.value);
                            break;
                        case Item::Action::PasteCurrent:
                            paste_current();
                            break;
                        case Item::Action::ClearClipboard:
                            clear_clipboard();
                            break;
                        case Item::Action::CopyStats:
                            export_stats_copy();
                            break;
                        case Item::Action::SaveStats:
                            export_stats_save();
                            break;
                        case Item::Action::ReportProblem:
                            show_report_dialog(hwnd_, engine_, engine_mu_);
                            break;
                        case Item::Action::ReportSettings:
                            open_report_settings();
                            break;
                        case Item::Action::None:
                            break;
                    }
                    break;
                }
            }
            return 0;
        }
        case WM_RBUTTONUP: {
            // Right-click a snippet row to delete that snippet.
            const float mx = static_cast<float>(static_cast<short>(LOWORD(lp)));
            const float my = static_cast<float>(static_cast<short>(HIWORD(lp)));
            for (size_t i = 0; i < item_rects_.size() && i < items_.size(); ++i) {
                const auto& r = item_rects_[i];
                if (mx >= r.left && mx <= r.right && my >= r.top && my <= r.bottom &&
                    items_[i].snippet_id != 0 && engine_) {
                    {
                        std::unique_lock<std::mutex> lock;
                        if (engine_mu_) lock = std::unique_lock<std::mutex>(*engine_mu_);
                        kb_engine_snippet_remove(engine_, items_[i].snippet_id);
                    }
                    reload_items();
                    InvalidateRect(hwnd_, nullptr, FALSE);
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
