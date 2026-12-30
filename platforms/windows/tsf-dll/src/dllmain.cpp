#include "class_factory.hpp"
#include "text_service.hpp"

#include <msctf.h>
#include <objbase.h>
#include <string>

namespace kb::tsf {

STDMETHODIMP KbClassFactory::QueryInterface(REFIID riid, void** ppv) {
    if (!ppv) return E_INVALIDARG;
    *ppv = nullptr;
    if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_IClassFactory)) {
        *ppv = static_cast<IClassFactory*>(this);
        AddRef();
        return S_OK;
    }
    return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) KbClassFactory::AddRef() {
    return ref_count_.fetch_add(1, std::memory_order_relaxed) + 1;
}

STDMETHODIMP_(ULONG) KbClassFactory::Release() {
    const ULONG count = ref_count_.fetch_sub(1, std::memory_order_acq_rel) - 1;
    if (count == 0) delete this;
    return count;
}

STDMETHODIMP KbClassFactory::CreateInstance(IUnknown* pUnkOuter, REFIID riid, void** ppv) {
    if (!ppv) return E_INVALIDARG;
    *ppv = nullptr;
    if (pUnkOuter != nullptr) return CLASS_E_NOAGGREGATION;

    auto* svc = new KbTextService();
    const HRESULT hr = svc->QueryInterface(riid, ppv);
    svc->Release();
    return hr;
}

STDMETHODIMP KbClassFactory::LockServer(BOOL fLock) {
    if (fLock) {
        dll_add_ref();
    } else {
        dll_release();
    }
    return S_OK;
}

namespace {

std::wstring guid_to_wstring(REFGUID guid) {
    wchar_t buf[64]{};
    StringFromGUID2(guid, buf, 64);
    return buf;
}

std::wstring get_module_path() {
    wchar_t path[MAX_PATH]{};
    GetModuleFileNameW(g_hmodule, path, MAX_PATH);
    return path;
}

} // namespace

} // namespace kb::tsf

BOOL APIENTRY DllMain(HMODULE hModule, DWORD ul_reason_for_call, LPVOID /*lpReserved*/) {
    if (ul_reason_for_call == DLL_PROCESS_ATTACH) {
        kb::tsf::g_hmodule = hModule;
        DisableThreadLibraryCalls(hModule);
    }
    return TRUE;
}

STDAPI DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID* ppv) {
    if (!ppv) return E_INVALIDARG;
    *ppv = nullptr;
    if (!IsEqualCLSID(rclsid, kb::tsf::kClsidKbTextService)) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }

    auto* factory = new kb::tsf::KbClassFactory();
    const HRESULT hr = factory->QueryInterface(riid, ppv);
    factory->Release();
    return hr;
}

STDAPI DllCanUnloadNow(void) {
    return (kb::tsf::g_dll_ref_count.load(std::memory_order_relaxed) == 0) ? S_OK : S_FALSE;
}

STDAPI DllRegisterServer(void) {
    const std::wstring clsid_str = kb::tsf::guid_to_wstring(kb::tsf::kClsidKbTextService);
    const std::wstring subkey = L"Software\\Classes\\CLSID\\" + clsid_str + L"\\InprocServer32";
    const std::wstring dll_path = kb::tsf::get_module_path();

    HKEY hkey = nullptr;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, subkey.c_str(), 0, nullptr, 0, KEY_WRITE, nullptr, &hkey, nullptr) != ERROR_SUCCESS) {
        return E_FAIL;
    }
    RegSetValueExW(hkey, nullptr, 0, REG_SZ, reinterpret_cast<const BYTE*>(dll_path.c_str()),
                   static_cast<DWORD>((dll_path.size() + 1) * sizeof(wchar_t)));
    const wchar_t* model = L"Apartment";
    RegSetValueExW(hkey, L"ThreadingModel", 0, REG_SZ, reinterpret_cast<const BYTE*>(model),
                   static_cast<DWORD>((wcslen(model) + 1) * sizeof(wchar_t)));
    RegCloseKey(hkey);

    ITfInputProcessorProfileMgr* mgr = nullptr;
    HRESULT hr = CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr, CLSCTX_INPROC_SERVER,
                                  IID_ITfInputProcessorProfileMgr, reinterpret_cast<void**>(&mgr));
    if (SUCCEEDED(hr) && mgr) {
        const wchar_t* desc = L"KB Pinyin IME";
        hr = mgr->RegisterProfile(
            kb::tsf::kClsidKbTextService,
            MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED),
            kb::tsf::kGuidKbProfile,
            desc,
            static_cast<ULONG>(wcslen(desc)),
            dll_path.c_str(),
            static_cast<ULONG>(dll_path.size()),
            0,
            nullptr,
            0,
            TRUE,
            0);
        mgr->Release();
    }
    return hr;
}

STDAPI DllUnregisterServer(void) {
    ITfInputProcessorProfileMgr* mgr = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr, CLSCTX_INPROC_SERVER,
                                   IID_ITfInputProcessorProfileMgr, reinterpret_cast<void**>(&mgr))) && mgr) {
        mgr->UnregisterProfile(
            kb::tsf::kClsidKbTextService,
            MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED),
            kb::tsf::kGuidKbProfile,
            0);
        mgr->Release();
    }

    const std::wstring clsid_str = kb::tsf::guid_to_wstring(kb::tsf::kClsidKbTextService);
    const std::wstring subkey = L"Software\\Classes\\CLSID\\" + clsid_str;
    RegDeleteTreeW(HKEY_CURRENT_USER, subkey.c_str());
    return S_OK;
}
