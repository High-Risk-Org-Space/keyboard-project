#include "composition_sink.hpp"
#include "text_service.hpp"

namespace kb::tsf {

std::wstring utf8_to_wide(const std::string& utf8) {
    if (utf8.empty()) return {};
    const int len = MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), nullptr, 0);
    if (len <= 0) return {};
    std::wstring out(static_cast<size_t>(len), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), out.data(), len);
    return out;
}

std::string wide_to_utf8(const std::wstring& wide) {
    if (wide.empty()) return {};
    const int len = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), nullptr, 0, nullptr, nullptr);
    if (len <= 0) return {};
    std::string out(static_cast<size_t>(len), '\0');
    WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), out.data(), len, nullptr, nullptr);
    return out;
}

KbEditSession::KbEditSession(KbTextService* owner, Callback cb)
    : owner_(owner), cb_(std::move(cb)), ref_count_(1) {
    if (owner_) owner_->AddRef();
}

KbEditSession::~KbEditSession() {
    if (owner_) owner_->Release();
}

STDMETHODIMP KbEditSession::QueryInterface(REFIID riid, void** ppv) {
    if (!ppv) return E_INVALIDARG;
    *ppv = nullptr;
    if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_ITfEditSession)) {
        *ppv = static_cast<ITfEditSession*>(this);
        AddRef();
        return S_OK;
    }
    return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) KbEditSession::AddRef() {
    return InterlockedIncrement(&ref_count_);
}

STDMETHODIMP_(ULONG) KbEditSession::Release() {
    const ULONG count = InterlockedDecrement(&ref_count_);
    if (count == 0) delete this;
    return count;
}

STDMETHODIMP KbEditSession::DoEditSession(TfEditCookie ec) {
    return cb_ ? cb_(ec) : S_OK;
}

HRESULT query_caret_rect(ITfContext* context, TfEditCookie ec, ITfComposition* composition, CaretRect& out_caret) {
    out_caret = {};
    if (!context) return E_INVALIDARG;

    ITfContextView* view = nullptr;
    if (FAILED(context->GetActiveView(&view)) || !view) {
        return E_FAIL;
    }

    ITfRange* range = nullptr;
    if (composition) {
        composition->GetRange(&range);
    } else {
        TF_SELECTION sel{};
        ULONG fetched = 0;
        if (SUCCEEDED(context->GetSelection(ec, TF_DEFAULT_SELECTION, 1, &sel, &fetched)) && fetched == 1) {
            range = sel.range;
        }
    }

    HRESULT hr = E_FAIL;
    if (range) {
        RECT rc{};
        BOOL clipped = FALSE;
        hr = view->GetTextExt(ec, range, &rc, &clipped);
        if (SUCCEEDED(hr)) {
            out_caret.valid = true;
            out_caret.x = rc.left;
            out_caret.y = rc.bottom;
            out_caret.height = (rc.bottom > rc.top) ? (rc.bottom - rc.top) : 20;
        }
        range->Release();
    }

    view->Release();
    return hr;
}

