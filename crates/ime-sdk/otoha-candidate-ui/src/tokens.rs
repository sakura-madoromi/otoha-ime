//! 与 Otoha Studio (`DESIGN.md` / `apps/studio/src/styles/tokens.css`) 对齐的候选窗视觉 Token。

use tiny_skia::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    SakuraDark,
    SakuraLight,
}

#[derive(Debug, Clone, Copy)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn with_alpha_mul(self, mul: f32) -> Self {
        Self {
            a: (self.a * mul).clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn to_skia(self) -> Color {
        Color::from_rgba8(self.r, self.g, self.b, (self.a.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// 96% 不透明 Mica 面板底色
    pub panel_bg: Rgba,
    /// 左上角极淡 Mica 环境青蓝微光
    pub mica_sheen: Rgba,
    /// 卡片常规边框
    pub border: Rgba,
    /// 方向性高光顶边（暗色亮 / 浅色轻）
    pub border_top: Rgba,
    /// 方向性压底边（暗色沉 / 浅色重）
    pub border_bottom: Rgba,
    /// 内部分隔线
    pub divider: Rgba,
    /// 选中候选焦点胶囊背景
    pub pill_bg: Rgba,
    /// 鼠标悬停轻质底纹（Magpie subtle hover）
    pub hover_bg: Rgba,
    /// 选中候选焦点胶囊边框
    pub pill_border: Rgba,
    /// 选中候选焦点胶囊顶边高光
    pub pill_highlight: Rgba,
    /// 主交互色（音羽青蓝）
    pub primary: Rgba,
    /// 神经预测下划线色
    pub neural_underline: Rgba,
    /// Tab 差异字青蓝柔光底纹峰值色
    pub diff_glow: Rgba,
    /// 常规正文色
    pub text: Rgba,
    /// 高亮候选正文色
    pub text_active: Rgba,
    /// 候选窗顶部预编辑文字色
    pub text_secondary: Rgba,
    /// 注释与弱化文字色
    pub text_muted: Rgba,
    /// 普通候选序号色
    pub label: Rgba,
    /// 高亮候选序号色
    pub label_active: Rgba,
    /// 翻页箭头可用色
    pub pager: Rgba,
    /// 翻页箭头禁用色
    pub pager_disabled: Rgba,
    /// 投影基准色
    pub shadow_rgb: (u8, u8, u8),
    /// 投影最大不透明度
    pub shadow_peak_alpha: f32,
    /// 二维矩阵 Row 0 浮起卡片背景
    pub header_card_bg: Rgba,
    /// 二维矩阵 Row 0 卡片边框
    pub header_card_border: Rgba,
    /// 二维矩阵单字区微沉凹槽（sunken well）背景
    pub sunken_well_bg: Rgba,
    /// 二维矩阵微沉凹槽内边框
    pub sunken_well_border: Rgba,
    /// 二维矩阵单元间细分隔线
    pub cell_border: Rgba,
    /// 二维矩阵空槽占位符（`—`）文字色
    pub slot_empty_dash: Rgba,
    /// 二维矩阵已锁定词块底部 2px 实线色
    pub pin_bar: Rgba,
    /// 二维矩阵未锁低置信词块琥珀细虚线色
    pub low_margin_amber: Rgba,
    /// 二维矩阵焦点胶囊轻质主色填充
    pub matrix_pill_fill: Rgba,
    /// 二维矩阵边缘溢出（‹/›）与单列滚动（▴/▾）微提示色
    pub overflow_cue: Rgba,
    /// TODO(auto-punct-v1): 句末幽灵标点半透明色
    pub ghost_punct: Rgba,
}

impl Palette {
    pub fn for_theme(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::Dark => Self {
                panel_bg: Rgba::new(0x25, 0x28, 0x2f, 0.96),
                mica_sheen: Rgba::new(0x24, 0xc4, 0xb6, 0.055),
                border: Rgba::new(255, 255, 255, 0.085),
                border_top: Rgba::new(255, 255, 255, 0.14),
                border_bottom: Rgba::new(0, 0, 0, 0.36),
                divider: Rgba::new(255, 255, 255, 0.065),
                pill_bg: Rgba::new(0x32, 0x37, 0x42, 0.94),
                hover_bg: Rgba::new(255, 255, 255, 0.065),
                pill_border: Rgba::new(255, 255, 255, 0.09),
                pill_highlight: Rgba::new(255, 255, 255, 0.12),
                primary: Rgba::new(0x24, 0xc4, 0xb6, 1.0),
                neural_underline: Rgba::new(0x24, 0xc4, 0xb6, 0.72),
                diff_glow: Rgba::new(0x24, 0xc4, 0xb6, 0.28),
                text: Rgba::new(0xe6, 0xea, 0xf2, 1.0),
                text_active: Rgba::new(0xf7, 0xf9, 0xfc, 1.0),
                text_secondary: Rgba::new(0xb7, 0xbf, 0xcb, 1.0),
                text_muted: Rgba::new(0x8a, 0x94, 0xa3, 1.0),
                label: Rgba::new(0x7c, 0x86, 0x96, 1.0),
                label_active: Rgba::new(0x24, 0xc4, 0xb6, 1.0),
                pager: Rgba::new(0x9a, 0xa4, 0xb4, 0.9),
                pager_disabled: Rgba::new(0x64, 0x6e, 0x7d, 0.4),
                shadow_rgb: (0, 0, 0),
                shadow_peak_alpha: 0.34,
                header_card_bg: Rgba::new(0x2d, 0x31, 0x3a, 0.96),
                header_card_border: Rgba::new(255, 255, 255, 0.085),
                sunken_well_bg: Rgba::new(0x1b, 0x1e, 0x24, 0.90),
                sunken_well_border: Rgba::new(255, 255, 255, 0.055),
                cell_border: Rgba::new(255, 255, 255, 0.05),
                slot_empty_dash: Rgba::new(0x7c, 0x86, 0x96, 0.45),
                pin_bar: Rgba::new(0x24, 0xc4, 0xb6, 0.92),
                low_margin_amber: Rgba::new(0xe5, 0xa8, 0x4b, 0.85),
                matrix_pill_fill: Rgba::new(0x24, 0xc4, 0xb6, 0.13),
                overflow_cue: Rgba::new(0xa5, 0xaf, 0xbe, 0.82),
                ghost_punct: Rgba::new(0x9a, 0xa4, 0xb4, 0.56),
            },
            ThemeMode::Light => Self {
                panel_bg: Rgba::new(0xfa, 0xfb, 0xfd, 0.96),
                mica_sheen: Rgba::new(0x0d, 0x8a, 0x80, 0.045),
                border: Rgba::new(15, 23, 42, 0.085),
                border_top: Rgba::new(255, 255, 255, 0.90),
                border_bottom: Rgba::new(15, 23, 42, 0.16),
                divider: Rgba::new(15, 23, 42, 0.065),
                pill_bg: Rgba::new(0xec, 0xf1, 0xf6, 0.96),
                hover_bg: Rgba::new(15, 23, 42, 0.055),
                pill_border: Rgba::new(15, 23, 42, 0.075),
                pill_highlight: Rgba::new(255, 255, 255, 0.95),
                primary: Rgba::new(0x0d, 0x8a, 0x80, 1.0),
                neural_underline: Rgba::new(0x0d, 0x8a, 0x80, 0.65),
                diff_glow: Rgba::new(0x0d, 0x8a, 0x80, 0.18),
                text: Rgba::new(0x1f, 0x29, 0x37, 1.0),
                text_active: Rgba::new(0x0f, 0x17, 0x2a, 1.0),
                text_secondary: Rgba::new(0x4b, 0x55, 0x63, 1.0),
                text_muted: Rgba::new(0x64, 0x70, 0x82, 1.0),
                label: Rgba::new(0x6b, 0x72, 0x80, 1.0),
                label_active: Rgba::new(0x0d, 0x8a, 0x80, 1.0),
                pager: Rgba::new(0x4b, 0x55, 0x63, 0.85),
                pager_disabled: Rgba::new(0x9c, 0xa3, 0xaf, 0.45),
                shadow_rgb: (15, 23, 42),
                shadow_peak_alpha: 0.14,
                header_card_bg: Rgba::new(0xff, 0xff, 0xff, 0.98),
                header_card_border: Rgba::new(15, 23, 42, 0.09),
                sunken_well_bg: Rgba::new(0xee, 0xf2, 0xf7, 0.92),
                sunken_well_border: Rgba::new(15, 23, 42, 0.07),
                cell_border: Rgba::new(15, 23, 42, 0.055),
                slot_empty_dash: Rgba::new(0x6b, 0x72, 0x80, 0.45),
                pin_bar: Rgba::new(0x0d, 0x8a, 0x80, 0.90),
                low_margin_amber: Rgba::new(0xc2, 0x78, 0x03, 0.85),
                matrix_pill_fill: Rgba::new(0x0d, 0x8a, 0x80, 0.10),
                overflow_cue: Rgba::new(0x4b, 0x55, 0x63, 0.82),
                ghost_punct: Rgba::new(0x64, 0x70, 0x82, 0.56),
            },
            // 参考 madoromi.dev「深色星空 × 微樱」：梅紫灰暗面 + 克制烟粉主交互色
            ThemeMode::SakuraDark => Self {
                panel_bg: Rgba::new(0x21, 0x20, 0x2a, 0.96),
                mica_sheen: Rgba::new(0xe6, 0xa4, 0xb5, 0.065),
                border: Rgba::new(224, 212, 232, 0.11),
                border_top: Rgba::new(255, 240, 246, 0.145),
                border_bottom: Rgba::new(6, 4, 12, 0.38),
                divider: Rgba::new(224, 212, 232, 0.075),
                pill_bg: Rgba::new(0x32, 0x2e, 0x3d, 0.94),
                hover_bg: Rgba::new(230, 164, 181, 0.085),
                pill_border: Rgba::new(232, 176, 194, 0.15),
                pill_highlight: Rgba::new(255, 242, 247, 0.13),
                primary: Rgba::new(0xe6, 0xa4, 0xb5, 1.0),
                neural_underline: Rgba::new(0xe6, 0xa4, 0xb5, 0.72),
                diff_glow: Rgba::new(0xe6, 0xa4, 0xb5, 0.28),
                text: Rgba::new(0xed, 0xe6, 0xf3, 1.0),
                text_active: Rgba::new(0xf7, 0xf2, 0xfa, 1.0),
                text_secondary: Rgba::new(0xc2, 0xba, 0xd0, 1.0),
                text_muted: Rgba::new(0xa4, 0x9b, 0xb8, 1.0),
                label: Rgba::new(0x96, 0x8d, 0xaa, 1.0),
                label_active: Rgba::new(0xf4, 0xc2, 0xcf, 1.0),
                pager: Rgba::new(0xb4, 0xa9, 0xc6, 0.9),
                pager_disabled: Rgba::new(0x78, 0x6f, 0x8a, 0.42),
                shadow_rgb: (6, 4, 14),
                shadow_peak_alpha: 0.36,
                header_card_bg: Rgba::new(0x2a, 0x28, 0x36, 0.96),
                header_card_border: Rgba::new(224, 212, 232, 0.105),
                sunken_well_bg: Rgba::new(0x18, 0x16, 0x20, 0.90),
                sunken_well_border: Rgba::new(224, 212, 232, 0.065),
                cell_border: Rgba::new(224, 212, 232, 0.055),
                slot_empty_dash: Rgba::new(0x96, 0x8d, 0xaa, 0.45),
                pin_bar: Rgba::new(0xe6, 0xa4, 0xb5, 0.92),
                low_margin_amber: Rgba::new(0xe5, 0xa8, 0x4b, 0.82),
                matrix_pill_fill: Rgba::new(0xe6, 0xa4, 0xb5, 0.14),
                overflow_cue: Rgba::new(0xb8, 0xad, 0xca, 0.84),
                ghost_punct: Rgba::new(0xb4, 0xa9, 0xc6, 0.56),
            },
            // 参考 madoromi.dev「樱花白昼」：雾樱纸白底面 + 沉稳梅樱主交互色
            ThemeMode::SakuraLight => Self {
                panel_bg: Rgba::new(0xfa, 0xf7, 0xfb, 0.96),
                mica_sheen: Rgba::new(0xb5, 0x5f, 0x78, 0.048),
                border: Rgba::new(120, 96, 128, 0.10),
                border_top: Rgba::new(255, 255, 255, 0.92),
                border_bottom: Rgba::new(156, 118, 138, 0.20),
                divider: Rgba::new(88, 76, 106, 0.075),
                pill_bg: Rgba::new(0xf1, 0xe9, 0xf3, 0.96),
                hover_bg: Rgba::new(181, 95, 120, 0.065),
                pill_border: Rgba::new(156, 118, 138, 0.15),
                pill_highlight: Rgba::new(255, 255, 255, 0.95),
                primary: Rgba::new(0xb5, 0x5f, 0x78, 1.0),
                neural_underline: Rgba::new(0xb5, 0x5f, 0x78, 0.64),
                diff_glow: Rgba::new(0xb5, 0x5f, 0x78, 0.18),
                text: Rgba::new(0x2d, 0x26, 0x38, 1.0),
                text_active: Rgba::new(0x1f, 0x1a, 0x28, 1.0),
                text_secondary: Rgba::new(0x53, 0x4a, 0x62, 1.0),
                text_muted: Rgba::new(0x67, 0x5d, 0x78, 1.0),
                label: Rgba::new(0x6d, 0x63, 0x7d, 1.0),
                label_active: Rgba::new(0x94, 0x44, 0x5c, 1.0),
                pager: Rgba::new(0x53, 0x4a, 0x62, 0.85),
                pager_disabled: Rgba::new(0x9a, 0x8e, 0xad, 0.45),
                shadow_rgb: (42, 28, 56),
                shadow_peak_alpha: 0.14,
                header_card_bg: Rgba::new(0xff, 0xfd, 0xff, 0.98),
                header_card_border: Rgba::new(120, 96, 128, 0.11),
                sunken_well_bg: Rgba::new(0xf1, 0xeb, 0xf4, 0.92),
                sunken_well_border: Rgba::new(120, 96, 128, 0.08),
                cell_border: Rgba::new(120, 96, 128, 0.06),
                slot_empty_dash: Rgba::new(0x6d, 0x63, 0x7d, 0.45),
                pin_bar: Rgba::new(0xb5, 0x5f, 0x78, 0.90),
                low_margin_amber: Rgba::new(0xc2, 0x78, 0x03, 0.82),
                matrix_pill_fill: Rgba::new(0xb5, 0x5f, 0x78, 0.11),
                overflow_cue: Rgba::new(0x53, 0x4a, 0x62, 0.82),
                ghost_punct: Rgba::new(0x67, 0x5d, 0x78, 0.56),
            },
        }
    }
}

/// 几何与间距常量（逻辑像素）
pub const SHADOW_LEFT: f32 = 12.0;
pub const SHADOW_RIGHT: f32 = 12.0;
pub const SHADOW_TOP: f32 = 10.0;
pub const SHADOW_BOTTOM: f32 = 18.0;

pub const PANEL_RADIUS: f32 = 10.0;
pub const PILL_RADIUS: f32 = 6.5;

pub const PANEL_PAD_X: f32 = 7.0;
pub const PANEL_PAD_Y: f32 = 6.0;

pub const ITEM_PAD_LEFT: f32 = 11.0;
pub const ITEM_PAD_RIGHT: f32 = 10.0;
pub const ITEM_PAD_Y: f32 = 5.0;
pub const ITEM_GAP_H: f32 = 3.0;
pub const LABEL_TEXT_GAP: f32 = 5.0;
pub const TEXT_COMMENT_GAP: f32 = 7.0;
pub const COMMENT_BADGE_PAD_X: f32 = 5.0;
pub const COMMENT_BADGE_PAD_Y: f32 = 1.5;
pub const COMMENT_BADGE_RADIUS: f32 = 4.0;
pub const ACCENT_BAR_W: f32 = 3.0;
pub const ACCENT_BAR_INSET_X: f32 = 3.0;
pub const PAGER_BTN_W: f32 = 22.0;
pub const PAGER_BTN_H: f32 = 24.0;
pub const PREEDIT_PAD_X: f32 = 8.0;
pub const PREEDIT_PAD_Y: f32 = 4.0;
pub const DEFAULT_MAX_LOGICAL_W: f32 = 920.0;

/// 二维多粒度词组修订矩阵几何常量（逻辑像素）
pub const MATRIX_VISIBLE_CHAR_ROWS: usize = 4;
pub const MATRIX_MAX_WORD_ROWS: usize = 3;
pub const MATRIX_CELL_PAD_X: f32 = 9.0;
pub const MATRIX_CHUNK_EXTRA_PAD: f32 = 4.0;
pub const MATRIX_CELL_PAD_Y: f32 = 5.0;
pub const MATRIX_CHAR_CELL_PAD_Y: f32 = 4.0;
pub const MATRIX_HEADER_PAD_Y: f32 = 6.0;
pub const MATRIX_COL_GAP: f32 = 2.0;
pub const MATRIX_ROW_GAP: f32 = 2.0;
pub const MATRIX_ZONE_GAP: f32 = 6.0;
pub const MATRIX_WELL_PAD_X: f32 = 3.0;
pub const MATRIX_WELL_PAD_Y: f32 = 3.0;
pub const MATRIX_WELL_RADIUS: f32 = 7.0;
pub const MATRIX_CELL_RADIUS: f32 = 5.5;
pub const MATRIX_OVERFLOW_RAIL_W: f32 = 20.0;
pub const MATRIX_SCROLL_CUE_H: f32 = 11.0;
pub const MATRIX_PIN_BAR_H: f32 = 2.0;
pub const MATRIX_DEFAULT_LOW_MARGIN: f32 = 0.35;
