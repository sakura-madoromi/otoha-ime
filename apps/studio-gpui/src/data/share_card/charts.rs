//! 分享卡片 SVG 内嵌图表片段渲染（每日趋势柱图、24 小时节律柱图、竖版来源构成条）。

use std::fmt::Write as _;

use super::palette::{FONT_MONO, FONT_SANS, Palette, esc, fmt_int_u64, is_iso_day};
use crate::data::models::{DailyPoint, HourlyPoint, SourceBreakdown};

/// 渲染每日字数柱状趋势图（取最近最多 `max_bars` 天）。
pub(super) fn render_daily_chart(
    daily: &[DailyPoint],
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    max_bars: usize,
    p: &Palette,
) -> String {
    let mut sorted: Vec<&DailyPoint> = daily.iter().filter(|d| is_iso_day(&d.day)).collect();
    sorted.sort_by(|a, b| a.day.cmp(&b.day));
    let slice = &sorted[sorted.len().saturating_sub(max_bars)..];

    let pad_x = 22.0;
    let header_y = y + 26.0;
    let plot_top = y + 46.0;
    let plot_bottom = y + h - 28.0;
    let plot_h = (plot_bottom - plot_top).max(24.0);
    let plot_w = w - pad_x * 2.0;

    if slice.is_empty() {
        return format!(
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="14" fill="{sub}" stroke="{bs}" stroke-width="1"/>
    <text x="{hx}" y="{header_y}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{sec}">每日输入字数趋势</text>
    <text x="{cx}" y="{cy}" text-anchor="middle" font-family="{FONT_SANS}" font-size="13" fill="{muted}">暂无多日趋势数据</text>"#,
            sub = p.bg_sub_card,
            bs = p.border_subtle,
            hx = x + pad_x,
            sec = p.text_secondary,
            cx = x + w / 2.0,
            cy = y + h / 2.0 + 12.0,
            muted = p.text_muted,
        );
    }

    let (mut peak_idx, mut peak_val) = (0usize, 0u64);
    for (idx, d) in slice.iter().enumerate() {
        if d.chars > peak_val {
            peak_val = d.chars;
            peak_idx = idx;
        }
    }
    let max_val = peak_val.max(1) as f64;
    let peak_badge = format!("单日最高 {} · {} 字", &slice[peak_idx].day[5..], fmt_int_u64(peak_val));

    let n = slice.len();
    let gap = if n > 20 { 5.0 } else if n > 10 { 8.0 } else { 12.0 };
    let bar_w = ((plot_w - gap * (n.saturating_sub(1) as f64)) / (n as f64)).clamp(4.0, 34.0);
    let total_w = bar_w * (n as f64) + gap * (n.saturating_sub(1) as f64);
    let start_x = x + pad_x + (plot_w - total_w) / 2.0;
    let step_label = if n <= 7 { 1 } else if n <= 14 { 2 } else { n.div_ceil(6) };

    let (mut bars, mut labels) = (String::new(), String::new());
    for (i, d) in slice.iter().enumerate() {
        let bh = if d.chars > 0 { ((d.chars as f64 / max_val) * plot_h).round().max(4.0) } else { 2.0 };
        let bx = start_x + (i as f64) * (bar_w + gap);
        let by = plot_bottom - bh;
        let fill = if i == peak_idx && d.chars > 0 { p.primary } else { "url(#otohaBarGrad)" };
        let opacity = if d.chars > 0 { if i == peak_idx { "1" } else { "0.78" } } else { "0.25" };
        let rx = (bar_w / 2.0).min(4.0);
        let _ = writeln!(bars, r#"<rect x="{bx:.1}" y="{by:.1}" width="{bar_w:.1}" height="{bh:.0}" rx="{rx:.1}" fill="{fill}" fill-opacity="{opacity}"/>"#);
        if i == 0 || i == n - 1 || i % step_label == 0 {
            let _ = writeln!(
                labels,
                r#"<text x="{lx:.1}" y="{ly}" text-anchor="middle" font-family="{FONT_MONO}" font-size="11" fill="{muted}">{day}</text>"#,
                lx = bx + bar_w / 2.0,
                ly = y + h - 10.0,
                muted = p.text_muted,
                day = esc(&d.day[5..]),
            );
        }
    }

    let mid_y = plot_top + plot_h / 2.0;
    format!(
        r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="14" fill="{sub}" stroke="{bs}" stroke-width="1"/>
    <text x="{hx}" y="{header_y}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{sec}">每日输入字数趋势（{n} 天）</text>
    <text x="{rx}" y="{header_y}" text-anchor="end" font-family="{FONT_MONO}" font-size="12" font-weight="600" fill="{pri}">{badge}</text>
    <line x1="{hx}" y1="{plot_bottom}" x2="{rx}" y2="{plot_bottom}" stroke="{bdr}" stroke-width="1"/>
    <line x1="{hx}" y1="{mid_y:.1}" x2="{rx}" y2="{mid_y:.1}" stroke="{bs}" stroke-width="1" stroke-dasharray="3 4"/>
    {bars}{labels}"#,
        sub = p.bg_sub_card,
        bs = p.border_subtle,
        hx = x + pad_x,
        rx = x + w - pad_x,
        sec = p.text_secondary,
        pri = p.primary,
        badge = esc(&peak_badge),
        bdr = p.border,
    )
}

/// 渲染 24 小时活跃节律柱状图。
pub(super) fn render_hourly_chart(
    hourly: &[HourlyPoint],
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    p: &Palette,
) -> String {
    let pad_x = 22.0;
    let header_y = y + 26.0;
    let plot_top = y + 46.0;
    let plot_bottom = y + h - 28.0;
    let plot_h = (plot_bottom - plot_top).max(24.0);
    let plot_w = w - pad_x * 2.0;

    let mut buckets = [0u64; 24];
    for pt in hourly {
        if (pt.hour as usize) < 24 {
            buckets[pt.hour as usize] = buckets[pt.hour as usize].saturating_add(pt.chars);
        }
    }
    let (mut peak_hour, mut peak_val) = (0usize, 0u64);
    for (idx, &v) in buckets.iter().enumerate() {
        if v > peak_val {
            peak_val = v;
            peak_hour = idx;
        }
    }
    let max_val = peak_val.max(1) as f64;
    let peak_text = if peak_val > 0 {
        format!("最活跃 {peak_hour:02}:00 · {} 字", fmt_int_u64(peak_val))
    } else {
        "暂无时段记录".to_owned()
    };

    let gap = 6.0;
    let bar_w = (plot_w - gap * 23.0) / 24.0;
    let (mut bars, mut ticks) = (String::new(), String::new());
    for (hr, &v) in buckets.iter().enumerate() {
        let bx = x + pad_x + (hr as f64) * (bar_w + gap);
        let bh = if v > 0 { ((v as f64 / max_val) * plot_h).round().max(4.0) } else { 2.0 };
        let by = plot_bottom - bh;
        let fill = if hr == peak_hour && v > 0 { p.primary } else { "url(#otohaBarGrad)" };
        let opacity = if v > 0 { if hr == peak_hour { "1" } else { "0.72" } } else { "0.24" };
        let rx = (bar_w / 2.0).min(4.0);
        let _ = writeln!(bars, r#"<rect x="{bx:.1}" y="{by:.1}" width="{bar_w:.1}" height="{bh:.0}" rx="{rx:.1}" fill="{fill}" fill-opacity="{opacity}"/>"#);
        if matches!(hr, 0 | 6 | 12 | 18 | 23) {
            let _ = writeln!(
                ticks,
                r#"<text x="{tx:.1}" y="{ty}" text-anchor="middle" font-family="{FONT_MONO}" font-size="11" fill="{muted}">{hr:02}h</text>"#,
                tx = bx + bar_w / 2.0,
                ty = y + h - 10.0,
                muted = p.text_muted,
            );
        }
    }

    format!(
        r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="14" fill="{sub}" stroke="{bs}" stroke-width="1"/>
    <text x="{hx}" y="{header_y}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{sec}">24 小时打字节律分布</text>
    <text x="{rx}" y="{header_y}" text-anchor="end" font-family="{FONT_MONO}" font-size="12" font-weight="600" fill="{pri}">{pt}</text>
    <line x1="{hx}" y1="{plot_bottom}" x2="{rx}" y2="{plot_bottom}" stroke="{bdr}" stroke-width="1"/>
    {bars}{ticks}"#,
        sub = p.bg_sub_card,
        bs = p.border_subtle,
        hx = x + pad_x,
        rx = x + w - pad_x,
        sec = p.text_secondary,
        pri = p.primary,
        pt = esc(&peak_text),
        bdr = p.border,
    )
}

/// 渲染竖版海报底部的 4 分组上屏来源构成条。
pub(super) fn render_source_breakdown(
    sources: &SourceBreakdown,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    p: &Palette,
) -> String {
    let pad_x = 22.0;
    let groups = [
        ("神经首选", sources.otoha_top1, p.primary),
        ("备选与前缀", sources.otoha_alt.saturating_add(sources.otoha_word), p.indigo),
        ("短语与工具", sources.user_phrase.saturating_add(sources.utility), p.amber),
        ("词库直出", sources.rime_fallback, p.text_muted),
    ];
    let total: u64 = groups.iter().map(|(_, c, _)| *c).sum();
    let bar_x = x + pad_x;
    let bar_y = y + 44.0;
    let bar_w = w - pad_x * 2.0;
    let bar_h = 14.0;

    let mut segs = String::new();
    let mut cursor = bar_x;
    if total > 0 {
        for (idx, &(_, count, color)) in groups.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let seg_w = if idx == groups.len() - 1 {
                (bar_x + bar_w - cursor).max(2.0)
            } else {
                (count as f64 / total as f64) * bar_w
            };
            let _ = writeln!(segs, r#"<rect x="{cursor:.1}" y="{bar_y}" width="{sw:.1}" height="{bar_h}" fill="{color}"/>"#, sw = seg_w.max(2.0));
            cursor += seg_w;
        }
    } else {
        let _ = writeln!(segs, r#"<rect x="{bar_x}" y="{bar_y}" width="{bar_w}" height="{bar_h}" fill="{bm}"/>"#, bm = p.bar_muted);
    }

    let col_w = bar_w / 4.0;
    let mut legends = String::new();
    for (i, &(label, count, color)) in groups.iter().enumerate() {
        let lx = bar_x + (i as f64) * col_w;
        let ly = bar_y + 38.0;
        let pct = if total > 0 { (count as f64 / total as f64) * 100.0 } else { 0.0 };
        let _ = writeln!(
            legends,
            r#"<g><circle cx="{cx:.1}" cy="{cy}" r="4.5" fill="{color}"/><text x="{tx:.1}" y="{ly}" font-family="{FONT_SANS}" font-size="12" fill="{sec}">{lbl}</text><text x="{tx:.1}" y="{py}" font-family="{FONT_MONO}" font-size="13" font-weight="700" fill="{txt}">{pct:.1}%</text></g>"#,
            cx = lx + 5.0,
            cy = ly - 4.0,
            tx = lx + 15.0,
            sec = p.text_secondary,
            lbl = esc(label),
            py = ly + 19.0,
            txt = p.text,
        );
    }

    format!(
        r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="14" fill="{sub}" stroke="{bs}" stroke-width="1"/>
    <text x="{bar_x}" y="{ty}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{sec}">上屏来源构成</text>
    <text x="{rx}" y="{ty}" text-anchor="end" font-family="{FONT_MONO}" font-size="12" fill="{muted}">共 {tot} 次上屏</text>
    <clipPath id="otohaSourceBarClip"><rect x="{bar_x}" y="{bar_y}" width="{bar_w}" height="{bar_h}" rx="7"/></clipPath>
    <g clip-path="url(#otohaSourceBarClip)">{segs}</g>
    {legends}"#,
        sub = p.bg_sub_card,
        bs = p.border_subtle,
        ty = y + 26.0,
        sec = p.text_secondary,
        rx = x + w - pad_x,
        muted = p.text_muted,
        tot = fmt_int_u64(total),
    )
}
