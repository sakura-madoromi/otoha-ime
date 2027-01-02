//! 内嵌纯 Rust 矢量 SVG 图标库（Lucide / Fluent 纤细单色线稿）。
//!
//! 所有图标统一采用 `viewBox="0 0 24 24"`、`stroke="#000000"`、`stroke-width="1.7"`、
//! 圆角端点与拐角，通过 `gpui::svg().data(...)` 交给内置 `resvg` 光栅化为 alpha 遮罩，
//! 并自动跟随 `.text_color(color)` 适配深浅双主题与交互状态（零新增系统依赖）。

use gpui::{Hsla, Pixels, Styled, Svg, Transformation, radians, svg};

/// Otoha Studio 标准矢量图标枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    /// 推理引擎 / CPU 芯片。
    Cpu,
    /// 输入方案 / 键盘。
    Keyboard,
    /// 词库与短语 / 书本。
    BookOpen,
    /// 数据统计 / 柱状图。
    BarChart,
    /// 偏好设置 / 滑块。
    Sliders,
    /// 检查更新 / 同步刷新。
    RefreshCw,
    /// 系统诊断 / 活性脉冲。
    Activity,
    /// 折叠侧栏。
    PanelLeft,
    /// 展开侧栏。
    PanelLeftOpen,
    /// 浅色主题 / 太阳。
    Sun,
    /// 深色主题 / 月亮。
    Moon,
    /// 搜索 / 命令面板。
    Search,
    /// 最小化 / 减号。
    Minus,
    /// 最大化 / 方框。
    Square,
    /// 关闭 / 叉号。
    X,
    /// 折叠箭头（向下，可配合旋转做展开动画）。
    ChevronDown,
    /// 新增 / 加号。
    Plus,
    /// 勾选 / 完成。
    Check,
    /// 成功圆圈勾选。
    CheckCircle,
    /// 告警三角形。
    AlertTriangle,
    /// 信息提示圆圈。
    Info,
    /// 错误圆圈叉号。
    XCircle,
    /// 隐私安全盾牌。
    Shield,
    /// 神经智能 / 星光。
    Sparkles,
    /// 复制。
    Copy,
    /// 删除 / 垃圾桶。
    Trash,
    /// 模型槽位 / 分层。
    Layers,
    /// 扩展包 / 包裹。
    Package,
    /// 规则与快捷键 / 闪电。
    Zap,
    /// 网络 / 镜像。
    Globe,
    /// 锁定 / 敏感输入。
    Lock,
    /// 无痕 / 隐藏。
    EyeOff,
    /// 繁简 / 语言。
    Languages,
    /// 候选数量 / 井号。
    Hash,
    /// 解码束宽 / 分支。
    GitBranch,
    /// 应用模式 / 窗口。
    AppWindow,
    /// 发布通道 / 双向切换。
    ArrowLeftRight,
    /// 匿名心跳 / 信号波。
    Radio,
    /// 回滚 / 撤销。
    RotateCcw,
    /// 外观主题 / 调色板。
    Palette,
    /// 系统托盘 / 归档收件箱。
    Tray,
    /// 命令行 / 自定义镜像。
    Terminal,
}

macro_rules! icon_svg {
    ($body:expr) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">"##,
            $body,
            "</svg>"
        )
        .as_bytes()
    };
}

