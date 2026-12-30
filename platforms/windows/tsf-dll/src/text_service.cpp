#include "text_service.hpp"
#include "class_factory.hpp"
#include "composition_sink.hpp"
#include "key_event_sink.hpp"

#include <inputscope.h>

#include <vector>

#include "kb_input_scope.hpp"

namespace kb::tsf {

KbTextService::KbTextService() {
    dll_add_ref();
}

KbTextService::~KbTextService() {
    if (composition_) {
        composition_->Release();
        composition_ = nullptr;
    }
    if (thread_mgr_) {
        thread_mgr_->Release();
        thread_mgr_ = nullptr;
    }
    dll_release();
}

STDMETHODIMP KbTextService::QueryInterface(REFIID riid, void** ppv) {
    if (!ppv) return E_INVALIDARG;
    *ppv = nullptr;

    if (IsEqualIID(riid, IID_IUnknown) ||
        IsEqualIID(riid, IID_ITfTextInputProcessor) ||
        IsEqualIID(riid, IID_ITfTextInputProcessorEx)) {
        *ppv = static_cast<ITfTextInputProcessorEx*>(this);
    } else if (IsEqualIID(riid, IID_ITfThreadMgrEventSink)) {
        *ppv = static_cast<ITfThreadMgrEventSink*>(this);
    } else if (IsEqualIID(riid, IID_ITfKeyEventSink)) {
        *ppv = static_cast<ITfKeyEventSink*>(this);
    } else if (IsEqualIID(riid, IID_ITfCompositionSink)) {
        *ppv = static_cast<ITfCompositionSink*>(this);
    } else {
        return E_NOINTERFACE;
    }

    AddRef();
    return S_OK;
}

STDMETHODIMP_(ULONG) KbTextService::AddRef() {
    return ref_count_.fetch_add(1, std::memory_order_relaxed) + 1;
}

STDMETHODIMP_(ULONG) KbTextService::Release() {
    const ULONG count = ref_count_.fetch_sub(1, std::memory_order_acq_rel) - 1;
    if (count == 0) {
        delete this;
    }
    return count;
}

STDMETHODIMP KbTextService::Activate(ITfThreadMgr* ptim, TfClientId tid) {
    return ActivateEx(ptim, tid, 0);
}

STDMETHODIMP KbTextService::ActivateEx(ITfThreadMgr* ptim, TfClientId tid, DWORD /*dwFlags*/) {
    if (!ptim) return E_INVALIDARG;
    thread_mgr_ = ptim;
    thread_mgr_->AddRef();
    client_id_ = tid;

    ITfSource* source = nullptr;
    if (SUCCEEDED(thread_mgr_->QueryInterface(IID_ITfSource, reinterpret_cast<void**>(&source))) && source) {
        source->AdviseSink(IID_ITfThreadMgrEventSink, static_cast<ITfThreadMgrEventSink*>(this), &thread_mgr_cookie_);
        source->Release();
    }

    ITfKeystrokeMgr* keystroke_mgr = nullptr;
    if (SUCCEEDED(thread_mgr_->QueryInterface(IID_ITfKeystrokeMgr, reinterpret_cast<void**>(&keystroke_mgr))) && keystroke_mgr) {
        keystroke_mgr->AdviseKeyEventSink(client_id_, static_cast<ITfKeyEventSink*>(this), TRUE);
        keystroke_mgr->Release();
    }

    return S_OK;
}

STDMETHODIMP KbTextService::Deactivate() {
    if (thread_mgr_) {
        ITfKeystrokeMgr* keystroke_mgr = nullptr;
        if (SUCCEEDED(thread_mgr_->QueryInterface(IID_ITfKeystrokeMgr, reinterpret_cast<void**>(&keystroke_mgr))) && keystroke_mgr) {
            keystroke_mgr->UnadviseKeyEventSink(client_id_);
            keystroke_mgr->Release();
        }

        if (thread_mgr_cookie_ != TF_INVALID_COOKIE) {
            ITfSource* source = nullptr;
            if (SUCCEEDED(thread_mgr_->QueryInterface(IID_ITfSource, reinterpret_cast<void**>(&source))) && source) {
                source->UnadviseSink(thread_mgr_cookie_);
                source->Release();
            }
            thread_mgr_cookie_ = TF_INVALID_COOKIE;
        }

        thread_mgr_->Release();
        thread_mgr_ = nullptr;
    }

    if (composition_) {
        composition_->Release();
        composition_ = nullptr;
    }

    pipe_.disconnect();
    sync_.reset();
    last_context_id_ = 0;
    client_id_ = TF_CLIENTID_NULL;
    return S_OK;
}

void KbTextService::set_composition(ITfComposition* comp) {
    if (composition_ == comp) return;
    if (composition_) composition_->Release();
    composition_ = comp;
    if (composition_) composition_->AddRef();
}

namespace {

// Defined locally: neither mingw's libuuid nor MSVC's uuid.lib exports these.
// GUID_PROP_INPUTSCOPE {1713dd5a-68e7-4a5b-9af6-592a595c778d} (inputscope.h / mozc)
const GUID kGuidPropInputScope = {0x1713dd5a, 0x68e7, 0x4a5b, {0x9a, 0xf6, 0x59, 0x2a, 0x59, 0x5c, 0x77, 0x8d}};
// IID_ITfInputScope {fde1eaee-6924-4cdf-91e7-da38cff5559d}
const GUID kIidTfInputScope = {0xfde1eaee, 0x6924, 0x4cdf, {0x91, 0xe7, 0xda, 0x38, 0xcf, 0xf5, 0x55, 0x9d}};

static_assert(kb::ipc::kIsPassword == IS_PASSWORD, "InputScope mismatch");
static_assert(kb::ipc::kIsPrivate == IS_PRIVATE, "InputScope mismatch");
static_assert(kb::ipc::kIsNumericPassword == IS_NUMERIC_PASSWORD, "InputScope mismatch");
static_assert(kb::ipc::kIsNumericPin == IS_NUMERIC_PIN, "InputScope mismatch");
static_assert(kb::ipc::kIsAlphanumericPin == IS_ALPHANUMERIC_PIN, "InputScope mismatch");
static_assert(kb::ipc::kIsAlphanumericPinSet == IS_ALPHANUMERIC_PIN_SET, "InputScope mismatch");

// Must run inside an edit session (needs `ec`). Fails closed (see kb_input_scope.hpp).
bool read_scope_sensitive(ITfContext* pic, TfEditCookie ec) {
    using kb::ipc::ScopeRead;
    if (!pic) return true;

    ITfReadOnlyProperty* prop = nullptr;
    if (FAILED(pic->GetAppProperty(kGuidPropInputScope, &prop)) || !prop) {
        return kb::ipc::scope_read_is_sensitive(ScopeRead::Failed, nullptr, 0);
    }

    // Prefer the active selection (the scope may be attached to it); fall back to the start.
    ITfRange* range = nullptr;
    TF_SELECTION sel{};
    ULONG fetched = 0;
    if (SUCCEEDED(pic->GetSelection(ec, TF_DEFAULT_SELECTION, 1, &sel, &fetched)) && fetched == 1) {
        range = sel.range;
    }
    if (!range && FAILED(pic->GetStart(ec, &range))) range = nullptr;

    ScopeRead status = ScopeRead::Failed;
    std::vector<int> scopes;
    if (range) {
        VARIANT var;
        VariantInit(&var);
        const HRESULT hr = prop->GetValue(ec, range, &var);
        if (hr == S_FALSE || (SUCCEEDED(hr) && var.vt == VT_EMPTY)) {
            status = ScopeRead::Unset;
        } else if (SUCCEEDED(hr) && var.vt == VT_UNKNOWN && var.punkVal) {
            ITfInputScope* scope = nullptr;
            if (SUCCEEDED(var.punkVal->QueryInterface(kIidTfInputScope, reinterpret_cast<void**>(&scope))) && scope) {
                InputScope* raw = nullptr;
                UINT count = 0;
                if (SUCCEEDED(scope->GetInputScopes(&raw, &count)) && raw) {
                    for (UINT i = 0; i < count; ++i) scopes.push_back(static_cast<int>(raw[i]));
                    CoTaskMemFree(raw);
                    status = ScopeRead::Value;
                }
                scope->Release();
            }
        }
        VariantClear(&var);
        range->Release();
    }
    prop->Release();
    return kb::ipc::scope_read_is_sensitive(status, scopes.data(), scopes.size());
}

} // namespace

bool KbTextService::is_context_sensitive(ITfContext* pic) {
    if (!pic) return true;  // fail closed
    bool sensitive = true;
    auto* session = new KbEditSession(this, [&](TfEditCookie ec) -> HRESULT {
        sensitive = read_scope_sensitive(pic, ec);
        return S_OK;
    });
    HRESULT session_hr = S_OK;
    const HRESULT hr = pic->RequestEditSession(client_id_, session, TF_ES_SYNC | TF_ES_READ, &session_hr);
    session->Release();
    if (FAILED(hr) || FAILED(session_hr)) return true;
    return sensitive;
}

bool KbTextService::sync_sensitive(bool sensitive, uint64_t context_id, bool focused) {
    bool delivered = true;
    if (sync_.should_send(sensitive)) {
        kb::ipc::FocusChangedMsg fmsg;
        fmsg.focused = focused;
        fmsg.context_id = context_id;
        fmsg.is_sensitive = sensitive;
        delivered = pipe_.send_focus_changed(fmsg);
        sync_.record(sensitive, delivered);
    }
    return delivered;
}

STDMETHODIMP KbTextService::OnInitDocumentMgr(ITfDocumentMgr* /*pdim*/) { return S_OK; }
STDMETHODIMP KbTextService::OnUninitDocumentMgr(ITfDocumentMgr* /*pdim*/) { return S_OK; }
STDMETHODIMP KbTextService::OnPushContext(ITfContext* /*pic*/) { return S_OK; }
STDMETHODIMP KbTextService::OnPopContext(ITfContext* /*pic*/) { return S_OK; }

STDMETHODIMP KbTextService::OnSetFocus(ITfDocumentMgr* pdimFocus, ITfDocumentMgr* /*pdimPrevFocus*/) {
    kb::ipc::FocusChangedMsg msg;
    msg.focused = (pdimFocus != nullptr);
    msg.context_id = reinterpret_cast<uint64_t>(pdimFocus);

    if (pdimFocus) {
        ITfContext* top_ctx = nullptr;
        if (SUCCEEDED(pdimFocus->GetTop(&top_ctx)) && top_ctx) {
            msg.is_sensitive = is_context_sensitive(top_ctx);
            top_ctx->Release();
        } else {
            msg.is_sensitive = true;  // fail closed
        }
    }
    last_context_id_ = msg.context_id;
    sync_.record(msg.is_sensitive, pipe_.send_focus_changed(msg));
    return S_OK;
}

STDMETHODIMP KbTextService::OnSetFocus(BOOL fForeground) {
    if (!fForeground) {
        pipe_.send_reset();
    }
    return S_OK;
}

STDMETHODIMP KbTextService::OnTestKeyDown(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) {
    return handle_key_event(pic, wParam, lParam, true, true, pfEaten);
}

STDMETHODIMP KbTextService::OnKeyDown(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) {
    return handle_key_event(pic, wParam, lParam, true, false, pfEaten);
}

STDMETHODIMP KbTextService::OnTestKeyUp(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) {
    return handle_key_event(pic, wParam, lParam, false, true, pfEaten);
}

STDMETHODIMP KbTextService::OnKeyUp(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) {
    return handle_key_event(pic, wParam, lParam, false, false, pfEaten);
}

STDMETHODIMP KbTextService::OnPreservedKey(ITfContext* /*pic*/, REFGUID /*rguid*/, BOOL* pfEaten) {
    if (pfEaten) *pfEaten = FALSE;
    return S_OK;
}

STDMETHODIMP KbTextService::OnCompositionTerminated(TfEditCookie /*ecWrite*/, ITfComposition* pComposition) {
    if (pComposition && pComposition == composition_) {
        set_composition(nullptr);
        pipe_.send_reset();
    }
    return S_OK;
}

HRESULT KbTextService::handle_key_event(
    ITfContext* pic,
    WPARAM wParam,
    LPARAM lParam,
    bool is_press,
    bool dry_run,
    BOOL* pfEaten) {
    if (!pfEaten) return E_INVALIDARG;
    *pfEaten = FALSE;
    if (!pic) return S_OK;

    const uint32_t kb_code = vk_to_kb_keycode(wParam);
    const uint32_t mods = extract_modifiers();
    const uint32_t codepoint = is_press ? vk_to_unicode(wParam, lParam) : 0;

    // Track standalone Shift tap for EN/ZH toggle. Both halves are
    // forwarded to the daemon (its engine toggles on key-up only after a
    // key-down it has seen), but Shift itself is never eaten: the host app
    // must still observe it for capitalisation and shortcuts.
    bool force_not_eaten = false;
    if (kb_code == 0x10) {
        if (dry_run) {
            *pfEaten = FALSE;
            return S_OK;
        }
        if (is_press) {
            // Ctrl/Alt/Meta+Shift is a shortcut, not a mode-toggle tap.
            shift_down_alone_ = (mods & ((1u << 1) | (1u << 2) | (1u << 3))) == 0;
            force_not_eaten = true;  // fall through and forward the key-down
        } else if (!shift_down_alone_) {
            *pfEaten = FALSE;
            return S_OK;
        } else {
            shift_down_alone_ = false;
            force_not_eaten = true;  // fall through and forward the key-up
        }
    } else if (is_press && !dry_run) {
        shift_down_alone_ = false;
    }

    // Do not intercept Ctrl/Alt shortcuts except when composing.
    if ((mods & ((1u << 1) | (1u << 2) | (1u << 3))) != 0 && composition_ == nullptr) {
        *pfEaten = FALSE;
        return S_OK;
    }

    // For dry_run (OnTestKeyDown), we eat printable/editing keys when in ZH or composing.
    // To stay stateless in the DLL, forward to daemon on actual OnKeyDown/OnKeyUp,
    // and in OnTestKeyDown conservatively return TRUE for keys we handle when composing or ASCII letters.
    if (dry_run) {
        if (!is_press) {
            *pfEaten = FALSE;
            return S_OK;
        }
        const bool printable = (codepoint >= 0x20 && codepoint < 0x7F);
        const bool editing_during_comp = (composition_ != nullptr) && (kb_code != 0);
        *pfEaten = (printable || editing_during_comp) ? TRUE : FALSE;
        return S_OK;
    }

    // One read session for both the caret and the input scope (re-checked on every
    // key: the focus-time read can fail or go stale). Failure => sensitive.
    CaretRect caret{};
    bool sensitive = true;
    auto* caret_session = new KbEditSession(this, [&](TfEditCookie ec) -> HRESULT {
        sensitive = read_scope_sensitive(pic, ec);
        // Caret lookup may fail (no layout/view); that must not mark the field sensitive.
        query_caret_rect(pic, ec, composition_, caret);
        return S_OK;
    });
    HRESULT session_hr = S_OK;
    const HRESULT req_hr = pic->RequestEditSession(client_id_, caret_session, TF_ES_SYNC | TF_ES_READ, &session_hr);
    caret_session->Release();
    if (FAILED(req_hr) || FAILED(session_hr)) sensitive = true;
    const bool synced = sync_sensitive(sensitive, last_context_id_, true);
    // Fail closed: never send a sensitive keystroke if the daemon may not know the field is sensitive.
    if (!kb::ipc::key_send_allowed(sensitive, synced)) {
        *pfEaten = FALSE;
        return S_OK;
    }

    kb::ipc::KeyEventReq req;
    req.key_code = kb_code;
    req.codepoint = codepoint;
    req.modifiers = mods;
    req.is_press = is_press;
    req.has_caret = caret.valid;
    req.caret_x = caret.x;
    req.caret_y = caret.y;
    req.caret_h = caret.height;

    kb::ipc::KeyEventResp resp;
    if (!pipe_.send_key_event(req, resp)) {
        *pfEaten = FALSE;
        return S_OK;
    }

    *pfEaten = (!force_not_eaten && resp.consumed) ? TRUE : FALSE;
    if (resp.consumed || !resp.commit_text.empty() || !resp.preedit_text.empty() || composition_ != nullptr) {
        CaretRect post_caret{};
        apply_composition_and_commit(
            this,
            pic,
            client_id_,
            utf8_to_wide(resp.commit_text),
            utf8_to_wide(resp.preedit_text),
            resp.preedit_cursor,
            &post_caret);
        if (post_caret.valid) {
            pipe_.send_caret_update({post_caret.x, post_caret.y, post_caret.height});
        }
    }

    return S_OK;
}

} // namespace kb::tsf
