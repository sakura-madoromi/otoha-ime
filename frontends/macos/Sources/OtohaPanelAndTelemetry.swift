// Otoha macOS 组句 IPC 请求、SessionFsm 候选/矩阵载荷接入、面板渲染与零明文上屏遥测。
//
// 许可证：GPL-3.0-or-later

import Cocoa
import InputMethodKit

extension OtohaInputController {
    /// 向 `compose` 请求追加二维修订矩阵所需字段（`want_matrix` 与 `pinned_spans`）。
    private func appendMatrixComposeRequestFields(into msg: inout [String: Any]) {
        if otoha_session_want_matrix(fsm) {
            msg["want_matrix"] = true
        }
        let pinCount = otoha_session_matrix_pinned_count(fsm)
        if pinCount > 0 {
            var spans: [[String: Any]] = []
            spans.reserveCapacity(pinCount)
            for i in 0..<pinCount {
                var sp = OtohaMatrixPinnedSpanView()
                guard otoha_session_matrix_pinned_at(fsm, i, &sp) else { continue }
                spans.append([
                    "rel_start": sp.rel_start,
                    "rel_end": sp.rel_end,
                    "text": OtohaText.strViewToString(sp.text),
                    "explicit_pin": sp.explicit_pin,
                ])
            }
            if !spans.isEmpty {
                msg["pinned_spans"] = spans
            }
        }
    }

    /// 解析后端 `ComposeResult.matrix` JSON 并写入 `SessionFsm`（调用结束后清零临时明文缓冲）。
    @discardableResult
    private func applyMatrixPayload(from res: [String: Any]) -> Bool {
        guard let m = res["matrix"] as? [String: Any] else { return false }

        let wordRowCount = max(0, (m["word_row_count"] as? Int) ?? 0)
        var initZone = UInt8(OTOHA_MATRIX_ZONE_WORD_ROWS.rawValue)
        var initColIdx = 0
        var initRowInZone = 0
        if let focus = m["initial_focus"] as? [Any], focus.count >= 3 {
            if let z = (focus[0] as? NSNumber)?.intValue {
                initZone = UInt8(min(max(z, 0), 2))
            }
            if let c = (focus[1] as? NSNumber)?.intValue {
                initColIdx = max(0, c)
            }
            if let r = (focus[2] as? NSNumber)?.intValue {
                initRowInZone = max(0, r)
            }
        }

        // 所有字符串集中存入单一连续字节区，保证 FFI 调用期间指针稳定且结束后集中清零。
        var arena: [UInt8] = []
        arena.reserveCapacity(1024)
        func appendUtf8(_ s: String) -> (Int, Int) {
            let start = arena.count
            arena.append(contentsOf: s.utf8)
            return (start, arena.count - start)
        }

        struct SpanChunk {
            let colStart: Int
            let colEnd: Int
            let relStart: Int
            let relEnd: Int
            let currentText: (Int, Int)
            let minMargin: Float
            let pinned: Bool
            let explicitPin: Bool
            let altRange: Range<Int>
        }
        struct SpanCol {
            let colIdx: Int
            let relStart: Int
            let relEnd: Int
            let currentChar: (Int, Int)
            let margin: Float
            let pinned: Bool
            let altRange: Range<Int>
        }

        var altWordSpans: [(Int, Int)] = []
        var spanChunks: [SpanChunk] = []
        if let arr = m["word_chunks"] as? [[String: Any]] {
            spanChunks.reserveCapacity(arr.count)
            for item in arr {
                let altStart = altWordSpans.count
                if let alts = item["alt_words"] as? [String] {
                    for w in alts {
                        altWordSpans.append(appendUtf8(w))
                    }
                }
                let altEnd = altWordSpans.count
                spanChunks.append(SpanChunk(
                    colStart: max(0, (item["col_start"] as? Int) ?? 0),
                    colEnd: max(0, (item["col_end"] as? Int) ?? 0),
                    relStart: max(0, (item["rel_start"] as? Int) ?? 0),
                    relEnd: max(0, (item["rel_end"] as? Int) ?? 0),
                    currentText: appendUtf8((item["current_text"] as? String) ?? ""),
                    minMargin: (item["min_margin"] as? NSNumber)?.floatValue ?? 0.0,
                    pinned: (item["pinned"] as? Bool) ?? false,
                    explicitPin: (item["explicit_pin"] as? Bool) ?? false,
                    altRange: altStart..<altEnd
                ))
            }
        }

        var altCharSpans: [(Int, Int)] = []
        var spanCols: [SpanCol] = []
        if let arr = m["char_columns"] as? [[String: Any]] {
            spanCols.reserveCapacity(arr.count)
            for item in arr {
                let altStart = altCharSpans.count
                if let alts = item["alt_chars"] as? [String] {
                    for ch in alts {
                        altCharSpans.append(appendUtf8(ch))
                    }
                }
                let altEnd = altCharSpans.count
                spanCols.append(SpanCol(
                    colIdx: max(0, (item["col_idx"] as? Int) ?? 0),
                    relStart: max(0, (item["rel_start"] as? Int) ?? 0),
                    relEnd: max(0, (item["rel_end"] as? Int) ?? 0),
                    currentChar: appendUtf8((item["current_char"] as? String) ?? ""),
                    margin: (item["margin"] as? NSNumber)?.floatValue ?? 0.0,
                    pinned: (item["pinned"] as? Bool) ?? false,
                    altRange: altStart..<altEnd
                ))
            }
        }

        if arena.isEmpty {
            arena.append(0)
        }

        var applied = false
        arena.withUnsafeBufferPointer { rawBuf in
            guard let base = rawBuf.baseAddress else { return }
            let charBase = UnsafeRawPointer(base).assumingMemoryBound(to: CChar.self)
            func strPtr(_ span: (Int, Int)) -> UnsafePointer<CChar>? {
                span.1 > 0 ? charBase.advanced(by: span.0) : nil
            }

            let altWordViews: [OtohaStrView] = altWordSpans.map { sp in
                OtohaStrView(ptr: strPtr(sp), len: sp.1)
            }
            let altCharViews: [OtohaStrView] = altCharSpans.map { sp in
                OtohaStrView(ptr: strPtr(sp), len: sp.1)
            }

            altWordViews.withUnsafeBufferPointer { awBuf in
                altCharViews.withUnsafeBufferPointer { acBuf in
                    let ffiChunks: [OtohaMatrixChunkInput] = spanChunks.map { sc in
                        let altPtr = (!sc.altRange.isEmpty && awBuf.baseAddress != nil)
                            ? awBuf.baseAddress!.advanced(by: sc.altRange.lowerBound)
                            : nil
                        return OtohaMatrixChunkInput(
                            col_start: sc.colStart,
                            col_end: sc.colEnd,
                            rel_start: sc.relStart,
                            rel_end: sc.relEnd,
                            current_text: strPtr(sc.currentText),
                            current_text_len: sc.currentText.1,
                            min_margin: sc.minMargin,
                            pinned: sc.pinned,
                            explicit_pin: sc.explicitPin,
                            alt_words: altPtr,
                            alt_words_len: sc.altRange.count
                        )
                    }
                    let ffiCols: [OtohaMatrixColInput] = spanCols.map { sc in
                        let altPtr = (!sc.altRange.isEmpty && acBuf.baseAddress != nil)
                            ? acBuf.baseAddress!.advanced(by: sc.altRange.lowerBound)
                            : nil
                        return OtohaMatrixColInput(
                            col_idx: sc.colIdx,
                            rel_start: sc.relStart,
                            rel_end: sc.relEnd,
                            current_char: strPtr(sc.currentChar),
                            current_char_len: sc.currentChar.1,
                            margin: sc.margin,
                            pinned: sc.pinned,
                            alt_chars: altPtr,
                            alt_chars_len: sc.altRange.count
                        )
                    }
                    ffiChunks.withUnsafeBufferPointer { cBuf in
                        ffiCols.withUnsafeBufferPointer { lBuf in
                            applied = otoha_session_matrix_apply_payload(
                                fsm,
                                wordRowCount,
                                cBuf.isEmpty ? nil : cBuf.baseAddress,
                                cBuf.count,
                                lBuf.isEmpty ? nil : lBuf.baseAddress,
                                lBuf.count,
                                initZone,
                                initColIdx,
                                initRowInZone
                            )
                        }
                    }
                }
            }
        }

        // 清零临时明文字节缓冲
        for i in 0..<arena.count { arena[i] = 0 }
        return applied
    }

