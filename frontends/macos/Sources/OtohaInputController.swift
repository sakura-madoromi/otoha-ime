// Otoha macOS 原生 InputMethodKit 控制器主类：生命周期、菜单栏扩展与 SessionFsm 宿主管理。
//
// 许可证：GPL-3.0-or-later
// 直接通过本地 Unix Domain Socket 与 otoha-runtime 通信，交互状态全权委托 otoha-session SessionFsm；
// 键盘分发与面板/遥测实现位于同模块扩展文件 OtohaKeyHandler.swift 与 OtohaPanelAndTelemetry.swift。

import Carbon
import Cocoa
import InputMethodKit

@objc(OtohaInputController)
final class OtohaInputController: IMKInputController {
    let shared = OtohaSharedEngine.shared
    let wireId: UInt64
    /// 共享纯 Rust 交互状态机句柄（包含组句缓冲、候选列表、二维修订矩阵、标点引号与英文回合计数）。
    let fsm: OpaquePointer

    // 停手提示定时器（Tab 整句轮换轻提示）
    var hintTimer: Timer?
    var hintGeneration: UInt64 = 0

    // 按应用自动学习初始中英文态的会话跟踪字段（零明文）
    var activeAppId: String = ""
    var appActivatedTime: TimeInterval = 0
    var appHadInput: Bool = false
    var pendingEarlySwitch: Int = 0

    // 隐私同步与上下文冻结标志
    var syncedPrivacyEpoch: UInt64 = 0
    var lastSensitive: Bool = false
    var lastExcluded: Bool = false
    var ctxFrozen: Bool = false

    /// Apple IMKTextInput / NSTextInputClient 规范的无显式替换范围哨兵（location = NSNotFound, length = 0）。
    static let noReplacementRange = NSRange(location: NSNotFound, length: 0)

    weak var activeClient: (any IMKTextInput)?
    /// 记录当前控制器是否已向活跃宿主写入非空 markedText，避免无预编辑态下误发空 setMarkedText("") 抹掉选区。
    var hasMarkedTextInClient: Bool = false

    override init!(server: IMKServer!, delegate: Any!, client inputClient: Any!) {
        guard let ptr = otoha_fsm_new() else {
            return nil
        }
        self.fsm = ptr
        self.wireId = OtohaSharedEngine.shared.allocateWireId()
        super.init(server: server, delegate: delegate, client: inputClient)
        syncFsmModesFromShared()
        syncMatrixConfig()
    }

    deinit {
        cancelHintTimer()
        otoha_fsm_free(fsm)
    }

    // MARK: - SessionFsm 状态同步与查询辅助

    func fsmSummary() -> OtohaFsmStateSummary {
        var sum = OtohaFsmStateSummary()
        _ = otoha_fsm_state_summary(fsm, &sum)
        return sum
    }

    func fsmIsComposing() -> Bool {
        otoha_fsm_raw_view(fsm).len > 0
    }

    /// 将 macOS 全局共享的中英文与标点模式同步至当前控制器持有的 SessionFsm。
    func syncFsmModesFromShared() {
        otoha_fsm_set_ascii_mode(fsm, shared.asciiMode)
        otoha_fsm_set_ascii_punct(fsm, shared.asciiPunct)
    }

    /// 将最新二维修订矩阵与自动标点配置同步至当前 SessionFsm。
    func syncMatrixConfig() {
        var mcfg = shared.config.buildMatrixConfig()
        otoha_session_set_matrix_config(fsm, &mcfg)
    }

    // MARK: - IMK 生命周期