impl IconName {
    /// 返回对应图标的精简 SVG 字节切片（`stroke-width="1.7"` 单色遮罩源）。
    pub fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::Cpu => icon_svg!(
                r#"<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9" y="9" width="6" height="6" rx="1"/><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>"#
            ),
            Self::Keyboard => icon_svg!(
                r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h.01M10 9h.01M14 9h.01M18 9h.01M6 12h.01M10 12h.01M14 12h.01M18 12h.01M7 15h10"/>"#
            ),
            Self::BookOpen => icon_svg!(
                r#"<path d="M2 5h6a4 4 0 0 1 4 4v11a3 3 0 0 0-3-3H2z"/><path d="M22 5h-6a4 4 0 0 0-4 4v11a3 3 0 0 1 3-3h7z"/>"#
            ),
            Self::BarChart => icon_svg!(r#"<path d="M4 20h16M7 16v-4M12 16V7M17 16v-7"/>"#),
            Self::Sliders => icon_svg!(
                r#"<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>"#
            ),
            Self::RefreshCw => icon_svg!(
                r#"<path d="M20 11a8 8 0 1 0 1.4 5.5"/><path d="M20 4v7h-7"/>"#
            ),
            Self::Activity => icon_svg!(r#"<path d="M3 12h4l3-7 4 14 3-7h4"/>"#),
            Self::PanelLeft => icon_svg!(
                r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9 4v16"/>"#
            ),
            Self::PanelLeftOpen => icon_svg!(
                r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9 4v16M13 9l3 3-3 3"/>"#
            ),
            Self::Sun => icon_svg!(
                r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>"#
            ),
            Self::Moon => icon_svg!(
                r#"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>"#
            ),
            Self::Search => icon_svg!(
                r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#
            ),
            Self::Minus => icon_svg!(r#"<path d="M5 12h14"/>"#),
            Self::Square => icon_svg!(r#"<rect x="6" y="6" width="12" height="12" rx="1.5"/>"#),
            Self::X => icon_svg!(r#"<path d="M6 6l12 12M18 6 6 18"/>"#),
            Self::ChevronDown => icon_svg!(r#"<path d="m6 9 6 6 6-6"/>"#),
            Self::Plus => icon_svg!(r#"<path d="M12 5v14M5 12h14"/>"#),
            Self::Check => icon_svg!(r#"<path d="m5 12 4.5 4.5L19 7"/>"#),
            Self::CheckCircle => icon_svg!(
                r#"<circle cx="12" cy="12" r="9"/><path d="m8.5 12 2.5 2.5 4.5-5"/>"#
            ),
            Self::AlertTriangle => icon_svg!(
                r#"<path d="M12 3.5 2.8 19.5a1 1 0 0 0 .87 1.5h16.66a1 1 0 0 0 .87-1.5L12 3.5z"/><path d="M12 9v4M12 17h.01"/>"#
            ),
            Self::Info => icon_svg!(
                r#"<circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/>"#
            ),
            Self::XCircle => icon_svg!(
                r#"<circle cx="12" cy="12" r="9"/><path d="m9.5 9.5 5 5M14.5 9.5l-5 5"/>"#
            ),
            Self::Shield => icon_svg!(
                r#"<path d="M12 3 4.5 6v6c0 4.6 3.2 7.8 7.5 9 4.3-1.2 7.5-4.4 7.5-9V6L12 3z"/><path d="m9 12 2 2 4-4"/>"#
            ),
            Self::Sparkles => icon_svg!(
                r#"<path d="M12 3l1.6 4.9L18.5 9.5l-4.9 1.6L12 16l-1.6-4.9L5.5 9.5l4.9-1.6L12 3z"/><path d="M19 15l.7 2.1L21.8 18l-2.1.7L19 20.8l-.7-2.1L16.2 18l2.1-.9L19 15z"/>"#
            ),
            Self::Copy => icon_svg!(
                r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>"#
            ),
            Self::Trash => icon_svg!(
                r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/>"#
            ),
            Self::Layers => icon_svg!(
                r#"<path d="M12 3 3 7.5 12 12l9-4.5L12 3z"/><path d="m3 12 9 4.5 9-4.5M3 16.5 12 21l9-4.5"/>"#
            ),
            Self::Package => icon_svg!(
                r#"<path d="M12 2.5 4 6.8v10.4L12 21.5l8-4.3V6.8L12 2.5z"/><path d="m4 6.8 8 4.4 8-4.4M12 11.2v10.3"/>"#
            ),
            Self::Zap => icon_svg!(r#"<path d="M13 2 4 14h7l-1 8 9-12h-7l1-8z"/>"#),
            Self::Globe => icon_svg!(
                r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>"#
            ),
            Self::Lock => icon_svg!(
                r#"<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#
            ),
            Self::EyeOff => icon_svg!(
                r#"<path d="M3 3l18 18"/><path d="M10.6 10.6a2 2 0 0 0 2.8 2.8"/><path d="M9.9 5.2A10 10 0 0 1 21 12a9.9 9.9 0 0 1-3 3.9M6.2 6.2A10 10 0 0 0 3 12a9.9 9.9 0 0 0 10.9 6.6"/>"#
            ),
            Self::Languages => icon_svg!(
                r#"<path d="M5 8h9M9.5 5v3M12 8c-.6 4-3 7-6 8.5M7 11c1.2 2 3.2 3.8 5.5 5"/><path d="m14 20 3.5-9 3.5 9M15.2 17h4.6"/>"#
            ),
            Self::Hash => icon_svg!(r#"<path d="M4 9h16M4 15h16M10 3 8 21M16 3l-2 18"/>"#),
            Self::GitBranch => icon_svg!(
                r#"<circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><path d="M6 8.5v7M18 8.5c0 4.5-6 3.5-12 6"/>"#
            ),
            Self::AppWindow => icon_svg!(
                r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M7 6.5h.01M10 6.5h.01"/>"#
            ),
            Self::ArrowLeftRight => icon_svg!(
                r#"<path d="m16 4 4 4-4 4M20 8H4M8 20l-4-4 4-4M4 16h16"/>"#
            ),
            Self::Radio => icon_svg!(
                r#"<circle cx="12" cy="12" r="2"/><path d="M16.2 7.8a6 6 0 0 1 0 8.4M7.8 16.2a6 6 0 0 1 0-8.4M19.1 4.9a10 10 0 0 1 0 14.2M4.9 19.1a10 10 0 0 1 0-14.2"/>"#
            ),
            Self::RotateCcw => icon_svg!(
                r#"<path d="M4 12a8 8 0 1 0 2.3-5.6L4 8.7"/><path d="M4 3.5v5.2h5.2"/>"#
            ),
            Self::Palette => icon_svg!(
                r#"<path d="M12 3a9 9 0 1 0 0 18h1.5a2.5 2.5 0 0 0 0-5H12a2 2 0 0 1-2-2 2 2 0 0 1 2-2h6a3 3 0 0 0 3-3c0-3.3-4-6-9-6z"/><circle cx="7.5" cy="11.5" r=".8"/><circle cx="9.5" cy="7.5" r=".8"/><circle cx="14.5" cy="7.5" r=".8"/>"#
            ),
            Self::Tray => icon_svg!(
                r#"<path d="M4 13h4l2 3h4l2-3h4"/><path d="M5 5h14l1 8v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-6l1-8z"/>"#
            ),
            Self::Terminal => icon_svg!(r#"<path d="m5 8 5 4-5 4M12 16h7"/>"#),
        }
    }
}

/// 构造指定尺寸与着色的矢量 SVG 图标元素。
pub fn icon(name: IconName, size_px: Pixels, color: Hsla) -> Svg {
    svg().data(name.svg_bytes()).size(size_px).text_color(color).flex_shrink_0()
}

/// 构造带旋转角度（弧度）的矢量 SVG 图标元素（如折叠箭头 `0 ↔ π`）。
pub fn icon_rotated(name: IconName, size_px: Pixels, color: Hsla, angle_rad: f32) -> Svg {
    icon(name, size_px, color).with_transformation(Transformation::rotate(radians(angle_rad)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_are_valid_svg_documents() {
        let all = [
            IconName::Cpu,
            IconName::Keyboard,
            IconName::BookOpen,
            IconName::BarChart,
            IconName::Sliders,
            IconName::RefreshCw,
            IconName::Activity,
            IconName::PanelLeft,
            IconName::PanelLeftOpen,
            IconName::Sun,
            IconName::Moon,
            IconName::Search,
            IconName::Minus,
            IconName::Square,
            IconName::X,
            IconName::ChevronDown,
            IconName::Plus,
            IconName::Check,
            IconName::CheckCircle,
            IconName::AlertTriangle,
            IconName::Info,
            IconName::XCircle,
            IconName::Shield,
            IconName::Sparkles,
            IconName::Copy,
            IconName::Trash,
            IconName::Layers,
            IconName::Package,
            IconName::Zap,
            IconName::Globe,
            IconName::Lock,
            IconName::EyeOff,
            IconName::Languages,
            IconName::Hash,
            IconName::GitBranch,
            IconName::AppWindow,
            IconName::ArrowLeftRight,
            IconName::Radio,
            IconName::RotateCcw,
            IconName::Palette,
            IconName::Tray,
            IconName::Terminal,
        ];
        for name in all {
            let text = std::str::from_utf8(name.svg_bytes()).expect("utf8 svg");
            assert!(text.starts_with("<svg ") && text.ends_with("</svg>"), "{name:?}");
            assert!(text.contains(r#"viewBox="0 0 24 24""#), "{name:?}");
        }
    }
}