    func composeAndRender(client: (any IMKTextInput)?, isCycleOrHint: Bool) {
        let raw = OtohaText.strViewToString(otoha_fsm_raw_view(fsm))
        if raw.isEmpty {
            clearSession(client: client, sendClear: true)
            return
        }
        let tail = OtohaText.strViewToString(otoha_fsm_tail_view(fsm))
        if tail.isEmpty {
            clearSession(client: client, sendClear: true)
            return
        }

        if !shared.ensureSynced(forcePoll: false) {
            showNotice(label: OtohaNotice.offlineLabel, comment: OtohaNotice.offlineComment, client: client)
            return
        }

        let appId = clientBundleId(client)
        let sensitive = isSensitiveInput()
        let excluded = isExcludedApp(appId)
        syncPrivacy(sensitive: sensitive, excluded: excluded)
        if sensitive || excluded {
            shared.modeToast.hide()
            clearSession(client: client, sendClear: true)
            return
        }

        syncMatrixConfig()
        let sum = fsmSummary()
        var fcfg = shared.config.buildFsmConfig()
        let creq = otoha_fsm_prepare_compose(fsm, isCycleOrHint, &fcfg)
        let confirmed = OtohaText.strViewToString(otoha_fsm_confirmed_view(fsm))
        let reqId = shared.allocateRequestId()

        var msg: [String: Any] = [
            "type": "compose",
            "version": 1,
            "session": wireId,
            "request": reqId,
            "raw": tail,
            "seg_start": sum.seg_start,
            "confirmed": confirmed,
            "full_raw": raw,
            "cycle_index": creq.cycle_index,
            "allow_hint": creq.allow_hint,
            "client_config_version": shared.configVersion,
        ]
        appendMatrixComposeRequestFields(into: &msg)
        if !appId.isEmpty {
            msg["app"] = appId
        }
        if let store = shared.ctxStore, isContextAllowed(appId: appId) {
            var ctxBuf = [CChar](repeating: 0, count: 512)
            let ctxLen: Int
            let wantTrace = isTraceAllowed(appId: appId)
            if !ctxFrozen && sum.seg_start == 0 {
                let host = extractHostContextLeft(client: client)
                if wantTrace {
                    ctxLen = appId.withCString { aPtr in
                        host.text.withCString { hPtr in
                            ctxBuf.withUnsafeMutableBufferPointer { dst in
                                otoha_ctx_store_begin_sentence_traced(
                                    store, aPtr, appId.utf8.count, wireId,
                                    host.hasHost, host.hasHost ? hPtr : nil,
                                    host.hasHost ? host.text.utf8.count : 0,
                                    0, dst.baseAddress, dst.count
                                )
                            }
                        }
                    }
                    var tr = OtohaContextTraceOut()
                    if otoha_ctx_store_read_last_trace(store, &tr) {
                        let rightText = extractHostContextRight(client: client)
                        msg["trace_context"] = buildTraceContextDict(tr: tr, hostRight: rightText)
                    }
                    memset(&tr, 0, MemoryLayout<OtohaContextTraceOut>.size)
                } else {
                    ctxLen = appId.withCString { aPtr in
                        host.text.withCString { hPtr in
                            ctxBuf.withUnsafeMutableBufferPointer { dst in
                                otoha_ctx_store_begin_sentence(
                                    store, aPtr, appId.utf8.count, wireId,
                                    host.hasHost, host.hasHost ? hPtr : nil,
                                    host.hasHost ? host.text.utf8.count : 0,
                                    0, dst.baseAddress, dst.count
                                )
                            }
                        }
                    }
                }
                ctxFrozen = true
            } else {
                ctxLen = appId.withCString { aPtr in
                    ctxBuf.withUnsafeMutableBufferPointer { dst in
                        otoha_ctx_store_get_frozen(store, aPtr, appId.utf8.count, wireId, dst.baseAddress, dst.count)
                    }
                }
            }
            if ctxLen > 0 {
                msg["context_before_cursor"] = String(
                    decoding: ctxBuf.prefix(ctxLen).map { UInt8(bitPattern: $0) },
                    as: UTF8.self
                )
                for i in 0..<ctxLen { ctxBuf[i] = 0 }
            }
        }

        let timeout = OtohaIPCClient.syncTimeoutMs(forSyllables: max(2, tail.utf8.count / 2))
        let res: [String: Any]
        switch shared.ipc.roundtripResult(msg, timeoutMs: timeout) {
        case .ok(let dict):
            res = dict
        case .timedOut:
            shared.onDisconnect()
            showNotice(label: OtohaNotice.busyLabel, comment: OtohaNotice.busyComment, client: client)
            return
        case .disconnected:
            shared.onDisconnect()
            showNotice(label: OtohaNotice.offlineLabel, comment: OtohaNotice.offlineComment, client: client)
            return
        }

        let resVersion = (res["version"] as? Int) ?? 0
        let resReq = (res["request"] as? UInt64) ?? UInt64(max(0, (res["request"] as? Int) ?? 0))
        if resVersion != 1 || resReq != reqId {
            shared.ipc.disconnect(backoffSeconds: 0.25)
            shared.onDisconnect()
            showNotice(label: OtohaNotice.offlineLabel, comment: OtohaNotice.offlineComment, client: client)
            return
        }

        var parsedVer: UInt64?
        if let ver = res["config_version"] as? UInt64 {
            parsedVer = ver
        } else if let ver = res["config_version"] as? Int {
            parsedVer = UInt64(max(0, ver))
        }
        if let cfgObj = res["config"] as? [String: Any] {
            shared.applyConfig(json: cfgObj, version: parsedVer)
        } else if let ver = parsedVer {
            shared.configVersion = ver
        }

        if let err = res["error"] as? String, !err.isEmpty {
            if err == "private" {
                clearSession(client: client, sendClear: false)
            } else if err == "no_model" {
                showNotice(label: OtohaNotice.noModelLabel, comment: OtohaNotice.noModelComment, client: client)
            } else if err == "lexicon_unavailable" {
                showNotice(label: OtohaNotice.offlineLabel, comment: OtohaNotice.offlineComment, client: client)
            } else {
                var emptyCfg = shared.config.buildFsmConfig()
                _ = otoha_fsm_apply_compose_response(
                    fsm, false, nil, 0, false, 0, nil, 0, 0,
                    false, emptyCfg.hint_delay_ms, isCycleOrHint, &emptyCfg
                )
                if otoha_session_want_matrix(fsm) || otoha_session_is_matrix_active(fsm) {
                    otoha_session_matrix_collapse(fsm)
                }
                renderPanel(client: client)
            }
            return
        }

        let dispStr = (res["display_preedit"] as? String) ?? tail
        let hasPrevCut: Bool
        let prevCut: Int
        if let cut = res["prev_syllable_cut"] as? Int, cut >= 0 {
            hasPrevCut = true
            prevCut = cut
        } else {
            hasPrevCut = false
            prevCut = 0
        }

        var arena: [UInt8] = []
        arena.reserveCapacity(1024)
        func appendUtf8(_ s: String) -> (Int, Int) {
            let start = arena.count
            arena.append(contentsOf: s.utf8)
            return (start, arena.count - start)
        }

        let dispSpan = appendUtf8(dispStr)
        struct SpanCand {
            let text: (Int, Int)
            let canonical: (Int, Int)
            let comment: (Int, Int)
            let preedit: (Int, Int)
            let source: (Int, Int)
            let start: Int
            let end: Int
            let underlineBytes: Int
            let learnedKey: (Int, Int)
            let learnedWord: (Int, Int)
            let punctuatedText: (Int, Int)
        }
        var spanCands: [SpanCand] = []
        if let arr = res["candidates"] as? [[String: Any]] {
            spanCands.reserveCapacity(arr.count)
            for item in arr {
                guard let text = item["text"] as? String, !text.isEmpty else { continue }
                spanCands.append(SpanCand(
                    text: appendUtf8(text),
                    canonical: appendUtf8((item["canonical_text"] as? String) ?? ""),
                    comment: appendUtf8((item["comment"] as? String) ?? ""),
                    preedit: appendUtf8((item["preedit"] as? String) ?? tail),
                    source: appendUtf8((item["source"] as? String) ?? "otoha_lex"),
                    start: max(0, (item["start"] as? Int) ?? sum.seg_start),
                    end: max(0, (item["end"] as? Int) ?? raw.utf8.count),
                    underlineBytes: max(0, (item["underline_bytes"] as? Int) ?? 0),
                    learnedKey: appendUtf8((item["learned_pinyin_key"] as? String) ?? ""),
                    learnedWord: appendUtf8((item["learned_word"] as? String) ?? ""),
                    punctuatedText: appendUtf8((item["punctuated_text"] as? String) ?? "")
                ))
            }
        }
        if arena.isEmpty {
            arena.append(0)
        }

        let sentenceCount = max(0, (res["sentence_count"] as? Int) ?? 0)
        let hintEligible = (res["hint_eligible"] as? Bool) ?? false
        let rawDelay = (res["hint_delay_ms"] as? Int) ?? shared.config.sentenceCycleHintDelayMs
        let hintDelayMs = Int32(min(max(rawDelay, 0), 2000))
        var afterCfg = shared.config.buildFsmConfig()
        var shouldSched = false

        arena.withUnsafeBufferPointer { rawBuf in
            guard let base = rawBuf.baseAddress else { return }
            let charBase = UnsafeRawPointer(base).assumingMemoryBound(to: CChar.self)
            func strPtr(_ span: (Int, Int)) -> UnsafePointer<CChar>? {
                span.1 > 0 ? charBase.advanced(by: span.0) : nil
            }

            let ffiInputs: [OtohaFsmCandidateInput] = spanCands.map { sc in
                OtohaFsmCandidateInput(
                    text: strPtr(sc.text),
                    text_len: sc.text.1,
                    canonical_text: strPtr(sc.canonical),
                    canonical_text_len: sc.canonical.1,
                    comment: strPtr(sc.comment),
                    comment_len: sc.comment.1,
                    preedit: strPtr(sc.preedit),
                    preedit_len: sc.preedit.1,
                    source: strPtr(sc.source),
                    source_len: sc.source.1,
                    start: sc.start,
                    end: sc.end,
                    underline_bytes: sc.underlineBytes,
                    learned_pinyin_key: strPtr(sc.learnedKey),
                    learned_pinyin_key_len: sc.learnedKey.1,
                    learned_word: strPtr(sc.learnedWord),
                    learned_word_len: sc.learnedWord.1
                )
            }
            ffiInputs.withUnsafeBufferPointer { inBuf in
                shouldSched = otoha_fsm_apply_compose_response(
                    fsm,
                    true,
                    strPtr(dispSpan),
                    dispSpan.1,
                    hasPrevCut,
                    prevCut,
                    inBuf.isEmpty ? nil : inBuf.baseAddress,
                    inBuf.count,
                    sentenceCount,
                    hintEligible,
                    hintDelayMs,
                    isCycleOrHint,
                    &afterCfg
                )
            }
            for (idx, sc) in spanCands.enumerated() where sc.punctuatedText.1 > 0 {
                _ = otoha_session_set_candidate_punctuated_text(
                    fsm,
                    idx,
                    strPtr(sc.punctuatedText),
                    sc.punctuatedText.1
                )
            }
        }
        for i in 0..<arena.count { arena[i] = 0 }

        // 若请求期望矩阵但响应未携带有效矩阵载荷，收起矩阵态避免拦截后续按键。
        if !applyMatrixPayload(from: res) && otoha_session_want_matrix(fsm) {
            otoha_session_matrix_collapse(fsm)
        }

        renderPanel(client: client)
        if shouldSched {
            scheduleHintTimer(client: client)
        } else {
            cancelHintTimer()
        }
    }

