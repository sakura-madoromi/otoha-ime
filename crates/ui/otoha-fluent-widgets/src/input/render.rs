//! `FluentTextInput` 文本整形、掩码渲染、选区底色、预编辑下划线与光标绘制。
//!
//! - 聚焦态使用主色边框与 `1.5px` 底部强调条及竖线光标，非聚焦悬停高亮边框；
//! - 掩码模式（`masked == true`）以等字符数 `•` 渲染并精确映射选区/光标坐标；
//! - 绘制文本时施加 `-0.75px` CJK 垂直光学补偿，保持选区与光标严格居中于输入框内高。

use gpui::{
    Bounds, Context, ElementInputHandler, Font, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, Styled, TextAlign, TextRun, UnderlineStyle, Window,
    canvas, div, fill, point, prelude::FluentBuilder, px, size,
};

use super::FluentTextInput;

impl FluentTextInput {
    pub(super) fn build_runs(
        &self,
        font: Font,
        display_len: usize,
        is_placeholder: bool,
    ) -> Vec<TextRun> {
        if display_len == 0 {
            return Vec::new();
        }
        if is_placeholder {
            return vec![TextRun {
                len: display_len,
                font,
                color: self.theme.text_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
        }

        if self.masked {
            return vec![TextRun {
                len: display_len,
                font,
                color: self.theme.text,
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
        }

        let Some(marked) = self.buffer.marked_utf8() else {
            return vec![TextRun {
                len: display_len,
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
        if marked.end < display_len {
            runs.push(TextRun {
                len: display_len - marked.end,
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
        let hover_border = self.theme.text_muted;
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
            .when(!is_focused, |d| d.hover(move |s| s.border_color(hover_border)))
            .cursor_text()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(if is_focused { 1.5 } else { 0.0 }))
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
                                } else if this.masked {
                                    "•".repeat(this.buffer.char_count()).into()
                                } else {
                                    this.buffer.text().to_string().into()
                                };
                                let runs = this.build_runs(font.clone(), text.len(), empty);
                                let raw_sel = this.buffer.selected_utf8();
                                let disp_sel = this.display_offset_for_utf8(raw_sel.start)
                                    ..this.display_offset_for_utf8(raw_sel.end);
                                let disp_cursor =
                                    this.display_offset_for_utf8(this.buffer.cursor_utf8());
                                (
                                    text,
                                    runs,
                                    empty,
                                    disp_sel,
                                    disp_cursor,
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

                        // 对 CJK/Latin 基线施加 -0.75px 光学上移补偿，保持选区与光标严格居中。
                        let paint_origin = point(text_origin.x, text_origin.y - px(0.75));
                        let _ = shaped.paint(
                            paint_origin,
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
