// 音羽 Windows 前端共用的按键映射与匿名管道客户端。
// 许可证：GPL-3.0-or-later
#pragma once
#include <windows.h>

#include <string>
#include "sentence.h"

namespace otoha {
constexpr UINT panelWake = WM_APP + 0x341;
struct Result {
  bool consumed = false;
  std::wstring commit, preedit, candidates;
};

// 仅翻译当前输入法需要的按键。零表示交回宿主。
BYTE mapKey(WPARAM key, bool composing, bool shift, bool bypass);
BYTE translateKey(WPARAM key, bool composing, bool matrix = false);
std::wstring modulePath(HMODULE module);

// 只在松开时确认单击。组合键、按键重复和失焦都不能造成额外切换。
bool shortcutDown();
class InputMode {
 public:
  static bool shift(WPARAM key) {
    return key == VK_SHIFT || key == VK_LSHIFT || key == VK_RSHIFT;
  }
  bool english() const { return english_; }
  void cancel() { pending_ = afterDigit_ = false; }
  // 不查询编辑框。只记上一键是否为直通的数字，保留 3.14 和 12:30 的半角分隔符。
  bool passSeparator(WPARAM key, BYTE code, bool composing, bool modified) {
    bool pass = !composing && afterDigit_ && (code == '.' || code == ':');
    cancel();
    afterDigit_ = !english_ && !composing && !modified &&
                  ((key >= '0' && key <= '9') ||
                   (key >= VK_NUMPAD0 && key <= VK_NUMPAD9));
    return pass;
  }
  void press(LPARAM flags, bool allowed) {
    if (!allowed)
      cancel();
    else if (!(flags & (1L << 30)))
      pending_ = !pending_;
  }
  bool pending(WPARAM key) const { return pending_ && shift(key); }
  bool release(WPARAM key, bool allowed) {
    if (!pending(key)) return false;
    cancel();
    return allowed;
  }
  void toggle() { english_ = !english_; }
  void restore(bool english) {
    cancel();
    english_ = english;
  }

 private:
  bool pending_ = false;
  bool afterDigit_ = false;
  bool english_ = false;
};

class Engine {
 public:
  Engine() = default;
  Engine(const Engine&) = delete;
  Engine& operator=(const Engine&) = delete;
  ~Engine() { close(); }
  bool start(HMODULE module, bool panel = false, HWND wake = nullptr);
  BYTE takeClick();
  // 跨引擎重启仍单调递增，供宿主识别 COM 回调期间失效的点击。
  ULONGLONG revision() const { return revision_; }
  bool ready(DWORD timeout);
  bool prefixLimit(BYTE& limit);
  bool send(BYTE code, Result& reply, const RECT* caret = nullptr,
            std::wstring_view prefix = {});
  void reset() noexcept;
  void close();
  bool composing() const { return composing_; }
  bool initialized() const { return initialized_; }
  bool matrix() const { return matrix_; }
  bool rememberApps() const { return (preferences_ & 4) != 0; }
  void restoreMode(InputMode& mode) {
    if (restore_ && rememberApps()) mode.restore((preferences_ & 8) != 0);
    restore_ = false;
  }
  void committed() {
    if (preferences_ & 2) notify(0xb0);
  }
  void rememberMode(bool english) {
    if (rememberApps()) notify(english ? 0xb2 : 0xb1);
  }

 private:
  bool read(void* dst, DWORD length, DWORD timeout);
  bool fail();
  void notify(BYTE code);
  HANDLE process_ = nullptr, input_ = nullptr, output_ = nullptr;
  HANDLE clicks_ = nullptr;
  DWORD frame_ = 0;
  ULONGLONG revision_ = 0;
  bool initialized_ = false, composing_ = false, panel_ = false,
       matrix_ = false;
  bool restore_ = false;
  BYTE preferences_ = 0;
};
}  // namespace otoha