    func selectCandidate(
        at globalIndex: Int,
        client: (any IMKTextInput)?,
        trailingPunct: String = "",
        punctAutoCommit: Bool = false
    ) {
        guard globalIndex >= 0 else { return }
        let out: OtohaFsmOutcome
        if trailingPunct.isEmpty {
            out = otoha_fsm_select_candidate(fsm, globalIndex, nil, 0, punctAutoCommit)
        } else {
            out = trailingPunct.withCString { pPtr in
                otoha_fsm_select_candidate(fsm, globalIndex, pPtr, trailingPunct.utf8.count, punctAutoCommit)
            }
        }
        handleFsmOutcome(out, client: client, appId: clientBundleId(client))
    }

    func turnCandidatePage(delta: Int, client: (any IMKTextInput)?) {
        let sum = fsmSummary()
        guard sum.is_composing, !sum.readonly_notice, sum.candidates_len > 0 else { return }
        let pageSize = max(3, min(shared.config.candidatePageSize, 9))
        let currentPage = sum.selected_idx / pageSize
        if delta < 0, currentPage > 0 {
            otoha_fsm_set_selected_idx(fsm, (currentPage - 1) * pageSize)
            renderPanel(client: client)
        } else if delta > 0, (currentPage + 1) * pageSize < sum.candidates_len {
            otoha_fsm_set_selected_idx(fsm, (currentPage + 1) * pageSize)
            renderPanel(client: client)
        }
    }

