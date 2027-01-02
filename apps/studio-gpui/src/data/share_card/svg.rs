//! 分享卡片配置选项、公用页眉/页脚/KPI 构建与 SVG 外壳。

use serde::{Deserialize, Serialize};

use super::layouts::{render_landscape_card, render_portrait_card};
use super::palette::{
    FONT_MONO, FONT_SANS, PALETTE_DARK, PALETTE_LIGHT, Palette, current_utc_ymd, esc,
    estimate_text_width, fmt_fixed, fmt_pct, format_readable_model_name, is_iso_day,
    render_brand_mark, sanitize_signature,
};
use crate::data::models::{StatsReport, format_stats_scheme_label};

/// 分享卡片色彩主题。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareCardTheme {
    /// 极光暗夜主题。
    #[default]
    Dark,
    /// 宣纸浅青主题。
    Light,
}

/// 分享卡片画幅比例。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareCardAspect {
    /// 横版 `1200×675`（16:9，2× PNG `2400×1350`）。
    #[default]
    Landscape,
    /// 竖版 `900×1200`（3:4，2× PNG `1800×2400`）。
    Portrait,
}

/// 分享卡片画布逻辑像素尺寸。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareCardDimensions {
    /// 逻辑宽度（px）。
    pub width: u32,
    /// 逻辑高度（px）。
    pub height: u32,
}

/// 横版卡片尺寸常量（`1200×675`）。
pub const CARD_LANDSCAPE: ShareCardDimensions = ShareCardDimensions { width: 1200, height: 675 };

/// 竖版卡片尺寸常量（`900×1200`）。
pub const CARD_PORTRAIT: ShareCardDimensions = ShareCardDimensions { width: 900, height: 1200 };

impl ShareCardAspect {
    /// 返回对应画幅的逻辑尺寸。
    pub fn dimensions(self) -> ShareCardDimensions {
        match self {
            Self::Landscape => CARD_LANDSCAPE,
            Self::Portrait => CARD_PORTRAIT,
        }
    }

    /// 返回用于导出文件名的比例标记（`"16x9"` 或 `"3x4"`）。
    pub fn ratio_tag(self) -> &'static str {
        match self {
            Self::Landscape => "16x9",
            Self::Portrait => "3x4",
        }
    }
}

/// 分享卡片渲染选项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareCardOptions {
    /// 明暗配色主题。
    pub theme: ShareCardTheme,
    /// 横版 / 竖版画幅。
    pub aspect: ShareCardAspect,
    /// 底栏是否展示主力输入方案。
    pub show_scheme: bool,
    /// 底栏是否展示主力推理模型。
    pub show_model: bool,
    /// 底栏是否展示自定义署名。
    pub show_signature: bool,
    /// 用户自定义署名文本（自动清洗控制字符并截断至 32 个 Unicode 字符）。
    pub signature: String,
    /// 应用版本号（用于底栏品牌尾标）。
    pub app_version: String,
}

impl Default for ShareCardOptions {
    fn default() -> Self {
        Self {
            theme: ShareCardTheme::Dark,
            aspect: ShareCardAspect::Landscape,
            show_scheme: true,
            show_model: true,
            show_signature: false,
            signature: String::new(),
            app_version: env!("OTOHA_BUILD_VERSION").to_owned(),
        }
    }
}

pub(super) struct KpiItem {
    pub label: &'static str,
    pub value: String,
    pub unit: &'static str,
    pub sub: String,
}

/// 根据脱敏统计报表与选项生成自包含的纯矢量 SVG 分享卡片字符串。
pub fn build_share_card_svg(report: &StatsReport, opts: &ShareCardOptions) -> String {
    let palette = match opts.theme {
        ShareCardTheme::Dark => &PALETTE_DARK,
        ShareCardTheme::Light => &PALETTE_LIGHT,
    };
    match opts.aspect {
        ShareCardAspect::Landscape => render_landscape_card(report, opts, palette),
        ShareCardAspect::Portrait => render_portrait_card(report, opts, palette),
    }
}

