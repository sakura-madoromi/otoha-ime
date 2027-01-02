//! 仪表板通用排版辅助（千分位格式化、颜色插值、9 项动态副标题）与全视口浮层容器。

use gpui::{
    AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, Pixels, Position, Style, Window, deferred, point,
    size,
};

use crate::data::StatsReport;

/// 将无符号整数格式化为千分位逗号字符串（如 `12,345`）。
pub(super) fn format_u64(value: u64) -> String {
    let raw = value.to_string();
    let len = raw.len();
    if len <= 3 {
        return raw;
    }
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in raw.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// 在两种 `Hsla` 颜色间按 `ratio ∈ [0.0, 1.0]` 执行线性混合（用于热力图 5 级插值）。
pub(super) fn blend_hsla(base: Hsla, accent: Hsla, ratio: f32) -> Hsla {
    let r = ratio.clamp(0.0, 1.0);
    let bg = base.to_rgb();
    let fg = accent.to_rgb();
    gpui::Rgba {
        r: bg.r + (fg.r - bg.r) * r,
        g: bg.g + (fg.g - bg.g) * r,
        b: bg.b + (fg.b - bg.b) * r,
        a: bg.a + (fg.a - bg.a) * r,
    }
    .into()
}

/// 返回各统计卡片对应的 9 项动态副标题文案（对齐 `DashboardView.vue::subtitleFor`）。
pub(super) fn subtitle_for(id: &str, report: &StatsReport) -> Option<String> {
    match id {
        "speed_kpi" => Some(format!("{} 字", format_u64(report.overview.chars_total))),
        "efficiency_kpi" => Some(format!("{} 键", format_u64(report.overview.keystrokes_total))),
        "neural_kpi" => Some(format!("{} 次预测", format_u64(report.overview.predict_calls))),
        "margin_confidence" => Some(format!("平均分差 {:.2}", report.overview.avg_margin)),
        "latency_histogram" => Some(format!("平均 {:.1} ms", report.overview.avg_latency_ms)),
        "source_breakdown" => Some(format!("{} 句", format_u64(report.sources.total()))),
        "daily_trend" => Some(format!("{} 天", report.daily.len())),
        "model_compare" => Some(format!("{} 个模型", report.models.len())),
        "scheme_compare" => Some(format!("{} 套方案", report.schemes.len())),
        _ => None,
    }
}

/// 将模态浮层元素提升至整窗视口顶层（脱离滚动容器裁切并覆盖整个窗口）。
pub(super) fn viewport_overlay(child: impl IntoElement) -> AnyElement {
    deferred(ViewportOverlay { child: child.into_any_element() })
        .with_priority(10)
        .into_any_element()
}

struct ViewportOverlay {
    child: AnyElement,
}

impl Element for ViewportOverlay {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let vp = window.viewport_size();
        let child_id = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            display: Display::Flex,
            size: size(vp.width.into(), vp.height.into()),
            ..Style::default()
        };
        (window.request_layout(style, [child_id], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let offset = point(-bounds.origin.x, -bounds.origin.y);
        window.with_element_offset(offset, |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
