/* Otoha macOS Swift/C99 统一桥接头文件：同时暴露会话核心与 Fluent 2 候选框渲染核心。
 *
 * 许可证：GPL-3.0-or-later
 */
#ifndef OTOHA_MACOS_BRIDGE_H
#define OTOHA_MACOS_BRIDGE_H

#include "../../../crates/ime-sdk/otoha-session/include/otoha_session.h"
#include "../../../crates/ime-sdk/otoha-candidate-ui/include/otoha_ui_renderer.h"

/* Swift Clang 导入器不导入带显式强转的复杂 C 宏，此处以静态常量原样桥接修饰键位掩码。 */
static const uint8_t OTOHA_MAC_FSM_MOD_SHIFT = OTOHA_FSM_MOD_SHIFT;
static const uint8_t OTOHA_MAC_FSM_MOD_CTRL = OTOHA_FSM_MOD_CTRL;
static const uint8_t OTOHA_MAC_FSM_MOD_ALT = OTOHA_FSM_MOD_ALT;
static const uint8_t OTOHA_MAC_FSM_MOD_SUPER = OTOHA_FSM_MOD_SUPER;
static const uint8_t OTOHA_MAC_FSM_MOD_CAPSLOCK = OTOHA_FSM_MOD_CAPSLOCK;

#endif /* OTOHA_MACOS_BRIDGE_H */
