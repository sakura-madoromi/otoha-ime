// 许可证：GPL-3.0-or-later
#include "client.h"

#include <array>
#include <cstring>
#include <vector>

namespace otoha {
BYTE mapKey(WPARAM key, bool composing, bool shift, bool bypass) {
  if (bypass) return 0;
  if (shift) {
    switch (key) {
      case VK_BACK:
        return composing ? 0xac : 0;
      case VK_TAB:
        return composing ? 0xa9 : 0;
      case VK_RETURN:
        return composing ? 0xaa : 0;
      case VK_OEM_PLUS:
        return composing ? '+' : 0;
      case VK_OEM_MINUS:
        return '_';
      case VK_OEM_4:
        return '{';
      case VK_OEM_6:
        return '}';
      case VK_OEM_COMMA:
        return '<';
      case VK_OEM_PERIOD:
        return '>';
      case '4':
        return '$';
      case '5':
        return composing ? '%' : 0;
      case '6':
        return '^';
      case '8':
        return composing ? '*' : 0;
      case '9':
        return '(';
      case '0':
        return ')';
      case '1':
        return '!';
      case VK_OEM_1:
        return ':';
      case VK_OEM_2:
        return '?';
      case VK_OEM_7:
        return '"';
      default:
        return 0;
    }
  }
  if (key >= 'A' && key <= 'Z') return static_cast<BYTE>(key - 'A' + 'a');
  switch (key) {
    case VK_OEM_4:
      return '[';
    case VK_OEM_6:
      return ']';
    case VK_OEM_5:
      return '\\';
    case VK_OEM_3:
      return '`';
    case VK_OEM_PLUS:
      return '=';
    case VK_OEM_COMMA:
      return ',';
    case VK_OEM_PERIOD:
      return '.';
    case VK_OEM_1:
      return ';';
    case VK_OEM_7:
      return '\'';
  }
  if (!composing) return 0;
  if (key >= '0' && key <= '9') return static_cast<BYTE>(key);
  if (key >= VK_NUMPAD0 && key <= VK_NUMPAD9)
    return static_cast<BYTE>(key - VK_NUMPAD0 + '0');
  switch (key) {
    case VK_LEFT:
      return 1;
    case VK_RIGHT:
      return 2;
    case VK_UP:
      return 3;
    case VK_DOWN:
      return 4;
    case VK_PRIOR:
      return 5;
    case VK_NEXT:
      return 6;
    case VK_DELETE:
      return 7;
    case VK_BACK:
    case VK_TAB:
    case VK_RETURN:
    case VK_ESCAPE:
    case VK_SPACE:
      return static_cast<BYTE>(key);
    case VK_HOME:
      return 10;
    case VK_END:
      return 11;
    case VK_OEM_MINUS:
      return '-';
    case VK_ADD:
      return '+';
    case VK_SUBTRACT:
      return '-';
    case VK_MULTIPLY:
      return '*';
    case VK_DIVIDE:
    case VK_OEM_2:
      return '/';
    case VK_DECIMAL:
      return '.';
    default:
      return 0;
  }
}

bool shortcutDown() {
  auto down = [](int vk) { return (GetKeyState(vk) & 0x8000) != 0; };
  return down(VK_CONTROL) || down(VK_MENU) || down(VK_LWIN) || down(VK_RWIN);
}

BYTE translateKey(WPARAM key, bool composing, bool matrix) {
  auto down = [](int vk) { return (GetKeyState(vk) & 0x8000) != 0; };
  if (composing && down(VK_CONTROL) && !down(VK_MENU) && !down(VK_SHIFT) &&
      !down(VK_LWIN) && !down(VK_RWIN) && !(GetKeyState(VK_CAPITAL) & 1)) {
    switch (key) {
      case VK_LEFT:
        return 0xa0;
      case VK_RIGHT:
        return 0xa1;
      case VK_BACK:
        return 0xa2;
      case VK_DELETE:
        return 0xa3;
      case VK_HOME:
        return 0xa4;
      case VK_END:
        return 0xa5;
      case VK_DOWN:
        return 0xa6;
      case VK_UP:
        return matrix ? 0xa7 : 0;
      case VK_OEM_PERIOD:
        return 0xa8;
    }
  }
  return mapKey(key, composing, (GetKeyState(VK_SHIFT) & 0x8000) != 0,
                shortcutDown() || (GetKeyState(VK_CAPITAL) & 1));
}

std::wstring modulePath(HMODULE module) {
  std::wstring path(32768, L'\0');
  const DWORD n =
      GetModuleFileNameW(module, path.data(), static_cast<DWORD>(path.size()));
  if (!n || n >= path.size()) return {};
  path.resize(n);
  return path;
}

namespace {
struct Handle {
  HANDLE value = nullptr;
  ~Handle() {
    if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value);
  }
};
}  // namespace
bool Engine::start(HMODULE module, bool panel, HWND wake) {
  if (process_ && WaitForSingleObject(process_, 0) == WAIT_OBJECT_0) close();
  if (process_) return true;
  panel_ = panel;
  auto path = modulePath(module);
  if (path.empty()) return false;
  auto dir = path.substr(0, path.find_last_of(L'\\'));
  auto exe = dir + L"\\otoha-tsf-engine.exe";
  SECURITY_ATTRIBUTES sa{sizeof(sa), nullptr, TRUE};
  Handle request, reply, sink, click;
  sink.value =
      CreateFileW(L"NUL", GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                  &sa, OPEN_EXISTING, 0, nullptr);
  if (sink.value == INVALID_HANDLE_VALUE ||
      !CreatePipe(&request.value, &input_, &sa, 4096) ||
      !CreatePipe(&output_, &reply.value, &sa, 65536) ||
      !SetHandleInformation(input_, HANDLE_FLAG_INHERIT, 0) ||
      !SetHandleInformation(output_, HANDLE_FLAG_INHERIT, 0))
    return fail();

  // 除标准流外，仅交互浮窗继承点击管道的写端。
  if (panel && wake &&
      (!CreatePipe(&clicks_, &click.value, &sa, 4096) ||
       !SetHandleInformation(clicks_, HANDLE_FLAG_INHERIT, 0)))
    return fail();
  HANDLE handles[] = {request.value, reply.value, sink.value, click.value};
  SIZE_T size = 0;
  InitializeProcThreadAttributeList(nullptr, 1, 0, &size);
  if (!size) return fail();
  std::vector<BYTE> buffer(size);
  STARTUPINFOEXW si{};
  si.StartupInfo.cb = sizeof(si);
  si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
  si.StartupInfo.hStdInput = request.value;
  si.StartupInfo.hStdOutput = reply.value;
  si.StartupInfo.hStdError = sink.value;
  si.lpAttributeList =
      reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(buffer.data());
  if (!InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &size))
    return fail();
  PROCESS_INFORMATION pi{};
  auto command = L"\"" + exe + (panel ? L"\" --panel" : L"\" --preview");
  if (click.value)
    command += L" " + std::to_wstring(reinterpret_cast<UINT_PTR>(wake)) + L" " +
               std::to_wstring(reinterpret_cast<UINT_PTR>(click.value));
  command += L" --preferences";
  BYTE identity[256]{};
  if (panel) {
    command += L" --personal --sentence-v1";
    // 只在私有管道中发送程序文件名，不传路径、标题或命令行。
    auto host = modulePath(nullptr);
    auto name = host.substr(host.find_last_of(L"\\/") + 1);
    identity[0] = static_cast<BYTE>(WideCharToMultiByte(
        CP_UTF8, WC_ERR_INVALID_CHARS, name.data(),
        static_cast<int>(name.size()), reinterpret_cast<char*>(identity + 1),
        255, nullptr, nullptr));
  }
  bool ok =
      UpdateProcThreadAttribute(
          si.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles,
          sizeof(HANDLE) * (click.value ? 4 : 3), nullptr, nullptr) &&
      CreateProcessW(exe.c_str(), command.data(), nullptr, nullptr, TRUE,
                     EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW, nullptr,
                     dir.c_str(), &si.StartupInfo, &pi);
  DeleteProcThreadAttributeList(si.lpAttributeList);
  if (!ok) return fail();
  CloseHandle(pi.hThread);
  process_ = pi.hProcess;
  if (panel) {
    DWORD sizeOut = 0;
    const DWORD length = 1u + identity[0];
    if (!WriteFile(input_, identity, length, &sizeOut, nullptr) ||
        sizeOut != length)
      return fail();
  }
  return true;
}

