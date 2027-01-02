//! 主题令牌与 Fluent 2 视觉常量定义。
//!
//! 精确对应 `DESIGN.md` 中的双主题色彩层级（深色 Graphite / 浅色 Cool Alabaster）、
//! Otoha Teal 主交互色、WCAG AA 语义状态色、WinUI 3 方向性 `ControlElevationBorder`、
//! 悬停/按压/键帽方向性阴影栈、标准圆角阶梯、字体栈绑定及 Fluent 2 缓动曲线参数。

use gpui::{
    Background, BoxShadow, Global, Hsla, Pixels, linear_color_stop, linear_gradient, point, px,
    rgb, rgba,
};

use super::fonts::FontStack;

/// 主题明暗模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// 深色中性石墨主题（Graphite）。
    #[default]
    Dark,
    /// 浅色冷调云白主题（Cool Alabaster）。
    Light,
}

/// WinUI 3 对齐的圆角阶梯常量。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiusTokens {
    /// 极小圆角（`5px`），用于状态徽标、键帽与紧凑内嵌项。
    pub xs: Pixels,
    /// 小圆角（`6px`），用于按钮、输入框与导航项。
    pub sm: Pixels,
    /// 中等圆角（`8px`），用于面板卡片、设置行与凹槽容器。
    pub md: Pixels,
    /// 大圆角（`12px`），用于内嵌画布左上角与模态弹窗外壳。
    pub lg: Pixels,
}

impl Default for RadiusTokens {
    fn default() -> Self {
        Self { xs: px(5.0), sm: px(6.0), md: px(8.0), lg: px(12.0) }
    }
}

/// Fluent 2 动效时窗与贝塞尔曲线参数。
///
/// 遵循「离手即响应、落位轻刹住」的非对称节奏：入场减速、退场短加速。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    /// 入场过渡时长（毫秒，默认 `200ms`）。
    pub enter_ms: u64,
    /// 退场过渡时长（毫秒，默认 `110ms`）。
    pub exit_ms: u64,
    /// Decelerate 入场三次贝塞尔控制点 `[x1, y1, x2, y2]`。
    pub decelerate_bezier: [f32; 4],
    /// Spring 跟随三次贝塞尔控制点 `[x1, y1, x2, y2]`。
    pub spring_bezier: [f32; 4],
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self {
            enter_ms: 200,
            exit_ms: 110,
            decelerate_bezier: [0.1, 0.9, 0.2, 1.0],
            spring_bezier: [0.16, 1.0, 0.3, 1.0],
        }
    }
}

impl MotionTokens {
    /// 按给定归一化进度 `t ∈ [0.0, 1.0]` 计算三次贝塞尔曲线 `y(t)` 近似值。
    pub fn sample_cubic_bezier(control: [f32; 4], t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let [x1, y1, x2, y2] = control;
        let mut u = t;
        for _ in 0..6 {
            let inv = 1.0 - u;
            let bx = 3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u;
            let dbx = 3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2);
            if dbx.abs() < 1e-5 {
                break;
            }
            u = (u - (bx - t) / dbx).clamp(0.0, 1.0);
        }
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    }
}