    func handleMatrixClickCell(
        zone: UInt8,
        colIdx: Int,
        rowInZone: Int,
        shiftHeld: Bool,
        client: (any IMKTextInput)?
    ) {
        guard otoha_session_is_matrix_active(fsm), colIdx >= 0, rowInZone >= 0 else { return }
        let out = otoha_session_matrix_click_cell(fsm, zone, colIdx, rowInZone, shiftHeld)
        handleFsmOutcome(out, client: client, appId: clientBundleId(client))
    }

    func handleMatrixScrollCol(colIdx: Int, delta: Int32, client: (any IMKTextInput)?) {
        guard otoha_session_is_matrix_active(fsm), colIdx >= 0, delta != 0 else { return }
        if otoha_session_matrix_scroll_col(fsm, colIdx, delta) {
            renderPanel(client: client)
        }
    }

    func handleMatrixMoveCol(delta: Int32, client: (any IMKTextInput)?) {
        guard otoha_session_is_matrix_active(fsm), delta != 0 else { return }
        let key: UInt8 = delta < 0
            ? UInt8(OTOHA_FSM_KEY_LEFT.rawValue)
            : UInt8(OTOHA_FSM_KEY_RIGHT.rawValue)
        let nowUs = UInt64(max(0.0, ProcessInfo.processInfo.systemUptime * 1_000_000.0))
        let ev = OtohaFsmKeyEvent(key: key, ascii_ch: 0, mods: 0, now_us: nowUs)
        var fcfg = shared.config.buildFsmConfig()
        let out = otoha_fsm_on_key(fsm, ev, &fcfg)
        handleFsmOutcome(out, client: client, appId: clientBundleId(client))
    }