pub(super) fn build_kpi_items(report: &StatsReport) -> [KpiItem; 4] {
    let ov = &report.overview;
    let fourth = if ov.tab_cycles_total >= 5 {
        KpiItem {
            label: "Tab 整句救回",
            value: fmt_fixed(ov.tab_rescue_rate_pct, 1),
            unit: "%",
            sub: format!("缓存命中 {}", fmt_pct(ov.cache_hit_rate_pct, 1)),
        }
    } else {
        KpiItem {
            label: "缓存命中率",
            value: fmt_fixed(ov.cache_hit_rate_pct, 1),
            unit: "%",
            sub: format!("剪枝省算 {}", fmt_pct(ov.beam_pruned_pct, 1)),
        }
    };
    [
        KpiItem {
            label: "平均字速",
            value: fmt_fixed(ov.cpm, 1),
            unit: "字/分",
            sub: format!("10 秒峰值 {} 字/分", fmt_fixed(ov.peak_cpm, 1)),
        },
        KpiItem {
            label: "平均码长",
            value: fmt_fixed(ov.avg_code_length, 2),
            unit: "键/字",
            sub: format!("退格率 {}", fmt_pct(ov.backspace_rate_pct, 1)),
        },
        KpiItem {
            label: "本地推理延迟",
            value: fmt_fixed(ov.p50_latency_ms, 1),
            unit: "ms",
            sub: format!("P95 {} ms", fmt_fixed(ov.p95_latency_ms, 1)),
        },
        fourth,
    ]
}

fn range_label(range: &str) -> &str {
    match range {
        "today" => "今日统计",
        "7d" => "近 7 天",
        "30d" => "近 30 天",
        "all" => "全部累计",
        other if !other.is_empty() => other,
        _ => "近 7 天",
    }
}

fn fmt_date_span(report: &StatsReport) -> String {
    let mut days: Vec<&str> = report
        .daily
        .iter()
        .map(|d| d.day.as_str())
        .filter(|d| is_iso_day(d))
        .collect();
    days.sort_unstable();
    if days.is_empty() {
        let (y, m, d) = current_utc_ymd();
        return format!("{y:04}.{m:02}.{d:02}");
    }
    let first = days[0].replace('-', ".");
    let last = days[days.len() - 1].replace('-', ".");
    if first == last { first } else { format!("{first} – {last}") }
}

fn top_scheme_label(report: &StatsReport) -> Option<String> {
    report
        .schemes
        .iter()
        .filter(|s| s.chars > 0)
        .max_by_key(|s| s.chars)
        .map(|s| format_stats_scheme_label(&s.scheme, false))
}

fn top_model_label(report: &StatsReport) -> Option<String> {
    let mut rows: Vec<_> = report.models.iter().filter(|m| m.chars > 0).collect();
    rows.sort_by_key(|m| std::cmp::Reverse(m.chars));
    rows.into_iter()
        .map(|r| format_readable_model_name(&r.model_id))
        .find(|s| !s.is_empty())
}

