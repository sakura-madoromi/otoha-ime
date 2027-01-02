//! 跨平台中英文字体栈（方案 B2）与 GPUI 0.3 清晰渲染初始化。
//!
//! - 内嵌 OFL-1.1 静态 `Geist` 与 `Geist Mono`（`Regular 400` / `Medium 500` / `SemiBold 600`）TTF，
//!   避免 Linux 下 GPUI 0.3 `fontdb`/`swash` 不支持 WOFF2 与可变字重轴的问题；
//! - 启动时调用 [`init_typography`] 切换 `TextRenderingMode::Grayscale` 消除亚像素彩边，
//!   并结合 `all_font_names()` 实时解析真实存在的首字体（优先本机 `HarmonyOS Sans SC` → 内嵌 `Geist`），
//!   彻底规避 GPUI 0.3 首字体缺失时连带丢弃 `FontFallbacks` 与字重的行为。

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::OnceLock;

use gpui::{App, Font, FontFallbacks, SharedString, Styled, TextRenderingMode};

const GEIST_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Geist-Regular.ttf");
const GEIST_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Geist-Medium.ttf");
const GEIST_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Geist-SemiBold.ttf");
const GEIST_MONO_REGULAR: &[u8] = include_bytes!("../../assets/fonts/GeistMono-Regular.ttf");
const GEIST_MONO_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/GeistMono-Medium.ttf");
const GEIST_MONO_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/GeistMono-SemiBold.ttf");

/// 界面正文无衬线字体优先级列表（优先系统 `HarmonyOS Sans SC`，次选内嵌静态 `Geist` + CJK 回退）。
pub const UI_FONT_PRIORITY: &[&str] = &[
    "HarmonyOS Sans SC",
    "Geist",
    "Sarasa UI SC",
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "PingFang SC",
    "Microsoft YaHei UI",
    "Noto Sans SC",
    "Inter",
    "DejaVu Sans",
];

/// 等宽数字、版本与代码字体优先级列表（优先内嵌静态 `Geist Mono` + 系统等宽回退）。
pub const MONO_FONT_PRIORITY: &[&str] = &[
    "Geist Mono",
    "JetBrains Mono",
    "Fira Code",
    "Noto Sans Mono CJK SC",
    "Cascadia Code",
    "DejaVu Sans Mono",
];

/// 字体族优先级栈描述（静态常量视图，保持既有接口兼容）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontStack {
    /// 首选主字体族名称。
    pub primary: &'static str,
    /// 按优先级排列的回退字体族列表（包含 OFL / CJK 与通用族兜底）。
    pub fallbacks: &'static [&'static str],
}

/// 界面正文默认静态字体栈常量。
pub const UI_FONT_STACK: FontStack = FontStack {
    primary: "HarmonyOS Sans SC",
    fallbacks: &[
        "Geist",
        "Sarasa UI SC",
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "Microsoft YaHei UI",
        "Inter",
        "DejaVu Sans",
        "sans-serif",
    ],
};

/// 等宽数字、代码与路径默认静态字体栈常量。
pub const MONO_FONT_STACK: FontStack = FontStack {
    primary: "Geist Mono",
    fallbacks: &[
        "JetBrains Mono",
        "Fira Code",
        "Noto Sans Mono CJK SC",
        "DejaVu Sans Mono",
        "monospace",
    ],
};

impl FontStack {
    /// 界面正文默认字体栈别名。
    pub const UI: Self = UI_FONT_STACK;
    /// 等宽字体栈别名。
    pub const MONO: Self = MONO_FONT_STACK;

    /// 构造供 `gpui::Font` 使用的 `FontFallbacks` 实例。
    pub fn to_fallbacks(&self) -> FontFallbacks {
        FontFallbacks::from_fonts(self.fallbacks.iter().map(|s| (*s).to_owned()).collect())
    }