    func commitFromFsm(client: (any IMKTextInput)?) {
        var cv = OtohaFsmCommitView()
        guard otoha_fsm_last_commit(fsm, &cv),
              cv.kind != UInt8(OTOHA_FSM_COMMIT_NONE.rawValue)
        else { return }

        let bodyText = OtohaText.strViewToString(cv.body_text)
        let finalCommit = OtohaText.strViewToString(cv.commit_text)
        let canonicalAll = OtohaText.strViewToString(cv.canonical_text)
        let primarySource = OtohaText.strViewToString(cv.primary_source)
        let appId = clientBundleId(client)

        if cv.kind == UInt8(OTOHA_FSM_COMMIT_PUNCT.rawValue) {
            if let store = shared.ctxStore, isContextAllowed(appId: appId), !finalCommit.isEmpty {
                appId.withCString { aPtr in
                    finalCommit.withCString { tPtr in
                        otoha_ctx_store_on_commit(
                            store, aPtr, appId.utf8.count, wireId,
                            tPtr, finalCommit.utf8.count, true, false, 0
                        )
                    }
                }
            }
            insertCommitted(finalCommit, client: client)
            return
        }

        if cv.kind == UInt8(OTOHA_FSM_COMMIT_CAPSLOCK_RAW.rawValue) {
            if let store = shared.ctxStore, isContextAllowed(appId: appId), !finalCommit.isEmpty {
                let ctxText = canonicalAll.isEmpty ? finalCommit : canonicalAll
                appId.withCString { aPtr in
                    ctxText.withCString { tPtr in
                        otoha_ctx_store_on_commit(
                            store, aPtr, appId.utf8.count, wireId,
                            tPtr, ctxText.utf8.count, false, OtohaText.hasAnyHanzi(finalCommit), 0
                        )
                    }
                }
            }
            sendTraceCommitFromFsm(appId: appId, commitKind: "raw_ascii", cv: cv)
            clearSessionPanelOnly(
                client: client,
                sendClear: true,
                clearMarked: finalCommit.isEmpty,
                exitReason: OTOHA_UI_EXIT_COMMIT
            )
            insertCommitted(finalCommit, client: client)
            return
        }

        if cv.kind == UInt8(OTOHA_FSM_COMMIT_RAW_ASCII.rawValue) {
            if !cv.pure_raw_ascii && OtohaText.hasAnyHanzi(finalCommit) {
                let strongZh = (pendingEarlySwitch == -1)
                pendingEarlySwitch = 0
                appHadInput = true
                shared.reportAppModeEvent(
                    appId: activeAppId,
                    sensitive: isSensitiveInput(),
                    isEn: false,
                    strong: strongZh
                )
            }
            if let store = shared.ctxStore, isContextAllowed(appId: appId), !finalCommit.isEmpty {
                let ctxText = canonicalAll.isEmpty ? finalCommit : canonicalAll
                appId.withCString { aPtr in
                    ctxText.withCString { tPtr in
                        otoha_ctx_store_on_commit(
                            store, aPtr, appId.utf8.count, wireId,
                            tPtr, ctxText.utf8.count, false, OtohaText.hasAnyHanzi(finalCommit), 0
                        )
                    }
                }
            }
            sendTraceCommitFromFsm(appId: appId, commitKind: "raw_ascii", cv: cv)
            clearSessionPanelOnly(
                client: client,
                sendClear: true,
                clearMarked: finalCommit.isEmpty,
                exitReason: OTOHA_UI_EXIT_COMMIT
            )
            insertCommitted(finalCommit, client: client)
            return
        }

        if cv.kind == UInt8(OTOHA_FSM_COMMIT_SELECT_CHAR.rawValue) {
            if OtohaText.hasAnyHanzi(finalCommit) {
                let strongZh = (pendingEarlySwitch == -1)
                pendingEarlySwitch = 0
                appHadInput = true
                shared.reportAppModeEvent(
                    appId: activeAppId,
                    sensitive: isSensitiveInput(),
                    isEn: false,
                    strong: strongZh
                )
            }
            if let store = shared.ctxStore, isContextAllowed(appId: appId), !finalCommit.isEmpty {
                let ctxText = canonicalAll.isEmpty ? finalCommit : canonicalAll
                appId.withCString { aPtr in
                    ctxText.withCString { tPtr in
                        otoha_ctx_store_on_commit(
                            store, aPtr, appId.utf8.count, wireId,
                            tPtr, ctxText.utf8.count, false, OtohaText.hasAnyHanzi(finalCommit), 0
                        )
                    }
                }
            }
            sendTraceCommitFromFsm(appId: appId, commitKind: "candidate", cv: cv)
            clearSessionPanelOnly(
                client: client,
                sendClear: true,
                clearMarked: finalCommit.isEmpty,
                exitReason: OTOHA_UI_EXIT_COMMIT
            )
            insertCommitted(finalCommit, client: client)
            return
        }

        // OTOHA_FSM_COMMIT_CANDIDATE / OTOHA_FSM_COMMIT_PUNCT_AUTO_COMMIT
        let basePrivate = isSensitiveInput() || shared.config.privacyMode || isExcludedApp(appId)
        let statsBlocked = basePrivate || isStatsExcludedApp(appId)
        let charsCount = OtohaText.utf8Count(bodyText)
        let shouldRecord = !bodyText.isEmpty
            && (OtohaText.hasAnyHanzi(bodyText) || primarySource == "otoha_user" || primarySource == "otoha_tool")

        var notifiedBackend = false
        if !basePrivate && shared.config.learningEnabled && !bodyText.isEmpty && shared.ipc.isConnected {
            var pieces: [[String: Any]] = []
            pieces.reserveCapacity(cv.pieces_len + (cv.has_picked ? 1 : 0))
            for i in 0..<cv.pieces_len {
                var pv = OtohaFsmPieceView()
                guard otoha_fsm_last_commit_piece_at(fsm, i, &pv) else { continue }
                var obj: [String: Any] = [
                    "text": OtohaText.strViewToString(pv.text),
                    "preedit": OtohaText.strViewToString(pv.preedit),
                    "source": OtohaText.strViewToString(pv.source),
                    "candidate_index": pv.candidate_index,
                ]
                let canon = OtohaText.strViewToString(pv.canonical_text)
                if !canon.isEmpty { obj["canonical_text"] = canon }
                pieces.append(obj)
            }
            if cv.has_picked {
                var pk = OtohaFsmCandidateView()
                if otoha_fsm_last_commit_picked(fsm, &pk) {
                    var obj: [String: Any] = [
                        "text": OtohaText.strViewToString(pk.text),
                        "preedit": OtohaText.strViewToString(pk.preedit),
                        "source": OtohaText.strViewToString(pk.source),
                        "candidate_index": cv.candidate_index,
                    ]
                    let canon = OtohaText.strViewToString(pk.canonical_text)
                    if !canon.isEmpty { obj["canonical_text"] = canon }
                    pieces.append(obj)
                }
            }
            var learnEv: [String: Any] = [
                "session": wireId,
                "pieces": pieces,
                "input_scheme": shared.config.inputScheme,
            ]
            if !appId.isEmpty { learnEv["app"] = appId }
            if !shared.ipc.sendOnly(["type": "commit_learn", "event": learnEv]) {
                shared.onDisconnect()
            } else {
                notifiedBackend = true
            }
        }

        if !statsBlocked && shared.config.statsEnabled && shouldRecord && shared.ipc.isConnected {
            var ev: [String: Any] = [
                "session": wireId,
                "chars": charsCount,
                "syllables": charsCount,
                "source": primarySource,
                "candidate_index": cv.candidate_index,
                "input_scheme": shared.config.inputScheme,
                "keystrokes": cv.keystrokes,
                "backspaces": cv.backspaces,
                "aborts": 0,
                "punct_auto_commit": cv.punct_auto_commit,
                "tab_cycles": cv.tab_cycles,
                "tab_rescued": cv.tab_cycles > 0 && primarySource == "otoha_alt",
                "hint_shown": cv.saw_hint_shown,
            ]
            var flags = OtohaFsmCommitFlags()
            if otoha_session_last_commit_flags(fsm, &flags) {
                ev["chunk_grid_used"] = flags.chunk_grid_used
                ev["auto_punct_commit"] = flags.auto_punct_commit
            }
            if !appId.isEmpty { ev["app"] = appId }
            if !shared.ipc.sendOnly(["type": "commit_stats", "event": ev]) {
                shared.onDisconnect()
            } else {
                notifiedBackend = true
            }
        }

        if !bodyText.isEmpty && OtohaText.hasAnyHanzi(bodyText) {
            let strongZh = (pendingEarlySwitch == -1)
            pendingEarlySwitch = 0
            appHadInput = true
            shared.reportAppModeEvent(
                appId: activeAppId,
                sensitive: isSensitiveInput(),
                isEn: false,
                strong: strongZh
            )
        }

        if let store = shared.ctxStore, isContextAllowed(appId: appId), !finalCommit.isEmpty {
            let ctxText = canonicalAll.isEmpty ? finalCommit : canonicalAll
            let isZh = OtohaText.hasAnyHanzi(bodyText)
            appId.withCString { aPtr in
                ctxText.withCString { cPtr in
                    otoha_ctx_store_on_commit(
                        store, aPtr, appId.utf8.count, wireId,
                        cPtr, ctxText.utf8.count, cv.was_top1, isZh, 0
                    )
                }
            }
        }

        if isTraceAllowed(appId: appId) {
            sendTraceCommitFromFsm(
                appId: appId,
                commitKind: cv.punct_auto_commit ? "punct_auto_commit" : "candidate",
                cv: cv
            )
        }

        clearSessionPanelOnly(
            client: client,
            sendClear: !notifiedBackend,
            clearMarked: finalCommit.isEmpty,
            exitReason: OTOHA_UI_EXIT_COMMIT
        )
        insertCommitted(finalCommit, client: client)
    }

