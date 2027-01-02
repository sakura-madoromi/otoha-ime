//! Linux Wayland / X11 CSD 窗口拖拽、双击最大化、右键窗口菜单与 8 向边缘缩放辅助。
//!
//! `gpui_platform_linux 0.3.0` 中 Wayland 与 X11 平台的 `on_hit_test_window_control`
//! 均为空实现，且平台层不会自动合成 CSD 边框缩放热区；因此本模块为客户端装饰模式提供：
//! - 顶栏与侧栏品牌头的原生移动（`start_window_move`）、双击最大化（`zoom_window`）与系统菜单（`show_window_menu`）；
//! - 顶栏交互控件的按下事件防冒泡辅助（不阻断 `on_click` 与 `.active()` 按压态）；
//! - 贴合窗口四边（`5px`）与四角（`10px × 10px`）的隐形缩放热区与方向光标，并严格遵循 `tiling`、最大化与全屏状态。

use gpui::{
    CursorStyle, Decorations, Div, InteractiveElement, MouseButton, ResizeEdge, Styled, Tiling,
    Window, WindowControls, div, px,
};

/// CSD 四边隐形缩放热区厚度（逻辑像素，避开顶栏按钮 `11px` 顶距与侧栏 `8px` 左边距）。
const EDGE_THICKNESS: f32 = 5.0;
/// CSD 四角隐形缩放热区尺寸（逻辑像素，避开右上角关闭钮 `14px` 右距与底栏 `10px` 底距）。
const CORNER_SIZE: f32 = 10.0;

/// 为 CSD 标题栏或品牌头挂载左键拖拽、双击最大化与右键系统窗口菜单处理器。
///
/// 非客户端装饰（`Decorations::Server`）下原样返回，不干扰系统标题栏行为。
pub(super) fn attach_csd_drag_handlers(
    el: Div,
    decorations: Decorations,
    controls: WindowControls,
) -> Div {
    if !matches!(decorations, Decorations::Client { .. }) {
        return el;
    }

    el.on_mouse_down(MouseButton::Left, move |ev, window, cx| match ev.click_count {
        1 => {
            window.start_window_move();
            cx.stop_propagation();
        }
        2 if controls.maximize => {
            window.zoom_window();
            cx.stop_propagation();
        }
        _ => {}
    })
    .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
        if controls.window_menu {
            window.show_window_menu(ev.position);
            cx.stop_propagation();
        }
    })
}

/// 阻止交互控件上的鼠标按下事件冒泡至外层 CSD 顶栏拖拽与右键菜单处理器。
///
/// GPUI 0.3 在 `paint_mouse_listeners` 中先注册 `mouse_down_listeners`，后注册
/// `on_click` 与 `.active()` 的内部 `MouseDownEvent` 监听器；冒泡阶段按逆序派发，
/// 因此在此调用 `cx.stop_propagation()` 可完整保留控件的按压态与点击回调，同时避免
/// 点击按钮或搜索槽位时误触发 `start_window_move()`、`zoom_window()` 或 `show_window_menu()`。
pub(super) fn stop_titlebar_drag<E: InteractiveElement>(el: E) -> E {
    el.on_mouse_down(MouseButton::Left, |_ev, _window, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_ev, _window, cx| cx.stop_propagation())
}

/// 根据窗口装饰模式、平铺边、最大化、全屏与可缩放标志计算当前应启用的缩放方向。
fn active_resize_edges(
    decorations: Decorations,
    maximized: bool,
    fullscreen: bool,
    resizable: bool,
) -> Vec<ResizeEdge> {
    if !resizable || maximized || fullscreen {
        return Vec::new();
    }
    let Decorations::Client { tiling } = decorations else {
        return Vec::new();
    };

    let mut edges = Vec::with_capacity(8);
    if !tiling.top {
        edges.push(ResizeEdge::Top);
    }
    if !tiling.bottom {
        edges.push(ResizeEdge::Bottom);
    }
    if !tiling.left {
        edges.push(ResizeEdge::Left);
    }
    if !tiling.right {
        edges.push(ResizeEdge::Right);
    }
    if !tiling.top && !tiling.left {
        edges.push(ResizeEdge::TopLeft);
    }
    if !tiling.top && !tiling.right {
        edges.push(ResizeEdge::TopRight);
    }
    if !tiling.bottom && !tiling.left {
        edges.push(ResizeEdge::BottomLeft);
    }
    if !tiling.bottom && !tiling.right {
        edges.push(ResizeEdge::BottomRight);
    }
    edges
}

