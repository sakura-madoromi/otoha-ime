// Windows 桌面文字服务。预编辑只在候选窗显示，上屏才写入宿主选区。
// 许可证：GPL-3.0-or-later
#include "client.h"

#include <commctrl.h>
#include <msctf.h>

#include <initguid.h>
#include <inputscope.h>
#include <wrl/client.h>

#include <algorithm>
#include <atomic>
#include <new>

#include "identity.h"
#include "edit_once.h"

namespace {
using Microsoft::WRL::ComPtr;
using namespace otoha;
std::atomic<long> live{0};
HMODULE module{};

struct Counted {
  Counted() { ++live; }
  virtual ~Counted() { --live; }
  ULONG retain() { return ++refs; }
  ULONG release() {
    ULONG count = --refs;
    if (!count) delete this;
    return count;
  }

 private:
  std::atomic<ULONG> refs{1};
};

bool disabled(ITfContext* ctx) {
  TF_STATUS status{};
  if (!ctx || FAILED(ctx->GetStatus(&status)) ||
      (status.dwDynamicFlags & TS_SD_READONLY))
    return true;
  ComPtr<ITfCompartmentMgr> compartments;
  if (FAILED(ctx->QueryInterface(IID_PPV_ARGS(&compartments)))) return true;
  for (auto guid :
       {GUID_COMPARTMENT_KEYBOARD_DISABLED, GUID_COMPARTMENT_EMPTYCONTEXT}) {
    ComPtr<ITfCompartment> c;
    VARIANT v{};
    if (SUCCEEDED(compartments->GetCompartment(guid, &c)) && c &&
        SUCCEEDED(c->GetValue(&v))) {
      bool off = v.vt == VT_I4 && v.lVal != 0;
      VariantClear(&v);
      if (off) return true;
    }
  }
  return false;
}

bool nativeEdit(HWND hwnd) {
  wchar_t cls[64]{};
  return hwnd && GetClassNameW(hwnd, cls, 64) &&
         (!_wcsicmp(cls, L"Edit") || !_wcsnicmp(cls, L"RichEdit", 8));
}

bool passwordEdit(HWND hwnd) {
  return nativeEdit(hwnd) &&
         ((GetWindowLongPtrW(hwnd, GWL_STYLE) & ES_PASSWORD) ||
          (GetWindowThreadProcessId(hwnd, nullptr) == GetCurrentThreadId() &&
           SendMessageW(hwnd, EM_GETPASSWORDCHAR, 0, 0)));
}

bool sensitive(ITfContext* ctx, TfEditCookie cookie, ITfRange* range,
               HWND hwnd) {
  HWND focus = GetFocus();
  if (passwordEdit(hwnd) || (focus != hwnd && passwordEdit(focus))) return true;
  ComPtr<ITfReadOnlyProperty> prop;
  if (FAILED(ctx->GetAppProperty(GUID_PROP_INPUTSCOPE, &prop)) || !prop)
    return true;
  VARIANT v{};
  HRESULT hr = prop->GetValue(cookie, range, &v);
  // 系统 RichEdit 未设置输入范围时会返回 E_FAIL 和空值。
  // 仅对已核实的焦点编辑框容许此情况，其他查询错误仍拒绝。
  if (hr == E_FAIL && v.vt == VT_EMPTY && hwnd == focus && nativeEdit(hwnd))
    return false;
  bool reject =
      FAILED(hr) || (v.vt != VT_EMPTY && (v.vt != VT_UNKNOWN || !v.punkVal));
  if (v.vt == VT_UNKNOWN && v.punkVal) {
    ComPtr<ITfInputScope> scope;
    InputScope* list = nullptr;
    UINT count = 0;
    if (FAILED(v.punkVal->QueryInterface(IID_PPV_ARGS(&scope))) ||
        FAILED(scope->GetInputScopes(&list, &count)) || (count && !list)) {
      reject = true;
    } else {
      for (UINT i = 0; i < count; ++i) {
        switch (list[i]) {
          case IS_PRIVATE:
          case IS_PASSWORD:
          case IS_NUMERIC_PASSWORD:
          case IS_NUMERIC_PIN:
          case IS_ALPHANUMERIC_PIN:
          case IS_ALPHANUMERIC_PIN_SET:
            reject = true;
        }
      }
    }
    CoTaskMemFree(list);
  }
  VariantClear(&v);
  return reject;
}

struct Prefix {
  wchar_t data[maxPrefix]{};
  ULONG length = 0;
  ~Prefix() { SecureZeroMemory(data, sizeof(data)); }
  std::wstring_view sentence() const { return sentencePrefix({data, length}); }
};

// 只读已通过敏感检查的空选区左侧。宿主不支持时沿用无前文推理。
void readPrefix(ITfContext* ctx, TfEditCookie cookie, ITfRange* caret,
                HWND hwnd, BYTE limit, Prefix& result) {
  BOOL empty = FALSE;
  ComPtr<ITfRange> left;
  LONG moved = 0;
  if (!limit || limit > maxPrefix || caret->IsEmpty(cookie, &empty) != S_OK ||
      !empty || caret->Clone(&left) != S_OK || !left ||
      FAILED(left->ShiftStart(cookie, -static_cast<LONG>(limit), &moved, nullptr)) ||
      moved >= 0 || moved < -static_cast<LONG>(limit) ||
      sensitive(ctx, cookie, left.Get(), hwnd)) return;
  ULONG n = 0;
  if (SUCCEEDED(left->GetText(cookie, 0, result.data, limit, &n)) && n <= limit)
    result.length = n;
}

// 推理在两次编辑锁之间完成。
class Edit final : public ITfEditSession, public Counted {
 public:
  Edit(ITfContext* ctx, const std::wstring& text) : ctx_(ctx), text_(text) {}
  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** p) override {
    if (!p) return E_POINTER;
    *p = nullptr;
    if (iid != IID_IUnknown && iid != __uuidof(ITfEditSession))
      return E_NOINTERFACE;
    *p = static_cast<ITfEditSession*>(this);
    AddRef();
    return S_OK;
  }
  ULONG STDMETHODCALLTYPE AddRef() override { return retain(); }
  ULONG STDMETHODCALLTYPE Release() override { return release(); }
  HRESULT STDMETHODCALLTYPE DoEditSession(TfEditCookie cookie) override {
    return once_.run([&] { return apply(cookie); });
  }
  void finish() { once_.finish(); }
  BYTE limit = 0;
  Prefix prefix;
  bool located = false;
  RECT rect{};

