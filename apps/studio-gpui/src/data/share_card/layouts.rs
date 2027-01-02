//! 横版（`1200×675`）与竖版（`900×1200`）分享卡片布局渲染器。

use std::fmt::Write as _;

use super::charts::{render_daily_chart, render_hourly_chart, render_source_breakdown};
use super::palette::{FONT_MONO, FONT_SANS, Palette, esc, fmt_int_u64, fmt_pct};
use super::svg::{
    CARD_LANDSCAPE, CARD_PORTRAIT, ShareCardOptions, build_kpi_items, render_footer_tags,
    render_header, render_svg_shell,
};
use crate::data::models::StatsReport;

pub(super) fn render_landscape_card(
    report: &StatsReport,
    opts: &ShareCardOptions,
    p: &Palette,
) -> String {
    let dims = CARD_LANDSCAPE;
    let pad = 64.0;
    let cw = f64::from(dims.width) - pad * 2.0;
    let ov = &report.overview;
    let (hero_gap, hero_y, hero_h) = (20.0, 132.0, 142.0);
    let hero_w = (cw - hero_gap) / 2.0;

    let chars_str = fmt_int_u64(ov.chars_total);
    let chars_meta = format!(
        "连续活跃 {} 天 · 累计 {} 天 · {} 次上屏",
        ov.streak_days,
        ov.active_days,
        fmt_int_u64(ov.commits_total)
    );
    let hit_str = fmt_pct(ov.top1_hit_rate_pct, 1);
    let hit_meta = format!(
        "神经整句辅助 {} · {} 次本地预测",
        fmt_pct(ov.neural_assist_rate_pct, 1),
        fmt_int_u64(ov.predict_calls)
    );

    let (kpi_y, kpi_h, kpi_gap) = (294.0, 92.0, 16.0);
    let kpi_w = (cw - kpi_gap * 3.0) / 4.0;
    let mut kpis = String::new();
    for (idx, item) in build_kpi_items(report).iter().enumerate() {
        let kx = pad + (idx as f64) * (kpi_w + kpi_gap);
        let dx = if item.unit == "%" { "2" } else { "5" };
        let ufont = if matches!(item.unit, "%" | "ms") { FONT_MONO } else { FONT_SANS };
        let _ = writeln!(
            kpis,
            r#"<g><rect x="{kx:.1}" y="{kpi_y}" width="{kpi_w:.1}" height="{kpi_h}" rx="12" fill="{sub}" stroke="{bs}" stroke-width="1"/><text x="{tx:.1}" y="{y1}" font-family="{FONT_SANS}" font-size="12" fill="{muted}">{lbl}</text><text x="{tx:.1}" y="{y2}" font-family="{FONT_MONO}" font-size="23" font-weight="700" fill="{txt}">{val}<tspan dx="{dx}" font-family="{ufont}" font-size="13" font-weight="500" fill="{muted}">{unit}</tspan></text><text x="{tx:.1}" y="{y3}" font-family="{FONT_SANS}" font-size="11.5" fill="{muted}">{s}</text></g>"#,
            sub = p.bg_sub_card,
            bs = p.border_subtle,
            tx = kx + 18.0,
            y1 = kpi_y + 26.0,
            y2 = kpi_y + 56.0,
            y3 = kpi_y + 78.0,
            muted = p.text_muted,
            lbl = esc(item.label),
            txt = p.text,
            val = esc(&item.value),
            unit = esc(item.unit),
            s = esc(&item.sub),
        );
    }

    let chart = if report.range == "today" || report.daily.len() <= 1 {
        render_hourly_chart(&report.hourly, pad, 406.0, cw, 168.0, p)
    } else {
        render_daily_chart(&report.daily, pad, 406.0, cw, 168.0, 30, p)
    };

    let hx2 = pad + hero_w + hero_gap;
    let inner = format!(
        r#"{header}
    <line x1="{pad}" y1="116" x2="{rx}" y2="116" stroke="{bs}" stroke-width="1"/>
    <g>
      <rect x="{pad}" y="{hero_y}" width="{hero_w}" height="{hero_h}" rx="14" fill="{sub}" stroke="{bs}" stroke-width="1"/>
      <text x="{lx1}" y="{hy1}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{sec}">累计输入字数</text>
      <text x="{lx1}" y="{hy2}" font-family="{FONT_MONO}" font-size="50" font-weight="700" fill="{txt}">{cs}<tspan dx="8" font-family="{FONT_SANS}" font-size="18" font-weight="500" fill="{muted}">字</tspan></text>
      <text x="{lx1}" y="{hy3}" font-family="{FONT_SANS}" font-size="12.5" fill="{muted}">{cm}</text>
      <rect x="{hx2}" y="{hero_y}" width="{hero_w}" height="{hero_h}" rx="14" fill="{acc}" stroke="{ba}" stroke-width="1"/>
      <text x="{lx2}" y="{hy1}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{pri}">神经首选命中率（P@1）</text>
      <text x="{lx2}" y="{hy2}" font-family="{FONT_MONO}" font-size="50" font-weight="700" fill="{pri}">{hs}</text>
      <text x="{lx2}" y="{hy3}" font-family="{FONT_SANS}" font-size="12.5" fill="{sec}">{hm}</text>
    </g>
    {kpis}{chart}{footer}"#,
        header = render_header(report, pad, 62.0, cw, p),
        rx = pad + cw,
        bs = p.border_subtle,
        sub = p.bg_sub_card,
        lx1 = pad + 24.0,
        lx2 = hx2 + 24.0,
        hy1 = hero_y + 30.0,
        hy2 = hero_y + 92.0,
        hy3 = hero_y + 122.0,
        sec = p.text_secondary,
        txt = p.text,
        muted = p.text_muted,
        cs = esc(&chars_str),
        cm = esc(&chars_meta),
        acc = p.bg_hero_accent,
        ba = p.border_accent,
        pri = p.primary,
        hs = esc(&hit_str),
        hm = esc(&hit_meta),
        footer = render_footer_tags(report, opts, pad, 616.0, cw, p),
    );
    render_svg_shell(dims.width, dims.height, p, &inner)
}