/// Otoha Studio 完整主题令牌集合。
#[derive(Debug, Clone, Copy)]
pub struct FluentTheme {
    /// 当前明暗模式。
    pub mode: ThemeMode,
    /// 最外层壳层与侧栏背景（`--c-bg-shell`）。
    pub bg_shell: Hsla,
    /// 内嵌工作区画布背景（`--c-bg-page`）。
    pub bg_page: Hsla,
    /// 卡片、设置行与弹窗背景（`--c-bg-panel`）。
    pub bg_panel: Hsla,
    /// 悬停态次级按钮、分段高亮胶囊背景（`--c-bg-elevated`）。
    pub bg_elevated: Hsla,
    /// 凹槽、输入框与分段轨道背景（`--c-bg-sunken`）。
    pub bg_sunken: Hsla,
    /// 内部细分隔线与壳层接缝（`--c-border-subtle`）。
    pub border_subtle: Hsla,
    /// 默认卡片与容器边框（`--c-border`）。
    pub border: Hsla,
    /// 交互控件、悬停强调与弹窗边框（`--c-border-strong`）。
    pub border_strong: Hsla,
    /// 卡片顶部 `1px` 内高光（`--c-card-highlight`）。
    pub card_highlight: Hsla,
    /// WinUI 3 `ControlElevationBorder` 顶部高光色（暗色显著，浅色克制）。
    pub elevation_top: Hsla,
    /// WinUI 3 `ControlElevationBorder` 底部压重色（浅色显著，暗色克制）。
    pub elevation_bottom: Hsla,
    /// 模态弹窗遮罩背景。
    pub backdrop: Hsla,
    /// 主正文文字色（`--c-text`）。
    pub text: Hsla,
    /// 次级标题与说明文字色（`--c-text-secondary`）。
    pub text_secondary: Hsla,
    /// 弱化辅助与元数据文字色（`--c-text-muted`）。
    pub text_muted: Hsla,
    /// 主色实心填充上的前景文字色（`--c-text-on-color`）。
    pub text_on_color: Hsla,
    /// Otoha Teal 主交互色（`--c-primary`）。
    pub primary: Hsla,
    /// 主交互色悬停态（`--c-primary-light`）。
    pub primary_hover: Hsla,
    /// 主交互色按压态（`--c-primary-dark`）。
    pub primary_active: Hsla,
    /// 主交互色浅底渲染（`--c-primary-bg`）。
    pub primary_bg: Hsla,
    /// 在线 / 正常语义前景色（`--c-signal`）。
    pub signal: Hsla,
    /// 在线 / 正常语义底色（`--c-signal-bg`）。
    pub signal_bg: Hsla,
    /// 警告语义前景色（`--c-warning`）。
    pub warning: Hsla,
    /// 警告语义底色（`--c-warning-bg`）。
    pub warning_bg: Hsla,
    /// 错误 / 破坏性语义前景色（`--c-error`）。
    pub error: Hsla,
    /// 错误 / 破坏性语义底色（`--c-error-bg`）。
    pub error_bg: Hsla,
    /// 信息提示语义前景色（`--c-info`）。
    pub info: Hsla,
    /// 信息提示语义底色（`--c-info-bg`）。
    pub info_bg: Hsla,
    /// 中性胶囊底色。
    pub neutral_bg: Hsla,
    /// 导航项与幽灵按钮悬停底色。
    pub hover_tint: Hsla,
    /// 文本选区高亮底色。
    pub selection_bg: Hsla,
    /// 圆角阶梯令牌。
    pub radius: RadiusTokens,
    /// Fluent 2 动效参数令牌。
    pub motion: MotionTokens,
    /// 是否启用减弱动效（综合系统 `reduce_motion` 与用户偏好）。
    pub reduced_motion: bool,
    /// 正文无衬线字体回退栈（静态描述）。
    pub ui_font: FontStack,
    /// 等宽数字/代码字体回退栈（静态描述）。
    pub mono_font: FontStack,
    /// 等宽数字/代码/路径通用字体族名称（兼容直接 `.font_family(...)` 调用）。
    pub font_mono: &'static str,
}

impl Global for FluentTheme {}