pub(super) fn render_header(report: &StatsReport, x: f64, y: f64, w: f64, p: &Palette) -> String {
    let rlabel = range_label(&report.range);
    let date_span = fmt_date_span(report);
    let pill_w = estimate_text_width(rlabel, 13.0) + 26.0;
    let pill_x = x + w - pill_w;
    format!(
        r#"<g>
      {brand}
      <text x="{tx}" y="{ty1}" font-family="{FONT_SANS}" font-size="22" font-weight="700" fill="{txt}">音羽输入报告</text>
      <text x="{tx}" y="{ty2}" font-family="{FONT_MONO}" font-size="11" letter-spacing="1.4" fill="{muted}">OTOHA LOCAL TYPING REPORT</text>
      <rect x="{pill_x}" y="{py}" width="{pill_w}" height="24" rx="12" fill="{pill_bg}" stroke="{bdr_acc}" stroke-width="1"/>
      <text x="{pcx}" y="{pty}" text-anchor="middle" font-family="{FONT_SANS}" font-size="12" font-weight="600" fill="{pri}">{rlabel}</text>
      <text x="{rx}" y="{dy}" text-anchor="end" font-family="{FONT_MONO}" font-size="12" fill="{muted}">{span}</text>
    </g>"#,
        brand = render_brand_mark(x, y, 42.0, p),
        tx = x + 56.0,
        ty1 = y + 20.0,
        ty2 = y + 39.0,
        txt = p.text,
        muted = p.text_muted,
        py = y + 1.0,
        pill_bg = p.primary_pill_bg,
        bdr_acc = p.border_accent,
        pcx = pill_x + pill_w / 2.0,
        pty = y + 17.5,
        pri = p.primary,
        rlabel = esc(rlabel),
        rx = x + w,
        dy = y + 42.0,
        span = esc(&date_span),
    )
}

pub(super) fn render_footer_tags(
    report: &StatsReport,
    opts: &ShareCardOptions,
    x: f64,
    y: f64,
    w: f64,
    p: &Palette,
) -> String {
    let mut env_parts = Vec::new();
    if opts.show_scheme && let Some(s) = top_scheme_label(report) {
        env_parts.push(s);
    }
    if opts.show_model && let Some(m) = top_model_label(report) {
        env_parts.push(m);
    }
    let left_text = if env_parts.is_empty() {
        "纯本地零明文聚合 · 物理零联网推理".to_owned()
    } else {
        format!("纯本地零明文聚合 · {}", env_parts.join(" · "))
    };
    let sig = if opts.show_signature { sanitize_signature(&opts.signature) } else { String::new() };
    let ver = opts.app_version.trim();
    let brand_tail = if ver.is_empty() { "Otoha IME".to_owned() } else { format!("Otoha IME v{ver}") };
    let right_text = if sig.is_empty() { brand_tail } else { format!("{sig} · {brand_tail}") };

    format!(
        r#"<g>
      <circle cx="{cx}" cy="{cy}" r="4" fill="{pri}"/>
      <text x="{lx}" y="{y}" font-family="{FONT_SANS}" font-size="12.5" fill="{muted}">{left}</text>
      <text x="{rx}" y="{y}" text-anchor="end" font-family="{FONT_MONO}" font-size="12.5" font-weight="600" fill="{sec}">{right}</text>
    </g>"#,
        cx = x + 5.0,
        cy = y - 4.0,
        pri = p.primary,
        lx = x + 16.0,
        muted = p.text_muted,
        left = esc(&left_text),
        rx = x + w,
        sec = p.text_secondary,
        right = esc(&right_text),
    )
}

pub(super) fn render_svg_shell(width: u32, height: u32, p: &Palette, inner: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">
  <defs>
    <radialGradient id="otohaGlow" cx="12%" cy="8%" r="65%">
      <stop offset="0%" stop-color="{pri}" stop-opacity="{glow}"/>
      <stop offset="100%" stop-color="{page}" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="otohaBarGrad" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="{bt}"/>
      <stop offset="100%" stop-color="{bb}"/>
    </linearGradient>
  </defs>
  <rect x="0" y="0" width="{width}" height="{height}" fill="{page}"/>
  <rect x="0" y="0" width="{width}" height="{height}" fill="url(#otohaGlow)"/>
  <rect x="28" y="28" width="{iw}" height="{ih}" rx="20" fill="{card}" stroke="{bdr}" stroke-width="1.2"/>
  {inner}
</svg>"#,
        pri = p.primary,
        glow = p.glow_opacity,
        page = p.bg_page,
        bt = p.bar_top,
        bb = p.bar_bottom,
        iw = width - 56,
        ih = height - 56,
        card = p.bg_card,
        bdr = p.border,
    )
}