 private:
  EditOnce once_;
  HRESULT apply(TfEditCookie cookie) {
    TF_SELECTION selection{};
    ULONG n = 0;
    if (FAILED(ctx_->GetSelection(cookie, TF_DEFAULT_SELECTION, 1, &selection,
                                  &n)) ||
        n != 1)
      return E_FAIL;
    ComPtr<ITfRange> range;
    range.Attach(selection.range);
    ComPtr<ITfContextView> view;
    HWND hwnd = nullptr;
    if (SUCCEEDED(ctx_->GetActiveView(&view)) && view) view->GetWnd(&hwnd);
    if (!range || sensitive(ctx_.Get(), cookie, range.Get(), hwnd))
      return E_ACCESSDENIED;
    if (!text_.empty()) {
      ComPtr<ITfInsertAtSelection> insert;
      HRESULT hr = ctx_.As(&insert);
      if (FAILED(hr)) return hr;
      // RichEdit 会拒绝 TF_IAS_NOQUERY 配合空输出指针的写法。
      ComPtr<ITfRange> written;
      hr = insert->InsertTextAtSelection(
          cookie, 0, text_.data(), static_cast<LONG>(text_.size()), &written);
      if (hr != S_OK) return hr;
      // 已写入后即使无法移动光标，也不能让宿主再处理一次提交键。
      if (written && SUCCEEDED(written->Collapse(cookie, TF_ANCHOR_END))) {
        TF_SELECTION caret{written.Get(), {TF_AE_NONE, FALSE}};
        ctx_->SetSelection(cookie, 1, &caret);
      }
      return S_OK;
    }
    if (limit) readPrefix(ctx_.Get(), cookie, range.Get(), hwnd, limit, prefix);
    BOOL clipped = FALSE;
    if (view) {
      located =
          SUCCEEDED(view->GetTextExt(cookie, range.Get(), &rect, &clipped)) &&
          !clipped;
    }
    return S_OK;
  }
  ComPtr<ITfContext> ctx_;
  std::wstring text_;
};

bool edit(ITfContext* ctx, TfClientId id, const std::wstring& text, RECT& rect,
          BYTE limit = 0, Prefix* prefix = nullptr) {
  ComPtr<Edit> task;
  task.Attach(new (std::nothrow) Edit(ctx, text));
  if (!task) return false;
  task->limit = limit;
  HRESULT result = E_FAIL;
  DWORD flags = TF_ES_SYNC | (text.empty() ? TF_ES_READ : TF_ES_READWRITE);
  HRESULT hr = ctx->RequestEditSession(id, task.Get(), flags, &result);
  task->finish();
  if (FAILED(hr) || result != S_OK) return false;
  if (task->located) rect = task->rect;
  if (prefix) *prefix = task->prefix;
  return true;
}

