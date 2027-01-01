// 在 TSF 编辑锁内截取当前句。截断前的内容不传出宿主。
// 许可证：GPL-3.0-or-later
#pragma once
#include <string_view>

namespace otoha {
constexpr size_t maxPrefix = 64;
inline std::wstring_view sentencePrefix(std::wstring_view text) {
  if (text.size() > maxPrefix) text.remove_prefix(text.size() - maxPrefix);
  // 保留句内逗号、顿号、分号、冒号。数字或域名内部的英文点不是句号。
  auto ascii = [](wchar_t c) {
    return (c >= L'0' && c <= L'9') || (c >= L'a' && c <= L'z') ||
           (c >= L'A' && c <= L'Z');
  };
  constexpr std::wstring_view stops = L"\r\n\u2028\u2029。！？!?…\ufffc";
  bool boundary = false;
  for (size_t i = text.size(); i > 0; --i) {
    wchar_t c = text[i - 1];
    if (c == L'.' && i > 1 && i < text.size() &&
        ascii(text[i - 2]) && ascii(text[i])) continue;
    if (c == L'.' || !c || stops.find(c) != std::wstring_view::npos) {
      text.remove_prefix(i);
      boundary = true;
      break;
    }
  }
  if (!text.empty() && text.front() >= 0xdc00 && text.front() <= 0xdfff)
    text.remove_prefix(1);
  if (boundary) {
    constexpr std::wstring_view closing = L"”’」』）】";
    while (!text.empty() && closing.find(text.front()) != std::wstring_view::npos)
      text.remove_prefix(1);
  }
  while (!text.empty() && (text.front() == L' ' || text.front() == L'\t' ||
                           text.front() == L'　')) text.remove_prefix(1);
  return text;
}
}  // namespace otoha
