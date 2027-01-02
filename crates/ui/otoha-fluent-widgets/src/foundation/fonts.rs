//! 跨平台中英文字体栈与等宽字体回退常量定义。
//!
//! 优先选用 `"HarmonyOS Sans SC"` 作为正文界面主字体，按顺序回退至 OFL / CJK
//! 开源无衬线字体与系统通用族；等宽栈用于版本号、路径、延迟指标与键帽展示。

use gpui::{Font, FontFallbacks};

/// 字体族优先级栈描述（首选主字体 + 有序回退链）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontStack {
    /// 首选主字体族名称。
    pub primary: &'static str,
    /// 按优先级排列的回退字体族列表（包含 OFL / CJK 与通用族兜底）。
    pub fallbacks: &'static [&'static str],
}

/// 界面正文默认字体栈：优先 `HarmonyOS Sans SC`，依次回退至 OFL / CJK 常见无衬线字体。
pub const UI_FONT_STACK: FontStack = FontStack {
    primary: "HarmonyOS Sans SC",
    fallbacks: &[
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "WenQuanYi Micro Hei",
        "Inter",
        "DejaVu Sans",
        "sans-serif",
    ],
};

/// 等宽数字、代码与路径默认字体栈。
pub const MONO_FONT_STACK: FontStack = FontStack {
    primary: "JetBrains Mono",
    fallbacks: &[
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_font_stack_prioritizes_harmonyos_sans_with_cjk_and_generic_fallbacks() {
        assert_eq!(FontStack::UI.primary, "HarmonyOS Sans SC");
        assert!(FontStack::UI.fallbacks.contains(&"Noto Sans CJK SC"));
        assert!(FontStack::UI.fallbacks.contains(&"Source Han Sans SC"));
        assert_eq!(FontStack::UI.fallbacks.last(), Some(&"sans-serif"));

        let font = FontStack::UI.to_gpui_font();
        assert_eq!(font.family.as_ref(), "HarmonyOS Sans SC");
        let list = font.fallbacks.expect("ui fallbacks").fallback_list().to_vec();
        assert_eq!(list.first().map(String::as_str), Some("Noto Sans CJK SC"));
    }

    #[test]
    fn mono_font_stack_ends_with_monospace_fallback() {
        assert_eq!(FontStack::MONO.primary, "JetBrains Mono");
        assert_eq!(FontStack::MONO.fallbacks.last(), Some(&"monospace"));
        let all: Vec<&str> = FontStack::MONO.families().collect();
        assert_eq!(all.first(), Some(&"JetBrains Mono"));
        assert_eq!(all.last(), Some(&"monospace"));
    }
}
