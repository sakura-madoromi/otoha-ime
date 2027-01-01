// Otoha macOS 薄壳键盘事件适配：隐私门控、NSEvent 键码翻译并委托至 otoha-session SessionFsm。
//
// 许可证：GPL-3.0-or-later

import Cocoa
import InputMethodKit

extension OtohaInputController {
    /// 将 macOS `NSEvent` 翻译为平台无关的 `OtohaFsmKeyEvent`。
    ///
    /// - 组句态：将裸 `Option + Backspace` 归一化为 `Ctrl + Backspace`（按音节退格），保留 `Command` 快捷键透传。
    /// - 非组句态：将 `Command + A/V/X/Z/Y`（含 `Command + Shift + Z` 重做）、`Option/Command + Backspace/方向键`
    ///   归一化为 `Ctrl` 修饰，使 `SessionFsm` 准确分类直通前文池动作（`consumed` 仍保持 `false` 不拦截宿主快捷键）。
    private func translateMacKey(_ event: NSEvent, isComposing: Bool) -> OtohaFsmKeyEvent {
        let flags = event.modifierFlags
        let keyCode = event.keyCode
        let chars = event.characters ?? ""
        let charsIgnoring = event.charactersIgnoringModifiers ?? ""

        let hasShift = flags.contains(.shift)
        let hasCtrl = flags.contains(.control)
        let hasOption = flags.contains(.option)
        let hasCommand = flags.contains(.command)
        let hasCapsLock = flags.contains(.capsLock)

        var mods: UInt8 = 0
        if hasShift { mods |= UInt8(OTOHA_MAC_FSM_MOD_SHIFT) }
        if hasCtrl { mods |= UInt8(OTOHA_MAC_FSM_MOD_CTRL) }
        if hasOption { mods |= UInt8(OTOHA_MAC_FSM_MOD_ALT) }
        if hasCommand { mods |= UInt8(OTOHA_MAC_FSM_MOD_SUPER) }
        if hasCapsLock { mods |= UInt8(OTOHA_MAC_FSM_MOD_CAPSLOCK) }

        var fsmKey = UInt8(OTOHA_FSM_KEY_OTHER.rawValue)
        var asciiCh: UInt8 = 0

        switch keyCode {
        case 51: // Backspace
            fsmKey = UInt8(OTOHA_FSM_KEY_BACKSPACE.rawValue)
            if isComposing && hasOption && !hasCtrl && !hasCommand && !hasShift {
                mods = (mods & ~UInt8(OTOHA_MAC_FSM_MOD_ALT)) | UInt8(OTOHA_MAC_FSM_MOD_CTRL)
            } else if !isComposing && (hasOption || hasCommand) && !hasCtrl {
                mods = (mods & ~(UInt8(OTOHA_MAC_FSM_MOD_ALT) | UInt8(OTOHA_MAC_FSM_MOD_SUPER))) | UInt8(OTOHA_MAC_FSM_MOD_CTRL)
            }
        case 117: // Forward Delete
            fsmKey = UInt8(OTOHA_FSM_KEY_DELETE.rawValue)
        case 36, 76: // Return / Numpad Enter
            fsmKey = UInt8(OTOHA_FSM_KEY_RETURN.rawValue)
        case 53: // Escape
            fsmKey = UInt8(OTOHA_FSM_KEY_ESCAPE.rawValue)
        case 49: // Space
            fsmKey = UInt8(OTOHA_FSM_KEY_SPACE.rawValue)
        case 48: // Tab / Backtab
            fsmKey = hasShift
                ? UInt8(OTOHA_FSM_KEY_ISO_LEFT_TAB.rawValue)
                : UInt8(OTOHA_FSM_KEY_TAB.rawValue)
        case 123: // Left
            fsmKey = UInt8(OTOHA_FSM_KEY_LEFT.rawValue)
        case 124: // Right
            fsmKey = UInt8(OTOHA_FSM_KEY_RIGHT.rawValue)
        case 126: // Up
            fsmKey = UInt8(OTOHA_FSM_KEY_UP.rawValue)
        case 125: // Down
            fsmKey = UInt8(OTOHA_FSM_KEY_DOWN.rawValue)
        case 115: // Home
            fsmKey = UInt8(OTOHA_FSM_KEY_HOME.rawValue)
        case 119: // End
            fsmKey = UInt8(OTOHA_FSM_KEY_END.rawValue)
        case 116: // PageUp
            fsmKey = UInt8(OTOHA_FSM_KEY_PAGE_UP.rawValue)
        case 121: // PageDown
            fsmKey = UInt8(OTOHA_FSM_KEY_PAGE_DOWN.rawValue)
        // 小键盘数字与运算符
        case 82: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "0")
        case 83: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "1")
        case 84: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "2")
        case 85: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "3")
        case 86: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "4")
        case 87: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "5")
        case 88: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "6")
        case 89: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "7")
        case 91: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "8")
        case 92: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIGIT.rawValue); asciiCh = UInt8(ascii: "9")
        case 69: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_ADD.rawValue)
        case 78: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_SUB.rawValue)
        case 67: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_MUL.rawValue)
        case 75: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DIV.rawValue)
        case 65: fsmKey = UInt8(OTOHA_FSM_KEY_KEYPAD_DEC.rawValue)
        default:
            // Control / Command 组合键下 `characters` 常为控制字符，优先取 `charactersIgnoringModifiers` 的可见 ASCII。
            let preferRawAscii = hasCtrl || hasCommand
            if !preferRawAscii, chars.count == 1, let ch = chars.first, let b = ch.asciiValue,
               b >= 0x20 && b < 0x7F
            {
                fsmKey = UInt8(OTOHA_FSM_KEY_ASCII.rawValue)
                asciiCh = b
            } else if charsIgnoring.count == 1, let ch = charsIgnoring.first, let b = ch.asciiValue,
                      b >= 0x20 && b < 0x7F
            {
                fsmKey = UInt8(OTOHA_FSM_KEY_ASCII.rawValue)
                asciiCh = b
            } else if keyCode == 47 && hasCtrl && !hasOption && !hasCommand && !hasShift {
                // 兼容部分键盘布局下 Control+. 的句号键码回退
                fsmKey = UInt8(OTOHA_FSM_KEY_ASCII.rawValue)
                asciiCh = UInt8(ascii: ".")
            }
        }

        // 非组句态：将 macOS 的 Command+A/V/X/Z/Y 及 Option/Command 方向键归一化为 Ctrl，便于共享前文池识别编辑断层
        if !isComposing {
            let isNavKey = fsmKey == UInt8(OTOHA_FSM_KEY_LEFT.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_RIGHT.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_UP.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_DOWN.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_HOME.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_END.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_PAGE_UP.rawValue)
                || fsmKey == UInt8(OTOHA_FSM_KEY_PAGE_DOWN.rawValue)
            if isNavKey && (hasOption || hasCommand) {
                mods &= ~(UInt8(OTOHA_MAC_FSM_MOD_ALT) | UInt8(OTOHA_MAC_FSM_MOD_SUPER))
            } else if hasCommand && !hasCtrl && !hasOption && fsmKey == UInt8(OTOHA_FSM_KEY_ASCII.rawValue) {
                let lower = (asciiCh >= UInt8(ascii: "A") && asciiCh <= UInt8(ascii: "Z"))
                    ? (asciiCh + 32)
                    : asciiCh
                let isMacEditCmd = (!hasShift && (lower == UInt8(ascii: "a") || lower == UInt8(ascii: "v")
                    || lower == UInt8(ascii: "x") || lower == UInt8(ascii: "z") || lower == UInt8(ascii: "y")))
                    || (hasShift && lower == UInt8(ascii: "z"))
                if isMacEditCmd {
                    mods = (mods & ~UInt8(OTOHA_MAC_FSM_MOD_SUPER)) | UInt8(OTOHA_MAC_FSM_MOD_CTRL)
                }
            }
        }

        let nowUs = UInt64(max(0.0, ProcessInfo.processInfo.systemUptime * 1_000_000.0))
        return OtohaFsmKeyEvent(key: fsmKey, ascii_ch: asciiCh, mods: mods, now_us: nowUs)
    }

    func applyDirectContextAction(_ action: UInt8, asciiCh: UInt8, appId: String) {
        guard let store = shared.ctxStore, isContextAllowed(appId: appId) else { return }
        guard action != UInt8(OTOHA_FSM_DIRECT_CTX_NONE.rawValue) else { return }
        switch action {
        case UInt8(OTOHA_FSM_DIRECT_CTX_ENTER.rawValue):
            appId.withCString { aPtr in
                otoha_ctx_store_on_enter(store, aPtr, appId.utf8.count, wireId, 0)
            }
        case UInt8(OTOHA_FSM_DIRECT_CTX_BARE_BACKSPACE.rawValue):
            appId.withCString { aPtr in
                otoha_ctx_store_on_bare_backspace(store, aPtr, appId.utf8.count, wireId, 0)
            }
        case UInt8(OTOHA_FSM_DIRECT_CTX_CURSOR_BREAK.rawValue):
            appId.withCString { aPtr in
                otoha_ctx_store_on_cursor_break(store, aPtr, appId.utf8.count, wireId, false, 0)
            }
        case UInt8(OTOHA_FSM_DIRECT_CTX_CURSOR_BREAK_CLEARED_ALL.rawValue):
            appId.withCString { aPtr in
                otoha_ctx_store_on_cursor_break(store, aPtr, appId.utf8.count, wireId, true, 0)
            }
        case UInt8(OTOHA_FSM_DIRECT_CTX_COMMIT_ASCII.rawValue):
            var ch = CChar(bitPattern: asciiCh)
            appId.withCString { aPtr in
                withUnsafePointer(to: &ch) { cPtr in
                    otoha_ctx_store_on_commit(store, aPtr, appId.utf8.count, wireId, cPtr, 1, true, false, 0)
                }
            }
        default:
            break
        }
    }

    func handleFsmOutcome(_ out: OtohaFsmOutcome, client: (any IMKTextInput)?, appId: String) {
        if out.en_turn_report_chars > 0 {
            reportEnTurnChars(out.en_turn_report_chars)
        }

        if out.punct_mode_toggled {
            shared.asciiPunct = otoha_fsm_ascii_punct(fsm)
            let anchor = queryAnchorRect(client: client)
            shared.modeToast.show(
                label: shared.asciiPunct ? "." : "。",
                isChinese: !shared.asciiPunct,
                anchorRect: anchor
            )
        }

        if out.direct_ctx_action != UInt8(OTOHA_FSM_DIRECT_CTX_NONE.rawValue) {
            applyDirectContextAction(out.direct_ctx_action, asciiCh: out.direct_ctx_ascii, appId: appId)
        }

        if out.aborted {
            let sum = fsmSummary()
            reportAbortTelemetry(
                appId: appId,
                keystrokes: sum.last_abort_keystrokes,
                backspaces: sum.last_abort_backspaces
            )
            clearSessionPanelOnly(
                client: client,
                sendClear: out.need_notify_session_clear,
                exitReason: OTOHA_UI_EXIT_CANCEL
            )
            return
        }

        if out.has_forget {
            _ = forgetCandidate(at: out.forget_candidate_idx, client: client)
            return
        }

        if out.commit_kind != UInt8(OTOHA_FSM_COMMIT_NONE.rawValue) {
            commitFromFsm(client: client)
            return
        }

        if out.need_compose {
            composeAndRender(client: client, isCycleOrHint: out.is_cycle_or_hint)
            return
        }

        if out.panel_changed {
            renderPanel(client: client)
            return
        }

        if out.need_clear_panel {
            clearSessionPanelOnly(
                client: client,
                sendClear: out.need_notify_session_clear,
                exitReason: OTOHA_UI_EXIT_CANCEL
            )
        }
    }

    func handleKeyEvent(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event = event else { return false }
        let client: (any IMKTextInput)? = (sender as? (any IMKTextInput)) ?? self.client()
        activeClient = client

        // 1. 密码框 / 排除应用立即透传并零化会话缓冲
        let appId = clientBundleId(client)
        let sensitive = isSensitiveInput()
        let excluded = isExcludedApp(appId)
        if sensitive || excluded {
            syncPrivacy(sensitive: sensitive, excluded: excluded)
            if let store = shared.ctxStore {
                if !activeAppId.isEmpty && activeAppId != appId {
                    activeAppId.withCString { pPtr in
                        otoha_ctx_store_focus_out(store, pPtr, activeAppId.utf8.count, wireId, 0)
                    }
                }
                appId.withCString { aPtr in
                    otoha_ctx_store_clear_session(store, aPtr, appId.utf8.count, wireId)
                }
            }
            pendingEarlySwitch = 0
            activeAppId.removeAll()
            let hadRaw = otoha_fsm_clear_privacy_and_quotes(fsm)
            if hadRaw || ctxFrozen {
                clearSessionPanelOnly(client: client, sendClear: true)
            }
            return false
        }

        guard event.type == .keyDown else { return false }

        if appId != activeAppId {
            applyAppInitialMode(client: client)
        }

        syncFsmModesFromShared()
        syncMatrixConfig()

        let sum = fsmSummary()
        let hasCas = !event.modifierFlags.intersection([.control, .option, .command]).isEmpty
        let capsLock = event.modifierFlags.contains(.capsLock)

        // 2. 空输入非修饰态按键前刷新最新后端配置并重检应用排除名单
        if !sum.is_composing && !sum.ascii_mode && !hasCas && !capsLock {
            _ = shared.ensureSynced(forcePoll: true)
            syncMatrixConfig()
            if isExcludedApp(appId) {
                if let store = shared.ctxStore {
                    appId.withCString { aPtr in
                        otoha_ctx_store_clear_session(store, aPtr, appId.utf8.count, wireId)
                    }
                }
                activeAppId.removeAll()
                _ = otoha_fsm_clear_privacy_and_quotes(fsm)
                syncPrivacy(sensitive: false, excluded: true)
                return false
            }
        }

        // 3. 翻译键码并委托共享 SessionFsm 执行核心状态流转
        let fsmEv = translateMacKey(event, isComposing: sum.is_composing)
        // auto_punct 未启用或当前模型不支持时，组句态不吞掉宿主 Control+Return
        let autoPunctActive = shared.config.autoPunctEnabled && shared.config.modelSupportsAutoPunct
        if !autoPunctActive && sum.is_composing
            && fsmEv.key == UInt8(OTOHA_FSM_KEY_RETURN.rawValue)
            && (fsmEv.mods & UInt8(OTOHA_MAC_FSM_MOD_CTRL)) != 0
            && (fsmEv.mods & (UInt8(OTOHA_MAC_FSM_MOD_ALT) | UInt8(OTOHA_MAC_FSM_MOD_SUPER) | UInt8(OTOHA_MAC_FSM_MOD_SHIFT))) == 0
        {
            return false
        }

        var fcfg = shared.config.buildFsmConfig()
        let out = otoha_fsm_on_key(fsm, fsmEv, &fcfg)
        handleFsmOutcome(out, client: client, appId: appId)
        return out.consumed
    }
}
