// 使用系统注册的音羽，只向本进程的 RichEdit 发送固定测试键。
// 许可证：GPL-3.0-or-later
#include <msctf.h>
#include <richedit.h>
#include <wrl/client.h>

#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string_view>

#include "identity.h"

namespace {
using Microsoft::WRL::ComPtr;
using namespace otoha;
namespace fs = std::filesystem;
// 仅供本测试进程及其引擎使用，独立于用户的配置和学习库。
struct IsolatedProfile {
  fs::path root;
  bool prepare() {
    GUID guid{};
    wchar_t tempName[48]{};
    if (FAILED(CoCreateGuid(&guid)) || !StringFromGUID2(guid, tempName, 48))
      return false;
    auto base = fs::temp_directory_path() / tempName;
    if (!fs::create_directory(base)) return false;
    root = base;
    if (!fs::create_directory(root / L"OtohaTSF")) return false;
    std::ofstream config(root / L"OtohaTSF" / L"settings.json");
    config << R"({"learn_words":true,"remember_apps":false})";
    config.close();
    return config.good() &&
           SetEnvironmentVariableW(L"LOCALAPPDATA", root.c_str());
  }
  ~IsolatedProfile() {
    if (root.empty()) return;
    std::error_code ec;
    auto dir = root / L"OtohaTSF";
    for (auto file :
         {L"settings.json", L"memory.lock", L"memory.new", L"memory.bin"})
      fs::remove(dir / file, ec);
    fs::remove(dir, ec);
    fs::remove(root, ec);
  }
};
IsolatedProfile profile;

void pump() {
  MSG msg{};
  while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
    TranslateMessage(&msg);
    DispatchMessageW(&msg);
  }
  Sleep(5);
}