    func isTraceAllowed(appId: String) -> Bool {
        shared.config.traceCaptureActive
            && !shared.config.privacyMode
            && !isSensitiveInput()
            && !isExcludedApp(appId)
            && !isStatsExcludedApp(appId)
    }

    func extractHostContextRight(client: (any IMKTextInput)?) -> String? {
        guard let client = client else { return nil }
        let sel = client.selectedRange()
        if sel.location == NSNotFound || sel.length == NSNotFound || sel.location < 0 || sel.length < 0 {
            return nil
        }
        let (start, overflow) = sel.location.addingReportingOverflow(sel.length)
        if overflow || start < 0 { return nil }
        var attr: NSAttributedString?
        for tryLen in [96, 48, 16, 4] {
            if let s = client.attributedSubstring(from: NSRange(location: start, length: tryLen)) {
                attr = s
                break
            }
        }
        guard let str = attr?.string, !str.isEmpty else { return nil }
        var bytes = Array(str.utf8)
        if bytes.count > 256 {
            var cut = 256
            while cut > 0 && (bytes[cut] & 0xC0) == 0x80 { cut -= 1 }
            bytes = Array(bytes.prefix(cut))
        }
        return String(decoding: bytes, as: UTF8.self)
    }

    func buildTraceContextDict(tr: OtohaContextTraceOut, hostRight: String?) -> [String: Any] {
        func readFixed<T>(_ tuple: T, len: Int) -> String {
            guard len > 0 else { return "" }
            return withUnsafeBytes(of: tuple) { raw in
                let clamped = min(len, raw.count)
                return String(decoding: raw.prefix(clamped), as: UTF8.self)
            }
        }
        let stateBefore = otoha_draft_state_name(tr.draft_state_before).map { String(cString: $0) } ?? "empty"
        let stateAfter = otoha_draft_state_name(tr.draft_state_after).map { String(cString: $0) } ?? "empty"
        let arbRule = otoha_arbitration_rule_name(tr.arbitration_rule).map { String(cString: $0) } ?? "none"
        var d: [String: Any] = [
            "has_host_surrounding": tr.has_host_param,
            "ring_history_before": readFixed(tr.ring_history_before, len: tr.ring_history_before_len),
            "ring_draft_before": readFixed(tr.ring_draft_before, len: tr.ring_draft_before_len),
            "ring_history_after": readFixed(tr.ring_history_after, len: tr.ring_history_after_len),
            "ring_draft_after": readFixed(tr.ring_draft_after, len: tr.ring_draft_after_len),
            "draft_state_before": stateBefore,
            "draft_state_after": stateAfter,
            "arbitration_rule": arbRule,
            "host_ever_echoed": tr.host_ever_echoed,
            "bs_streak": tr.bs_streak,
            "miss_streak": tr.miss_streak,
        ]
        if tr.has_host_param {
            d["host_surrounding_left"] = readFixed(tr.host_surrounding_raw, len: tr.host_surrounding_len)
        }
        if let hr = hostRight, !hr.isEmpty {
            d["host_surrounding_right"] = hr
        }
        return d
    }

    func sendTraceCommitFromFsm(
        appId: String,
        commitKind: String,
        cv: OtohaFsmCommitView?,
        overrideKeystrokes: UInt64 = 0,
        overrideBackspaces: UInt64 = 0
    ) {
        guard isTraceAllowed(appId: appId), shared.ipc.isConnected else { return }
        var pieces: [[String: Any]] = []
        var sawAlt = false
        if let cv = cv {
            for i in 0..<cv.pieces_len {
                var pv = OtohaFsmPieceView()
                guard otoha_fsm_last_commit_piece_at(fsm, i, &pv) else { continue }
                let src = OtohaText.strViewToString(pv.source)
                if src == "otoha_alt" { sawAlt = true }
                var p: [String: Any] = [
                    "text": OtohaText.strViewToString(pv.text),
                    "preedit": OtohaText.strViewToString(pv.preedit),
                    "source": src,
                    "candidate_index": pv.candidate_index,
                ]
                let canon = OtohaText.strViewToString(pv.canonical_text)
                if !canon.isEmpty { p["canonical_text"] = canon }
                pieces.append(p)
            }
            if cv.has_picked {
                var pk = OtohaFsmCandidateView()
                if otoha_fsm_last_commit_picked(fsm, &pk) {
                    let src = OtohaText.strViewToString(pk.source)
                    if src == "otoha_alt" { sawAlt = true }
                    var p: [String: Any] = [
                        "text": OtohaText.strViewToString(pk.text),
                        "preedit": OtohaText.strViewToString(pk.preedit),
                        "source": src,
                        "candidate_index": cv.has_candidate_index ? cv.candidate_index : 0,
                    ]
                    let canon = OtohaText.strViewToString(pk.canonical_text)
                    if !canon.isEmpty { p["canonical_text"] = canon }
                    pieces.append(p)
                }
            }
        }
        let committedText = cv.map { OtohaText.strViewToString($0.commit_text) } ?? ""
        let canonicalAll = cv.map { OtohaText.strViewToString($0.canonical_text) } ?? ""
        let ks = cv?.keystrokes ?? overrideKeystrokes
        let bs = cv?.backspaces ?? overrideBackspaces
        let tc = cv?.tab_cycles ?? 0
        var ev: [String: Any] = [
            "session": wireId,
            "input_scheme": shared.config.inputScheme,
            "commit_kind": commitKind,
            "committed_text": committedText,
            "pieces": pieces,
            "was_top1": cv?.was_top1 ?? false,
            "keystrokes": ks,
            "backspaces": bs,
            "tab_cycles": tc,
            "tab_rescued": tc > 0 && sawAlt,
        ]
        if !appId.isEmpty { ev["app"] = appId }
        if !canonicalAll.isEmpty && canonicalAll != committedText {
            ev["canonical_text"] = canonicalAll
        }
        if let cv = cv, cv.has_candidate_index {
            ev["candidate_index"] = cv.candidate_index
        }
        if !shared.ipc.sendOnly(["type": "trace_commit", "event": ev]) {
            shared.onDisconnect()
        }
    }

    func reportAbortTelemetry(appId: String, keystrokes: UInt64, backspaces: UInt64) {
        sendTraceCommitFromFsm(
            appId: appId,
            commitKind: "abort",
            cv: nil,
            overrideKeystrokes: keystrokes,
            overrideBackspaces: backspaces
        )
        let blocked = isSensitiveInput() || shared.config.privacyMode
            || isExcludedApp(appId) || isStatsExcludedApp(appId)
        guard !blocked && shared.config.statsEnabled && shared.ipc.isConnected else { return }
        var ev: [String: Any] = [
            "session": wireId,
            "keystrokes": keystrokes,
            "backspaces": backspaces,
            "aborts": 1,
            "input_scheme": shared.config.inputScheme,
        ]
        if !appId.isEmpty { ev["app"] = appId }
        if !shared.ipc.sendOnly(["type": "key_telemetry", "event": ev]) {
            shared.onDisconnect()
        }
    }

