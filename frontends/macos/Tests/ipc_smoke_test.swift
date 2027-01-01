// Otoha macOS Swift IPC 与文本逻辑冒烟测试（对接真实 otoha-runtime 守护进程）。
//
// 许可证：GPL-3.0-or-later

import Foundation

@main
struct OtohaMacOSSmokeTest {
    static func assertEqual<T: Equatable>(_ a: T, _ b: T, _ msg: String) {
        if a != b {
            fputs("ASSERTION FAILED: \(msg) (got \(a), expected \(b))\n", stderr)
            exit(1)
        }
    }

    static func assertTrue(_ cond: Bool, _ msg: String) {
        if !cond {
            fputs("ASSERTION FAILED: \(msg)\n", stderr)
            exit(1)
        }
    }

    static func main() {
        // 1. 纯逻辑单测：标点交替引号、UTF-8 前缀下划线截断、工具字符与方案名
        var dq = false
        var sq = false
        assertEqual(OtohaText.mapPunctuation("\"", doubleQuoteOpen: &dq, singleQuoteOpen: &sq), "“", "左双引号")
        assertEqual(OtohaText.mapPunctuation("\"", doubleQuoteOpen: &dq, singleQuoteOpen: &sq), "”", "右双引号")
        assertEqual(OtohaText.mapPunctuation("'", doubleQuoteOpen: &dq, singleQuoteOpen: &sq), "‘", "左单引号")
        assertEqual(OtohaText.mapPunctuation("'", doubleQuoteOpen: &dq, singleQuoteOpen: &sq), "’", "右单引号")
        assertEqual(OtohaText.mapPunctuation("{", doubleQuoteOpen: &dq, singleQuoteOpen: &sq), "「", "左单直角引号")
        assertEqual(OtohaText.mapPunctuation("}", doubleQuoteOpen: &dq, singleQuoteOpen: &sq), "」", "右单直角引号")
        assertEqual(OtohaText.mapPunctuation("{", doubleQuoteOpen: &dq, singleQuoteOpen: &sq, bracePunctMode: 1), "『", "左双直角引号")
        assertEqual(OtohaText.mapPunctuation("}", doubleQuoteOpen: &dq, singleQuoteOpen: &sq, bracePunctMode: 1), "』", "右双直角引号")
        assertEqual(OtohaText.mapPunctuation("{", doubleQuoteOpen: &dq, singleQuoteOpen: &sq, bracePunctMode: 2), nil, "半角花括号透传")
        assertTrue(OtohaText.isEqSymbolPanel("=fh"), "符号面板识别")
        assertTrue(!OtohaText.isEqSymbolPanel("=100km>mi"), "非符号面板区分")
        assertEqual(OtohaText.firstChar("音羽输入法"), "音", "以词定字首字")
        assertEqual(OtohaText.lastChar("音羽输入法"), "法", "以词定字末字")
        assertEqual(OtohaText.utf16LengthForUtf8Prefix("你好世界", byteLimit: 6), 2, "UTF-8 6 字节对应前 2 个汉字")
        assertEqual(OtohaText.utf16LengthForUtf8Prefix("你好世界", byteLimit: 7), 2, "非边界截断安全向下对齐")
        assertTrue(OtohaText.hasAnyHanzi("hello音"), "检测汉字")
        assertTrue(!OtohaText.hasAnyHanzi("hello123"), "纯 ASCII 不含汉字")

        // 1.5 预编辑视觉光标映射（全拼撇号精确映射 + 双拼展开中部编辑回退原码）与跨进程通知冷却判重
        let fullMapped = OtohaText.computePreeditDisplayAndCursor(
            tail: "wshizgr",
            displayTail: "w'shi'z'g'r",
            relCursorUtf8: 4
        )
        assertEqual(fullMapped.text, "w'shi'z'g'r", "全拼中部编辑保留撇号")
        assertEqual(fullMapped.cursorUtf8, 5, "全拼中部光标跳过撇号落在 w'shi| 位置")

        let dpMid = OtohaText.computePreeditDisplayAndCursor(
            tail: "jbtm",
            displayTail: "jin'tian",
            relCursorUtf8: 3
        )
        assertEqual(dpMid.text, "jbtm", "双拼中部编辑自动回退原码串")
        assertEqual(dpMid.cursorUtf8, 3, "双拼中部光标准确落在 jbt|m")

        let dpEnd = OtohaText.computePreeditDisplayAndCursor(
            tail: "jbtm",
            displayTail: "jin'tian",
            relCursorUtf8: 4
        )
        assertEqual(dpEnd.text, "jin'tian", "双拼末尾光标保留展开全拼")
        assertEqual(dpEnd.cursorUtf8, 8, "双拼末尾光标落在末尾")

        var cfgCheck = LiveConfig()
        cfgCheck.apply(json: [
            "excluded_apps": ["keepassxc"],
            "stats_excluded_apps": ["wechat"],
            "double_pinyin_preedit_mode": "compact",
            "chunk_grid_enabled": true,
            "chunk_grid_trigger_key": "ctrl_down",
            "chunk_repredict_mode": "explicit",
            "chunk_low_margin_threshold": 0.42,
            "auto_punct_enabled": true,
            "auto_punct_commit_key": "shift_space",
            "model_supports_auto_punct": true,
            "scheme_uses_semicolon": true,
        ])
        assertTrue(cfgCheck.excludedApps.contains("keepassxc"), "隐私直通应用解码")
        assertTrue(cfgCheck.statsExcludedApps.contains("wechat"), "仅排除统计应用解码")
        assertEqual(cfgCheck.doublePinyinPreeditMode, "compact", "双拼紧凑预编辑配置解码")
        assertEqual(cfgCheck.chunkRepredictMode, "explicit", "矩阵重预测模式解码")
        assertTrue(abs(cfgCheck.chunkLowMarginThreshold - 0.42) < 0.001, "矩阵低置信阈值解码")
        assertTrue(OtohaText.appIdMatches("Terminal", "com.apple.Terminal"), "Bundle ID 末段匹配")
        assertTrue(OtohaText.appIdMatches("windowsterminal", "WindowsTerminal.exe"), ".exe 归一化匹配")
        assertTrue(!OtohaText.appIdMatches("Terminal", "com.apple.Notes"), "非匹配应用返回 false")

        // 1.8 SessionFsm C99 ABI 与双拼分号奇偶位 / 二维修订矩阵配置往返校验
        guard let fsm = otoha_fsm_new() else {
            fputs("ASSERTION FAILED: otoha_fsm_new 返回 nil\n", stderr)
            exit(1)
        }
        defer { otoha_fsm_free(fsm) }
        var mcfg = cfgCheck.buildMatrixConfig()
        otoha_session_set_matrix_config(fsm, &mcfg)
        var readMcfg = OtohaMatrixConfig()
        assertTrue(otoha_session_get_matrix_config(fsm, &readMcfg), "读取矩阵配置成功")
        assertEqual(readMcfg.chunk_grid_enabled, true, "矩阵开关透传一致")
        assertEqual(readMcfg.chunk_repredict_mode, UInt8(OTOHA_MATRIX_REPREDICT_EXPLICIT.rawValue), "矩阵重预测模式一致")
        assertEqual(readMcfg.auto_punct_enabled, true, "自动标点开关受模型能力门控开启")
        assertEqual(readMcfg.auto_punct_commit_key, UInt8(OTOHA_AUTO_PUNCT_KEY_SHIFT_SPACE.rawValue), "自动标点热键一致")

        var fcfg = cfgCheck.buildFsmConfig()
        let keyK = OtohaFsmKeyEvent(key: UInt8(OTOHA_FSM_KEY_ASCII.rawValue), ascii_ch: UInt8(ascii: "k"), mods: 0, now_us: 1)
        let outK = otoha_fsm_on_key(fsm, keyK, &fcfg)
        assertTrue(outK.consumed && outK.need_compose, "SessionFsm 接收首字母 k")
        let keySemi = OtohaFsmKeyEvent(key: UInt8(OTOHA_FSM_KEY_ASCII.rawValue), ascii_ch: UInt8(ascii: ";"), mods: 0, now_us: 2)
        let outSemi = otoha_fsm_on_key(fsm, keySemi, &fcfg)
        assertTrue(outSemi.consumed && outSemi.need_compose, "双拼奇数声母位后分号作为韵母插入")
        assertEqual(OtohaText.strViewToString(otoha_fsm_raw_view(fsm)), "k;", "双拼原码为 k;")

        // 1.9 二维修订矩阵全链路：应用候选响应 -> Ctrl+Down 触发展开 -> 灌入载荷 -> 光栅渲染与点击交互
        let candText = "你好"
        let candPreedit = "k;"
        let candSource = "otoha_top1"
        candText.withCString { tPtr in
            candPreedit.withCString { pPtr in
                candSource.withCString { sPtr in
                    let inputs = [OtohaFsmCandidateInput(
                        text: tPtr,
                        text_len: candText.utf8.count,
                        canonical_text: nil,
                        canonical_text_len: 0,
                        comment: nil,
                        comment_len: 0,
                        preedit: pPtr,
                        preedit_len: candPreedit.utf8.count,
                        source: sPtr,
                        source_len: candSource.utf8.count,
                        start: 0,
                        end: 2,
                        underline_bytes: 0,
                        learned_pinyin_key: nil,
                        learned_pinyin_key_len: 0,
                        learned_word: nil,
                        learned_word_len: 0
                    )]
                    inputs.withUnsafeBufferPointer { inBuf in
                        _ = otoha_fsm_apply_compose_response(
                            fsm, true, pPtr, candPreedit.utf8.count,
                            false, 0, inBuf.baseAddress, inBuf.count,
                            1, false, 400, false, &fcfg
                        )
                    }
                }
            }
        }
        let openEv = OtohaFsmKeyEvent(
            key: UInt8(OTOHA_FSM_KEY_DOWN.rawValue),
            ascii_ch: 0,
            mods: OTOHA_MAC_FSM_MOD_CTRL,
            now_us: 3
        )
        let openOut = otoha_fsm_on_key(fsm, openEv, &fcfg)
        assertTrue(openOut.consumed && openOut.need_compose && otoha_session_want_matrix(fsm), "Ctrl+Down 触发二维矩阵展开并请求矩阵载荷")

        let chunkText = "你好"
        let altWord = "拟好"
        let colChar0 = "你"
        let colAlt0 = "拟"
        let colChar1 = "好"
        let colAlt1 = "号"
        var matrixApplied = false
        chunkText.withCString { ctPtr in
            altWord.withCString { awPtr in
                colChar0.withCString { c0Ptr in
                    colAlt0.withCString { a0Ptr in
                        colChar1.withCString { c1Ptr in
                            colAlt1.withCString { a1Ptr in
                                let awViews = [OtohaStrView(ptr: awPtr, len: altWord.utf8.count)]
                                let a0Views = [OtohaStrView(ptr: a0Ptr, len: colAlt0.utf8.count)]
                                let a1Views = [OtohaStrView(ptr: a1Ptr, len: colAlt1.utf8.count)]
                                awViews.withUnsafeBufferPointer { awBuf in
                                    a0Views.withUnsafeBufferPointer { a0Buf in
                                        a1Views.withUnsafeBufferPointer { a1Buf in
                                            let chunks = [OtohaMatrixChunkInput(
                                                col_start: 0,
                                                col_end: 2,
                                                rel_start: 0,
                                                rel_end: 2,
                                                current_text: ctPtr,
                                                current_text_len: chunkText.utf8.count,
                                                min_margin: 0.2,
                                                pinned: false,
                                                explicit_pin: false,
                                                alt_words: awBuf.baseAddress,
                                                alt_words_len: awBuf.count
                                            )]
                                            let cols = [
                                                OtohaMatrixColInput(
                                                    col_idx: 0,
                                                    rel_start: 0,
                                                    rel_end: 1,
                                                    current_char: c0Ptr,
                                                    current_char_len: colChar0.utf8.count,
                                                    margin: 0.2,
                                                    pinned: false,
                                                    alt_chars: a0Buf.baseAddress,
                                                    alt_chars_len: a0Buf.count
                                                ),
                                                OtohaMatrixColInput(
                                                    col_idx: 1,
                                                    rel_start: 1,
                                                    rel_end: 2,
                                                    current_char: c1Ptr,
                                                    current_char_len: colChar1.utf8.count,
                                                    margin: 0.9,
                                                    pinned: false,
                                                    alt_chars: a1Buf.baseAddress,
                                                    alt_chars_len: a1Buf.count
                                                ),
                                            ]
                                            chunks.withUnsafeBufferPointer { cBuf in
                                                cols.withUnsafeBufferPointer { lBuf in
                                                    matrixApplied = otoha_session_matrix_apply_payload(
                                                        fsm,
                                                        1,
                                                        cBuf.baseAddress,
                                                        cBuf.count,
                                                        lBuf.baseAddress,
                                                        lBuf.count,
                                                        UInt8(OTOHA_MATRIX_ZONE_WORD_ROWS.rawValue),
                                                        0,
                                                        0
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assertTrue(matrixApplied && otoha_session_is_matrix_active(fsm), "二维矩阵载荷灌入并激活")
        var mi = OtohaMatrixInfo()
        assertTrue(otoha_session_matrix_info(fsm, &mi) && mi.chunk_count == 1 && mi.col_count == 2, "二维矩阵元信息一致")

        // 验证 otoha-ui-renderer 二维矩阵光栅渲染与命中/悬停/退场 ABI
        if let renderer = otoha_ui_new() {
            defer { otoha_ui_free(renderer) }
            var ucfg = OtohaUiConfig(
                theme: UInt8(OTOHA_UI_THEME_SAKURA_DARK.rawValue),
                reduced_motion: 0,
                font_size_px: 17.5,
                scale_factor: 2.0,
                max_logical_w: 800
            )
            otoha_ui_set_config(renderer, &ucfg)
            chunkText.withCString { ctPtr in
                altWord.withCString { awPtr in
                    colChar0.withCString { c0Ptr in
                        colAlt0.withCString { a0Ptr in
                            colChar1.withCString { c1Ptr in
                                colAlt1.withCString { a1Ptr in
                                    let awSlices = [OtohaUiUtf8Slice(ptr: awPtr, len: altWord.utf8.count)]
                                    let a0Slices = [OtohaUiUtf8Slice(ptr: a0Ptr, len: colAlt0.utf8.count)]
                                    let a1Slices = [OtohaUiUtf8Slice(ptr: a1Ptr, len: colAlt1.utf8.count)]
                                    awSlices.withUnsafeBufferPointer { awBuf in
                                        a0Slices.withUnsafeBufferPointer { a0Buf in
                                            a1Slices.withUnsafeBufferPointer { a1Buf in
                                                let uiChunks = [OtohaUiMatrixChunk(
                                                    col_start: 0,
                                                    col_end: 2,
                                                    current_text_ptr: ctPtr,
                                                    current_text_len: chunkText.utf8.count,
                                                    min_margin: 0.2,
                                                    pinned: 0,
                                                    explicit_pin: 0,
                                                    alt_words: awBuf.baseAddress,
                                                    alt_word_count: awBuf.count
                                                )]
                                                let uiCols = [
                                                    OtohaUiMatrixCharCol(
                                                        col_idx: 0,
                                                        current_char_ptr: c0Ptr,
                                                        current_char_len: colChar0.utf8.count,
                                                        margin: 0.2,
                                                        pinned: 0,
                                                        scroll_offset: 0,
                                                        alt_chars: a0Buf.baseAddress,
                                                        alt_char_count: a0Buf.count
                                                    ),
                                                    OtohaUiMatrixCharCol(
                                                        col_idx: 1,
                                                        current_char_ptr: c1Ptr,
                                                        current_char_len: colChar1.utf8.count,
                                                        margin: 0.9,
                                                        pinned: 0,
                                                        scroll_offset: 0,
                                                        alt_chars: a1Buf.baseAddress,
                                                        alt_char_count: a1Buf.count
                                                    ),
                                                ]
                                                uiChunks.withUnsafeBufferPointer { cBuf in
                                                    uiCols.withUnsafeBufferPointer { lBuf in
                                                        var mstate = OtohaUiMatrixState(
                                                            preedit_ptr: nil,
                                                            preedit_len: 0,
                                                            preedit_cursor: -1,
                                                            aux_up_ptr: nil,
                                                            aux_up_len: 0,
                                                            ghost_punct_ptr: nil,
                                                            ghost_punct_len: 0,
                                                            chunks: cBuf.baseAddress,
                                                            chunk_count: cBuf.count,
                                                            char_cols: lBuf.baseAddress,
                                                            char_col_count: lBuf.count,
                                                            word_row_count: 1,
                                                            visible_char_rows: 4,
                                                            focus_zone: UInt8(OTOHA_MATRIX_ZONE_WORD_ROWS.rawValue),
                                                            focus_col_idx: 0,
                                                            focus_row_in_zone: 0,
                                                            low_margin_threshold: 0.35,
                                                            visible: 1
                                                        )
                                                        otoha_ui_update_matrix(renderer, &mstate, 100)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let metrics = otoha_ui_measure_matrix(renderer, 100)
            assertTrue(metrics.visible == 1 && metrics.buffer_w > 0 && metrics.buffer_h > 0, "二维矩阵光栅测量有效")
            let stride = Int(metrics.buffer_w) * 4
            var pixels = [UInt8](repeating: 0, count: stride * Int(metrics.buffer_h))
            _ = pixels.withUnsafeMutableBufferPointer { dst in
                otoha_ui_render_matrix_bgra(renderer, 100, dst.baseAddress, metrics.buffer_w, metrics.buffer_h, UInt32(stride))
            }
            assertTrue(pixels.contains(where: { $0 != 0 }), "二维矩阵光栅渲染输出非空像素")
            var hit = otoha_ui_matrix_hit_test(renderer, Float(metrics.logical_w) * 0.5, Float(metrics.logical_h) * 0.5)
            _ = otoha_ui_matrix_set_hover_at(renderer, &hit, 120)
            otoha_ui_set_next_exit_reason(renderer, UInt8(OTOHA_UI_EXIT_COMMIT.rawValue))
        }

        // explicit 模式下点击单元格做本地静态替换（panel_changed）；切回 lock_left_auto 点击左列单字则触发锁左刷右重预测（need_compose）
        let staticClickOut = otoha_session_matrix_click_cell(fsm, UInt8(OTOHA_MATRIX_ZONE_WORD_ROWS.rawValue), 0, 0, false)
        assertTrue(staticClickOut.consumed && (staticClickOut.panel_changed || staticClickOut.need_compose), "explicit 模式点击矩阵词块备选生效")

        var autoMcfg = mcfg
        autoMcfg.chunk_repredict_mode = UInt8(OTOHA_MATRIX_REPREDICT_LOCK_LEFT_AUTO.rawValue)
        otoha_session_set_matrix_config(fsm, &autoMcfg)
        let repredictOut = otoha_session_matrix_click_cell(fsm, UInt8(OTOHA_MATRIX_ZONE_CHAR_ROWS.rawValue), 0, 0, false)
        assertTrue(repredictOut.consumed && repredictOut.need_compose, "lock_left_auto 模式点击左列单字触发锁左刷右重预测")

        // 2. 端到端 IPC 冒烟测试（由命令行传入 --runtime <path> 时执行）
        let args = CommandLine.arguments
        if let idx = args.firstIndex(of: "--runtime"), idx + 1 < args.count {
            let runtimeBin = args[idx + 1]
            let pid = ProcessInfo.processInfo.processIdentifier
            let tmpRoot = "/tmp/otoha-swift-test-\(pid)"
            let sockPath = "/tmp/otoha-swift-\(pid).sock"
            let fm = FileManager.default
            try? fm.removeItem(atPath: tmpRoot)
            try? fm.removeItem(atPath: sockPath)
            try! fm.createDirectory(atPath: "\(tmpRoot)/config", withIntermediateDirectories: true)
            try! fm.createDirectory(atPath: "\(tmpRoot)/data", withIntermediateDirectories: true)
            try! fm.createDirectory(atPath: "\(tmpRoot)/models", withIntermediateDirectories: true)

            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: runtimeBin)
            proc.arguments = ["serve", "--auto", sockPath]
            var env = ProcessInfo.processInfo.environment
            env["XDG_CONFIG_HOME"] = "\(tmpRoot)/config"
            env["XDG_DATA_HOME"] = "\(tmpRoot)/data"
            env["OTOHA_MODELS_DIR"] = "\(tmpRoot)/models"
            env["OTOHA_NO_SYSTEM_MODELS"] = "1"
            proc.environment = env
            proc.standardOutput = FileHandle.nullDevice
            proc.standardError = FileHandle.nullDevice
            try! proc.run()

            defer {
                if proc.isRunning {
                    proc.terminate()
                    proc.waitUntilExit()
                }
                try? fm.removeItem(atPath: tmpRoot)
                try? fm.removeItem(atPath: sockPath)
            }

            let client = OtohaIPCClient(endpoint: sockPath, autoSpawn: false)
            let deadline = ProcessInfo.processInfo.systemUptime + 5.0
            var statusReply: [String: Any]?
            while ProcessInfo.processInfo.systemUptime < deadline {
                if let st = client.roundtrip(["type": "status"], timeoutMs: 300) {
                    statusReply = st
                    break
                }
                usleep(40_000)
            }
            guard let st = statusReply else {
                fputs("ERROR: 等待 otoha-runtime 待机套接字就绪超时\n", stderr)
                exit(1)
            }
            assertTrue(!(st["runtime_version"] as? String ?? "").isEmpty, "runtime_version 非空")
            assertEqual(st["model_ready"] as? Bool, false, "无模型待机态")

            // 拉取配置并应用至 LiveConfig
            let cfgReply = client.roundtrip(["type": "get_config"], timeoutMs: 300)
            assertTrue(cfgReply != nil, "get_config 往返成功")
            var liveCfg = LiveConfig()
            if let cfgObj = cfgReply?["config"] as? [String: Any] {
                liveCfg.apply(json: cfgObj)
            }
            assertEqual(liveCfg.inputScheme, "full_pinyin", "默认方案 full_pinyin")

            // 验证 compose 无模型待机引导响应
            let comp = client.roundtrip([
                "type": "compose",
                "version": 1,
                "session": 1,
                "request": 1,
                "raw": "nihao",
                "full_raw": "nihao",
            ], timeoutMs: 300)
            assertEqual(comp?["error"] as? String, "no_model", "待机态返回 no_model")

            // 验证优雅关闭
            let bye = client.roundtrip(["type": "shutdown"], timeoutMs: 500)
            assertEqual(bye?["ok"] as? Bool, true, "shutdown 成功")
            proc.waitUntilExit()
            assertEqual(proc.terminationStatus, 0, "otoha-runtime 正常退出")
        }

        print("OK: macOS Swift IPC 与文本冒烟测试全部通过")
    }
}
