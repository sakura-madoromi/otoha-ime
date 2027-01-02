//! `MemoryBackend` 示例数据集构造器（模型、SAE、扩展包、双拼键位图与瘦身统计）。
//!
//! 将静态夹具与真实业务逻辑分离，保持 `memory_backend.rs` 精炼聚焦，
//! 供无头单元测试与离线界面开发复用。

use crate::data::{
    AppModeRule, DailyTrendPoint, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity,
    DistributionItem, ExtensionPackKind, ExtensionPackSummary, KeyCapMeta, LearnedPhraseEntry,
    ModelSummary, SaePatchSummary, SchemeSummary, StatsRange, StatsSnapshot, StudioConfigSummary,
    StudioSnapshot, UpdaterSnapshot, UserPhraseEntry,
};

pub(super) fn build_online_snapshot() -> StudioSnapshot {
    StudioSnapshot {
        runtime_online: true,
        model_ready: true,
        active_model_id: Some("otoha-zh-q4_k_m".to_owned()),
        available_update_version: None,
        config: StudioConfigSummary {
            app_modes: vec![
                AppModeRule { app_id: "Alacritty".to_owned(), mode: "ascii".to_owned() },
                AppModeRule {
                    app_id: "org.keepassxc.KeePassXC".to_owned(),
                    mode: "privacy_zdr".to_owned(),
                },
            ],
            ..StudioConfigSummary::default()
        },
        models: vec![
            ModelSummary {
                id: "otoha-zh-q4_k_m".to_owned(),
                active: true,
                valid: true,
                compatible: true,
            },
            ModelSummary {
                id: "otoha-zh-lite-q4".to_owned(),
                active: false,
                valid: true,
                compatible: true,
            },
        ],
        sae_patches: vec![
            SaePatchSummary {
                id: "sae-dev-terminology-v1".to_owned(),
                name: "开发者与技术词汇微调".to_owned(),
                target_model_id: "otoha-zh-q4_k_m".to_owned(),
                active: true,
                size_label: "3.8 MiB".to_owned(),
            },
            SaePatchSummary {
                id: "sae-acg-slang-v1".to_owned(),
                name: "日系与社区专有名词".to_owned(),
                target_model_id: "otoha-zh-q4_k_m".to_owned(),
                active: false,
                size_label: "2.4 MiB".to_owned(),
            },
        ],
        packs: vec![
            ExtensionPackSummary {
                id: "olp-zh-core".to_owned(),
                name: "中文基础高频词库".to_owned(),
                kind: ExtensionPackKind::Lexicon,
                version: "2026.12".to_owned(),
                enabled: true,
                entry_count: 68_400,
                order_index: Some(0),
                description: "通用高频中文词库包".to_owned(),
                role: "base".to_owned(),
                size_bytes: 2_400_000,
                valid: true,
                error: None,
                has_tripped_script: false,
            },
            ExtensionPackSummary {
                id: "olp-dev-en-zh".to_owned(),
                name: "编程与运维中英混排词库".to_owned(),
                kind: ExtensionPackKind::Lexicon,
                version: "2026.11".to_owned(),
                enabled: true,
                entry_count: 14_200,
                order_index: Some(1),
                description: "常见开发术语与命令".to_owned(),
                role: "domain".to_owned(),
                size_bytes: 640_000,
                valid: true,
                error: None,
                has_tripped_script: false,
            },
            ExtensionPackSummary {
                id: "orp-punct-smart".to_owned(),
                name: "智能中英文标点与日期宏".to_owned(),
                kind: ExtensionPackKind::Rule,
                version: "1.2.0".to_owned(),
                enabled: true,
                entry_count: 42,
                order_index: Some(0),
                description: "智能标点与日期宏脚本".to_owned(),
                role: String::new(),
                size_bytes: 48_000,
                valid: true,
                error: None,
                has_tripped_script: false,
            },
        ],
        updater: UpdaterSnapshot {
            can_rollback_model: true,
            ..UpdaterSnapshot::default()
        },
        schemes: sample_schemes(),
        user_phrases: vec![
            UserPhraseEntry { code: "otoha".to_owned(), text: "音葉输入法".to_owned(), weight: 100 },
            UserPhraseEntry { code: "mail".to_owned(), text: "dev@otoha.local".to_owned(), weight: 90 },
            UserPhraseEntry { code: "zdr".to_owned(), text: "零数据留存无痕模式".to_owned(), weight: 80 },
        ],
        learned_phrases: vec![
            LearnedPhraseEntry {
                pinyin: "yinye".to_owned(),
                text: "音葉".to_owned(),
                freq: 42,
                last_used: "2027-01-02".to_owned(),
                required_count: 2,
                reject_count: 0,
                origin: "explicit".to_owned(),
                stage: "active".to_owned(),
                updated_at: 1_798_848_000,
            },
            LearnedPhraseEntry {
                pinyin: "tuopan".to_owned(),
                text: "托盘驻留".to_owned(),
                freq: 19,
                last_used: "2027-01-01".to_owned(),
                required_count: 2,
                reject_count: 1,
                origin: "explicit".to_owned(),
                stage: "active".to_owned(),
                updated_at: 1_798_761_600,
            },
        ],
        stats: stats_for_range(StatsRange::Days7),
        diagnostics: DiagnosticReport {
            runtime_version: "0.5.0".to_owned(),
            service_endpoint: "$XDG_RUNTIME_DIR/otoha-runtime.sock".to_owned(),
            checks: vec![
                DiagnosticCheck {
                    id: "runtime_ipc".to_owned(),
                    title: "推理守护进程 Unix Socket".to_owned(),
                    severity: DiagnosticSeverity::Ok,
                    summary: "已连接本地离线守护进程（零网络、零 tokio）".to_owned(),
                    suggestion: None,
                },
                DiagnosticCheck {
                    id: "model_slot".to_owned(),
                    title: "本地模型槽位与完整性校验".to_owned(),
                    severity: DiagnosticSeverity::Ok,
                    summary: "当前激活模型 otoha-zh-q4_k_m 校验通过".to_owned(),
                    suggestion: None,
                },
                DiagnosticCheck {
                    id: "fcitx5_env".to_owned(),
                    title: "Fcitx5 Wayland 输入法前端".to_owned(),
                    severity: DiagnosticSeverity::Warning,
                    summary: "检测到 Wayland 会话，建议确认系统输入法设置已选中 Otoha".to_owned(),
                    suggestion: Some("可在系统设置中确认 Fcitx5 虚拟键盘已启用".to_owned()),
                },
            ],
        },
        ..StudioSnapshot::default()
    }
}

