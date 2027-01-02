//! 纯 `gpui 0.3` 单行文本输入框（`FluentTextInput`）。
//!
//! 直接实现 `gpui::EntityInputHandler`，无需引入 `gpui-base`：
//! - 正确兼容 Wayland `zwp_text_input_v3`（单字节 ASCII 经 `KeyDownEvent`、多字节 CJK
//!   经 `replace_text_in_range`、预编辑经 `replace_and_mark_text_in_range`）与 X11 XIM；
//! - 通过 `ShapedLine::x_for_index` 向平台返回精确光标矩形以定位输入法候选框；
//! - 支持预编辑下划线、鼠标点击定位、Shift 选区、Backspace/Delete 及剪贴板操作。

mod buffer;
mod render;

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseDownEvent, Pixels, Point, ShapedLine, SharedString, UTF16Selection, Window,
    point, px, size,
};

use crate::foundation::theme::FluentTheme;
use buffer::TextBuffer;

/// `FluentTextInput` 对外发出的交互事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputEvent {
    /// 文本内容发生变化（携带最新单行文本）。
    Changed(String),
    /// 用户按下 Enter 提交当前文本。
    Submitted(String),
}

/// 纯 `gpui 0.3` Fluent 2 风格单行文本输入框实体。
pub struct FluentTextInput {
    pub(super) focus_handle: FocusHandle,
    pub(super) buffer: TextBuffer,
    pub(super) placeholder: SharedString,
    pub(super) theme: FluentTheme,
    pub(super) masked: bool,
    pub(super) last_layout: Option<ShapedLine>,
    pub(super) last_text_origin: Option<Point<Pixels>>,
}

impl FluentTextInput {
    /// 创建空白单行输入框实体，指定占位提示与初始主题。
    pub fn new(
        placeholder: impl Into<SharedString>,
        theme: FluentTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_value("", placeholder, theme, cx)
    }