void Engine::notify(BYTE code) {
  if (!panel_ || !initialized_) return;
  BYTE frame[sizeof(RECT) + 1]{};
  frame[sizeof(RECT)] = code;
  DWORD n = 0;
  if (!WriteFile(input_, frame, sizeof(frame), &n, nullptr) ||
      n != sizeof(frame))
    close();
}

void Engine::close() {
  // 写端关闭后子进程读到文件尾并释放模型，宿主线程无需等待退出。
  if (input_) CloseHandle(input_);
  if (output_) CloseHandle(output_);
  if (process_) CloseHandle(process_);
  if (clicks_) CloseHandle(clicks_);
  process_ = input_ = output_ = clicks_ = nullptr;
  frame_ = 0;
  ++revision_;
  initialized_ = composing_ = matrix_ = false;
  restore_ = false;
  preferences_ = 0;
}
bool Engine::fail() {
  close();
  return false;
}

bool Engine::read(void* dst, DWORD length, DWORD timeout) {
  const ULONGLONG start = GetTickCount64();
  DWORD avail = 0;
  Handle timer;
  for (;;) {
    if (!PeekNamedPipe(output_, nullptr, 0, nullptr, &avail, nullptr))
      return false;
    if (avail >= length) break;
    if (GetTickCount64() - start >= timeout) return false;
    // 避免为一个输入法更改宿主的全局定时器分辨率。
    if (!timer.value) {
      timer.value = CreateWaitableTimerExW(
          nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
          TIMER_MODIFY_STATE | SYNCHRONIZE);
    }
    LARGE_INTEGER due{};
    due.QuadPart = -10000;
    if (timer.value &&
        SetWaitableTimer(timer.value, &due, 0, nullptr, nullptr, FALSE)) {
      HANDLE wait[] = {process_, timer.value};
      if (WaitForMultipleObjects(2, wait, FALSE, timeout) != WAIT_OBJECT_0 + 1)
        return false;
    } else if (WaitForSingleObject(process_, 1) != WAIT_TIMEOUT)
      return false;
  }
  DWORD got = 0;
  return ReadFile(output_, dst, length, &got, nullptr) && got == length;
}

