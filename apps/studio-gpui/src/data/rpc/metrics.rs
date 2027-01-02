//! 离线守护进程统计报表（`StatsReport`）与自学习词条（`LearnedEntry`）解析器。
//!
//! 完整解析 `otoha-storage::stats::report::StatsReport` 的全部 38 项 `StatsOverview`、
//! 6 项 `SourceBreakdown`、3 组直方图（`latency_histogram[12]`、`margin_histogram[8]`、`length_histogram[6]`）、
//! `daily[]`、`hourly[24]`、`models[]`、`schemes[]`，同时填充 `StatsSnapshot` 兼容字段。

use serde_json::Value;

use super::parse::str_field;
use crate::data::{
    DailyTrendPoint, DistributionItem, HourlyPoint, LearnedPhraseEntry, StatsRange, StatsReport,
    StatsSnapshot,
};

/// 解析守护进程 `list_learned_entries` RPC 响应或裸数组。
pub(crate) fn parse_learned_entries(val: &Value) -> Vec<LearnedPhraseEntry> {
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
                    abbr_key: str_field(e, "abbr_key"),
                    last_used_time: format_unix_minute(updated_at),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// 解析守护进程 `get_stats` RPC 响应（支持外层 `{ "report": ... }` 包裹或裸报表），
/// 保留完整 `StatsReport` 并同步填充向后兼容的精简汇总字段。
pub(crate) fn parse_stats_report(val: &Value, range: StatsRange) -> StatsSnapshot {
    let raw_report = if val.get("report").is_some() { &val["report"] } else { val };
    let mut report: StatsReport = serde_json::from_value(raw_report.clone()).unwrap_or_default();
    if report.range.trim().is_empty() {
        report.range = range.as_key().to_owned();
    }
    normalize_hourly_buckets(&mut report);

    let ov = &report.overview;
    let total_chars = ov.chars_total;
    let total_keystrokes = ov.keystrokes_total;
    let top1_hit_rate = (ov.top1_hit_rate_pct / 100.0).clamp(0.0, 1.0) as f32;
    let avg_latency_ms = ov.avg_latency_ms as f32;
    let cpm = ov.cpm as f32;
    let p95_latency_ms = ov.p95_latency_ms as f32;

    let trend: Vec<DailyTrendPoint> = report
        .daily
        .iter()
        .map(|p| DailyTrendPoint {
            label: p.day.clone(),
            chars: p.chars,
        })
        .collect();

    let model_rows: Vec<(String, u64)> = report
        .models
        .iter()
        .map(|m| (m.model_id.clone(), m.chars))
        .collect();

    let s = &report.sources;
    let source_rows: Vec<(String, u64)> = [
        ("神经整句首选", s.otoha_top1),
        ("神经整句次选", s.otoha_alt),
        ("神经候选词", s.otoha_word),
        ("自定义短语", s.user_phrase),
        ("快捷工具", s.utility),
        ("基础词库", s.rime_fallback),
    ]
    .into_iter()
    .filter(|&(_, count)| count > 0)
    .map(|(label, count)| (label.to_owned(), count))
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
        report,
    }
}

fn normalize_hourly_buckets(report: &mut StatsReport) {
    if report.hourly.len() == 24
        && report
            .hourly
            .iter()
            .enumerate()
            .all(|(idx, pt)| pt.hour == idx as u32)
    {
        return;
    }
    let mut buckets = [(0u64, 0u64); 24];
    for pt in &report.hourly {
        if (pt.hour as usize) < 24 {
            let slot = &mut buckets[pt.hour as usize];
            slot.0 = slot.0.saturating_add(pt.chars);
            slot.1 = slot.1.saturating_add(pt.commits);
        }
    }
    report.hourly = (0..24)
        .map(|h| HourlyPoint {
            hour: h as u32,
            chars: buckets[h].0,
            commits: buckets[h].1,
        })
        .collect();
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

fn unix_secs_to_ymd(unix_secs: i64) -> (i64, u64, u64) {
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m, d)
}

fn format_unix_day(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "-".to_owned();
    }
    let (y, m, d) = unix_secs_to_ymd(unix_secs);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 将 Unix 秒时间戳格式化为精确到分钟的 `YYYY-MM-DD HH:MM`。
pub(crate) fn format_unix_minute(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "-".to_owned();
    }
    let (y, m, d) = unix_secs_to_ymd(unix_secs);
    let rem = unix_secs.rem_euclid(86_400);
    let hh = rem / 3_600;
    let mm = (rem % 3_600) / 60;
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}")
}
