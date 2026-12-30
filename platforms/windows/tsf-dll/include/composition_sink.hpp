#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <msctf.h>

#include <functional>
#include <string>

namespace kb::tsf {

class KbTextService;

struct CaretRect {
    bool valid = false;
    int32_t x = 0;
    int32_t y = 0;
    int32_t height = 0;
};

class KbEditSession final : public ITfEditSession {
public:
    using Callback = std::function<HRESULT(TfEditCookie ec)>;

    explicit KbEditSession(KbTextService* owner, Callback cb);
    ~KbEditSession();

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;
    STDMETHODIMP DoEditSession(TfEditCookie ec) override;

private:
    KbTextService* owner_;
    Callback cb_;
    ULONG ref_count_;
};

HRESULT apply_composition_and_commit(
    KbTextService* service,
    ITfContext* context,
    TfClientId client_id,
    const std::wstring& commit_text,
    const std::wstring& preedit_text,
    uint32_t preedit_cursor,
    CaretRect* out_caret);

HRESULT query_caret_rect(ITfContext* context, TfEditCookie ec, ITfComposition* composition, CaretRect& out_caret);

std::wstring utf8_to_wide(const std::string& utf8);
std::string wide_to_utf8(const std::wstring& wide);

} // namespace kb::tsf