/// 返回指定缩放边/角对应的平台方向光标。
fn cursor_for_edge(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// 构造单条隐形 CSD 缩放边/角热区。
///
/// 使用 `.occlude()` 拦截边缘 `5px` / 四角 `10px` 范围内的底层悬停与标题栏拖拽命中，
/// 使边缘左键按下始终稳定触发 `window.start_window_resize(edge)`。
fn build_resize_handle(edge: ResizeEdge, tiling: Tiling) -> Div {
    let inset_left = if tiling.left { px(0.0) } else { px(CORNER_SIZE) };
    let inset_right = if tiling.right { px(0.0) } else { px(CORNER_SIZE) };
    let inset_top = if tiling.top { px(0.0) } else { px(CORNER_SIZE) };
    let inset_bottom = if tiling.bottom { px(0.0) } else { px(CORNER_SIZE) };

    let positioned = match edge {
        ResizeEdge::Top => div()
            .top(px(0.0))
            .left(inset_left)
            .right(inset_right)
            .h(px(EDGE_THICKNESS)),
        ResizeEdge::Bottom => div()
            .bottom(px(0.0))
            .left(inset_left)
            .right(inset_right)
            .h(px(EDGE_THICKNESS)),
        ResizeEdge::Left => div()
            .left(px(0.0))
            .top(inset_top)
            .bottom(inset_bottom)
            .w(px(EDGE_THICKNESS)),
        ResizeEdge::Right => div()
            .right(px(0.0))
            .top(inset_top)
            .bottom(inset_bottom)
            .w(px(EDGE_THICKNESS)),
        ResizeEdge::TopLeft => div()
            .top(px(0.0))
            .left(px(0.0))
            .w(px(CORNER_SIZE))
            .h(px(CORNER_SIZE)),
        ResizeEdge::TopRight => div()
            .top(px(0.0))
            .right(px(0.0))
            .w(px(CORNER_SIZE))
            .h(px(CORNER_SIZE)),
        ResizeEdge::BottomLeft => div()
            .bottom(px(0.0))
            .left(px(0.0))
            .w(px(CORNER_SIZE))
            .h(px(CORNER_SIZE)),
        ResizeEdge::BottomRight => div()
            .bottom(px(0.0))
            .right(px(0.0))
            .w(px(CORNER_SIZE))
            .h(px(CORNER_SIZE)),
    };

    positioned
        .absolute()
        .occlude()
        .cursor(cursor_for_edge(edge))
        .on_mouse_down(MouseButton::Left, move |_ev, window, cx| {
            window.start_window_resize(edge);
            cx.stop_propagation();
        })
}

/// 渲染当前窗口所需的 CSD 边缘与四角缩放热区列表。
///
/// 在服务端装饰、最大化、全屏或不可缩放窗口下返回空集合，避免遮挡边缘控件。
pub(super) fn render_resize_handles(decorations: Decorations, window: &Window) -> Vec<Div> {
    let edges = active_resize_edges(
        decorations,
        window.is_maximized(),
        window.is_fullscreen(),
        window.is_resizable(),
    );
    let Decorations::Client { tiling } = decorations else {
        return Vec::new();
    };

    edges.into_iter().map(|edge| build_resize_handle(edge, tiling)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_decorations_produce_no_resize_handles() {
        assert!(active_resize_edges(Decorations::Server, false, false, true).is_empty());
    }

    #[test]
    fn maximized_fullscreen_and_non_resizable_produce_no_handles() {
        let client = Decorations::Client { tiling: Tiling::default() };
        assert!(active_resize_edges(client, true, false, true).is_empty());
        assert!(active_resize_edges(client, false, true, true).is_empty());
        assert!(active_resize_edges(client, false, false, false).is_empty());
        assert!(
            active_resize_edges(Decorations::Client { tiling: Tiling::tiled() }, false, false, true)
                .is_empty()
        );
    }

    #[test]
    fn floating_client_window_enables_all_eight_edges() {
        let edges =
            active_resize_edges(Decorations::Client { tiling: Tiling::default() }, false, false, true);
        assert_eq!(edges.len(), 8);
        for expected in [
            ResizeEdge::Top,
            ResizeEdge::Bottom,
            ResizeEdge::Left,
            ResizeEdge::Right,
            ResizeEdge::TopLeft,
            ResizeEdge::TopRight,
            ResizeEdge::BottomLeft,
            ResizeEdge::BottomRight,
        ] {
            assert!(edges.contains(&expected));
        }
    }

    #[test]
    fn left_snapped_window_only_enables_right_edge() {
        let tiling = Tiling { top: true, bottom: true, left: true, right: false };
        let edges = active_resize_edges(Decorations::Client { tiling }, false, false, true);
        assert_eq!(edges, vec![ResizeEdge::Right]);
    }

    #[test]
    fn top_left_tiled_window_enables_bottom_right_and_corner() {
        let tiling = Tiling { top: true, bottom: false, left: true, right: false };
        let edges = active_resize_edges(Decorations::Client { tiling }, false, false, true);
        assert_eq!(edges, vec![ResizeEdge::Bottom, ResizeEdge::Right, ResizeEdge::BottomRight]);
    }

    #[test]
    fn cursor_mapping_covers_all_eight_directions() {
        assert_eq!(cursor_for_edge(ResizeEdge::Top), CursorStyle::ResizeUpDown);
        assert_eq!(cursor_for_edge(ResizeEdge::Bottom), CursorStyle::ResizeUpDown);
        assert_eq!(cursor_for_edge(ResizeEdge::Left), CursorStyle::ResizeLeftRight);
        assert_eq!(cursor_for_edge(ResizeEdge::Right), CursorStyle::ResizeLeftRight);
        assert_eq!(cursor_for_edge(ResizeEdge::TopLeft), CursorStyle::ResizeUpLeftDownRight);
        assert_eq!(cursor_for_edge(ResizeEdge::BottomRight), CursorStyle::ResizeUpLeftDownRight);
        assert_eq!(cursor_for_edge(ResizeEdge::TopRight), CursorStyle::ResizeUpRightDownLeft);
        assert_eq!(cursor_for_edge(ResizeEdge::BottomLeft), CursorStyle::ResizeUpRightDownLeft);
    }
}