bool test(ITfThreadMgr* mgr, HWND field, bool checkPrefix) {
  ComPtr<ITfInputProcessorProfileMgr> profiles;
  ComPtr<ITfKeystrokeMgr> keys;
  if (FAILED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                              CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&profiles))) ||
      FAILED(mgr->QueryInterface(IID_PPV_ARGS(&keys))))
    return false;
  SendMessageW(field, EM_SETEDITSTYLE, SES_USECTF, SES_USECTF);
  SetFocus(field);
  pump();
  if (FAILED(profiles->ActivateProfile(TF_PROFILETYPE_INPUTPROCESSOR, language,
                                       serviceId, profileId, nullptr,
                                       TF_IPPMF_FORPROCESS)))
    return false;
  auto ready = [&] {
    CLSID tip{};
    ComPtr<ITfDocumentMgr> doc;
    ComPtr<ITfContext> ctx;
    return GetFocus() == field && keys->GetForeground(&tip) == S_OK &&
           tip == serviceId && SUCCEEDED(mgr->GetFocus(&doc)) && doc &&
           SUCCEEDED(doc->GetTop(&ctx)) && ctx;
  };
  for (int i = 0; i < 200 && !ready(); ++i) pump();
  auto press = [&](WPARAM key, bool expected) {
    if (!ready()) return false;
    LPARAM scan =
        1 | (MapVirtualKeyW(static_cast<UINT>(key), MAPVK_VK_TO_VSC) << 16);
    BOOL testDown = FALSE, eaten = FALSE;
    if (FAILED(keys->TestKeyDown(key, scan, &testDown)) ||
        (testDown && FAILED(keys->KeyDown(key, scan, &eaten))))
      return false;
    BOOL up = FALSE;
    scan |= 0xc0000000;
    if (SUCCEEDED(keys->TestKeyUp(key, scan, &up)) && up)
      keys->KeyUp(key, scan, &up);
    // TSF 调用同步完成。隐藏测试框在按键之间分派桌面焦点消息会中断组句。
    return !!eaten == expected;
  };
  // 连续提交两次，同时验证第一次提交后光标在新文本末尾。
  for (auto key : std::wstring_view(L"NIHAO NIHAO "))
    if (!press(key, true)) return false;
  wchar_t value[16]{};
  GetWindowTextW(field, value, 16);
  if (std::wstring_view(value) != L"你好你好") return false;
  // 默认空格提交不写习惯。主动选词后等待引擎处理成功回执。
  const auto data = profile.root / L"OtohaTSF" / L"memory.bin";
  if (fs::exists(data)) return false;
  SetWindowTextW(field, L"");
  for (auto k : std::wstring_view(L"NIHAO1"))
    if (!press(k, true)) return false;
  for (int i = 0; i < 200 && !fs::exists(data); ++i) Sleep(5);
  if (!fs::exists(data)) return false;
  // 退格后的原文应直接上屏。英文放行字母，空缓冲单按再切回中文。
  SetWindowTextW(field, L"");
  for (auto key : std::wstring_view(L"NIHAOP\b"))
    if (!press(key, true)) return false;
  if (!press(VK_SHIFT, true) || !press('A', false)) return false;
  GetWindowTextW(field, value, 16);
  if (std::wstring_view(value) != L"nihao") return false;
  if (!press(VK_SHIFT, true) || !press('N', true) || !press('I', true) ||
      !press(VK_SPACE, true))
    return false;
  GetWindowTextW(field, value, 16);
  if (std::wstring_view(value) != L"nihao你") return false;
  // 输入框已有文本不应左右同一拼音的候选排序，也不能被替换。
  auto composeAfter = [&](const std::wstring& prefix, std::wstring& suffix) {
    SetWindowTextW(field, prefix.c_str());
    SendMessageW(field, EM_SETSEL, prefix.size(), prefix.size());
    for (auto k : std::wstring_view(L"GAI'XIA "))
      if (!press(k == L'\'' ? VK_OEM_7 : k, true)) return false;
    GetWindowTextW(field, value, 16);
    std::wstring result(value);
    if (result.compare(0, prefix.size(), prefix) != 0) return false;
    suffix = result.substr(prefix.size());
    return !suffix.empty();
  };
  std::wstring plain, help, history;
  if (!composeAfter(L"", plain) || !composeAfter(L"你帮我", help) ||
      !composeAfter(L"项羽兵败", history))
    return false;
  if (plain != help || plain != history) {
    std::fputs("Unexpected surrounding-text dependency.\n", stderr);
    return false;
  }
  if (checkPrefix) {
    // 可选模型专项验证。只改临时配置，固定测试文本不接触用户窗口。
    std::ofstream config(profile.root / L"OtohaTSF" / L"settings.json");
    config << R"({"sentence_prefix":true,"remember_apps":false})";
    config.close();
    if (!config.good() || !composeAfter(L"你帮我", help) ||
        !composeAfter(L"项羽兵败", history) || help == history)
      return false;
    SetWindowTextW(field, L"可以可以，我试试修改");
    SendMessageW(field, EM_SETSEL, 10, 10);
    for (auto k : std::wstring_view(L"XIA "))
      if (!press(k, true)) return false;
    GetWindowTextW(field, value, 16);
    if (std::wstring_view(value) != L"可以可以，我试试修改下") return false;
  }
  SetWindowTextW(field, L"");
  SendMessageW(field, EM_SETPASSWORDCHAR, L'*', 0);
  if (!SendMessageW(field, EM_GETPASSWORDCHAR, 0, 0) || !press('N', false) ||
      !press(VK_SHIFT, false))
    return false;
  SendMessageW(field, EM_SETPASSWORDCHAR, 0, 0);
  if (!press('N', true) || !press(VK_ESCAPE, true)) return false;
  if (!SendMessageW(field, EM_SETREADONLY, TRUE, 0)) return false;
  return press('N', false) && press(VK_SHIFT, false) && GetWindowTextLengthW(field) == 0;
}

bool run(bool checkPrefix) {
  ComPtr<ITfThreadMgr> mgr;
  TfClientId id{};
  if (FAILED(CoCreateInstance(CLSID_TF_ThreadMgr, nullptr, CLSCTX_INPROC_SERVER,
                              IID_PPV_ARGS(&mgr))) ||
      FAILED(mgr->Activate(&id)))
    return false;
  auto app = GetModuleHandleW(nullptr);
  HWND host =
      CreateWindowExW(WS_EX_TOOLWINDOW, L"STATIC", L"", WS_POPUP, -16000,
                      -16000, 480, 120, nullptr, nullptr, app, nullptr);
  HWND field =
      host ? CreateWindowExW(0, MSFTEDIT_CLASS, L"", WS_VISIBLE | WS_CHILD, 0,
                             0, 420, 90, host, nullptr, app, nullptr)
           : nullptr;
  bool ok = field && test(mgr.Get(), field, checkPrefix);
  if (host) DestroyWindow(host);
  mgr->Deactivate();
  return ok;
}
}  // namespace

int main(int argc, char** argv) {
  if (!profile.prepare()) return 1;
  if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return 1;
  HMODULE rich =
      LoadLibraryExW(L"msftedit.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
  bool ok = rich && run(argc == 2 && std::string_view(argv[1]) == "--prefix");
  CoUninitialize();
  if (rich) FreeLibrary(rich);
  if (!ok) std::fputs("Installed TSF RichEdit test failed.\n", stderr);
  return ok ? 0 : 1;
}