pub(super) fn stats_for_range(range: StatsRange) -> StatsSnapshot {
    let (scale, trend) = match range {
        StatsRange::Today => (
            1_u64,
            vec![
                DailyTrendPoint { label: "09:00".to_owned(), chars: 310 },
                DailyTrendPoint { label: "12:00".to_owned(), chars: 640 },
                DailyTrendPoint { label: "15:00".to_owned(), chars: 920 },
                DailyTrendPoint { label: "18:00".to_owned(), chars: 510 },
            ],
        ),
        StatsRange::Days7 => (
            7_u64,
            vec![
                DailyTrendPoint { label: "12-27".to_owned(), chars: 1_840 },
                DailyTrendPoint { label: "12-28".to_owned(), chars: 2_610 },
                DailyTrendPoint { label: "12-29".to_owned(), chars: 2_190 },
                DailyTrendPoint { label: "12-30".to_owned(), chars: 3_120 },
                DailyTrendPoint { label: "12-31".to_owned(), chars: 2_780 },
                DailyTrendPoint { label: "01-01".to_owned(), chars: 1_950 },
                DailyTrendPoint { label: "01-02".to_owned(), chars: 2_480 },
            ],
        ),
        StatsRange::Days30 => (
            28_u64,
            vec![
                DailyTrendPoint { label: "第1周".to_owned(), chars: 14_200 },
                DailyTrendPoint { label: "第2周".to_owned(), chars: 17_850 },
                DailyTrendPoint { label: "第3周".to_owned(), chars: 16_400 },
                DailyTrendPoint { label: "第4周".to_owned(), chars: 18_920 },
            ],
        ),
        StatsRange::All => (
            90_u64,
            vec![
                DailyTrendPoint { label: "10月".to_owned(), chars: 48_500 },
                DailyTrendPoint { label: "11月".to_owned(), chars: 61_200 },
                DailyTrendPoint { label: "12月".to_owned(), chars: 67_370 },
                DailyTrendPoint { label: "01月".to_owned(), chars: 14_430 },
            ],
        ),
    };
    let total_chars = 2_380 * scale;
    let total_keystrokes = 4_920 * scale;
    StatsSnapshot {
        range,
        total_chars,
        total_keystrokes,
        chars_per_keystroke: total_chars as f32 / total_keystrokes.max(1) as f32,
        top1_hit_rate: 0.894,
        avg_latency_ms: 8.6,
        trend,
        model_distribution: vec![
            DistributionItem { label: "otoha-zh-q4_k_m".to_owned(), count: 1_920 * scale, ratio: 0.81 },
            DistributionItem { label: "otoha-zh-lite-q4".to_owned(), count: 460 * scale, ratio: 0.19 },
        ],
        source_distribution: vec![
            DistributionItem { label: "神经整句解码".to_owned(), count: 1_760 * scale, ratio: 0.74 },
            DistributionItem { label: "本地自学习".to_owned(), count: 360 * scale, ratio: 0.15 },
            DistributionItem { label: "自定义短语".to_owned(), count: 190 * scale, ratio: 0.08 },
            DistributionItem { label: "基础词库".to_owned(), count: 70 * scale, ratio: 0.03 },
        ],
        cpm: 46.5,
        p95_latency_ms: 14.2,
        stats_paused: false,
    }
}