    /// 构造携带完整回退链的 `gpui::Font` 描述符。
    pub fn to_gpui_font(&self) -> Font {
        Font {
            family: self.primary.into(),
            fallbacks: Some(self.to_fallbacks()),
            ..Default::default()
        }
    }

    /// 按优先顺序依次迭代主字体及全部回退字体族名称。
    pub fn families(&self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.primary).chain(self.fallbacks.iter().copied())
    }
}

/// 经运行期系统字体库探测后的已解析字体栈（保证 `primary` 在平台字体库中存在）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFontStack {
    /// 已确认可用的首选主字体族名称。
    pub primary: SharedString,
    /// 按优先级排列的已安装回退字体链。
    pub fallbacks: FontFallbacks,
}

impl ResolvedFontStack {
    /// 按 `priority` 与已安装字体集合解析首个可用主字体及剩余有序回退链。
    pub fn resolve(
        priority: &[&str],
        installed: &HashSet<String>,
        default_primary: &'static str,
    ) -> Self {
        let mut found: Vec<String> = priority
            .iter()
            .filter(|name| installed.contains(**name))
            .map(|s| (*s).to_owned())
            .collect();
        let primary: SharedString = if !found.is_empty() {
            found.remove(0).into()
        } else {
            default_primary.into()
        };
        Self { primary, fallbacks: FontFallbacks::from_fonts(found) }
    }

    /// 将主字体族与回退链绑定至任意 `gpui::Styled` 元素，且不覆写已设置的字重与斜体样式。
    pub fn apply<E: Styled>(&self, mut el: E) -> E {
        let ts = el.text_style();
        ts.font_family = Some(self.primary.clone());
        ts.font_fallbacks = Some(self.fallbacks.clone());
        el
    }

    /// 构造携带完整回退链的 `gpui::Font` 描述符。
    pub fn to_gpui_font(&self) -> Font {
        Font {
            family: self.primary.clone(),
            fallbacks: Some(self.fallbacks.clone()),
            ..Default::default()
        }
    }
}

/// 经启动初始化后的正文与等宽双字体栈快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTypography {
    /// 界面正文与 CJK 回退字体栈。
    pub ui: ResolvedFontStack,
    /// 等宽数字、版本与路径字体栈。
    pub mono: ResolvedFontStack,
}

static RESOLVED_TYPOGRAPHY: OnceLock<ResolvedTypography> = OnceLock::new();

/// 返回内嵌 OFL-1.1 静态 TTF 字节列表（`Geist` 与 `Geist Mono` 各 400/500/600 三字重）。
pub fn embedded_ofl_fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(GEIST_REGULAR),
        Cow::Borrowed(GEIST_MEDIUM),
        Cow::Borrowed(GEIST_SEMIBOLD),
        Cow::Borrowed(GEIST_MONO_REGULAR),
        Cow::Borrowed(GEIST_MONO_MEDIUM),
        Cow::Borrowed(GEIST_MONO_SEMIBOLD),
    ]
}

/// 初始化应用排版系统：启用灰度抗锯齿、注册内嵌 OFL 字体并解析本机最优字体栈。
///
/// 应在 `gpui_platform::application().run(|cx| { ... })` 中打开首个窗口之前调用一次。
/// 返回解析后的界面正文 [`ResolvedFontStack`] 并同步缓存正文与等宽双栈供全局复用。
pub fn init_typography(cx: &mut App) -> ResolvedFontStack {
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
    let _ = cx.text_system().add_fonts(embedded_ofl_fonts());
    let installed: HashSet<String> = cx.text_system().all_font_names().into_iter().collect();
    let typography = ResolvedTypography {
        ui: ResolvedFontStack::resolve(UI_FONT_PRIORITY, &installed, "Geist"),
        mono: ResolvedFontStack::resolve(MONO_FONT_PRIORITY, &installed, "Geist Mono"),
    };
    let ui = typography.ui.clone();
    let _ = RESOLVED_TYPOGRAPHY.set(typography);
    ui
}