class Service final : public ITfTextInputProcessorEx,
                      public ITfKeyEventSink,
                      public ITfThreadMgrEventSink,
                      public ITfThreadFocusSink,
                      public Counted {
  ComPtr<ITfKeystrokeMgr> keys_;
  ComPtr<ITfSource> events_;
  TfClientId id_ = TF_CLIENTID_NULL;
  DWORD cookie_ = TF_INVALID_COOKIE;
  DWORD focusCookie_ = TF_INVALID_COOKIE;
  Engine engine_;
  InputMode mode_;
  ComPtr<ITfThreadMgr> manager_;
  ComPtr<ITfContext> composingContext_;
  HWND wake_ = nullptr, field_ = nullptr;
  RECT anchor_{};
  bool dispatching_ = false;

  static LRESULT CALLBACK listener(HWND hwnd, UINT msg, WPARAM w, LPARAM l,
                                   UINT_PTR id, DWORD_PTR data) {
    auto* self = reinterpret_cast<Service*>(data);
    if (msg == panelWake) {
      self->AddRef();
      self->click();
      self->Release();
      return 0;
    }
    if (msg == WM_NCDESTROY) {
      RemoveWindowSubclass(hwnd, listener, id);
      self->wake_ = nullptr;
    }
    return DefSubclassProc(hwnd, msg, w, l);
  }
  void click() {
    BYTE code = engine_.takeClick();
    const auto revision = engine_.revision();
    if (!code || dispatching_ || mode_.english() || !manager_ || !field_ ||
        GetFocus() != field_ ||
        GetWindowThreadProcessId(GetForegroundWindow(), nullptr) !=
            GetCurrentThreadId())
      return;
    ComPtr<ITfDocumentMgr> doc;
    ComPtr<ITfContext> ctx;
    if (FAILED(manager_->GetFocus(&doc)) || !doc || FAILED(doc->GetTop(&ctx)) ||
        !ctx || ctx.Get() != composingContext_.Get() ||
        revision != engine_.revision())
      return;
    mode_.cancel();
    dispatch(ctx.Get(), code, true);
  }
  // 只在当前前台线程准备引擎。预热时不访问文本或发送按键。
  void warmup() noexcept {
    HWND focus = GetFocus();
    // 注册按键接收器期间也可能同步回调焦点事件，须等通知窗口准备好。
    if (!manager_ || !focus ||
        GetWindowThreadProcessId(GetForegroundWindow(), nullptr) !=
            GetCurrentThreadId())
      return;
    try {
      engine_.start(module, true, wake_);
    } catch (...) {
      engine_.close();
    }
  }
  void reset() {
    mode_.cancel();
    composingContext_.Reset();
    field_ = nullptr;
    engine_.reset();
  }
  bool allowShift(ITfContext* ctx) {
    RECT rect{};
    if (!shortcutDown() && !disabled(ctx) && edit(ctx, id_, {}, rect))
      return true;
    mode_.cancel();
    if (engine_.composing()) reset();
    return false;
  }
  void restoreMode(ITfContext* ctx, WPARAM w) noexcept {
    if (engine_.initialized()) {
      engine_.restoreMode(mode_);
      return;
    }
    if ((!InputMode::shift(w) &&
         !translateKey(w, engine_.composing(), engine_.matrix())) ||
        !ctx || disabled(ctx))
      return;
    try {
      if (engine_.start(module, true, wake_) && engine_.ready(2000))
        engine_.restoreMode(mode_);
    } catch (...) {
      engine_.close();
    }
  }

 public:
  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** p) override {
    if (!p) return E_POINTER;
    *p = nullptr;
    if (iid == IID_IUnknown || iid == __uuidof(ITfTextInputProcessor) ||
        iid == __uuidof(ITfTextInputProcessorEx))
      *p = static_cast<ITfTextInputProcessorEx*>(this);
    else if (iid == __uuidof(ITfKeyEventSink))
      *p = static_cast<ITfKeyEventSink*>(this);
    else if (iid == __uuidof(ITfThreadMgrEventSink))
      *p = static_cast<ITfThreadMgrEventSink*>(this);
    else if (iid == __uuidof(ITfThreadFocusSink))
      *p = static_cast<ITfThreadFocusSink*>(this);
    else
      return E_NOINTERFACE;
    AddRef();
    return S_OK;
  }
  ULONG STDMETHODCALLTYPE AddRef() override { return retain(); }
  ULONG STDMETHODCALLTYPE Release() override { return release(); }
  HRESULT STDMETHODCALLTYPE Activate(ITfThreadMgr* mgr,
                                     TfClientId id) override {
    return ActivateEx(mgr, id, 0);
  }
  HRESULT STDMETHODCALLTYPE ActivateEx(ITfThreadMgr* mgr, TfClientId id,
                                       DWORD flags) override {
    if (!mgr || keys_) return E_INVALIDARG;
    if (flags & (TF_TMAE_SECUREMODE | TF_TMAE_UIELEMENTENABLEDONLY))
      return E_ACCESSDENIED;
    ComPtr<ITfKeystrokeMgr> keys;
    ComPtr<ITfSource> events;
    if (FAILED(mgr->QueryInterface(IID_PPV_ARGS(&keys))) ||
        FAILED(mgr->QueryInterface(IID_PPV_ARGS(&events))))
      return E_NOINTERFACE;
    HRESULT hr =
        events->AdviseSink(__uuidof(ITfThreadMgrEventSink),
                           static_cast<ITfThreadMgrEventSink*>(this), &cookie_);
    if (FAILED(hr)) return hr;
    hr = events->AdviseSink(__uuidof(ITfThreadFocusSink),
                            static_cast<ITfThreadFocusSink*>(this),
                            &focusCookie_);
    if (FAILED(hr)) {
      events->UnadviseSink(cookie_);
      return hr;
    }
    hr = keys->AdviseKeyEventSink(id, this, TRUE);
    if (FAILED(hr)) {
      events->UnadviseSink(focusCookie_);
      events->UnadviseSink(cookie_);
      return hr;
    }
    id_ = id;
    keys_ = keys;
    events_ = events;
    manager_ = mgr;
    // 仅接收唤醒消息，不显示窗口、不接管焦点。创建失败时仍可用键盘。
    wake_ = CreateWindowExW(0, L"STATIC", nullptr, 0, 0, 0, 0, 0, HWND_MESSAGE,
                            nullptr, module, nullptr);
    if (wake_ && !SetWindowSubclass(wake_, listener, 1,
                                    reinterpret_cast<DWORD_PTR>(this))) {
      DestroyWindow(wake_);
      wake_ = nullptr;
    }
    warmup();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE Deactivate() override {
    mode_ = {};
    if (wake_) DestroyWindow(wake_);
    composingContext_.Reset();
    field_ = nullptr;
    manager_.Reset();
    if (keys_) keys_->UnadviseKeyEventSink(id_);
    if (events_) {
      events_->UnadviseSink(focusCookie_);
      events_->UnadviseSink(cookie_);
    }
    keys_.Reset();
    events_.Reset();
    engine_.close();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnInitDocumentMgr(ITfDocumentMgr*) override {
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnUninitDocumentMgr(ITfDocumentMgr*) override {
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnSetFocus(ITfDocumentMgr*,
                                       ITfDocumentMgr*) override {
    reset();
    warmup();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnPushContext(ITfContext*) override {
    reset();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnPopContext(ITfContext*) override {
    reset();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnSetFocus(BOOL focus) override {
    if (!focus)
      reset();
    else
      warmup();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnSetThreadFocus() override {
    warmup();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnKillThreadFocus() override {
    mode_.cancel();
    composingContext_.Reset();
    field_ = nullptr;
    engine_.close();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnTestKeyDown(ITfContext* ctx, WPARAM w, LPARAM,
                                          BOOL* eat) override {
    if (!eat) return E_POINTER;
    // 交还宿主的组合键可能只经过试探回调。
    if (InputMode::shift(w)) {
      *eat = allowShift(ctx);
      return S_OK;
    }
    restoreMode(ctx, w);
    BYTE code = translateKey(w, engine_.composing(), engine_.matrix());
    bool pass = mode_.passSeparator(w, code, engine_.composing(),
                                    shortcutDown() || (GetKeyState(VK_SHIFT) & 0x8000));
    *eat = !pass && !mode_.english() && code && !disabled(ctx);
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnKeyDown(ITfContext* ctx, WPARAM w, LPARAM flags,
                                      BOOL* eat) override {
    if (!eat) return E_POINTER;
    *eat = FALSE;
    if (InputMode::shift(w)) {
      if (!allowShift(ctx)) return S_OK;
      restoreMode(ctx, w);
      mode_.press(flags, true);
      *eat = mode_.pending(w);
      return S_OK;
    }
    restoreMode(ctx, w);
    mode_.cancel();
    if (mode_.english()) return S_OK;
    BYTE code = translateKey(w, engine_.composing(), engine_.matrix());
    if (code) *eat = dispatch(ctx, code);
    return S_OK;
  }
  bool dispatch(ITfContext* ctx, BYTE code, bool mouse = false) {
    if (dispatching_) return false;
    dispatching_ = true;
    struct Guard {
      bool& busy;
      ~Guard() { busy = false; }
    } guard{dispatching_};
    const auto revision = engine_.revision();
    try {
      POINT pt{};
      GetCursorPos(&pt);
      RECT rect = mouse ? anchor_ : RECT{pt.x, pt.y, pt.x, pt.y};
      BYTE limit = 0;
      Prefix prefix;
      if (disabled(ctx) || !engine_.start(module, true, wake_) ||
          !engine_.ready(2000) ||
          (!mouse && code >= 'a' && code <= 'z' && !engine_.prefixLimit(limit)) ||
          !edit(ctx, id_, {}, rect, limit, &prefix)) {
        reset();
        return false;
      }
      // 查询焦点和取得编辑锁时宿主可以重入，旧点击不能落到下一段拼音上。
      if (mouse && (revision != engine_.revision() || GetFocus() != field_ ||
                    ctx != composingContext_.Get()))
        return false;
      Result out;
      if (!engine_.send(code, out, &rect, prefix.sentence())) {
        reset();
        return false;
      }
      if (!out.commit.empty() && !edit(ctx, id_, out.commit, rect)) {
        reset();
        return false;
      }
      // 宿主确认插入后再记录选择。被拒绝的编辑会话不学习。
      if (!out.commit.empty()) engine_.committed();
      composingContext_ = engine_.composing() ? ctx : nullptr;
      field_ = engine_.composing() ? GetFocus() : nullptr;
      anchor_ = rect;
      return out.consumed;
    } catch (...) {
      engine_.close();
      return false;
    }
  }
  HRESULT STDMETHODCALLTYPE OnTestKeyUp(ITfContext* ctx, WPARAM w, LPARAM,
                                        BOOL* eat) override {
    if (!eat) return E_POINTER;
    *eat = mode_.pending(w) && allowShift(ctx);
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnKeyUp(ITfContext* ctx, WPARAM w, LPARAM,
                                    BOOL* eat) override {
    if (!eat) return E_POINTER;
    *eat = FALSE;
    if (!mode_.pending(w) || !allowShift(ctx) || !mode_.release(w, true))
      return S_OK;
    // 交给引擎提交已编辑的原文，不向宿主发送回车。
    if (engine_.composing() &&
        !dispatch(ctx, engine_.matrix() ? 0xab : VK_RETURN))
      return S_OK;
    mode_.toggle();
    engine_.rememberMode(mode_.english());
    *eat = TRUE;
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnPreservedKey(ITfContext*, REFGUID,
                                           BOOL* eat) override {
    mode_.cancel();
    if (!eat) return E_POINTER;
    *eat = FALSE;
    return S_OK;
  }
};

class Factory final : public IClassFactory, public Counted {
 public:
  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** p) override {
    if (!p) return E_POINTER;
    *p = nullptr;
    if (iid != IID_IUnknown && iid != IID_IClassFactory) return E_NOINTERFACE;
    *p = static_cast<IClassFactory*>(this);
    AddRef();
    return S_OK;
  }
  ULONG STDMETHODCALLTYPE AddRef() override { return retain(); }
  ULONG STDMETHODCALLTYPE Release() override { return release(); }
  HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID iid,
                                           void** p) override {
    if (!p) return E_POINTER;
    *p = nullptr;
    if (outer) return CLASS_E_NOAGGREGATION;
    auto* s = new (std::nothrow) Service();
    if (!s) return E_OUTOFMEMORY;
    auto hr = s->QueryInterface(iid, p);
    s->Release();
    return hr;
  }
  HRESULT STDMETHODCALLTYPE LockServer(BOOL lock) override {
    if (lock)
      ++live;
    else
      --live;
    return S_OK;
  }
};
}  // namespace
BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, void*) {
  if (reason == DLL_PROCESS_ATTACH) module = inst;
  return TRUE;
}
STDAPI DllCanUnloadNow() { return live == 0 ? S_OK : S_FALSE; }
STDAPI DllGetClassObject(REFCLSID cls, REFIID iid, void** p) {
  if (!p) return E_POINTER;
  *p = nullptr;
  if (cls != otoha::serviceId) return CLASS_E_CLASSNOTAVAILABLE;
  auto* factory = new (std::nothrow) Factory();
  if (!factory) return E_OUTOFMEMORY;
  auto hr = factory->QueryInterface(iid, p);
  factory->Release();
  return hr;
}