fn flypy_keymap(sh_key: &str, ch_key: &str, zh_key: &str) -> Vec<KeyCapMeta> {
    let entries: &[(&str, &[&str])] = &[
        ("q", &["iu"]), ("w", &["ei"]), ("e", &["e"]), ("r", &["uan"]), ("t", &["üe"]),
        ("y", &["un"]), ("u", &["u"]), ("i", &["i"]), ("o", &["o", "uo"]), ("p", &["ie"]),
        ("a", &["a"]), ("s", &["iong", "ong"]), ("d", &["ai"]), ("f", &["en"]), ("g", &["eng"]),
        ("h", &["ang"]), ("j", &["an"]), ("k", &["ing", "uai"]), ("l", &["iang", "uang"]),
        ("z", &["ou"]), ("x", &["ia", "ua"]), ("c", &["ao"]), ("v", &["ui", "ü"]),
        ("b", &["in"]), ("n", &["iao"]), ("m", &["ian"]),
    ];
    entries
        .iter()
        .map(|&(k, finals)| {
            let initial = if k == sh_key {
                "sh"
            } else if k == ch_key {
                "ch"
            } else if k == zh_key {
                "zh"
            } else if !matches!(k, "a" | "e" | "i" | "o" | "u" | "v") {
                k
            } else {
                ""
            };
            KeyCapMeta {
                key: k.to_owned(),
                initial: initial.to_owned(),
                finals: finals.iter().map(|s| (*s).to_owned()).collect(),
            }
        })
        .collect()
}

pub(super) fn custom_keymap(sh_key: &str, ch_key: &str, zh_key: &str) -> Vec<KeyCapMeta> {
    flypy_keymap(sh_key, ch_key, zh_key)
}

fn sample_schemes() -> Vec<SchemeSummary> {
    vec![
        SchemeSummary {
            id: "full_pinyin".to_owned(),
            name: "全拼".to_owned(),
            kind: "full_pinyin".to_owned(),
            description: "标准汉语拼音全拼，支持未完音节实时续写与简拼整句。".to_owned(),
            uses_semicolon: false,
            zero_initial_hint: "标准全拼无需零声母引导键。".to_owned(),
            keymap: Vec::new(),
        },
        SchemeSummary {
            id: "flypy".to_owned(),
            name: "小鹤双拼".to_owned(),
            kind: "double_pinyin".to_owned(),
            description: "u=sh、i=ch、v=zh，手感均衡且不占用分号键。".to_owned(),
            uses_semicolon: false,
            zero_initial_hint: "零声母：单字母双写（aa/oo/ee），双字母原样，三字母首字母+韵母键。".to_owned(),
            keymap: flypy_keymap("u", "i", "v"),
        },
        SchemeSummary {
            id: "zrm".to_owned(),
            name: "自然码双拼".to_owned(),
            kind: "double_pinyin".to_owned(),
            description: "经典自然码布局（u=sh、i=ch、v=zh），广泛兼容老习惯。".to_owned(),
            uses_semicolon: false,
            zero_initial_hint: "零声母：单字母双写（aa/oo/ee），双字母原样，三字母首字母+韵母键。".to_owned(),
            keymap: flypy_keymap("u", "i", "v"),
        },
        SchemeSummary {
            id: "mspy".to_owned(),
            name: "微软双拼".to_owned(),
            kind: "double_pinyin".to_owned(),
            description: "Windows 微软拼音默认双拼方案，分号 ; 映射 ing。".to_owned(),
            uses_semicolon: true,
            zero_initial_hint: "零声母：o 引导 + 韵母键（兼容 a/e 开头音节）。".to_owned(),
            keymap: {
                let mut m = flypy_keymap("u", "i", "v");
                m.push(KeyCapMeta {
                    key: ";".to_owned(),
                    initial: String::new(),
                    finals: vec!["ing".to_owned()],
                });
                m
            },
        },
        SchemeSummary {
            id: "custom".to_owned(),
            name: "自定义双拼".to_owned(),
            kind: "double_pinyin".to_owned(),
            description: "可自由调整 sh / ch / zh 声母键位并即时热切生效。".to_owned(),
            uses_semicolon: false,
            zero_initial_hint: "零声母：单字母双写，三字母首字母+韵母键。".to_owned(),
            keymap: flypy_keymap("u", "i", "v"),
        },
    ]
}