    /// 对指定下标候选执行原地遗忘（仅当候选带有自学习词条标记时生效，绝不误删系统词库词）。
    @discardableResult
    func forgetCandidate(at globalIndex: Int, client: (any IMKTextInput)?) -> Bool {
        let sum = fsmSummary()
        guard !sum.readonly_notice, globalIndex >= 0, globalIndex < sum.candidates_len else {
            return false
        }
        var cv = OtohaFsmCandidateView()
        guard otoha_fsm_candidate_at(fsm, globalIndex, &cv) else { return false }
        let pyKey = OtohaText.strViewToString(cv.learned_pinyin_key)
        let word = OtohaText.strViewToString(cv.learned_word)
        guard !pyKey.isEmpty, !word.isEmpty else { return false }
        guard shared.ensureSynced(forcePoll: true) else { return false }

        let appId = clientBundleId(client)
        guard !isSensitiveInput(), !shared.config.privacyMode, !isExcludedApp(appId) else {
            return false
        }
        let msg: [String: Any] = [
            "type": "forget_learned_entry",
            "pinyin_key": pyKey,
            "word": word,
        ]
        let res: [String: Any]
        switch shared.ipc.roundtripResult(msg, timeoutMs: OtohaIPCClient.defaultSyncTimeoutMs()) {
        case .ok(let dict):
            res = dict
        case .timedOut, .disconnected:
            shared.onDisconnect()
            return false
        }
        if (res["ok"] as? Bool) == true {
            otoha_fsm_on_forget_succeeded(fsm)
            composeAndRender(client: client, isCycleOrHint: false)
            return true
        }
        return false
    }

    func showNotice(label: String, comment: String, client: (any IMKTextInput)?) {
        cancelHintTimer()
        label.withCString { lPtr in
            comment.withCString { cPtr in
                otoha_fsm_apply_readonly_notice(fsm, lPtr, label.utf8.count, cPtr, comment.utf8.count)
            }
        }
        renderPanel(client: client)
    }

