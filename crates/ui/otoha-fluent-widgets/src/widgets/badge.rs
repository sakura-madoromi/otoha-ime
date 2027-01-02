//! 语义状态胶囊原语（`StatusBadge`）。
//!
//! 提供六种 WCAG AA 语义色板、细语义边框与可选状态圆点，
//! 显式设置 `.line_height(relative(1.0))` 与光学上下内边距保证胶囊内 CJK 单行文字垂直居中。

use gpui::{
    Div, FontWeight, Hsla, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px,
    relative,
};

use crate::foundation::theme::FluentTheme;

/// 状态胶囊语义色板。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BadgeTone {
    /// 主交互色（Otoha Teal）。
    Primary,
    /// 在线 / 正常状态（Signal Green）。
    Signal,
    /// 需要注意 / 警告状态（Amber）。
    Warning,
    /// 错误 / 离线 / 破坏状态（Crimson）。
    Error,
    /// 信息提示状态（Blue）。
    Info,
    /// 中性辅助标签。
    #[default]
    Neutral,
}

/// 解析状态胶囊对应的 `(前景文字/圆点色, 浅底背景色, 细语义边框色)`。
fn badge_colors(tone: BadgeTone, theme: &FluentTheme) -> (Hsla, Hsla, Hsla) {
    match tone {
        BadgeTone::Primary => (theme.primary, theme.primary_bg, theme.primary.opacity(0.26)),
        BadgeTone::Signal => (theme.signal, theme.signal_bg, theme.signal.opacity(0.26)),
        BadgeTone::Warning => (theme.warning, theme.warning_bg, theme.warning.opacity(0.30)),
        BadgeTone::Error => (theme.error, theme.error_bg, theme.error.opacity(0.30)),
        BadgeTone::Info => (theme.info, theme.info_bg, theme.info.opacity(0.26)),
        BadgeTone::Neutral => (theme.text_secondary, theme.neutral_bg, theme.border),
    }
}

/// 构造语义状态胶囊（`StatusBadge`）。
///
/// 当 `show_dot` 为 `true` 时在文案左侧绘制 `6px` 语义圆点。
pub fn status_badge(
    label: impl Into<SharedString>,
    tone: BadgeTone,
    show_dot: bool,
    theme: &FluentTheme,
) -> Div {
    let (fg, bg, border) = badge_colors(tone, theme);

    div()
        .px(px(8.5))
        .pt(px(3.5))
        .pb(px(4.5))
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(11.5))
        .line_height(relative(1.0))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .flex_shrink_0()
        .whitespace_nowrap()
        .items_center()
        .gap(px(5.0))
        .when(show_dot, |d| {
            d.child(div().mt(px(0.5)).w(px(6.0)).h(px(6.0)).rounded(px(999.0)).bg(fg))
        })
        .child(label.into())
}
