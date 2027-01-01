// 仅用于音羽原生 TSF 前端，与历史小狼毫前端分开注册。
// 许可证：GPL-3.0-or-later
#pragma once
#include <windows.h>
namespace otoha {
inline constexpr GUID serviceId{
    0x505f4f63,
    0x1c48,
    0x4f62,
    {0xba, 0xa3, 0x80, 0x55, 0x6d, 0xb0, 0x07, 0xee}};
inline constexpr GUID profileId{
    0xa955d1c6,
    0x85f7,
    0x41de,
    {0x8c, 0xc2, 0x88, 0x30, 0xcd, 0xe3, 0x97, 0x1e}};
inline constexpr LANGID language =
    MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED);
inline constexpr wchar_t name[] = L"音羽全拼 (Otoha)";
}  // namespace otoha