    func renderPanel(client: (any IMKTextInput)?) {
        let sum = fsmSummary()
        guard sum.is_composing else {
            clearMarkedText(client: client)
            if shared.activeController === self || shared.activeController == nil {
                shared.panel.hide()
            }
            return
        }

        let raw = OtohaText.strViewToString(otoha_fsm_raw_view(fsm))
        let confirmed = OtohaText.strViewToString(otoha_fsm_confirmed_view(fsm))
        let displayPreedit = OtohaText.strViewToString(otoha_fsm_display_preedit_view(fsm))

        let clampedSegStart = min(sum.seg_start, raw.utf8.count)
        let rawTail = String(raw[raw.utf8.index(raw.utf8.startIndex, offsetBy: clampedSegStart)...])
        let clampedCursor = min(max(sum.cursor, clampedSegStart), raw.utf8.count)
        let preeditMapped = OtohaText.computePreeditDisplayAndCursor(
            tail: rawTail,
            displayTail: displayPreedit,
            relCursorUtf8: clampedCursor - clampedSegStart
        )
        let tail = preeditMapped.text
        let inline = shared.config.inlinePreedit

        // 行内预编辑模式在宿主内展示带下划线的编码；非行内模式仅保留最小占位或已确认前缀以固定候选窗位置
        if let client = client {
            let markedStr: String
            let caretLoc: Int
            if inline {
                markedStr = confirmed + tail
                caretLoc = (confirmed as NSString).length
                    + OtohaText.utf16LengthForUtf8Prefix(tail, byteLimit: preeditMapped.cursorUtf8)
            } else {
                // 非行内模式写入零宽空格 U+200B 作为非空标记文本：既避免可见空格导致光标抖动，
                // 又能确保微信（Qt6）/ Electron / 终端等宿主维持活跃组合态，不漏出原始拼音字母。
                markedStr = confirmed.isEmpty ? "\u{200B}" : confirmed
                caretLoc = (markedStr as NSString).length
            }
            let attr = NSAttributedString(
                string: markedStr,
                attributes: [
                    .underlineStyle: inline ? NSUnderlineStyle.single.rawValue : 0,
                    .markedClauseSegment: 0,
                ]
            )
            client.setMarkedText(
                attr,
                selectionRange: NSRange(location: caretLoc, length: 0),
                replacementRange: Self.noReplacementRange
            )
            hasMarkedTextInClient = true
        }

        let anchorRect = queryAnchorRect(client: client)
        shared.modeToast.hide()

        // 二维多粒度词组修订矩阵激活态：直接向 Fluent 2 渲染器推送矩阵结构，同时构造经典窗优雅降级快照
        if !sum.readonly_notice && otoha_session_is_matrix_active(fsm) {
            var mi = OtohaMatrixInfo()
            if otoha_session_matrix_info(fsm, &mi), mi.active, mi.col_count > 0 {
                var chunks: [MatrixChunkItem] = []
                chunks.reserveCapacity(mi.chunk_count)
                var activeChunkIdx: Int? = nil
                for i in 0..<mi.chunk_count {
                    var ch = OtohaMatrixChunkView()
                    guard otoha_session_matrix_chunk_at(fsm, i, &ch) else { continue }
                    if mi.col_idx >= ch.col_start && mi.col_idx < ch.col_end {
                        activeChunkIdx = chunks.count
                    }
                    var altWords: [String] = []
                    altWords.reserveCapacity(ch.alt_words_len)
                    for r in 0..<ch.alt_words_len {
                        let w = OtohaText.strViewToString(otoha_session_matrix_chunk_alt_at(fsm, i, r))
                        altWords.append(w)
                    }
                    chunks.append(MatrixChunkItem(
                        colStart: ch.col_start,
                        colEnd: ch.col_end,
                        currentText: OtohaText.strViewToString(ch.current_text),
                        minMargin: ch.min_margin,
                        pinned: ch.pinned,
                        explicitPin: ch.explicit_pin,
                        altWords: altWords
                    ))
                }

                var charCols: [MatrixCharColItem] = []
                charCols.reserveCapacity(mi.col_count)
                for c in 0..<mi.col_count {
                    var col = OtohaMatrixColView()
                    guard otoha_session_matrix_col_at(fsm, c, &col) else { continue }
                    var altChars: [String] = []
                    altChars.reserveCapacity(col.alt_chars_len)
                    for r in 0..<col.alt_chars_len {
                        let ch = OtohaText.strViewToString(otoha_session_matrix_col_alt_at(fsm, c, r))
                        altChars.append(ch)
                    }
                    charCols.append(MatrixCharColItem(
                        colIdx: col.col_idx,
                        currentChar: OtohaText.strViewToString(col.current_char),
                        margin: col.margin,
                        pinned: col.pinned,
                        scrollOffset: col.scroll_offset,
                        altChars: altChars
                    ))
                }

                let matrixSnap = MatrixPanelSnapshot(
                    preeditConfirmed: confirmed,
                    preeditTail: tail,
                    preeditCursorUtf8: preeditMapped.cursorUtf8,
                    showPreeditBar: !inline,
                    ghostPunct: "",
                    lowMarginThreshold: shared.config.chunkLowMarginThreshold,
                    wordRowCount: mi.word_row_count,
                    focusZone: mi.zone,
                    focusColIdx: mi.col_idx,
                    focusRowInZone: mi.row_in_zone,
                    chunks: chunks,
                    charCols: charCols
                )

                // 关闭 Fluent 2 候选框时，经典窗降级展示当前词块/单字列的平铺备选列表
                var fallbackCands: [ComposedCandidate] = []
                var fallbackHighlight = 0
                if let ci = activeChunkIdx, ci < chunks.count {
                    for (r, alt) in chunks[ci].altWords.enumerated() where !alt.isEmpty {
                        if mi.zone == UInt8(OTOHA_MATRIX_ZONE_WORD_ROWS.rawValue) && mi.row_in_zone == r {
                            fallbackHighlight = fallbackCands.count
                        }
                        fallbackCands.append(ComposedCandidate(
                            text: alt,
                            comment: "词",
                            preedit: tail,
                            source: "otoha_alt",
                            start: clampedSegStart,
                            end: raw.utf8.count,
                            underlineBytes: 0
                        ))
                    }
                }
                if mi.col_idx < charCols.count {
                    let col = charCols[mi.col_idx]
                    let visCount = col.altChars.count > col.scrollOffset
                        ? min(4, col.altChars.count - col.scrollOffset)
                        : 0
                    for vr in 0..<visCount {
                        let alt = col.altChars[col.scrollOffset + vr]
                        guard !alt.isEmpty else { continue }
                        if mi.zone == UInt8(OTOHA_MATRIX_ZONE_CHAR_ROWS.rawValue) && mi.row_in_zone == vr {
                            fallbackHighlight = fallbackCands.count
                        }
                        fallbackCands.append(ComposedCandidate(
                            text: alt,
                            comment: "字",
                            preedit: tail,
                            source: "otoha_alt",
                            start: clampedSegStart,
                            end: raw.utf8.count,
                            underlineBytes: 0
                        ))
                    }
                }
                let fallbackSnap = CandidatePanelSnapshot(
                    preeditConfirmed: confirmed,
                    preeditTail: tail,
                    preeditCursorUtf8: preeditMapped.cursorUtf8,
                    showPreeditBar: !inline,
                    candidates: fallbackCands,
                    pageStart: 0,
                    pageSize: max(3, min(fallbackCands.count, 9)),
                    highlightedIndex: fallbackHighlight,
                    totalCount: fallbackCands.count,
                    vertical: true,
                    showUnderline: false,
                    readonlyNotice: false
                )

                shared.panel.updateMatrix(
                    snapshot: matrixSnap,
                    fallbackSnapshot: fallbackSnap,
                    anchorRect: anchorRect
                )
                return
            }
        }

        var cands: [ComposedCandidate] = []
        cands.reserveCapacity(sum.candidates_len)
        for i in 0..<sum.candidates_len {
            var cv = OtohaFsmCandidateView()
            guard otoha_fsm_candidate_at(fsm, i, &cv) else { continue }
            let canon = OtohaText.strViewToString(cv.canonical_text)
            let lk = OtohaText.strViewToString(cv.learned_pinyin_key)
            let lw = OtohaText.strViewToString(cv.learned_word)
            cands.append(ComposedCandidate(
                text: OtohaText.strViewToString(cv.text),
                canonicalText: canon.isEmpty ? nil : canon,
                comment: OtohaText.strViewToString(cv.comment),
                preedit: OtohaText.strViewToString(cv.preedit),
                source: OtohaText.strViewToString(cv.source),
                start: cv.start,
                end: cv.end,
                underlineBytes: cv.underline_bytes,
                learnedPinyinKey: lk.isEmpty ? nil : lk,
                learnedWord: lw.isEmpty ? nil : lw
            ))
        }

        let pageSize = max(3, min(shared.config.candidatePageSize, 9))
        let highlighted = cands.isEmpty ? 0 : min(sum.selected_idx, cands.count - 1)
        let pageStart = (highlighted / pageSize) * pageSize

        let snapshot = CandidatePanelSnapshot(
            preeditConfirmed: confirmed,
            preeditTail: tail,
            preeditCursorUtf8: preeditMapped.cursorUtf8,
            showPreeditBar: !inline,
            candidates: cands,
            pageStart: pageStart,
            pageSize: pageSize,
            highlightedIndex: highlighted,
            totalCount: cands.count,
            vertical: shared.config.candidateNavMode == "vertical",
            showUnderline: shared.config.candidateUnderline,
            readonlyNotice: sum.readonly_notice
        )

        shared.panel.update(snapshot: snapshot, anchorRect: anchorRect)
    }

    func queryAnchorRect(client: (any IMKTextInput)?) -> NSRect {
        guard let client = client else { return .zero }
        var lineRect = NSRect.zero
        _ = client.attributes(forCharacterIndex: 0, lineHeightRectangle: &lineRect)
        if lineRect == .zero {
            let sel = client.selectedRange()
            let idx = (sel.location == NSNotFound) ? 0 : sel.location
            _ = client.attributes(forCharacterIndex: idx, lineHeightRectangle: &lineRect)
        }
        return lineRect
    }

    func scheduleHintTimer(client: (any IMKTextInput)?) {
        cancelHintTimer()
        let sum = fsmSummary()
        guard sum.is_composing, sum.hint_eligible, !sum.hint_revealed, sum.hint_delay_ms > 0, sum.cycle_index == 0 else {
            return
        }
        let targetGen = hintGeneration
        let delaySec = Double(min(max(Int(sum.hint_delay_ms), 1), 2000)) / 1000.0
        hintTimer = Timer.scheduledTimer(withTimeInterval: delaySec, repeats: false) { [weak self] _ in
            guard let self = self, self.hintGeneration == targetGen else { return }
            if otoha_fsm_on_hint_timer_fired(self.fsm) {
                self.composeAndRender(client: self.activeClient ?? self.client(), isCycleOrHint: true)
            }
        }
    }

    func cancelHintTimer() {
        hintTimer?.invalidate()
        hintTimer = nil
        hintGeneration &+= 1
    }
}