bool Engine::ready(DWORD timeout) {
  if (initialized_) return true;
  char magic[4];
  if (!process_ || !read(magic, 4, timeout) ||
      memcmp(magic, panel_ ? "OTS3" : "OTS2", 4) != 0)
    return fail();
  BYTE flags = 0;
  if (!read(&flags, 1, timeout)) return fail();
  preferences_ = flags;
  restore_ = panel_;
  initialized_ = true;
  return true;
}

// 只在首键前询问当前模型和最新偏好。旧引擎未协商此扩展时不读正文。
bool Engine::prefixLimit(BYTE& limit) {
  limit = 0;
  if (!panel_ || composing_ || !(preferences_ & 0x10)) return true;
  notify(0xb3);
  if (!initialized_ || !read(&limit, 1, 1200) || limit > maxPrefix) return fail();
  return true;
}

bool Engine::send(BYTE code, Result& reply, const RECT* caret,
                  std::wstring_view prefix) {
  reply = {};
  DWORD sent = 0;
  WORD n = 0;
  if (!ready(2000)) return fail();
  // OTS3 固定在按键帧之前传入屏幕坐标，绘制全部由外部进程完成。
  BYTE request[sizeof(RECT) + 3 + maxPrefix * sizeof(wchar_t)]{};
  const DWORD offset = panel_ ? sizeof(RECT) : 0;
  if (panel_ && caret) memcpy(request, caret, sizeof(RECT));
  request[offset] = code;
  DWORD size = offset + 1;
  if (!prefix.empty()) {
    if (!(preferences_ & 0x10) || prefix.size() > maxPrefix || composing_)
      return fail();
    request[offset] = 0xfe;
    request[size++] = code;
    request[size++] = static_cast<BYTE>(prefix.size());
    auto length = static_cast<DWORD>(prefix.size() * sizeof(wchar_t));
    memcpy(request + size, prefix.data(), length);
    size += length;
  }
  bool written =
      WriteFile(input_, request, size, &sent, nullptr) && sent == size;
  SecureZeroMemory(request, sizeof(request));
  // 机器繁忙或长句整段重算时，避免把正常推理当成引擎退出。
  if (!written || !read(&n, 2, 1200) || n < 7 || n > 32766) return fail();
  struct Frame {
    std::array<BYTE, 32768> bytes;
    ~Frame() { SecureZeroMemory(bytes.data(), bytes.size()); }
  } data;
  if (!read(data.bytes.data(), n, 100)) return fail();
  size_t pos = 1;
  for (auto* field : {&reply.commit, &reply.preedit, &reply.candidates}) {
    if (pos + 2 > n) return fail();
    WORD len = 0;
    memcpy(&len, &data.bytes[pos], 2);
    pos += 2;
    size_t bytes = sizeof(wchar_t) * len;
    if (pos + bytes > n) return fail();
    field->resize(len);
    memcpy(field->data(), &data.bytes[pos], bytes);
    pos += bytes;
  }
  if (pos != n) return fail();
  reply.consumed = (data.bytes[0] & 1) != 0;
  composing_ = panel_ ? (data.bytes[0] & 2) != 0 : !reply.preedit.empty();
  matrix_ = (data.bytes[0] & 4) != 0;
  if (panel_ && (data.bytes[0] & 0x80))
    preferences_ = (preferences_ & 0x18) | ((data.bytes[0] >> 2) & 6);
  ++frame_;
  ++revision_;
  return true;
}
BYTE Engine::takeClick() {
  // 窗口消息只负责唤醒。只接受本实例管道中与当前候选帧一致的操作。
  BYTE event[5]{};
  DWORD avail = 0, readBytes = 0, frame = 0;
  if (!clicks_ ||
      !PeekNamedPipe(clicks_, nullptr, 0, nullptr, &avail, nullptr) ||
      avail < sizeof(event) ||
      !ReadFile(clicks_, event, sizeof(event), &readBytes, nullptr) ||
      readBytes != sizeof(event))
    return 0;
  memcpy(&frame, event, sizeof(frame));
  BYTE code = event[4];
  if (!composing_ || frame != frame_ ||
      !(code == 5 || code == 6 || (code >= '1' && code <= '9') ||
        (code == 0x90 && matrix_)))
    return 0;
  return (code >= '1' && code <= '9') ? static_cast<BYTE>(0x81 + code - '1')
                                      : code;
}
void Engine::reset() noexcept {
  if (!initialized_) return;
  try {
    Result unused;
    send(0, unused);
  } catch (...) {
    close();
  }
}
}  // namespace otoha
