//! `MemoryBackend` 统计报表与双拼方案示例夹具。

use crate::data::{
    DailyPoint, DailyTrendPoint, DistributionItem, HourlyPoint, KeyCapMeta, ModelStatsRow,
    SchemeStatsRow, SchemeSummary, SourceBreakdown, StatsOverview, StatsRange, StatsReport,
    StatsSnapshot,
};

pub(super) fn stats_for_range(range: StatsRange) -> StatsSnapshot {
    let (scale, trend) = match range {
        StatsRange::Today => (
            1_u64,
            vec![DailyTrendPoint { label: "2027-01-02".to_owned(), chars: 2_380 }],
        ),
        StatsRange::Days7 => (
            7_u64,
            vec![
                DailyTrendPoint { label: "2026-12-27".to_owned(), chars: 1_840 },
                DailyTrendPoint { label: "2026-12-28".to_owned(), chars: 2_610 },
                DailyTrendPoint { label: "2026-12-29".to_owned(), chars: 2_190 },
                DailyTrendPoint { label: "2026-12-30".to_owned(), chars: 3_120 },
                DailyTrendPoint { label: "2026-12-31".to_owned(), chars: 2_780 },
                DailyTrendPoint { label: "2027-01-01".to_owned(), chars: 1_950 },
                DailyTrendPoint { label: "2027-01-02".to_owned(), chars: 2_480 },
            ],
        ),
        StatsRange::Days30 => (
            28_u64,
            vec![
                DailyTrendPoint { label: "2026-12-10".to_owned(), chars: 14_200 },
                DailyTrendPoint { label: "2026-12-17".to_owned(), chars: 17_850 },
                DailyTrendPoint { label: "2026-12-24".to_owned(), chars: 16_400 },
                DailyTrendPoint { label: "2027-01-02".to_owned(), chars: 18_920 },
            ],
        ),
        StatsRange::All => (
            90_u64,
            vec![
                DailyTrendPoint { label: "2026-10-15".to_owned(), chars: 48_500 },
                DailyTrendPoint { label: "2026-11-15".to_owned(), chars: 61_200 },
                DailyTrendPoint { label: "2026-12-15".to_owned(), chars: 67_370 },
                DailyTrendPoint { label: "2027-01-02".to_owned(), chars: 14_430 },
            ],
        ),
    };
    let total_chars = 2_380 * scale;
    let total_keystrokes = 4_920 * scale;
    let daily: Vec<DailyPoint> = trend
        .iter()
        .map(|p| DailyPoint {
            day: p.label.clone(),
            chars: p.chars,
            commits: p.chars / 4,
            cpm: 46.5,
            top1_hit_rate_pct: 89.4,
            avg_latency_ms: 8.6,
        })
        .collect();
    let hourly: Vec<HourlyPoint> = (0..24)
        .map(|h| HourlyPoint {
            hour: h,
            chars: if (9..=22).contains(&h) { 120 * scale } else { 10 * scale },
            commits: if (9..=22).contains(&h) { 30 * scale } else { 2 * scale },
        })
        .collect();
    let report = StatsReport {
        range: range.as_key().to_owned(),
        overview: StatsOverview {
            commits_total: 620 * scale,
            chars_total: total_chars,
            syllables_total: total_chars,
            keystrokes_total: total_keystrokes,
            cpm: 46.5,
            kpm: 96.0,
            peak_cpm: 84.0,
            peak_kpm: 170.0,
            avg_code_length: 2.07,
            top1_hit_rate_pct: 89.4,
            neural_assist_rate_pct: 94.2,
            avg_latency_ms: 8.6,
            p50_latency_ms: 7.4,
            p90_latency_ms: 12.1,
            p95_latency_ms: 14.2,
            p99_latency_ms: 21.5,
            active_days: scale.min(30),
            streak_days: scale.min(7),
            ..StatsOverview::default()
        },
        sources: SourceBreakdown {
            otoha_top1: 1_760 * scale,
            otoha_alt: 180 * scale,
            otoha_word: 180 * scale,
            user_phrase: 190 * scale,
            utility: 20 * scale,
            rime_fallback: 50 * scale,
        },
        latency_histogram: [5, 18, 42, 65, 50, 30, 12, 6, 3, 2, 1, 0],
        margin_histogram: [4, 8, 12, 24, 48, 60, 42, 28],
        length_histogram: [40, 120, 95, 180, 130, 55],
        daily,
        hourly,
        models: vec![ModelStatsRow {
            model_id: "otoha-zh-q4_k_m".to_owned(),
            commits: 520 * scale,
            chars: 1_920 * scale,
            top1_hit_rate_pct: 90.2,
            neural_assist_rate_pct: 95.0,
            avg_margin: 1.65,
            p50_latency_ms: 7.2,
            p95_latency_ms: 13.8,
        }],
        schemes: vec![SchemeStatsRow {
            scheme: "flypy".to_owned(),
            commits: 620 * scale,
            chars: total_chars,
            cpm: 46.5,
            kpm: 96.0,
            avg_code_length: 2.07,
            top1_hit_rate_pct: 89.4,
        }],
    };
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
        report,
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

pub(super) fn sample_schemes() -> Vec<SchemeSummary> {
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
            id: "jiajia".to_owned(),
            name: "拼音加加双拼".to_owned(),
            kind: "double_pinyin".to_owned(),
            description: "经典拼音加加布局。".to_owned(),
            uses_semicolon: false,
            zero_initial_hint: "零声母：o 引导或单韵母直出。".to_owned(),
            keymap: flypy_keymap("u", "v", "v"),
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