impl FluentTheme {
    /// 按明暗模式构造对应主题令牌。
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    /// 绑定减弱动效标志（系统与用户任一开启即跳过过渡动画）。
    pub fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    /// 返回 `mica_shell` 使用的柔和 135° 环境光微渐变背景。
    pub fn ambient_gradient(&self) -> Background {
        let (from, to): (Hsla, Hsla) = match self.mode {
            ThemeMode::Dark => (rgb(0x21242b).into(), rgb(0x181a1f).into()),
            ThemeMode::Light => (rgb(0xf5f7fb).into(), rgb(0xebeff4).into()),
        };
        linear_gradient(135.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))
    }

    /// 返回导航项与幽灵按钮按压态底色（`--c-nav-active`）。
    pub fn nav_active(&self) -> Hsla {
        if self.mode == ThemeMode::Dark { rgba(0xffffff13).into() } else { rgba(0x0f172a12).into() }
    }

    /// 返回导航项与幽灵按钮按下瞬间的克制按压底色。
    pub fn nav_pressed(&self) -> Hsla {
        if self.mode == ThemeMode::Dark { rgba(0xffffff19).into() } else { rgba(0x0f172a17).into() }
    }

    /// 返回双拼键帽按下瞬间的柔和下陷底色（深色微沉、浅色微荫）。
    pub fn keycap_pressed_bg(&self) -> Hsla {
        if self.mode == ThemeMode::Dark { rgb(0x181a1f).into() } else { rgb(0xe4e8ef).into() }
    }

    /// 构造深色 Graphite 主题令牌。
    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            bg_shell: rgb(0x1c1d21).into(), bg_page: rgb(0x23252a).into(),
            bg_panel: rgb(0x2b2e34).into(), bg_elevated: rgb(0x343841).into(), bg_sunken: rgb(0x1d1f24).into(),
            border_subtle: rgba(0xffffff0d).into(), border: rgba(0xffffff16).into(), border_strong: rgba(0xffffff25).into(),
            card_highlight: rgba(0xffffff0c).into(), elevation_top: rgba(0xffffff1f).into(), elevation_bottom: rgba(0x00000052).into(),
            backdrop: rgba(0x0b0c0fa6).into(),
            text: rgb(0xf2f4f8).into(), text_secondary: rgb(0xb5bdc9).into(),
            text_muted: rgb(0x848e9d).into(), text_on_color: rgb(0x061c1b).into(),
            primary: rgb(0x24c4b6).into(), primary_hover: rgb(0x3cd8ca).into(),
            primary_active: rgb(0x169e93).into(), primary_bg: rgba(0x24c4b621).into(),
            signal: rgb(0x34d399).into(), signal_bg: rgba(0x34d39921).into(),
            warning: rgb(0xf5b942).into(), warning_bg: rgba(0xf5b94221).into(),
            error: rgb(0xf46b7a).into(), error_bg: rgba(0xf46b7a21).into(),
            info: rgb(0x60a5fa).into(), info_bg: rgba(0x60a5fa21).into(),
            neutral_bg: rgba(0xffffff12).into(), hover_tint: rgba(0xffffff0d).into(), selection_bg: rgba(0x24c4b644).into(),
            radius: RadiusTokens::default(), motion: MotionTokens::default(), reduced_motion: false,
            ui_font: FontStack::UI, mono_font: FontStack::MONO, font_mono: "monospace",
        }
    }

    /// 构造浅色 Cool Alabaster 主题令牌。
    pub fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            bg_shell: rgb(0xf1f3f6).into(), bg_page: rgb(0xf8f9fb).into(),
            bg_panel: rgb(0xffffff).into(), bg_elevated: rgb(0xffffff).into(), bg_sunken: rgb(0xeef1f5).into(),
            border_subtle: rgba(0x0f172a0e).into(), border: rgba(0x0f172a16).into(), border_strong: rgba(0x0f172a26).into(),
            card_highlight: rgba(0xffffffeb).into(), elevation_top: rgba(0xffffffff).into(), elevation_bottom: rgba(0x0f172a36).into(),
            backdrop: rgba(0x0f172a59).into(),
            text: rgb(0x111827).into(), text_secondary: rgb(0x4b5563).into(),
            text_muted: rgb(0x647082).into(), text_on_color: rgb(0xffffff).into(),
            primary: rgb(0x0d8a80).into(), primary_hover: rgb(0x0f9d92).into(),
            primary_active: rgb(0x0a6d65).into(), primary_bg: rgba(0x0d8a8017).into(),
            signal: rgb(0x059669).into(), signal_bg: rgba(0x0596691a).into(),
            warning: rgb(0xb45309).into(), warning_bg: rgba(0xb453091a).into(),
            error: rgb(0xdc2626).into(), error_bg: rgba(0xdc262617).into(),
            info: rgb(0x2563eb).into(), info_bg: rgba(0x2563eb17).into(),
            neutral_bg: rgba(0x0f172a0f).into(), hover_tint: rgba(0x0f172a0b).into(), selection_bg: rgba(0x0d8a8038).into(),
            radius: RadiusTokens::default(), motion: MotionTokens::default(), reduced_motion: false,
            ui_font: FontStack::UI, mono_font: FontStack::MONO, font_mono: "monospace",
        }
    }

    /// 返回卡片与次级按钮常态的方向性阴影栈（顶部内高光 + 底部压重 + 垂直软投影）。
    pub fn card_shadows(&self) -> Vec<BoxShadow> {
        let drop: Hsla = if self.mode == ThemeMode::Dark { rgba(0x00000045).into() } else { rgba(0x0f172a18).into() };
        vec![inset_edge(self.elevation_top, 1.0), inset_edge(self.elevation_bottom, -1.0), drop_shadow(drop, 2.0, 6.0, 0.0)]
    }

    /// 返回可交互卡片悬停抬升态的方向性软阴影栈（对应 `--shadow-card-hover`）。
    pub fn card_shadows_hover(&self) -> Vec<BoxShadow> {
        let (lg, sm): (Hsla, Hsla) = if self.mode == ThemeMode::Dark {
            (rgba(0x0000004d).into(), rgba(0x0000002e).into())
        } else {
            (rgba(0x0f172a12).into(), rgba(0x0f172a0a).into())
        };
        vec![inset_edge(self.elevation_top, 1.0), inset_edge(self.elevation_bottom, -1.0), drop_shadow(lg, 4.0, 12.0, 0.0), drop_shadow(sm, 1.0, 2.0, 0.0)]
    }

    /// 返回次级按钮常态的方向性 `ControlElevationBorder` 阴影栈（顶缘微光 + 底缘轻压 + 柔和接地影）。
    pub fn secondary_btn_shadows(&self) -> Vec<BoxShadow> {
        let drop: Hsla = if self.mode == ThemeMode::Dark { rgba(0x00000033).into() } else { rgba(0x0f172a12).into() };
        vec![inset_edge(self.elevation_top, 1.0), inset_edge(self.elevation_bottom, -1.0), drop_shadow(drop, 1.0, 2.0, 0.0)]
    }

    /// 返回主操作按钮常态的方向性顶部细高光、底缘微压与克制接地影。
    pub fn primary_btn_shadows(&self) -> Vec<BoxShadow> {
        let drop: Hsla = if self.mode == ThemeMode::Dark { rgba(0x00000033).into() } else { rgba(0x0d8a8026).into() };
        vec![inset_edge(rgba(0xffffff29).into(), 1.0), inset_edge(rgba(0x00000022).into(), -1.0), drop_shadow(drop, 1.0, 3.0, 0.0)]
    }

    /// 返回按钮与交互卡片按压态收敛阴影（移除外投影，仅保留极轻的顶部内缘细阴影）。
    pub fn pressed_btn_shadows(&self) -> Vec<BoxShadow> {
        let top: Hsla = if self.mode == ThemeMode::Dark { rgba(0x00000033).into() } else { rgba(0x0f172a16).into() };
        vec![inset_shadow(top, 1.0, 1.5, 0.0)]
    }

    /// 返回双拼实体键帽常态阴影栈（顶缘细微高光 + 克制接地外投影）。
    pub fn keycap_shadows(&self) -> Vec<BoxShadow> {
        let drop: Hsla = if self.mode == ThemeMode::Dark { rgba(0x00000040).into() } else { rgba(0x0f172a18).into() };
        vec![inset_edge(self.elevation_top, 1.0), drop_shadow(drop, 1.5, 3.0, 0.0)]
    }

    /// 返回双拼键帽按压态阴影栈（移除外投影并转为克制的顶部内凹轻阴影）。
    pub fn keycap_shadows_pressed(&self) -> Vec<BoxShadow> {
        let cavity: Hsla = if self.mode == ThemeMode::Dark { rgba(0x0000003d).into() } else { rgba(0x0f172a1a).into() };
        vec![inset_shadow(cavity, 1.5, 2.0, 0.0)]
    }

    /// 返回分段选择器选中胶囊的方向性微投影。
    pub fn segment_shadows(&self) -> Vec<BoxShadow> {
        let drop: Hsla = if self.mode == ThemeMode::Dark { rgba(0x00000044).into() } else { rgba(0x0f172a18).into() };
        vec![inset_edge(self.elevation_top, 1.0), drop_shadow(drop, 1.0, 3.0, 0.0)]
    }

    /// 返回模态弹窗的方向性深投影。
    pub fn modal_shadows(&self) -> Vec<BoxShadow> {
        let drop: Hsla = if self.mode == ThemeMode::Dark { rgba(0x0000007a).into() } else { rgba(0x0f172a2e).into() };
        vec![inset_edge(self.card_highlight, 1.0), drop_shadow(drop, 16.0, 40.0, -4.0)]
    }
}

