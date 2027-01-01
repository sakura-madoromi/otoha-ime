// 直接测试 COM 工厂、真实 TSF 线程管理器和按键接口。全程不写注册表。
// 许可证：GPL-3.0-or-later
#include "client.h"
#include "edit_once.h"
#include "identity.h"
#include <msctf.h>
#include <wrl/client.h>
#include <cstdio>
#include "mock_host.h"

#define CHECK(condition)                                \
  do {                                                  \
    if (!(condition)) {                                 \
      std::fprintf(stderr, "failed at %d\n", __LINE__); \
      return 1;                                         \
    }                                                   \
  } while (0)

int main() {
  // 同步写入中嵌套回调、写入后重复回调、请求结束后才到达的回调都不能重写。
  std::wstring document;
  auto insert = [&] {
    document += L"红温";
    return S_OK;
  };
  otoha::EditOnce first;
  HRESULT nested = S_OK;
  CHECK(first.run([&] {
    nested = first.run(insert);
    return insert();
  }) == S_OK);
  CHECK(FAILED(nested) && first.run(insert) == S_OK);
  first.finish();
  CHECK(first.run(insert) == S_OK && document == L"红温");
  otoha::EditOnce late, denied, second;
  late.finish();
  CHECK(FAILED(late.run(insert)));
  CHECK(denied.run([] { return E_ACCESSDENIED; }) == E_ACCESSDENIED);
  CHECK(denied.run(insert) == E_ACCESSDENIED && document == L"红温");
  CHECK(second.run(insert) == S_OK && document == L"红温红温");
  using Microsoft::WRL::ComPtr;
  CHECK(SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)));
  auto here = otoha::modulePath(nullptr);
  auto path = here.substr(0, here.rfind(L'\\') + 1) + L"otoha-tsf.dll";
  auto dll = LoadLibraryW(path.c_str());
  CHECK(dll);
  auto get = reinterpret_cast<decltype(&DllGetClassObject)>(
      GetProcAddress(dll, "DllGetClassObject"));
  auto unload = reinterpret_cast<decltype(&DllCanUnloadNow)>(
      GetProcAddress(dll, "DllCanUnloadNow"));
  CHECK(get && unload && GetProcAddress(dll, "DllRegisterServer") &&
        GetProcAddress(dll, "DllUnregisterServer"));
  CHECK(unload() == S_OK);
  {
    ComPtr<IClassFactory> factory;
    CHECK(get(CLSID_NULL, IID_PPV_ARGS(&factory)) == CLASS_E_CLASSNOTAVAILABLE);
    CHECK(get(otoha::serviceId, IID_PPV_ARGS(&factory)) == S_OK);
    CHECK(unload() == S_FALSE);
    ComPtr<ITfTextInputProcessorEx> service;
    CHECK(factory->CreateInstance(nullptr, IID_PPV_ARGS(&service)) == S_OK);
    ComPtr<ITfKeyEventSink> sink;
    CHECK(SUCCEEDED(service.As(&sink)));
    ComPtr<ITfThreadMgrEx> mgr;
    CHECK(
        SUCCEEDED(CoCreateInstance(CLSID_TF_ThreadMgr, nullptr,
                                   CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&mgr))));
    TfClientId id = TF_CLIENTID_NULL;
    CHECK(SUCCEEDED(mgr->ActivateEx(&id, TF_TMAE_NOACTIVATETIP)));
    CHECK(service->ActivateEx(mgr.Get(), id, TF_TMAE_SECUREMODE) ==
          E_ACCESSDENIED);
    ComPtr<ITfClientId> ids;
    CHECK(SUCCEEDED(mgr.As(&ids)));
    CHECK(SUCCEEDED(ids->GetClientId(otoha::serviceId, &id)));
    // 未安装的服务通常无法得到真实按键订阅，失败也必须释放事件订阅。
    auto hr = service->Activate(mgr.Get(), id);
    if (SUCCEEDED(hr))
      CHECK(SUCCEEDED(service->Deactivate()));
    else
      CHECK(hr == E_INVALIDARG);
    auto host = Microsoft::WRL::Make<MockHost>();
    host->deny = true;
    CHECK(service->Activate(host.Get(), 1) == E_ACCESSDENIED);
    CHECK(!host->keys && !host->events && !host->focus);
    host->deny = false;
    CHECK(SUCCEEDED(service->Activate(host.Get(), 1)));
    CHECK(host->keys && host->events && host->focus);
    CHECK(SUCCEEDED(host->focus->OnKillThreadFocus()));
    CHECK(service->Activate(host.Get(), 1) == E_INVALIDARG);
    CHECK(SUCCEEDED(host->events->OnSetFocus(nullptr, nullptr)));
    BOOL eat = TRUE;
    CHECK(SUCCEEDED(sink->OnTestKeyDown(nullptr, 'N', 0, &eat)) && !eat);
    eat = TRUE;
    CHECK(SUCCEEDED(sink->OnKeyDown(nullptr, 'N', 0, &eat)) && !eat);
    CHECK(SUCCEEDED(service->Deactivate()));
    CHECK(!host->keys && !host->events && !host->focus);
    CHECK(SUCCEEDED(mgr->Deactivate()));
  }
  CHECK(unload() == S_OK);
  FreeLibrary(dll);
  CoUninitialize();
  return 0;
}
