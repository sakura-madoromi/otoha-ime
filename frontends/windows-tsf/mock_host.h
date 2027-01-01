// 未注册的前端不能在桌面上接管键盘。此宿主只模拟事件订阅和 COM 引用关系。
// 许可证：GPL-3.0-or-later
#pragma once
#include <wrl/implements.h>
struct MockHost final
    : Microsoft::WRL::RuntimeClass<
          Microsoft::WRL::RuntimeClassFlags<Microsoft::WRL::ClassicCom>,
          ITfThreadMgr, ITfSource, ITfKeystrokeMgr> {
  Microsoft::WRL::ComPtr<ITfThreadMgrEventSink> events;
  Microsoft::WRL::ComPtr<ITfThreadFocusSink> focus;
  Microsoft::WRL::ComPtr<ITfKeyEventSink> keys;
  bool deny = false;
  STDMETHOD(AdviseSink)(REFIID iid, IUnknown* sink, DWORD* cookie) override {
    if (!focus && iid == __uuidof(ITfThreadFocusSink)) {
      *cookie = 8;
      return sink->QueryInterface(IID_PPV_ARGS(&focus));
    }
    if (events || iid != __uuidof(ITfThreadMgrEventSink)) return E_INVALIDARG;
    *cookie = 7;
    return sink->QueryInterface(IID_PPV_ARGS(&events));
  }
  STDMETHOD(UnadviseSink)(DWORD cookie) override {
    if (focus && cookie == 8) {
      focus.Reset();
      return S_OK;
    }
    if (!events || cookie != 7) return E_INVALIDARG;
    events.Reset();
    return S_OK;
  }
  STDMETHOD(AdviseKeyEventSink)(TfClientId id, ITfKeyEventSink* sink,
                                BOOL foreground) override {
    if (!foreground || keys || id != 1) return E_INVALIDARG;
    if (deny) return E_ACCESSDENIED;
    keys = sink;
    return S_OK;
  }
  STDMETHOD(UnadviseKeyEventSink)(TfClientId id) override {
    if (!keys || id != 1) return E_INVALIDARG;
    keys.Reset();
    return S_OK;
  }

#define UNUSED_METHOD(name, ...) \
  STDMETHOD(name)(__VA_ARGS__) override { return E_NOTIMPL; }
  UNUSED_METHOD(Activate, TfClientId*)
  UNUSED_METHOD(Deactivate)
  UNUSED_METHOD(CreateDocumentMgr, ITfDocumentMgr**)
  UNUSED_METHOD(EnumDocumentMgrs, IEnumTfDocumentMgrs**)
  UNUSED_METHOD(GetFocus, ITfDocumentMgr**)
  UNUSED_METHOD(SetFocus, ITfDocumentMgr*)
  UNUSED_METHOD(AssociateFocus, HWND, ITfDocumentMgr*, ITfDocumentMgr**)
  UNUSED_METHOD(IsThreadFocus, BOOL*)
  UNUSED_METHOD(GetFunctionProvider, REFCLSID, ITfFunctionProvider**)
  UNUSED_METHOD(EnumFunctionProviders, IEnumTfFunctionProviders**)
  UNUSED_METHOD(GetGlobalCompartment, ITfCompartmentMgr**)
  UNUSED_METHOD(GetForeground, CLSID*)
  UNUSED_METHOD(TestKeyDown, WPARAM, LPARAM, BOOL*)
  UNUSED_METHOD(TestKeyUp, WPARAM, LPARAM, BOOL*)
  UNUSED_METHOD(KeyDown, WPARAM, LPARAM, BOOL*)
  UNUSED_METHOD(KeyUp, WPARAM, LPARAM, BOOL*)
  UNUSED_METHOD(GetPreservedKey, ITfContext*, const TF_PRESERVEDKEY*, GUID*)
  UNUSED_METHOD(IsPreservedKey, REFGUID, const TF_PRESERVEDKEY*, BOOL*)
  UNUSED_METHOD(PreserveKey, TfClientId, REFGUID, const TF_PRESERVEDKEY*,
                const WCHAR*, ULONG)
  UNUSED_METHOD(UnpreserveKey, REFGUID, const TF_PRESERVEDKEY*)
  UNUSED_METHOD(SetPreservedKeyDescription, REFGUID, const WCHAR*, ULONG)
  UNUSED_METHOD(GetPreservedKeyDescription, REFGUID, BSTR*)
  UNUSED_METHOD(SimulatePreservedKey, ITfContext*, REFGUID, BOOL*)
#undef UNUSED_METHOD
};
