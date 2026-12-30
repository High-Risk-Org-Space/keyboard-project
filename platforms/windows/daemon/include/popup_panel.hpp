#pragma once

#include "d2d_ui.hpp"
#include "kb_ime.h"

#include <mutex>
#include <string>
#include <vector>

namespace kb::daemon {

enum class PopupTab : uint8_t {
    Emoji = 0,
    // Explicitly saved snippets plus paste/clear actions for the current
    // clipboard. Clipboard content is never recorded (no history).
    Snippets = 1,
    // Local aggregate-counter usefulness metrics + user-initiated export.
    // Counters contain no typed text; nothing is uploaded.
    Stats = 2,
};

class PopupPanel {
public:
    // engine_mu serializes engine access against the pipe-server threads;
    // may be nullptr only in tests that never touch the engine.
    PopupPanel(D2DContext& d2d, KbEngine* engine, std::mutex* engine_mu);
    ~PopupPanel();

    bool create(HINSTANCE hinst);
    void toggle(PopupTab tab, int anchor_x, int anchor_y);
    void hide();
    bool is_visible() const;
    HWND hwnd() const { return hwnd_; }

private:
    static LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp);
    LRESULT handle_message(UINT msg, WPARAM wp, LPARAM lp);
    void reload_items();
    void render();
    void ensure_resources();
    void discard_resources();
    void copy_to_clipboard(const std::string& utf8);
    // Inserts text into the focused app: there is no daemon-initiated commit
    // path over the IPC (request/response only), so this copies to the
    // clipboard and synthesizes Ctrl+V. The popup is WS_EX_NOACTIVATE, so
    // keyboard focus never left the target app.
    void insert_text(const std::string& utf8);
    // Synthesizes Ctrl+V without reading the clipboard at all.
    void paste_current();
    void clear_clipboard();
    // User-initiated export of the per-day aggregate counters as JSON:
    // copy to clipboard, or save under the user's Documents folder.
    void export_stats_copy();
    void export_stats_save();
    std::string stats_snapshot_json();

    D2DContext& d2d_;
    KbEngine* engine_;
    std::mutex* engine_mu_;
    HWND hwnd_ = nullptr;
    PopupTab tab_ = PopupTab::Emoji;
    int hovered_index_ = -1;

    struct Item {
        enum class Action : uint8_t {
            Insert,        // copy value to clipboard, then Ctrl+V
            PasteCurrent,  // Ctrl+V only; clipboard is never read
            ClearClipboard,
            None,          // display-only row (stats metrics)
            CopyStats,
            SaveStats,
            ReportProblem,
            ReportSettings,
        };
        std::string label;
        std::string value;
        Action action = Action::Insert;
        uint64_t snippet_id = 0;  // non-zero: right-click removes the snippet
    };
    std::vector<Item> items_;
    std::vector<D2D1_RECT_F> item_rects_;

    ID2D1HwndRenderTarget* rt_ = nullptr;
    IDWriteTextFormat* fmt_item_ = nullptr;
};

} // namespace kb::daemon
