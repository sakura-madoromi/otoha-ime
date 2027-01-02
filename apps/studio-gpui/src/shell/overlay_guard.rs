//! 模态弹窗与高层浮层的滚轮隔离与命中遮挡护栏（`overlay_guard`）。
//!
//! GPUI 0.3.0 的滚动与命中分发规则：
//! - `Frame::hit_test` 按后绘优先逆序扫描 `hitboxes`：仅当命中 `HitboxBehavior::BlockMouse`
//!   （由 `.occlude()` 声明）时才会 `break`，将底层容器从 `mouse_hit_test.ids` 中排除，
//!   同时阻断底层的 `is_hovered()` 与 `should_handle_scroll()`；
//! - `div.rs::paint_scroll_listener`（`.overflow_y_scroll()`）在冒泡阶段触发且不主动调用
//!   `cx.stop_propagation()`，若浮层未声明 `.occlude()` 且未拦截滚轮冒泡，滚轮事件会穿透至
//!   下层 `otoha-page-scroll` 导致两层同时滚动；
//! - 在浮层最外层遮罩节点挂载 `.occlude().on_scroll(|_, _, cx| cx.stop_propagation())`：
//!   其子元素（弹窗内 `.overflow_y_scroll()` 列表与交互控件）位于命中栈更上层、监听器列表
//!   更靠后，因而在冒泡逆序中先完成弹窗内列表滚动，再由外层浮层吞噬冒泡并彻底阻断下层穿透。

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Div, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement, Pixels, Style,
    Styled, Window, div, point, px, size,
};

/// 为模态对话框、命令面板或浮动提示层附加全量鼠标遮挡（`.occlude()`）与事件冒泡阻断。
///
/// 必须施加在浮层最外层节点（父于弹窗内部滚动列表与交互控件）：
/// - `.occlude()`（`HitboxBehavior::BlockMouse`）使 `Frame::hit_test` 在浮层边界立即截断，
///   底层一切元素同时失去 `is_hovered()` 与 `should_handle_scroll()`，根绝悬停高亮、提示气泡、
///   点击与滚轮穿透；
/// - `on_any_mouse_down` / `on_any_mouse_up` / `on_scroll` 在冒泡阶段调用 `cx.stop_propagation()`：
///   弹窗内部的子控件与 `.overflow_y_scroll()` 列表在冒泡逆序中先执行，随后在浮层外框被彻底吞噬，
///   无论点击遮罩空白、右键/中键点击还是列表顶底过滚均不会触及底层 `page_canvas` 或侧栏。
pub(crate) fn lock_overlay_scroll(overlay: Div) -> Div {
    let mut overlay = overlay
        .occlude()
        .on_any_mouse_down(|_ev, _window, cx| cx.stop_propagation())
        .on_scroll(|_ev, _window, cx| cx.stop_propagation());
    overlay
        .interactivity()
        .on_any_mouse_up(|_ev, _window, cx| cx.stop_propagation());
    overlay
}

/// 将页面视图内声明的模态浮层提升至全窗口视口 `(0, 0)` 顶层延迟绘制并锁定下层滚轮与命中。
///
/// 替代各视图各自重复实现的 `viewport_overlay` / `FullWindowOverlay`：
/// - 通过 `window.defer_draw(..., priority = 10, content_mask = None)` 脱离外层滚动容器裁切；
/// - 在全视口根节点同步应用 [`lock_overlay_scroll`]，确保整个窗口范围内无任何命中与滚轮泄漏。
pub(crate) fn viewport_modal_overlay(modal: Div) -> AnyElement {
    ViewportModalOverlay {
        modal: Some(lock_overlay_scroll(modal)),
    }
    .into_any_element()
}

struct ViewportModalOverlay {
    modal: Option<Div>,
}

impl Element for ViewportModalOverlay {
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
        let lid = window.request_layout(
            Style {
                size: size(px(0.0).into(), px(0.0).into()),
                ..Style::default()
            },
            [],
            cx,
        );
        (lid, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let vp = window.viewport_size();
        let mut root = lock_overlay_scroll(div().w(vp.width).h(vp.height).relative().child(modal))
            .into_any_element();
        root.layout_as_root(
            size(
                AvailableSpace::Definite(vp.width),
                AvailableSpace::Definite(vp.height),
            ),
            window,
            cx,
        );
        window.defer_draw(root, point(px(0.0), px(0.0)), 10, None);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::lock_overlay_scroll;
    use gpui::div;

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let entries = fs::read_dir(dir).expect("读取 studio-gpui 源码目录失败");
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn lock_overlay_scroll_constructs_div() {
        let _guarded = lock_overlay_scroll(div());
    }

    #[test]
    fn every_modal_and_palette_call_uses_lock_overlay_scroll() {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);
        files.sort();

        let overlay_builders = [
            "modal_dialog_with_options(",
            "modal_dialog(",
            "command_palette_overlay(",
        ];

        let mut total_calls = 0usize;
        for file in files {
            if file.ends_with("overlay_guard.rs") {
                continue;
            }
            let content = fs::read_to_string(&file).expect("读取源文件失败");
            for (line_idx, line) in content.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                for builder in overlay_builders {
                    if let Some(pos) = trimmed.find(builder) {
                        total_calls += 1;
                        let prefix = &trimmed[..pos];
                        let prev_line = line_idx
                            .checked_sub(1)
                            .and_then(|i| content.lines().nth(i))
                            .unwrap_or("");
                        assert!(
                            prefix.contains("lock_overlay_scroll(")
                                || prev_line.contains("lock_overlay_scroll("),
                            "浮层构造未包裹 lock_overlay_scroll: {}:{} -> {}",
                            file.display(),
                            line_idx + 1,
                            trimmed
                        );
                    }
                }
            }
        }
        assert!(
            total_calls >= 12,
            "预期至少覆盖 12 处模态弹窗/命令面板构造，实际仅发现 {total_calls} 处"
        );
    }

    #[test]
    fn shell_toast_overlay_is_guarded() {
        let shell_mod = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shell/mod.rs");
        let content = fs::read_to_string(&shell_mod).expect("读取 shell/mod.rs 失败");
        assert!(
            content.contains("lock_overlay_scroll("),
            "shell/mod.rs 的浮动 Toast 浮层必须通过 lock_overlay_scroll 阻断穿透"
        );
    }
}
