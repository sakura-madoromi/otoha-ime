//! 分享卡片调色板、字体栈、数值/日期/模型名格式化与品牌徽标渲染。

use std::time::{SystemTime, UNIX_EPOCH};

/// SVG 无衬线字体回退链（优先系统中文 + 内嵌 OFL Geist）。
pub(super) const FONT_SANS: &str =
    "'HarmonyOS Sans SC', 'Geist', 'PingFang SC', 'Noto Sans CJK SC', 'Source Han Sans SC', 'Microsoft YaHei', 'DejaVu Sans', sans-serif";

/// SVG 等宽字体回退链（优先内嵌 OFL Geist Mono + 系统等宽 + CJK 兜底）。
pub(super) const FONT_MONO: &str =
    "'Geist Mono', 'JetBrains Mono', 'Fira Code', 'Cascadia Code', 'DejaVu Sans Mono', 'Noto Sans CJK SC', monospace";

#[derive(Debug, Clone, Copy)]
pub(super) struct Palette {
    pub bg_page: &'static str,
    pub bg_card: &'static str,
    pub bg_sub_card: &'static str,
    pub bg_hero_accent: &'static str,
    pub border: &'static str,
    pub border_subtle: &'static str,
    pub border_accent: &'static str,
    pub text: &'static str,
    pub text_secondary: &'static str,
    pub text_muted: &'static str,
    pub primary: &'static str,
    pub primary_soft: &'static str,
    pub primary_pill_bg: &'static str,
    pub bar_top: &'static str,
    pub bar_bottom: &'static str,
    pub bar_muted: &'static str,
    pub amber: &'static str,
    pub indigo: &'static str,
    pub glow_opacity: &'static str,
}

pub(super) const PALETTE_DARK: Palette = Palette {
    bg_page: "#18191C",
    bg_card: "#23262C",
    bg_sub_card: "#2B2F37",
    bg_hero_accent: "#1D3232",
    border: "#343942",
    border_subtle: "#2C3038",
    border_accent: "#1E5956",
    text: "#F2F4F8",
    text_secondary: "#B5BDC9",
    text_muted: "#848E9D",
    primary: "#24C4B6",
    primary_soft: "#3CD8CA",
    primary_pill_bg: "#1B3333",
    bar_top: "#24C4B6",
    bar_bottom: "#14635D",
    bar_muted: "#313640",
    amber: "#F5B942",
    indigo: "#60A5FA",
    glow_opacity: "0.14",
};

pub(super) const PALETTE_LIGHT: Palette = Palette {
    bg_page: "#F2F4F7",
    bg_card: "#FFFFFF",
    bg_sub_card: "#F8F9FB",
    bg_hero_accent: "#EDF7F6",
    border: "#E2E6EC",
    border_subtle: "#ECEFF4",
    border_accent: "#A7DDD7",
    text: "#111827",
    text_secondary: "#4B5563",
    text_muted: "#647082",
    primary: "#0D8A80",
    primary_soft: "#0F9D92",
    primary_pill_bg: "#E6F5F3",
    bar_top: "#0D8A80",
    bar_bottom: "#7AD6CB",
    bar_muted: "#DCE4EA",
    amber: "#B45309",
    indigo: "#2563EB",
    glow_opacity: "0.10",
};

/// 清洗并截断用户署名：剔除控制字符/回车/制表符、去除首尾空白并保留至多 32 个 Unicode 字符。
pub fn sanitize_signature(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| if c.is_control() || c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    replaced.trim().chars().take(32).collect()
}

/// 将正式模型 ID 或旧版 V1 检查点 ID 格式化为底栏紧凑可读名。
pub fn format_readable_model_name(raw_id: &str) -> String {
    let trimmed = raw_id.trim();
    if trimmed.is_empty() || trimmed == "unknown" {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("otoha-v") {
        let parts: Vec<&str> = rest.split('-').collect();
        if parts.len() >= 3
            && !parts[0].is_empty()
            && parts[0].bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && !parts[1].is_empty()
            && parts[1].bytes().all(|b| b.is_ascii_alphabetic())
            && parts[2].len() == 4
            && parts[2].bytes().all(|b| b.is_ascii_digit())
        {
            let mut tier = parts[1].to_owned();
            if let Some(first) = tier.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            return format!("Otoha V{} {} {}", parts[0], tier, parts[2]);
        }
    }
    if let Some(rest) = lower.strip_prefix("otoha-") {
        let head = rest.split('-').next().unwrap_or("");
        let b = head.as_bytes();
        if (b.len() == 8 || (b.len() == 9 && b[8].is_ascii_alphabetic()))
            && b[0..8].iter().all(u8::is_ascii_digit)
        {
            return format!("Otoha-{}", &head[4..]);
        }
    }
    if trimmed.chars().count() <= 22 {
        trimmed.to_owned()
    } else {
        let prefix: String = trimmed.chars().take(20).collect();
        format!("{prefix}…")
    }
}

pub(super) fn esc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

pub(super) fn safe_num(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

pub(super) fn fmt_int_u64(v: u64) -> String {
    let digits = v.to_string();
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - idx;
        if idx > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(char::from(b));
    }
    out
}

pub(super) fn fmt_pct(v: f64, digits: usize) -> String {
    format!("{:.digits$}%", safe_num(v).clamp(0.0, 100.0))
}

pub(super) fn fmt_fixed(v: f64, digits: usize) -> String {
    format!("{:.digits$}", safe_num(v).max(0.0))
}

pub(super) fn is_iso_day(day: &str) -> bool {
    let b = day.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

pub(super) fn estimate_text_width(text: &str, font_size: f64) -> f64 {
    let units: f64 = text
        .chars()
        .map(|ch| if (ch as u32) > 127 { 1.0 } else { 0.58 })
        .sum();
    (units * font_size).ceil()
}

pub(super) fn current_utc_ymd() -> (i64, u64, u64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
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

pub(super) fn render_brand_mark(x: f64, y: f64, size: f64, p: &Palette) -> String {
    let scale = size / 40.0;
    format!(
        r#"<g transform="translate({x}, {y}) scale({scale:.4})">
      <rect x="0" y="0" width="40" height="40" rx="11" fill="{pill}" stroke="{accent}" stroke-width="1.2"/>
      <path d="M11 27.5 C12.5 16.5, 19.5 10.5, 29.5 10 C27.2 18.8, 22.2 25.2, 13.8 28.4 Z" fill="{primary}" fill-opacity="0.92"/>
      <path d="M13 28.5 C17.5 23.2, 22.8 18.2, 28.5 11.5" stroke="{card}" stroke-width="2" stroke-linecap="round" fill="none"/>
      <circle cx="28.2" cy="27.2" r="3" fill="{soft}"/>
    </g>"#,
        pill = p.primary_pill_bg,
        accent = p.border_accent,
        primary = p.primary,
        card = p.bg_card,
        soft = p.primary_soft,
    )
}