fn inset_edge(color: Hsla, offset_y: f32) -> BoxShadow {
    inset_shadow(color, offset_y, 0.0, 0.0)
}

fn inset_shadow(color: Hsla, offset_y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(offset_y)), blur_radius: px(blur), spread_radius: px(spread), inset: true }
}

fn drop_shadow(color: Hsla, offset_y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(offset_y)), blur_radius: px(blur), spread_radius: px(spread), inset: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dark_and_light_surface_layers_are_distinct() {
        let (dark, light) = (FluentTheme::dark(), FluentTheme::light());
        assert_eq!((dark.mode, light.mode), (ThemeMode::Dark, ThemeMode::Light));
        assert!(dark.bg_shell != dark.bg_page && dark.bg_page != dark.bg_panel && dark.bg_panel != dark.bg_elevated && dark.bg_panel != dark.bg_sunken);
        assert!(light.bg_shell != light.bg_page && light.bg_page != light.bg_panel && light.bg_panel != light.bg_sunken);
    }
    #[test]
    fn cubic_bezier_matches_fluent_decelerate_shape() {
        let m = MotionTokens::default();
        assert!((MotionTokens::sample_cubic_bezier(m.decelerate_bezier, 0.0)).abs() < 1e-4);
        assert!((MotionTokens::sample_cubic_bezier(m.decelerate_bezier, 1.0) - 1.0).abs() < 1e-4);
        assert!(MotionTokens::sample_cubic_bezier(m.decelerate_bezier, 0.3) > 0.7);
    }
}
