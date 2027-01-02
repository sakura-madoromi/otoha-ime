//! `FluentTextInput` 文本整形、选区底色、预编辑下划线与光标绘制。
//!
//! 将 `Render` 与 `canvas` 绘制逻辑从交互状态机拆出，确保单文件保持清晰聚焦：
//! - 聚焦态使用主色边框与 `1.5px` 竖线光标；
//! - IME 预编辑区间使用主色下划线标识；
//! - 在 `paint` 阶段向窗口注册 `ElementInputHandler` 并缓存最新 `ShapedLine`。

use gpui::{
    Bounds, Context, ElementInputHandler, Font, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, Styled, TextAlign, TextRun, UnderlineStyle, Window,
    canvas, div, fill, point, px, size,
};

use super::FluentTextInput;

impl FluentTextInput {
    pub(super) fn build_runs(&self, font: Font, is_placeholder: bool) -> Vec<TextRun> {
        let len = if is_placeholder {
            self.placeholder.len()
        } else {
            self.buffer.text().len()
        };
        if len == 0 {
            return Vec::new();
        }
        if is_placeholder {
            return vec![TextRun {
                len,
                font,
                color: self.theme.text_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
        }

        let Some(marked) = self.buffer.marked_utf8() else {
            return vec![TextRun {
                len,
                font,
                color: self.theme.text,
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
        };

        let mut runs = Vec::with_capacity(3);
        if marked.start > 0 {
            runs.push(TextRun {
                len: marked.start,
                font: font.clone(),
                color: self.theme.text,
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
        if !marked.is_empty() {
            runs.push(TextRun {
                len: marked.len(),
                font: font.clone(),
                color: self.theme.text,
                background_color: None,
                underline: Some(UnderlineStyle {
                    color: Some(self.theme.primary),
                    thickness: px(1.5),
                    wavy: false,
                }),
                strikethrough: None,
            });
        }
        if marked.end < len {
            runs.push(TextRun {
                len: len - marked.end,
                font,
                color: self.theme.text,
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
        runs
    }
}

impl Render for FluentTextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus_handle.is_focused(window);
        let border_color = if is_focused {
            self.theme.primary
        } else {
            self.theme.border_strong
        };
        let entity = cx.entity().clone();
        let focus_handle = self.focus_handle.clone();
        let theme = self.theme;

        div()
            .track_focus(&self.focus_handle)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .w_full()
            .h(px(34.0))
            .rounded(theme.radius.sm)
            .bg(theme.bg_sunken)
            .border_1()
            .border_color(border_color)
            .cursor_text()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(if is_focused { 2.0 } else { 0.0 }))
                    .bg(theme.primary),
            )
            .child(
                canvas(
                    |_bounds, _window, _cx| {},
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus_handle,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        let font = window.text_style().font();
                        let font_size = px(13.0);
                        let line_height = px(20.0);
                        let text_origin = point(
                            bounds.origin.x + px(10.0),
                            bounds.origin.y + (bounds.size.height - line_height) * 0.5,
                        );

                        let (display_text, runs, is_empty, selected, cursor, is_focused_now) =
                            entity.read_with(cx, |this, _cx| {
                                let empty = this.buffer.text().is_empty();
                                let text: SharedString = if empty {
                                    this.placeholder.clone()
                                } else {
                                    this.buffer.text().to_string().into()
                                };
                                let runs = this.build_runs(font.clone(), empty);
                                (
                                    text,
                                    runs,
                                    empty,
                                    this.buffer.selected_utf8(),
                                    this.buffer.cursor_utf8(),
                                    this.focus_handle.is_focused(window),
                                )
                            });

                        let shaped = window
                            .text_system()
                            .shape_line(display_text, font_size, &runs, None);

                        if is_focused_now && !is_empty && !selected.is_empty() {
                            let sx = shaped.x_for_index(selected.start);
                            let ex = shaped.x_for_index(selected.end);
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(text_origin.x + sx, text_origin.y),
                                    size((ex - sx).max(px(1.0)), line_height),
                                ),
                                theme.selection_bg,
                            ));
                        }

                        let _ = shaped.paint(
                            text_origin,
                            line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );

                        if is_focused_now {
                            let caret_x = if is_empty {
                                px(0.0)
                            } else {
                                shaped.x_for_index(cursor)
                            };
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(text_origin.x + caret_x, text_origin.y + px(1.0)),
                                    size(px(1.5), line_height - px(2.0)),
                                ),
                                theme.primary,
                            ));
                        }

                        entity.update(cx, |this, _cx| {
                            this.last_layout = Some(shaped);
                            this.last_text_origin = Some(text_origin);
                        });
                    },
                )
                .size_full(),
            )
    }
}