/// 返回当前生效的界面正文已解析字体栈（未初始化时回退至默认静态栈）。
pub fn active_ui_font() -> ResolvedFontStack {
    RESOLVED_TYPOGRAPHY
        .get()
        .map(|t| t.ui.clone())
        .unwrap_or_else(|| ResolvedFontStack {
            primary: "Geist".into(),
            fallbacks: UI_FONT_STACK.to_fallbacks(),
        })
}

/// 返回当前生效的等宽已解析字体栈（未初始化时回退至默认静态栈）。
pub fn active_mono_font() -> ResolvedFontStack {
    RESOLVED_TYPOGRAPHY
        .get()
        .map(|t| t.mono.clone())
        .unwrap_or_else(|| ResolvedFontStack {
            primary: MONO_FONT_STACK.primary.into(),
            fallbacks: MONO_FONT_STACK.to_fallbacks(),
        })
}

/// 为任意 `Styled` 元素应用当前正文主字体与 CJK 回退链（不覆写 `font_weight`）。
pub fn apply_ui<E: Styled>(el: E) -> E {
    if let Some(typo) = RESOLVED_TYPOGRAPHY.get() {
        typo.ui.apply(el)
    } else {
        active_ui_font().apply(el)
    }
}

/// 为任意 `Styled` 元素应用当前等宽主字体与回退链（不覆写 `font_weight`）。
pub fn apply_mono<E: Styled>(el: E) -> E {
    if let Some(typo) = RESOLVED_TYPOGRAPHY.get() {
        typo.mono.apply(el)
    } else {
        active_mono_font().apply(el)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{FontWeight, div};

    #[test]
    fn embedded_ofl_fonts_are_valid_sfnt_ttf_payloads() {
        let fonts = embedded_ofl_fonts();
        assert_eq!(fonts.len(), 6);
        for bytes in fonts {
            assert!(bytes.len() > 16_000, "unexpectedly small TTF asset");
            assert_eq!(&bytes[..4], &[0x00, 0x01, 0x00, 0x00], "expected TrueType sfnt header");
        }
    }

    #[test]
    fn resolved_stack_prefers_harmonyos_when_installed_and_falls_back_to_geist() {
        let with_harmony: HashSet<String> =
            ["HarmonyOS Sans SC", "Geist", "Noto Sans CJK SC"].into_iter().map(str::to_owned).collect();
        let resolved = ResolvedFontStack::resolve(UI_FONT_PRIORITY, &with_harmony, "Geist");
        assert_eq!(resolved.primary.as_ref(), "HarmonyOS Sans SC");
        assert_eq!(resolved.fallbacks.fallback_list(), &["Geist", "Noto Sans CJK SC"]);

        let without_harmony: HashSet<String> =
            ["Geist", "Noto Sans CJK SC", "Microsoft YaHei UI"].into_iter().map(str::to_owned).collect();
        let resolved_b = ResolvedFontStack::resolve(UI_FONT_PRIORITY, &without_harmony, "Geist");
        assert_eq!(resolved_b.primary.as_ref(), "Geist");
        assert_eq!(resolved_b.fallbacks.fallback_list(), &["Noto Sans CJK SC", "Microsoft YaHei UI"]);
    }

    #[test]
    fn apply_helpers_preserve_existing_font_weight() {
        let mut el = apply_mono(div().font_weight(FontWeight::MEDIUM));
        assert_eq!(el.text_style().font_weight, Some(FontWeight::MEDIUM));
        assert_eq!(el.text_style().font_family.as_deref(), Some("Geist Mono"));
        assert!(el.text_style().font_fallbacks.is_some());
    }

    #[test]
    fn static_font_stack_constants_keep_backward_compatibility() {
        assert_eq!(FontStack::UI.primary, "HarmonyOS Sans SC");
        assert!(FontStack::UI.fallbacks.contains(&"Noto Sans CJK SC"));
        assert_eq!(FontStack::MONO.primary, "Geist Mono");
        assert_eq!(FontStack::MONO.fallbacks.last(), Some(&"monospace"));
    }
}
