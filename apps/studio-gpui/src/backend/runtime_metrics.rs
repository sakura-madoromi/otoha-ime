//! 离线守护进程统计报表（`StatsReport`）与自学习词条（`LearnedEntry`）解析器。
//!
//! 从 `backend::runtime_parse` 拆出以维持单文件体量 ≤ 350 行；
//! 字段名与 `otoha-protocol` / `otoha-storage` 真实 JSON 协议严格对齐。

use serde_json::Value;

use super::runtime_parse::str_field;
use crate::state::{DailyTrendPoint, DistributionItem, LearnedPhraseEntry, StatsRange, StatsSnapshot};

/// 解析守护进程 `list_learned_entries` RPC 响应或裸数组。
pub(super) fn parse_learned_entries(val: &Value) -> Vec<LearnedPhraseEntry> {
    let arr = val["entries"].as_array().or_else(|| val.as_array());
    arr.map(|items| {
        items
            .iter()
            .filter_map(|e| {
                let updated_at = e["updated_at"].as_i64().unwrap_or(0);
                let explicit = e["explicit_count"].as_u64().unwrap_or(0);
                Some(LearnedPhraseEntry {
                    pinyin: e["pinyin_key"].as_str()?.to_owned(),
                    text: e["word"].as_str()?.to_owned(),
                    freq: explicit.min(u32::MAX as u64) as u32,
                    last_used: format_unix_day(updated_at),
                    required_count: e["required_count"].as_u64().unwrap_or(0).min(u32::MAX as u64)
                        as u32,
                    reject_count: e["reject_count"].as_u64().unwrap_or(0).min(u32::MAX as u64)
                        as u32,
                    origin: str_field(e, "origin"),
                    stage: str_field(e, "stage"),
                    updated_at,
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// 解析守护进程 `get_stats` RPC 响应（支持外层 `{ "report": ... }` 包裹或裸报表）。
pub(super) fn parse_stats_report(val: &Value, range: StatsRange) -> StatsSnapshot {
    let report = if val.get("report").is_some() { &val["report"] } else { val };
    let overview = &report["overview"];
    let total_chars = overview["chars_total"].as_u64().unwrap_or(0);
    let total_keystrokes = overview["keystrokes_total"].as_u64().unwrap_or(0);
    let top1_hit_rate =
        (overview["top1_hit_rate_pct"].as_f64().unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
    let avg_latency_ms = overview["avg_latency_ms"].as_f64().unwrap_or(0.0) as f32;
    let cpm = overview["cpm"].as_f64().unwrap_or(0.0) as f32;
    let p95_latency_ms = overview["p95_latency_ms"].as_f64().unwrap_or(0.0) as f32;

    let trend = report["daily"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    Some(DailyTrendPoint {
                        label: p["day"].as_str()?.to_owned(),
                        chars: p["chars"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let model_rows: Vec<(String, u64)> = report["models"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    Some((m["model_id"].as_str()?.to_owned(), m["chars"].as_u64().unwrap_or(0)))
                })
                .collect()
        })
        .unwrap_or_default();

    let sources = &report["sources"];
    let source_rows: Vec<(String, u64)> = [
        ("otoha_top1", "神经整句首选"),
        ("otoha_alt", "神经整句次选"),
        ("otoha_word", "神经候选词"),
        ("user_phrase", "自定义短语"),
        ("utility", "快捷工具"),
        ("rime_fallback", "基础词库"),
    ]
    .into_iter()
    .filter_map(|(key, label)| {
        let count = sources[key].as_u64().unwrap_or(0);
        (count > 0).then(|| (label.to_owned(), count))
    })
    .collect();

    StatsSnapshot {
        range,
        total_chars,
        total_keystrokes,
        chars_per_keystroke: if total_keystrokes > 0 {
            total_chars as f32 / total_keystrokes as f32
        } else {
            0.0
        },
        top1_hit_rate,
        avg_latency_ms,
        trend,
        model_distribution: to_distribution(model_rows),
        source_distribution: to_distribution(source_rows),
        cpm,
        p95_latency_ms,
        stats_paused: false,
    }
}

fn to_distribution(rows: Vec<(String, u64)>) -> Vec<DistributionItem> {
    let total: u64 = rows.iter().map(|(_, c)| *c).sum();
    if total == 0 {
        return Vec::new();
    }
    rows.into_iter()
        .map(|(label, count)| DistributionItem {
            label,
            count,
            ratio: count as f32 / total as f32,
        })
        .collect()
}

fn format_unix_day(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "-".to_owned();
    }
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