HRESULT apply_composition_and_commit(
    KbTextService* service,
    ITfContext* context,
    TfClientId client_id,
    const std::wstring& commit_text,
    const std::wstring& preedit_text,
    uint32_t preedit_cursor,
    CaretRect* out_caret) {
    if (!service || !context) return E_INVALIDARG;

    auto* session = new KbEditSession(service, [=](TfEditCookie ec) -> HRESULT {
        ITfComposition* comp = service->composition();

        // 1. Handle commit text if present.
        if (!commit_text.empty()) {
            if (comp) {
                ITfRange* range = nullptr;
                if (SUCCEEDED(comp->GetRange(&range)) && range) {
                    range->SetText(ec, 0, commit_text.c_str(), static_cast<LONG>(commit_text.size()));
                    range->Collapse(ec, TF_ANCHOR_END);
                    TF_SELECTION sel{};
                    sel.range = range;
                    sel.style.ase = TF_AE_NONE;
                    sel.style.fInterimChar = FALSE;
                    context->SetSelection(ec, 1, &sel);
                    range->Release();
                }
                comp->EndComposition(ec);
                service->set_composition(nullptr);
                comp = nullptr;
            } else {
                ITfInsertAtSelection* insert_at_sel = nullptr;
                if (SUCCEEDED(context->QueryInterface(IID_ITfInsertAtSelection, reinterpret_cast<void**>(&insert_at_sel))) && insert_at_sel) {
                    ITfRange* range = nullptr;
                    if (SUCCEEDED(insert_at_sel->InsertTextAtSelection(ec, 0, commit_text.c_str(), static_cast<LONG>(commit_text.size()), &range)) && range) {
                        range->Collapse(ec, TF_ANCHOR_END);
                        TF_SELECTION sel{};
                        sel.range = range;
                        sel.style.ase = TF_AE_NONE;
                        sel.style.fInterimChar = FALSE;
                        context->SetSelection(ec, 1, &sel);
                        range->Release();
                    }
                    insert_at_sel->Release();
                }
            }
        }

        // 2. Handle preedit text.
        if (!preedit_text.empty()) {
            if (!comp) {
                ITfContextComposition* ctx_comp = nullptr;
                ITfInsertAtSelection* insert_at_sel = nullptr;
                if (SUCCEEDED(context->QueryInterface(IID_ITfContextComposition, reinterpret_cast<void**>(&ctx_comp))) &&
                    SUCCEEDED(context->QueryInterface(IID_ITfInsertAtSelection, reinterpret_cast<void**>(&insert_at_sel))) &&
                    ctx_comp && insert_at_sel) {
                    ITfRange* range = nullptr;
                    if (SUCCEEDED(insert_at_sel->InsertTextAtSelection(ec, TF_IAS_QUERYONLY, nullptr, 0, &range)) && range) {
                        ITfComposition* new_comp = nullptr;
                        if (SUCCEEDED(ctx_comp->StartComposition(ec, range, service, &new_comp)) && new_comp) {
                            service->set_composition(new_comp);
                            comp = new_comp;
                            new_comp->Release();
                        }
                        range->Release();
                    }
                }
                if (ctx_comp) ctx_comp->Release();
                if (insert_at_sel) insert_at_sel->Release();
            }

            if (comp) {
                ITfRange* range = nullptr;
                if (SUCCEEDED(comp->GetRange(&range)) && range) {
                    range->SetText(ec, 0, preedit_text.c_str(), static_cast<LONG>(preedit_text.size()));
                    ITfRange* caret_range = nullptr;
                    if (SUCCEEDED(range->Clone(&caret_range)) && caret_range) {
                        caret_range->Collapse(ec, TF_ANCHOR_START);
                        LONG shifted = 0;
                        caret_range->ShiftStart(ec, static_cast<LONG>(preedit_cursor), &shifted, nullptr);
                        caret_range->Collapse(ec, TF_ANCHOR_START);
                        TF_SELECTION sel{};
                        sel.range = caret_range;
                        sel.style.ase = TF_AE_NONE;
                        sel.style.fInterimChar = FALSE;
                        context->SetSelection(ec, 1, &sel);
                        caret_range->Release();
                    }
                    range->Release();
                }
            }
        } else if (comp && commit_text.empty()) {
            // Empty preedit and no commit -> clear and end composition.
            ITfRange* range = nullptr;
            if (SUCCEEDED(comp->GetRange(&range)) && range) {
                range->SetText(ec, 0, L"", 0);
                range->Release();
            }
            comp->EndComposition(ec);
            service->set_composition(nullptr);
            comp = nullptr;
        }

        if (out_caret) {
            query_caret_rect(context, ec, service->composition(), *out_caret);
        }
        return S_OK;
    });

    HRESULT session_hr = S_OK;
    const HRESULT hr = context->RequestEditSession(client_id, session, TF_ES_SYNC | TF_ES_READWRITE, &session_hr);
    session->Release();
    return SUCCEEDED(hr) ? session_hr : hr;
}

} // namespace kb::tsf
