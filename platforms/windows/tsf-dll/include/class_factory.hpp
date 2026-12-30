#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <unknwn.h>
#include <atomic>

namespace kb::tsf {

// {8E4A9F21-6C3D-4B5E-9A12-3F7E8D1C2B01}
inline constexpr CLSID kClsidKbTextService = {
    0x8E4A9F21, 0x6C3D, 0x4B5E, {0x9A, 0x12, 0x3F, 0x7E, 0x8D, 0x1C, 0x2B, 0x01}
};

// {8E4A9F21-6C3D-4B5E-9A12-3F7E8D1C2B02}
inline constexpr GUID kGuidKbProfile = {
    0x8E4A9F21, 0x6C3D, 0x4B5E, {0x9A, 0x12, 0x3F, 0x7E, 0x8D, 0x1C, 0x2B, 0x02}
};

inline HMODULE g_hmodule = nullptr;
inline std::atomic<long> g_dll_ref_count{0};

inline void dll_add_ref() {
    g_dll_ref_count.fetch_add(1, std::memory_order_relaxed);
}

inline void dll_release() {
    g_dll_ref_count.fetch_sub(1, std::memory_order_relaxed);
}

class KbClassFactory final : public IClassFactory {
public:
    KbClassFactory() : ref_count_(1) { dll_add_ref(); }
    ~KbClassFactory() { dll_release(); }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;

    STDMETHODIMP CreateInstance(IUnknown* pUnkOuter, REFIID riid, void** ppv) override;
    STDMETHODIMP LockServer(BOOL fLock) override;

private:
    std::atomic<ULONG> ref_count_;
};

} // namespace kb::tsf
