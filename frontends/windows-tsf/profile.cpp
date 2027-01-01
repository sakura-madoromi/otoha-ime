// 管理当前用户的音羽语言配置。机器级 COM 注册由安装器负责。
// 许可证：GPL-3.0-or-later
#include "identity.h"
#include <msctf.h>
#include <wrl/client.h>

#include <cwchar>
#include <iterator>
#include <sddl.h>
#include <string>
#include <vector>

namespace {
using namespace otoha;
bool enabled() {
  Microsoft::WRL::ComPtr<ITfInputProcessorProfileMgr> profiles;
  TF_INPUTPROCESSORPROFILE info{};
  return SUCCEEDED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                                    CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&profiles))) &&
         profiles->GetProfile(TF_PROFILETYPE_INPUTPROCESSOR, language, serviceId,
                              profileId, nullptr, &info) == S_OK &&
         (info.dwFlags & TF_IPP_FLAG_ENABLED);
}

bool change(bool remove, LPCWSTR user = nullptr) {
  wchar_t cls[40]{}, profile[40]{}, spec[96]{};
  if (!StringFromGUID2(serviceId, cls, std::size(cls)) ||
      !StringFromGUID2(profileId, profile, std::size(profile)) ||
      swprintf_s(spec, L"0x%04X:%ls%ls", static_cast<unsigned>(language),
                 cls, profile) < 0)
    return false;
  auto input = LoadLibraryExW(L"input.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
  if (!input) return false;
  using Install = BOOL(WINAPI*)(LPCWSTR, DWORD);
  auto install = reinterpret_cast<Install>(GetProcAddress(input, "InstallLayoutOrTip"));
  // 只添加或移除这一项，绝不替换默认输入法或清空键盘列表。
  constexpr DWORD uninstall = 0x00000001;
  bool ok = false;
  if (user) {
    // pszUserReg 相对于 HKEY_USERS。跨账户时绝不能回退到管理员的 HKCU。
    using InstallFor = BOOL(WINAPI*)(LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, DWORD);
    auto installFor = reinterpret_cast<InstallFor>(
        GetProcAddress(input, "InstallLayoutOrTipUserReg"));
    constexpr DWORD noApplyToCurrentSession = 0x20;
    ok = installFor && installFor(user, nullptr, nullptr, spec,
                                  (remove ? uninstall : 0) | noApplyToCurrentSession);
  } else {
    ok = install && install(spec, remove ? uninstall : 0);
  }
  FreeLibrary(input);
  return ok && (remove || user || enabled());
}
constexpr wchar_t marker[] = L"Software\\OtohaTSF\\Installer";
constexpr wchar_t entry[] = L"EnabledBySetup";

bool enableForSetup() {
  // 在原用户上下文写标记。标记失败时不新增无法追踪的键盘项。
  DWORD flag = 1;
  if (RegSetKeyValueW(HKEY_CURRENT_USER, marker, entry, REG_DWORD,
                      &flag, sizeof(flag)) != ERROR_SUCCESS) return false;
  if (enabled() || change(false)) return true;
  RegDeleteKeyValueW(HKEY_CURRENT_USER, marker, entry);
  return false;
}

bool marked(const std::wstring& sid) {
  DWORD value = 0, bytes = sizeof(value);
  auto key = sid + L"\\" + marker;
  return RegGetValueW(HKEY_USERS, key.c_str(), entry, RRF_RT_REG_DWORD,
                      nullptr, &value, &bytes) == ERROR_SUCCESS && value == 1;
}

// 只处理安装程序标记的已加载用户配置，不打开离线用户文件。
template<class Marked, class Remove>
bool cleanup(const std::vector<std::wstring>& names, Marked owns, Remove remove) {
  bool ok = true;
  for (const auto& account : names) {
    PSID sid = nullptr;
    if (account.compare(0, 4, L"S-1-") != 0 ||
        !ConvertStringSidToSidW(account.c_str(), &sid)) continue;
    LocalFree(sid);
    if (owns(account) && !remove(account)) ok = false;
  }
  return ok;
}

bool disableInstalled() {
  std::vector<std::wstring> names;
  for (DWORD i = 0;; ++i) {
    wchar_t account[256]{};
    DWORD count = static_cast<DWORD>(std::size(account));
    auto status = RegEnumKeyExW(HKEY_USERS, i, account, &count, nullptr, nullptr,
                                nullptr, nullptr);
    if (status == ERROR_NO_MORE_ITEMS) break;
    if (status != ERROR_SUCCESS) return false;
    names.emplace_back(account);
  }
  return cleanup(names, marked, [](const std::wstring& account) {
    PSID sid = nullptr;
    if (!ConvertStringSidToSidW(account.c_str(), &sid)) return false;
    TOKEN_USER* user = nullptr;
    alignas(TOKEN_USER) BYTE token[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE]{};
    DWORD bytes = 0;
    if (GetTokenInformation(GetCurrentProcessToken(), TokenUser, token,
                            sizeof(token), &bytes))
      user = reinterpret_cast<TOKEN_USER*>(token);
    const bool current = user && EqualSid(user->User.Sid, sid);
    LocalFree(sid);
    if (!change(true, current ? nullptr : account.c_str())) return false;
    auto key = account + L"\\" + marker;
    return RegDeleteKeyValueW(HKEY_USERS, key.c_str(), entry) == ERROR_SUCCESS;
  });
}

#ifdef OTOHA_PROFILE_TEST
bool accountTest() {
  const std::wstring owner = L"S-1-5-21-1-2-3-1001";
  const std::wstring admin = L"S-1-5-21-1-2-3-1002";
  std::vector<std::wstring> removed;
  auto owns = [&](const auto& account) { return account == owner; };
  bool ok = cleanup({admin, L".DEFAULT", owner, owner + L"_Classes"}, owns,
                    [&](const auto& account) { removed.push_back(account); return true; });
  return ok && removed.size() == 1 && removed[0] == owner &&
         !cleanup({owner, admin}, owns, [](const auto&) { return false; });
}
// 使用两份临时用户注册表测试 input.dll。只在显式指定已注册测试时运行。
bool isolatedAccounts(HKEY root) {
  constexpr wchar_t owner[] = L"S-1-5-21-1000-2000-3000-1001";
  constexpr wchar_t admin[] = L"S-1-5-21-1000-2000-3000-1002";
  HKEY first = nullptr, second = nullptr;
  if (RegCreateKeyExW(root, owner, 0, nullptr, 0, KEY_ALL_ACCESS, nullptr,
                      &first, nullptr) != ERROR_SUCCESS) return false;
  DWORD flag = 1;
  bool ok = RegSetKeyValueW(first, marker, entry, REG_DWORD, &flag, sizeof(flag)) == ERROR_SUCCESS;
  RegCloseKey(first);
  if (!ok || RegCreateKeyExW(root, admin, 0, nullptr, 0, KEY_ALL_ACCESS, nullptr,
                             &second, nullptr) != ERROR_SUCCESS) return false;
  auto input = LoadLibraryExW(L"input.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
  using Count = UINT(WINAPI*)(LPCWSTR, LPCWSTR, LPCWSTR, LPVOID, UINT);
  auto count = input ? reinterpret_cast<Count>(
      GetProcAddress(input, "EnumEnabledLayoutOrTip")) : nullptr;
  auto total = [&](LPCWSTR id) { return count(id, nullptr, nullptr, nullptr, 0); };
  ok = count && RegOverridePredefKey(HKEY_USERS, root) == ERROR_SUCCESS &&
       RegOverridePredefKey(HKEY_CURRENT_USER, second) == ERROR_SUCCESS &&
       marked(owner) && !marked(admin) && !total(owner) && !total(admin) &&
       change(false, owner) && change(false, admin) && total(owner) && total(admin);
  if (ok) {
    auto before = total(admin);
    ok = disableInstalled() && !marked(owner) && !total(owner) && total(admin) == before;
  }
  RegOverridePredefKey(HKEY_CURRENT_USER, nullptr);
  RegOverridePredefKey(HKEY_USERS, nullptr);
  if (input) FreeLibrary(input);
  RegCloseKey(second);
  return ok;
}

bool registryTest() {
  GUID id{};
  wchar_t suffix[48]{};
  if (FAILED(CoCreateGuid(&id)) || !StringFromGUID2(id, suffix, 48)) return false;
  auto key = std::wstring(L"Software\\OtohaProfileTest-") + suffix;
  HKEY root = nullptr;
  DWORD disposition = 0;
  if (RegCreateKeyExW(HKEY_CURRENT_USER, key.c_str(), 0, nullptr, 0,
                      KEY_ALL_ACCESS, nullptr, &root, &disposition) != ERROR_SUCCESS)
    return false;
  bool fresh = disposition == REG_CREATED_NEW_KEY;
  bool ok = fresh && isolatedAccounts(root);
  RegCloseKey(root);
  return fresh && RegDeleteTreeW(HKEY_CURRENT_USER, key.c_str()) == ERROR_SUCCESS && ok;
}
#endif
}  // namespace

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR args, int) {
#ifdef OTOHA_PROFILE_TEST
  return (!wcscmp(args, L"--installed") ? registryTest() : accountTest()) ? 0 : 1;
#else
  if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return 1;
  bool ok = false;
  if (!wcscmp(args, L"--enable-installed"))
    ok = enableForSetup();
  else if (!wcscmp(args, L"--disable-installed"))
    ok = disableInstalled();
  else if (!wcscmp(args, L"--check"))
    ok = enabled();
  else if (!wcscmp(args, L"--enable"))
    ok = enabled() || change(false);
  else if (!wcscmp(args, L"--disable"))
    ok = change(true);
  CoUninitialize();
  return ok ? 0 : 1;
#endif
}
