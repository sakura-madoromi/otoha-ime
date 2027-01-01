// 注册和注销均由用户显式调用，只管理本前端的 CLSID 与简体中文配置。
// 许可证：GPL-3.0-or-later
#include "client.h"
#include "identity.h"
#include <msctf.h>
#include <wrl/client.h>
#include <iterator>
#include <memory>

extern "C" IMAGE_DOS_HEADER __ImageBase;
namespace {
using namespace otoha;
using Microsoft::WRL::ComPtr;
struct Apartment {
  HRESULT status = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  ~Apartment() {
    if (SUCCEEDED(status)) CoUninitialize();
  }
};

HRESULT registerTip(bool install) {
  Apartment apartment;
  if (FAILED(apartment.status) && apartment.status != RPC_E_CHANGED_MODE)
    return apartment.status;
  ComPtr<ITfInputProcessorProfileMgr> profiles;
  ComPtr<ITfCategoryMgr> categories;
  auto hr = CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                             CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&profiles));
  if (FAILED(hr)) return hr;
  hr = CoCreateInstance(CLSID_TF_CategoryMgr, nullptr, CLSCTX_INPROC_SERVER,
                        IID_PPV_ARGS(&categories));
  if (FAILED(hr)) return hr;

  auto file = modulePath(reinterpret_cast<HMODULE>(&__ImageBase));
  if (file.empty()) return E_FAIL;
  wchar_t cls[40]{};
  if (!StringFromGUID2(serviceId, cls, std::size(cls))) return E_FAIL;
  auto key = std::wstring(L"SOFTWARE\\Classes\\CLSID\\") + cls;
  auto server = key + L"\\InprocServer32";
  auto cleanup = [&]() {
    // 不递归删除，也不碰其他位置的注册项。
    auto err = RegDeleteKeyW(HKEY_LOCAL_MACHINE, server.c_str());
    if (err && err != ERROR_FILE_NOT_FOUND) return HRESULT_FROM_WIN32(err);
    err = RegDeleteKeyW(HKEY_LOCAL_MACHINE, key.c_str());
    return err == ERROR_FILE_NOT_FOUND ? S_OK : HRESULT_FROM_WIN32(err);
  };
  wchar_t current[32768]{};
  DWORD size = sizeof(current);
  auto status = RegGetValueW(HKEY_LOCAL_MACHINE, server.c_str(), nullptr,
                             RRF_RT_REG_SZ, nullptr, current, &size);
  if (status == ERROR_SUCCESS && _wcsicmp(current, file.c_str()))
    return HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS);
  if (status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND)
    return HRESULT_FROM_WIN32(status);
  if (!install) {
    if (status != ERROR_SUCCESS) return S_OK;
    hr = profiles->UnregisterProfile(serviceId, language, profileId, 0);
    if (FAILED(hr)) return hr;
    hr = categories->UnregisterCategory(serviceId, GUID_TFCAT_TIP_KEYBOARD,
                                        serviceId);
    if (FAILED(hr)) return hr;
    return cleanup();
  }
  if (status == ERROR_SUCCESS) return S_OK;
  HKEY sub{};
  DWORD disposition = 0;
  status = RegCreateKeyExW(HKEY_LOCAL_MACHINE, server.c_str(), 0, nullptr, 0,
                           KEY_SET_VALUE, nullptr, &sub, &disposition);
  if (status != ERROR_SUCCESS) return HRESULT_FROM_WIN32(status);
  if (disposition != REG_CREATED_NEW_KEY) {
    RegCloseKey(sub);
    return HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS);
  }
  status = RegSetValueExW(
      sub, nullptr, 0, REG_SZ, reinterpret_cast<const BYTE*>(file.c_str()),
      static_cast<DWORD>((file.size() + 1) * sizeof(wchar_t)));
  constexpr wchar_t threading[] = L"Apartment";
  if (!status)
    status = RegSetValueExW(sub, L"ThreadingModel", 0, REG_SZ,
                            reinterpret_cast<const BYTE*>(threading),
                            sizeof(threading));
  RegCloseKey(sub);
  if (status) {
    cleanup();
    return HRESULT_FROM_WIN32(status);
  }
  hr = categories->RegisterCategory(serviceId, GUID_TFCAT_TIP_KEYBOARD,
                                    serviceId);
  if (SUCCEEDED(hr)) {
    hr = profiles->RegisterProfile(
        serviceId, language, profileId, name,
        static_cast<ULONG>(std::size(name) - 1), file.c_str(),
        static_cast<ULONG>(file.size()), 0, nullptr, 0, FALSE, 0);
    if (FAILED(hr))
      categories->UnregisterCategory(serviceId, GUID_TFCAT_TIP_KEYBOARD,
                                     serviceId);
  }
  if (FAILED(hr)) cleanup();
  return hr;
}
}  // namespace
STDAPI DllRegisterServer() {
  try {
    return registerTip(true);
  } catch (...) {
    return E_FAIL;
  }
}
STDAPI DllUnregisterServer() {
  try {
    return registerTip(false);
  } catch (...) {
    return E_FAIL;
  }
}