pub(super) fn render_portrait_card(
    report: &StatsReport,
    opts: &ShareCardOptions,
    p: &Palette,
) -> String {
    let dims = CARD_PORTRAIT;
    let pad = 60.0;
    let cw = f64::from(dims.width) - pad * 2.0;
    let ov = &report.overview;
    let (hero_gap, hero_y, hero_h) = (18.0, 140.0, 152.0);
    let hero_w = (cw - hero_gap) / 2.0;

    let chars_str = fmt_int_u64(ov.chars_total);
    let chars_meta = format!("连续 {} 天 · 累计 {} 天", ov.streak_days, ov.active_days);
    let hit_str = fmt_pct(ov.top1_hit_rate_pct, 1);
    let hit_meta = format!("神经辅助 {}", fmt_pct(ov.neural_assist_rate_pct, 1));

    let (kpi_y, kpi_gap, kpi_h) = (312.0, 16.0, 92.0);
    let kpi_w = (cw - kpi_gap) / 2.0;
    let mut kpis = String::new();
    for (idx, item) in build_kpi_items(report).iter().enumerate() {
        let kx = pad + ((idx % 2) as f64) * (kpi_w + kpi_gap);
        let ky = kpi_y + ((idx / 2) as f64) * (kpi_h + kpi_gap);
        let dx = if item.unit == "%" { "2" } else { "6" };
        let ufont = if matches!(item.unit, "%" | "ms") { FONT_MONO } else { FONT_SANS };
        let _ = writeln!(
            kpis,
            r#"<g><rect x="{kx:.1}" y="{ky}" width="{kpi_w:.1}" height="{kpi_h}" rx="12" fill="{sub}" stroke="{bs}" stroke-width="1"/><text x="{tx:.1}" y="{y1}" font-family="{FONT_SANS}" font-size="12.5" fill="{muted}">{lbl}</text><text x="{tx:.1}" y="{y2}" font-family="{FONT_MONO}" font-size="25" font-weight="700" fill="{txt}">{val}<tspan dx="{dx}" font-family="{ufont}" font-size="13.5" font-weight="500" fill="{muted}">{unit}</tspan></text><text x="{tx:.1}" y="{y3}" font-family="{FONT_SANS}" font-size="12" fill="{muted}">{s}</text></g>"#,
            sub = p.bg_sub_card,
            bs = p.border_subtle,
            tx = kx + 20.0,
            y1 = ky + 26.0,
            y2 = ky + 57.0,
            y3 = ky + 79.0,
            muted = p.text_muted,
            lbl = esc(item.label),
            txt = p.text,
            val = esc(&item.value),
            unit = esc(item.unit),
            s = esc(&item.sub),
        );
    }

    let hx2 = pad + hero_w + hero_gap;
    let inner = format!(
        r#"{header}
    <line x1="{pad}" y1="120" x2="{rx}" y2="120" stroke="{bs}" stroke-width="1"/>
    <g>
      <rect x="{pad}" y="{hero_y}" width="{hero_w}" height="{hero_h}" rx="14" fill="{sub}" stroke="{bs}" stroke-width="1"/>
      <text x="{lx1}" y="{hy1}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{sec}">累计输入字数</text>
      <text x="{lx1}" y="{hy2}" font-family="{FONT_MONO}" font-size="44" font-weight="700" fill="{txt}">{cs}<tspan dx="6" font-family="{FONT_SANS}" font-size="16" font-weight="500" fill="{muted}">字</tspan></text>
      <text x="{lx1}" y="{hy3}" font-family="{FONT_SANS}" font-size="12.5" fill="{muted}">{cm}</text>
      <rect x="{hx2}" y="{hero_y}" width="{hero_w}" height="{hero_h}" rx="14" fill="{acc}" stroke="{ba}" stroke-width="1"/>
      <text x="{lx2}" y="{hy1}" font-family="{FONT_SANS}" font-size="13" font-weight="600" fill="{pri}">神经首选命中率（P@1）</text>
      <text x="{lx2}" y="{hy2}" font-family="{FONT_MONO}" font-size="44" font-weight="700" fill="{pri}">{hs}</text>
      <text x="{lx2}" y="{hy3}" font-family="{FONT_SANS}" font-size="12.5" fill="{sec}">{hm}</text>
    </g>
    {kpis}{daily}{hourly}{sources}
    <line x1="{pad}" y1="1084" x2="{rx}" y2="1084" stroke="{bs}" stroke-width="1"/>
    {footer}"#,
        header = render_header(report, pad, 64.0, cw, p),
        rx = pad + cw,
        bs = p.border_subtle,
        sub = p.bg_sub_card,
        lx1 = pad + 22.0,
        lx2 = hx2 + 22.0,
        hy1 = hero_y + 30.0,
        hy2 = hero_y + 94.0,
        hy3 = hero_y + 128.0,
        sec = p.text_secondary,
        txt = p.text,
        muted = p.text_muted,
        cs = esc(&chars_str),
        cm = esc(&chars_meta),
        acc = p.bg_hero_accent,
        ba = p.border_accent,
        pri = p.primary,
        hs = esc(&hit_str),
        hm = esc(&hit_meta),
        daily = render_daily_chart(&report.daily, pad, 534.0, cw, 184.0, 21, p),
        hourly = render_hourly_chart(&report.hourly, pad, 738.0, cw, 168.0, p),
        sources = render_source_breakdown(&report.sources, pad, 926.0, cw, 128.0, p),
        footer = render_footer_tags(report, opts, pad, 1126.0, cw, p),
    );
    render_svg_shell(dims.width, dims.height, p, &inner)
}
