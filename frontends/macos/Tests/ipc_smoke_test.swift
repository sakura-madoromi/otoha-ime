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