    /// 创建带初始文本的单行输入框实体，光标置于末尾。
    pub fn with_value(
        initial: impl AsRef<str>,
        placeholder: impl Into<SharedString>,
        theme: FluentTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            buffer: TextBuffer::new(initial),
            placeholder: placeholder.into(),
            theme,
            masked: false,
            last_layout: None,
            last_text_origin: None,
        }
    }

    /// 链式配置掩码输入模式（以 `•` 遮蔽敏感文本并禁止剪贴板明文复制）。
    pub fn with_masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    /// 运行期切换掩码输入模式并触发重绘。
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        if self.masked != masked {
            self.masked = masked;
            cx.notify();
        }
    }

    /// 返回当前是否处于掩码模式。
    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// 将内部 UTF-8 字节偏移映射为当前渲染文本（明文或 `•` 掩码串）的字节偏移。
    pub(super) fn display_offset_for_utf8(&self, utf8_offset: usize) -> usize {
        if !self.masked {
            return utf8_offset;
        }
        self.buffer.utf8_to_char_index(utf8_offset) * '•'.len_utf8()
    }

    /// 将当前渲染文本的字节偏移反向映射为内部 UTF-8 字节偏移。
    pub(super) fn utf8_offset_for_display(&self, display_offset: usize) -> usize {
        if !self.masked {
            return display_offset;
        }
        let bullet_len = '•'.len_utf8();
        self.buffer.char_index_to_utf8(display_offset / bullet_len)
    }

    /// 返回当前已输入文本内容。
    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    /// 以程序方式重置文本内容，光标移动至末尾并触发重绘。
    pub fn set_text(&mut self, text: impl AsRef<str>, cx: &mut Context<Self>) {
        self.buffer.set_text(text);
        cx.notify();
    }

    /// 更新输入框主题令牌（用于深浅主题热切换）。
    pub fn set_theme(&mut self, theme: FluentTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn emit_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(self.buffer.text().to_string()));
        cx.notify();
    }

    pub(super) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        if let (Some(line), Some(origin)) = (&self.last_layout, self.last_text_origin) {
            let local_x = (event.position.x - origin.x).max(px(0.0));
            let display_offset = line.closest_index_for_x(local_x);
            let offset = self.utf8_offset_for_display(display_offset);
            self.buffer.move_to_utf8(offset, event.modifiers.shift);
            cx.notify();
        }
    }

    pub(super) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let primary_mod = mods.control || mods.platform;
        let key = event.keystroke.key.as_str();

        if primary_mod && !mods.alt {
            match key {
                "a" => {
                    self.buffer.select_all();
                    cx.notify();
                }
                "c" => {
                    if !self.masked
                        && let Some(selected) = self.buffer.selected_text()
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
                    }
                }
                "x" => {
                    if let Some(selected) = self.buffer.selected_text() {
                        if !self.masked {
                            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
                        }
                        self.buffer.replace_utf16(None, "");
                        self.emit_change(window, cx);
                    }
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.buffer.replace_utf16(None, &text);
                        self.emit_change(window, cx);
                    }
                }
                _ => {}
            }
            return;
        }

        match key {
            "backspace" if self.buffer.backspace() => self.emit_change(window, cx),
            "delete" if self.buffer.delete_forward() => self.emit_change(window, cx),
            "backspace" | "delete" => {}
            "left" => { self.buffer.move_left(mods.shift); cx.notify(); }
            "right" => { self.buffer.move_right(mods.shift); cx.notify(); }
            "home" => { self.buffer.move_to_utf8(0, mods.shift); cx.notify(); }
            "end" => { self.buffer.move_to_utf8(self.buffer.text().len(), mods.shift); cx.notify(); }
            "enter" => cx.emit(TextInputEvent::Submitted(self.buffer.text().to_string())),
            _ => {
                // Wayland zwp_text_input_v3 将单字节 ASCII 提交路由至此，多字节提交走 EntityInputHandler。
                if !mods.alt
                    && let Some(ch) = &event.keystroke.key_char
                    && !ch.chars().all(char::is_control)
                {
                    self.buffer.replace_utf16(None, ch);
                    self.emit_change(window, cx);
                }
            }
        }
    }
}

impl Focusable for FluentTextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<TextInputEvent> for FluentTextInput {}

impl EntityInputHandler for FluentTextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let (text, adjusted) = self.buffer.text_for_utf16_range(range_utf16);
        *adjusted_range = Some(adjusted);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buffer.range_to_utf16(&self.buffer.selected_utf8()),
            reversed: self.buffer.is_selection_reversed(),
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.buffer
            .marked_utf8()
            .map(|range| self.buffer.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.unmark();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.replace_utf16(range_utf16, text);
        self.emit_change(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer
            .replace_and_mark_utf16(range_utf16, new_text, new_selected_range_utf16);
        self.emit_change(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.buffer.range_from_utf16(&range_utf16);
        let origin_x = self
            .last_text_origin
            .map(|p| p.x)
            .unwrap_or(element_bounds.origin.x + px(10.0));
        let (start_x, end_x) = if let Some(line) = &self.last_layout {
            (
                line.x_for_index(self.display_offset_for_utf8(range.start)),
                line.x_for_index(self.display_offset_for_utf8(range.end)),
            )
        } else {
            (px(0.0), px(2.0))
        };
        Some(Bounds::new(
            point(origin_x + start_x, element_bounds.origin.y),
            size((end_x - start_x).max(px(2.0)), element_bounds.size.height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line = self.last_layout.as_ref()?;
        let origin = self.last_text_origin?;
        let local_x = (point.x - origin.x).max(px(0.0));
        let display_offset = line.closest_index_for_x(local_x);
        Some(self.buffer.offset_to_utf16(self.utf8_offset_for_display(display_offset)))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.set_selected_utf16(range_utf16);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.len_utf16())
    }
}
