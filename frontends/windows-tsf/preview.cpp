// 免注册试打窗口。仅处理左侧编辑框在本窗口消息循环中接收的按键。
// 许可证：GPL-3.0-or-later
#include "client.h"

#include <imm.h>
#include <richedit.h>

#include <algorithm>

namespace {
constexpr wchar_t title[] = L"音羽  ·  Windows 试打";
struct Preview {
  otoha::Engine engine;
  otoha::InputMode mode;
  HWND left{}, right{};
  HFONT body{}, heading{}, hintFont{};
  HBRUSH background = CreateSolidBrush(RGB(243, 246, 250));
  std::wstring preedit, choices;
  int dpi = 96;
  int px(int x) const { return MulDiv(x, dpi, 96); }
  ~Preview() {
    DeleteObject(background);
    DeleteObject(heading);
    DeleteObject(body);
    DeleteObject(hintFont);
  }
  void layout(HWND hwnd) {
    RECT rc{};
    GetClientRect(hwnd, &rc);
    dpi = GetDpiForWindow(hwnd);
    auto setFont = [&](HFONT& font, int size, int weight) {
      if (font) DeleteObject(font);
      font = CreateFontW(-px(size), 0, 0, 0, weight, FALSE, FALSE, FALSE,
                         DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0,
                         L"Microsoft YaHei UI");
    };
    setFont(body, 19, FW_NORMAL);
    setFont(heading, 25, FW_BOLD);
    setFont(hintFont, 15, FW_NORMAL);
    int width = (rc.right - px(80)) / 2;
    for (auto edit : {left, right}) {
      SendMessageW(edit, WM_SETFONT, (WPARAM)body, FALSE);
      MoveWindow(edit, edit == left ? px(28) : px(52) + width, px(126), width,
                 std::max(px(75), int(rc.bottom) - px(398)), TRUE);
      SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN,
                   MAKELONG(px(12), px(12)));
    }
    InvalidateRect(hwnd, nullptr, TRUE);
  }
  void clear(HWND hwnd) {
    mode.cancel();
    engine.reset();
    preedit.clear();
    choices.clear();
    InvalidateRect(hwnd, nullptr, TRUE);
  }
  void paint(HWND hwnd) {
    PAINTSTRUCT ps{};
    HDC dc = BeginPaint(hwnd, &ps);
    RECT rc{};
    GetClientRect(hwnd, &rc);
    FillRect(dc, &rc, background);
    SetBkMode(dc, TRANSPARENT);
    constexpr COLORREF dark = RGB(21, 39, 64), blue = RGB(15, 91, 172),
                       gray = RGB(78, 98, 121);
    auto label = [&](int x, int y, int end, const std::wstring& text,
                     HFONT font, COLORREF color) {
      RECT bounds{x, y, end, y + px(36)};
      auto old = SelectObject(dc, font);
      SetTextColor(dc, color);
      DrawTextW(dc, text.c_str(), -1, &bounds,
                DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
      SelectObject(dc, old);
    };
    int x = px(28), end = rc.right - x, mid = rc.right / 2 + px(12),
        base = rc.bottom - px(251);
    label(x, px(17), end, L"音羽   /   双栏试打", heading, dark);
    label(x, px(58), end,
          L"左栏用音羽全拼，右栏用当前系统输入法。切换到右栏后可用 Win + "
          L"空格换输入法。",
          hintFont, gray);
    label(x, px(93), mid, L"01   音羽  ·  本地推理", body, blue);
    label(mid, px(93), end, L"02   系统输入法", body, dark);
    label(x, base, end,
          mode.english()    ? L"英文输入，单按 Shift 切回中文"
          : preedit.empty() ? L"等待输入拼音"
                            : preedit,
          body, blue);
    if (!mode.english() && choices.empty()) {
      label(x, base + px(48), end, L"试着连续输入  jintianwanshangyiqiquchifan",
            hintFont, gray);
      label(x, base + px(83), end, L"或输入  woxiangshishizhegeshurufa",
            hintFont, gray);
    }
    size_t first = 0;
    for (int row = 0; row < 5 && first < choices.size(); ++row) {
      auto e = choices.find(L'\n', first);
      label(x, base + px(36 + row * 30), end, choices.substr(first, e - first),
            body, choices[first] == L'▶' ? blue : dark);
      if (e == std::wstring::npos) break;
      first = e + 1;
    }
    label(x, rc.bottom - px(45), end,
          L"空格选中     1–5 选词     ↑ ↓ 切换     PgUp / PgDn 翻页     Enter "
          L"原文     Esc 取消     Shift 中英切换",
          hintFont, gray);
    EndPaint(hwnd, &ps);
  }
};
LRESULT CALLBACK windowProc(HWND h, UINT msg, WPARAM w, LPARAM l) {
  auto* p = reinterpret_cast<Preview*>(GetWindowLongPtrW(h, GWLP_USERDATA));
  if (msg == WM_NCCREATE) {
    p = static_cast<Preview*>(
        reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
    SetWindowLongPtrW(h, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(p));
  }
  if (!p) return DefWindowProcW(h, msg, w, l);
  switch (msg) {
    case WM_CREATE: {
      auto make = [&](const wchar_t* cls) {
        return CreateWindowExW(
            0, cls, L"",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | ES_MULTILINE |
                ES_AUTOVSCROLL | ES_WANTRETURN,
            0, 0, 1, 1, h, nullptr, GetModuleHandleW(nullptr), nullptr);
      };
      p->left = make(MSFTEDIT_CLASS);
      p->right = make(L"EDIT");
      if (!p->left || !p->right) return -1;
      ImmAssociateContextEx(p->left, nullptr, 0);
      return 0;
    }
    case WM_SIZE:
      if (w != SIZE_MINIMIZED) p->layout(h);
      return 0;
    case WM_DPICHANGED: {
      RECT r = *reinterpret_cast<RECT*>(l);
      SetWindowPos(h, nullptr, r.left, r.top, r.right - r.left,
                   r.bottom - r.top, SWP_NOZORDER);
      p->layout(h);
      return 0;
    }
    case WM_GETMINMAXINFO: {
      auto& min = reinterpret_cast<MINMAXINFO*>(l)->ptMinTrackSize;
      min = {p->px(730), p->px(570)};
      return 0;
    }
    case WM_COMMAND:
      if (reinterpret_cast<HWND>(l) == p->left && HIWORD(w) == EN_KILLFOCUS)
        p->clear(h);
      return 0;
    case WM_PAINT:
      p->paint(h);
      return 0;
    case WM_ERASEBKGND:
      return 1;
    case WM_DESTROY:
      PostQuitMessage(0);
      return 0;
  }
  return DefWindowProcW(h, msg, w, l);
}
}  // namespace
int WINAPI wWinMain(HINSTANCE inst, HINSTANCE, PWSTR args, int show) {
  bool test = wcscmp(args, L"--self-test") == 0;
  SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
  Preview p;
  if (!LoadLibraryExW(L"msftedit.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32))
    return 1;
  if (!p.engine.start(inst) || !p.engine.ready(15000)) {
    if (test) return 1;
    MessageBoxW(
        nullptr,
        L"无法加载离线引擎。请检查同目录的 otoha-tsf-engine.exe 和 model.omp。",
        title, MB_ICONERROR);
    return 1;
  }
  WNDCLASSW wc{};
  wc.lpfnWndProc = windowProc;
  wc.hInstance = inst;
  wc.lpszClassName = L"OtohaTypingPreview";
  wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
  if (!RegisterClassW(&wc)) return 1;
  p.dpi = GetDpiForSystem();
  HWND h = CreateWindowW(wc.lpszClassName, title, WS_OVERLAPPEDWINDOW,
                         CW_USEDEFAULT, CW_USEDEFAULT, p.px(920), p.px(680),
                         nullptr, nullptr, inst, &p);
  if (!h) return 1;
  if (test) {
    // 测试消息仅投递给本进程的隐藏窗口，不模拟系统键盘输入。
    SetWindowTextW(p.right, L"右栏");
    for (char key : std::string("NIHAO ZHONG"))
      PostMessageW(p.left, WM_KEYDOWN, key, 0);
    PostMessageW(h, WM_COMMAND, MAKEWPARAM(0, EN_KILLFOCUS),
                 reinterpret_cast<LPARAM>(p.left));
    PostMessageW(p.left, WM_KEYDOWN, 'A', 0);
    PostMessageW(p.left, WM_KEYDOWN, VK_RETURN, 0);
    for (char key : std::string("NIHAO"))
      PostMessageW(p.left, WM_KEYDOWN, key, 0);
    for (int i = 0; i < 2; ++i) {
      PostMessageW(p.left, WM_KEYDOWN, VK_SHIFT, 0);
      PostMessageW(p.left, WM_KEYUP, VK_SHIFT, 0);
    }
    PostMessageW(h, WM_APP, 0, 0);
  } else {
    ShowWindow(h, show);
    SetFocus(p.left);
  }
  MSG msg{};
  while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
    if (test && msg.hwnd == h && msg.message == WM_APP) {
      wchar_t left[32]{}, right[32]{};
      GetWindowTextW(p.left, left, 32);
      GetWindowTextW(p.right, right, 32);
      bool ok = std::wstring(left) == L"你好anihao" && !p.mode.english() &&
                std::wstring(right) == L"右栏" && p.preedit.empty() &&
                p.choices.empty();
      DestroyWindow(h);
      return ok ? 0 : 1;
    }
    if (msg.hwnd == p.left && msg.message == WM_LBUTTONDOWN) p.clear(h);
    if (msg.hwnd == p.left && msg.message == WM_SYSKEYDOWN) p.mode.cancel();
    if (msg.hwnd == p.left &&
        (msg.message == WM_KEYDOWN || msg.message == WM_KEYUP)) {
      BYTE key = 0;
      bool toggle = false;
      if (msg.message == WM_KEYUP) {
        toggle = p.mode.release(msg.wParam, test || !otoha::shortcutDown());
        if (toggle && p.engine.composing()) key = VK_RETURN;
      } else if (otoha::InputMode::shift(msg.wParam)) {
        p.mode.press(msg.lParam, test || !otoha::shortcutDown());
      } else {
        if (!p.mode.english())
          key = test ? otoha::mapKey(msg.wParam, p.engine.composing(), false,
                                     false)
                     : otoha::translateKey(msg.wParam, p.engine.composing());
        if (p.mode.passSeparator(msg.wParam, key, p.engine.composing(),
                                 otoha::shortcutDown() || (GetKeyState(VK_SHIFT) & 0x8000)))
          key = 0;
      }
      if (key) {
        otoha::Result r;
        if (!p.engine.send(key, r)) {
          p.clear(h);
          if (test) {
            DestroyWindow(h);
            return 1;
          }
          MessageBoxW(h, L"推理进程未响应，请重新打开试打窗口。", title,
                      MB_ICONERROR);
          break;
        }
        p.preedit = r.preedit;
        p.choices = r.candidates;
        if (!r.commit.empty())
          SendMessageW(p.left, EM_REPLACESEL, TRUE, (LPARAM)r.commit.c_str());
        InvalidateRect(h, nullptr, FALSE);
        if (r.consumed && !toggle) continue;
        if (!r.consumed) toggle = false;
      }
      if (toggle) {
        p.mode.toggle();
        InvalidateRect(h, nullptr, FALSE);
        continue;
      }
    }
    TranslateMessage(&msg);
    DispatchMessageW(&msg);
  }
  if (IsWindow(h)) DestroyWindow(h);
  return test ? 1 : 0;
}