    override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        let client = sender as? (any IMKTextInput)
        activeClient = client
        hasMarkedTextInClient = false
        shared.activeController = self
        shared.panel.onSelectIndex = { [weak self] index in
            guard let self = self, let c = self.activeClient ?? self.client() else {
                return
            }
            self.selectCandidate(at: index, client: c)
        }
        shared.panel.onPageTurn = { [weak self] delta in
            guard let self = self, let c = self.activeClient ?? self.client() else {
                return
            }
            self.turnCandidatePage(delta: delta, client: c)
        }
        shared.panel.onMatrixClickCell = { [weak self] zone, colIdx, rowInZone, shiftHeld in
            guard let self = self, let c = self.activeClient ?? self.client() else {
                return
            }
            self.handleMatrixClickCell(
                zone: zone,
                colIdx: colIdx,
                rowInZone: rowInZone,
                shiftHeld: shiftHeld,
                client: c
            )
        }
        shared.panel.onMatrixScrollCol = { [weak self] colIdx, delta in
            guard let self = self, let c = self.activeClient ?? self.client() else {
                return
            }
            self.handleMatrixScrollCol(colIdx: colIdx, delta: delta, client: c)
        }
        shared.panel.onMatrixMoveCol = { [weak self] delta in
            guard let self = self, let c = self.activeClient ?? self.client() else {
                return
            }
            self.handleMatrixMoveCol(delta: delta, client: c)
        }
        _ = shared.ensureSynced(forcePoll: true)
        syncMatrixConfig()
        let appId = clientBundleId(client)
        syncPrivacy(sensitive: isSensitiveInput(), excluded: isExcludedApp(appId))
        let now = ProcessInfo.processInfo.systemUptime
        let explicitSwitch = (shared.pendingInputSourceSwitchTime > 0
            && now >= shared.pendingInputSourceSwitchTime
            && now - shared.pendingInputSourceSwitchTime <= 0.6)
        applyAppInitialMode(client: client, forceChinese: explicitSwitch)
        syncFsmModesFromShared()
        showModeToastIfPendingSwitch()
    }

    override func deactivateServer(_ sender: Any!) {
        let client = (sender as? (any IMKTextInput)) ?? activeClient
        if shared.activeController === self {
            shared.activeController = nil
        }
        flushEnTurnIfPending()
        if let store = shared.ctxStore {
            let appId = activeAppId.isEmpty ? clientBundleId(client) : activeAppId
            appId.withCString { aPtr in
                otoha_ctx_store_focus_out(store, aPtr, appId.utf8.count, wireId, 0)
            }
        }
        otoha_fsm_reset_saw_ctrl_a(fsm)
        activeAppId.removeAll()
        appActivatedTime = 0
        appHadInput = false
        pendingEarlySwitch = 0
        otoha_fsm_reset_quotes(fsm)
        clearSession(client: client, sendClear: true, immediateHide: true)
        activeClient = nil
        super.deactivateServer(sender)
    }

    func flushEnTurnIfPending() {
        let chars = otoha_fsm_flush_en_turn_chars(fsm)
        guard chars > 0 else { return }
        reportEnTurnChars(chars)
    }

    func reportEnTurnChars(_ chars: UInt32) {
        guard chars > 0 else { return }
        let strong = (pendingEarlySwitch == 1)
        if chars >= 2 || (strong && chars >= 1) {
            pendingEarlySwitch = 0
            appHadInput = true
            shared.reportAppModeEvent(
                appId: activeAppId,
                sensitive: isSensitiveInput() || lastSensitive,
                isEn: true,
                strong: strong
            )
        }
    }

    func applyAppInitialMode(client: (any IMKTextInput)?, forceChinese: Bool = false) {
        flushEnTurnIfPending()
        if fsmIsComposing() {
            clearSession(client: client, sendClear: true)
        }
        otoha_fsm_reset_quotes(fsm)
        otoha_fsm_reset_saw_ctrl_a(fsm)

        _ = shared.ensureSynced(forcePoll: false)
        syncMatrixConfig()
        let prevAppId = activeAppId
        let appId = clientBundleId(client)
        if let store = shared.ctxStore, !prevAppId.isEmpty, prevAppId != appId {
            prevAppId.withCString { pPtr in
                otoha_ctx_store_focus_out(store, pPtr, prevAppId.utf8.count, wireId, 0)
            }
        }
        let sensitive = isSensitiveInput()
        let excluded = isExcludedApp(appId)
        syncPrivacy(sensitive: sensitive, excluded: excluded)
        if appId.isEmpty || sensitive || excluded {
            if let store = shared.ctxStore, (sensitive || excluded) {
                appId.withCString { aPtr in
                    otoha_ctx_store_clear_session(store, aPtr, appId.utf8.count, wireId)
                }
            }
            activeAppId.removeAll()
            appActivatedTime = 0
            appHadInput = false
            pendingEarlySwitch = 0
            if forceChinese && !sensitive && !excluded {
                shared.asciiMode = false
                otoha_fsm_set_ascii_mode(fsm, false)
            }
            return
        }

        activeAppId = appId
        appActivatedTime = ProcessInfo.processInfo.systemUptime
        appHadInput = false
        pendingEarlySwitch = 0

        if forceChinese {
            // 用户从外部输入源（如 ABC）显式切入 Otoha，强制进入中文拼音态并刷新 10 分钟手动记忆，
            // 避免陷入 ABC ↔ Otoha（英）循环；后续上屏按普通中文回合上报，不误触强纠偏。
            shared.asciiMode = false
            shared.recordManualAppMode(appId: appId, asciiMode: false)
        } else if let targetAscii = shared.resolveInitialAsciiMode(appId: appId) {
            shared.asciiMode = targetAscii
        }
        syncFsmModesFromShared()
        shared.sendContextWarmup(appId: appId, wireId: wireId, sensitive: sensitive)
    }

    /// 处理分布式输入源切换通知略晚于 activateServer 到达的情形：若用户尚未键入内容，立即复位为中文态并弹出「中」气泡。
    func handleExplicitInputSourceSwitch() {
        let client = activeClient ?? self.client()
        if !fsmIsComposing() && !appHadInput {
            let appId = activeAppId.isEmpty ? clientBundleId(client) : activeAppId
            let sensitive = isSensitiveInput()
            let excluded = isExcludedApp(appId)
            if !sensitive && !excluded {
                shared.asciiMode = false
                otoha_fsm_set_ascii_mode(fsm, false)
                if !appId.isEmpty {
                    shared.recordManualAppMode(appId: appId, asciiMode: false)
                }
            }
        }
        showModeToastIfPendingSwitch()
    }

    /// 检测到通过系统快捷键（中/英键、Control+Space、地球键）切入 Otoha 时，在光标旁短暂展示当前模式气泡。
    func showModeToastIfPendingSwitch() {
        let now = ProcessInfo.processInfo.systemUptime
        guard now - shared.pendingInputSourceSwitchTime <= 0.6 else { return }
        shared.pendingInputSourceSwitchTime = 0
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.03) { [weak self] in
            guard let self = self, self.shared.activeController === self, !self.fsmIsComposing() else {
                return
            }
            let targetClient = self.activeClient ?? self.client()
            let anchor = self.queryAnchorRect(client: targetClient)
            self.shared.modeToast.show(
                label: self.shared.asciiMode ? "英" : "中",
                isChinese: !self.shared.asciiMode,
                anchorRect: anchor
            )
        }
    }

    override func commitComposition(_ sender: Any!) {
        let client = (sender as? (any IMKTextInput)) ?? activeClient
        if fsmIsComposing() {
            // 委托 SessionFsm 将未确认尾段与已确认前缀合并结算，保证与 Return 上屏及追踪契约完全一致。
            let prevAscii = shared.asciiMode
            let out = otoha_fsm_switch_ascii_mode(fsm, prevAscii, true)
            if out.commit_kind != UInt8(OTOHA_FSM_COMMIT_NONE.rawValue) {
                commitFromFsm(client: client)
            } else {
                clearSession(client: client, sendClear: true)
            }
        } else {
            cancelHintTimer()
            otoha_fsm_clear_composition(fsm)
            ctxFrozen = false
            clearMarkedText(client: client)
        }
    }

    override func recognizedEvents(_ sender: Any!) -> Int {
        Int(NSEvent.EventTypeMask.keyDown.rawValue)
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        handleKeyEvent(event, client: sender)
    }

    // MARK: - 菜单栏扩展

    override func menu() -> NSMenu! {
        let menu = NSMenu(title: "Otoha 音羽")

        let modeTitle = shared.asciiMode
            ? "切换为中文输入（当前：英文）"
            : "切换为英文输入（当前：\(OtohaText.schemeDisplayName(shared.config.inputScheme))）"
        // IMKInputController 菜单通过 XPC 转发，target 留空由系统路由至当前活跃控制器实例。
        let modeItem = NSMenuItem(title: modeTitle, action: #selector(toggleAsciiModeMenu(_:)), keyEquivalent: "")
        menu.addItem(modeItem)

        let punctTitle = shared.asciiPunct
            ? "切换为中文标点（当前：半角标点）"
            : "切换为半角标点（当前：中文标点）"
        let punctItem = NSMenuItem(title: punctTitle, action: #selector(toggleAsciiPunctMenu(_:)), keyEquivalent: "")
        menu.addItem(punctItem)

        menu.addItem(.separator())

        let studioItem = NSMenuItem(title: "打开 Otoha 控制面板", action: #selector(openStudioMenu(_:)), keyEquivalent: "")
        menu.addItem(studioItem)

        let restartItem = NSMenuItem(title: "重启 OtohaRuntime 后端", action: #selector(restartRuntimeMenu(_:)), keyEquivalent: "")
        menu.addItem(restartItem)

        return menu
    }

    @objc func toggleAsciiModeMenu(_ sender: Any?) {
        let cmdClient = (sender as? [AnyHashable: Any])?[kIMKCommandClientName] as? (any IMKTextInput)
        let client = cmdClient ?? activeClient ?? self.client()
        flushEnTurnIfPending()
        let newAscii = !shared.asciiMode
        let out = otoha_fsm_switch_ascii_mode(fsm, newAscii, true)
        shared.asciiMode = newAscii
        if out.commit_kind != UInt8(OTOHA_FSM_COMMIT_NONE.rawValue) {
            commitFromFsm(client: client)
        } else if out.need_clear_panel {
            clearSession(client: client, sendClear: out.need_notify_session_clear)
        }
        let appId = activeAppId.isEmpty ? clientBundleId(client) : activeAppId
        if !appId.isEmpty && !isSensitiveInput() && !isExcludedApp(appId) {
            let now = ProcessInfo.processInfo.systemUptime
            shared.recordManualAppMode(appId: appId, asciiMode: shared.asciiMode)
            if !appHadInput && appActivatedTime > 0 && now >= appActivatedTime
                && now - appActivatedTime <= OtohaText.earlyAppModeSwitchWindowSec
            {
                pendingEarlySwitch = shared.asciiMode ? 1 : -1
            }
        }
        let anchor = queryAnchorRect(client: client)
        shared.modeToast.show(
            label: shared.asciiMode ? "英" : "中",
            isChinese: !shared.asciiMode,
            anchorRect: anchor
        )
    }

    @objc func toggleAsciiPunctMenu(_ sender: Any?) {
        let cmdClient = (sender as? [AnyHashable: Any])?[kIMKCommandClientName] as? (any IMKTextInput)
        let client = cmdClient ?? activeClient ?? self.client()
        otoha_fsm_toggle_ascii_punct(fsm)
        shared.asciiPunct = otoha_fsm_ascii_punct(fsm)
        let anchor = queryAnchorRect(client: client)
        shared.modeToast.show(
            label: shared.asciiPunct ? "." : "。",
            isChinese: !shared.asciiPunct,
            anchorRect: anchor
        )
    }

    @objc func openStudioMenu(_ sender: Any?) {
        shared.openStudio()
    }

    @objc func restartRuntimeMenu(_ sender: Any?) {
        shared.restartRuntime()
    }

    // MARK: - 会话清理、隐私同步与宿主上下文提取

    func isContextAllowed(appId: String) -> Bool {
        guard shared.ctxStore != nil,
              shared.config.contextDisambiguationEnabled,
              !shared.config.privacyMode,
              !isSensitiveInput(),
              !isExcludedApp(appId)
        else { return false }
        return true
    }

    /// 按 macOS UTF-16 码元单位采集光标左侧（选区起点 `sel.location` 左侧）最多 200 码元正文。
    func extractHostContextLeft(client: (any IMKTextInput)?) -> (hasHost: Bool, text: String) {
        guard let client = client else { return (false, "") }
        let sel = client.selectedRange()
        if sel.location == NSNotFound || sel.length == NSNotFound || sel.location < 0 {
            return (false, "")
        }
        if sel.location == 0 {
            return (true, "")
        }
        let maxUnits = 200
        let start = (sel.location > maxUnits) ? (sel.location - maxUnits) : 0
        let len = sel.location - start
        if let attr = client.attributedSubstring(from: NSRange(location: start, length: len)) {
            return (true, attr.string)
        }
        // 若 start 恰好落在 UTF-16 代理对中间，严格宿主会返回 nil；向右退 1 码元重试。
        if start > 0 && len > 1,
           let attr = client.attributedSubstring(from: NSRange(location: start + 1, length: len - 1))
        {
            return (true, attr.string)
        }
        return (false, "")
    }

    /// 清理本地面板与后端会话缓存，并清空 SessionFsm 组句状态。
    func clearSession(
        client: (any IMKTextInput)?,
        sendClear: Bool,
        clearMarked: Bool = true,
        immediateHide: Bool = false,
        exitReason: OtohaUiExitReason = OTOHA_UI_EXIT_CANCEL
    ) {
        let hadFsmSession = otoha_fsm_clear_session(fsm)
        let hadActiveSession = hadFsmSession || ctxFrozen
        clearSessionPanelOnly(
            client: client,
            sendClear: sendClear && hadActiveSession,
            clearMarked: clearMarked,
            immediateHide: immediateHide,
            exitReason: exitReason
        )
    }

    /// 仅收尾宿主面板与后端会话缓存（供 SessionFsm 内部已完成清理的提交/中止路径调用）。
    func clearSessionPanelOnly(
        client: (any IMKTextInput)?,
        sendClear: Bool,
        clearMarked: Bool = true,
        immediateHide: Bool = false,
        exitReason: OtohaUiExitReason = OTOHA_UI_EXIT_CANCEL
    ) {
        cancelHintTimer()
        ctxFrozen = false
        if sendClear && shared.ipc.isConnected {
            if !shared.ipc.sendOnly(["type": "session_clear", "session": wireId]) {
                shared.onDisconnect()
            }
        }
        if clearMarked {
            clearMarkedText(client: client)
        }
        if shared.activeController === self || shared.activeController == nil {
            shared.panel.hide(immediate: immediateHide, exitReason: exitReason)
        }
    }

    func clearMarkedText(client: (any IMKTextInput)?) {
        guard hasMarkedTextInClient else { return }
        hasMarkedTextInClient = false
        guard let client = client else { return }
        client.setMarkedText(
            NSAttributedString(string: ""),
            selectionRange: NSRange(location: 0, length: 0),
            replacementRange: Self.noReplacementRange
        )
    }

    func insertCommitted(_ text: String, client: (any IMKTextInput)?) {
        guard let client = client, !text.isEmpty else { return }
        // 按 IMKTextInput 契约，insertText 会自动替换并结束当前 markedText。
        hasMarkedTextInClient = false
        client.insertText(text, replacementRange: Self.noReplacementRange)
    }

    func syncPrivacy(sensitive: Bool, excluded: Bool) {
        if syncedPrivacyEpoch == shared.connectionEpoch && lastSensitive == sensitive && lastExcluded == excluded {
            return
        }
        lastSensitive = sensitive
        lastExcluded = excluded
        if shared.ipc.isConnected {
            if shared.ipc.sendOnly([
                "type": "privacy",
                "session": wireId,
                "sensitive": sensitive,
                "excluded": excluded,
            ]) {
                syncedPrivacyEpoch = shared.connectionEpoch
            } else {
                shared.onDisconnect()
                syncedPrivacyEpoch = 0
            }
        } else {
            syncedPrivacyEpoch = 0
        }
    }

    func isSensitiveInput() -> Bool {
        IsSecureEventInputEnabled()
    }

    func clientBundleId(_ client: (any IMKTextInput)?) -> String {
        client?.bundleIdentifier() ?? ""
    }

    func isExcludedApp(_ bundleId: String) -> Bool {
        shared.config.isAppExcluded(bundleId)
    }

    func isStatsExcludedApp(_ bundleId: String) -> Bool {
        shared.config.isStatsExcluded(bundleId)
    }
}
