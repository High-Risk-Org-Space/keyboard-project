#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <msctf.h>

#include <atomic>

#include "kb_input_scope.hpp"
#include "pipe_client.hpp"

namespace kb::tsf {

class KbTextService final : public ITfTextInputProcessorEx,
                            public ITfThreadMgrEventSink,
                            public ITfKeyEventSink,
                            public ITfCompositionSink {
public:
    KbTextService();
    ~KbTextService();

    // IUnknown
    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;

    // ITfTextInputProcessor / ITfTextInputProcessorEx
    STDMETHODIMP Activate(ITfThreadMgr* ptim, TfClientId tid) override;
    STDMETHODIMP ActivateEx(ITfThreadMgr* ptim, TfClientId tid, DWORD dwFlags) override;
    STDMETHODIMP Deactivate() override;

    // ITfThreadMgrEventSink
    STDMETHODIMP OnInitDocumentMgr(ITfDocumentMgr* pdim) override;
    STDMETHODIMP OnUninitDocumentMgr(ITfDocumentMgr* pdim) override;
    STDMETHODIMP OnSetFocus(ITfDocumentMgr* pdimFocus, ITfDocumentMgr* pdimPrevFocus) override;
    STDMETHODIMP OnPushContext(ITfContext* pic) override;
    STDMETHODIMP OnPopContext(ITfContext* pic) override;

    // ITfKeyEventSink
    STDMETHODIMP OnSetFocus(BOOL fForeground) override;
    STDMETHODIMP OnTestKeyDown(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) override;
    STDMETHODIMP OnKeyDown(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) override;
    STDMETHODIMP OnTestKeyUp(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) override;
    STDMETHODIMP OnKeyUp(ITfContext* pic, WPARAM wParam, LPARAM lParam, BOOL* pfEaten) override;
    STDMETHODIMP OnPreservedKey(ITfContext* pic, REFGUID rguid, BOOL* pfEaten) override;

    // ITfCompositionSink
    STDMETHODIMP OnCompositionTerminated(TfEditCookie ecWrite, ITfComposition* pComposition) override;

    ITfComposition* composition() const { return composition_; }
    void set_composition(ITfComposition* comp);
    TfClientId client_id() const { return client_id_; }
    PipeClient& pipe_client() { return pipe_; }

private:
    HRESULT handle_key_event(ITfContext* pic, WPARAM wParam, LPARAM lParam, bool is_press, bool dry_run, BOOL* pfEaten);
    bool is_context_sensitive(ITfContext* pic);
    bool sync_sensitive(bool sensitive, uint64_t context_id, bool focused);

    std::atomic<ULONG> ref_count_{1};
    ITfThreadMgr* thread_mgr_ = nullptr;
    TfClientId client_id_ = TF_CLIENTID_NULL;
    DWORD thread_mgr_cookie_ = TF_INVALID_COOKIE;
    ITfComposition* composition_ = nullptr;

    PipeClient pipe_;
    bool shift_down_alone_ = false;
    kb::ipc::SensitiveSync sync_;
    uint64_t last_context_id_ = 0;
};

} // namespace kb::tsf
