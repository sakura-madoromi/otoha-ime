//! 纯 Rust 单行文本编辑缓冲区与 UTF-8 / UTF-16 偏移转换。
//!
//! 独立于 GPUI 窗口上下文，专责维护：
//! - UTF-8 文本内容、选区范围（支持反向选区锚点）与 IME 预编辑范围 `marked_utf8`；
//! - 面向 `EntityInputHandler` 的精确 UTF-8 ↔ UTF-16 码元互转（含 CJK 与代理对 Emoji）；
//! - 增删改、退格、前删、光标与选区移动及全选逻辑，并附带完整单元测试。

use std::ops::Range;

/// 单行文本编辑状态机，内部一律使用合法 UTF-8 字节偏移并保证字符边界对齐。
#[derive(Debug, Clone, Default)]
pub(crate) struct TextBuffer {
    content: String,
    selected_utf8: Range<usize>,
    selection_reversed: bool,
    marked_utf8: Option<Range<usize>>,
}

impl TextBuffer {
    /// 以初始文本构造缓冲区，光标默认置于文本末尾。
    pub(crate) fn new(initial: impl AsRef<str>) -> Self {
        let content = sanitize_single_line(initial.as_ref());
        let end = content.len();
        Self {
            content,
            selected_utf8: end..end,
            selection_reversed: false,
            marked_utf8: None,
        }
    }

    pub(crate) fn text(&self) -> &str { &self.content }
    pub(crate) fn selected_utf8(&self) -> Range<usize> { self.selected_utf8.clone() }
    pub(crate) fn is_selection_reversed(&self) -> bool { self.selection_reversed }
    pub(crate) fn marked_utf8(&self) -> Option<Range<usize>> { self.marked_utf8.clone() }
    pub(crate) fn len_utf16(&self) -> usize { self.content.encode_utf16().count() }
    pub(crate) fn char_count(&self) -> usize { self.content.chars().count() }

    pub(crate) fn set_text(&mut self, text: impl AsRef<str>) {
        self.content = sanitize_single_line(text.as_ref());
        let end = self.content.len();
        self.selected_utf8 = end..end;
        self.selection_reversed = false;
        self.marked_utf8 = None;
    }

    pub(crate) fn cursor_utf8(&self) -> usize {
        if self.selection_reversed { self.selected_utf8.start } else { self.selected_utf8.end }
    }

    pub(crate) fn selected_text(&self) -> Option<&str> {
        (!self.selected_utf8.is_empty()).then(|| &self.content[self.selected_utf8.clone()])
    }

    pub(crate) fn utf8_to_char_index(&self, utf8_offset: usize) -> usize {
        self.content[..self.clamp_to_char_boundary(utf8_offset)].chars().count()
    }

    pub(crate) fn char_index_to_utf8(&self, char_index: usize) -> usize {
        self.content.char_indices().nth(char_index).map(|(i, _)| i).unwrap_or(self.content.len())
    }

    pub(crate) fn offset_to_utf16(&self, utf8_offset: usize) -> usize {
        self.content[..self.clamp_to_char_boundary(utf8_offset)].encode_utf16().count()
    }

    pub(crate) fn offset_from_utf16(&self, utf16_offset: usize) -> usize {
        let mut utf16_count = 0;
        for (byte_idx, ch) in self.content.char_indices() {
            if utf16_count >= utf16_offset { return byte_idx; }
            utf16_count += ch.len_utf16();
        }
        self.content.len()
    }

    pub(crate) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub(crate) fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let (s, e) = (self.offset_from_utf16(range.start), self.offset_from_utf16(range.end));
        s.min(e)..s.max(e)
    }

    pub(crate) fn text_for_utf16_range(&self, range_utf16: Range<usize>) -> (String, Range<usize>) {
        let range = self.range_from_utf16(&range_utf16);
        let adjusted = self.range_to_utf16(&range);
        (self.content[range].to_string(), adjusted)
    }

    pub(crate) fn move_to_utf8(&mut self, offset: usize, keep_selection: bool) {
        let target = self.clamp_to_char_boundary(offset);
        if keep_selection {
            let anchor = if self.selection_reversed {
                self.selected_utf8.end
            } else {
                self.selected_utf8.start
            };
            if target < anchor {
                self.selected_utf8 = target..anchor;
                self.selection_reversed = true;
            } else {
                self.selected_utf8 = anchor..target;
                self.selection_reversed = false;
            }
        } else {
            self.selected_utf8 = target..target;
            self.selection_reversed = false;
        }
        self.marked_utf8 = None;
    }

    pub(crate) fn set_selected_utf16(&mut self, range_utf16: Range<usize>) {
        self.selected_utf8 = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
    }

    pub(crate) fn unmark(&mut self) {
        self.marked_utf8 = None;
    }

    pub(crate) fn replace_utf16(&mut self, range_utf16: Option<Range<usize>>, new_text: &str) {
        let sanitized = sanitize_single_line(new_text);
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_utf8.take())
            .unwrap_or_else(|| self.selected_utf8.clone());
        self.content.replace_range(range.clone(), &sanitized);
        let cursor = range.start + sanitized.len();
        self.selected_utf8 = cursor..cursor;
        self.selection_reversed = false;
        self.marked_utf8 = None;
    }

    pub(crate) fn replace_and_mark_utf16(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_utf16: Option<Range<usize>>,
    ) {
        let sanitized = sanitize_single_line(new_text);
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_utf8.clone())
            .unwrap_or_else(|| self.selected_utf8.clone());
        self.content.replace_range(range.clone(), &sanitized);
        let marked_end = range.start + sanitized.len();
        self.marked_utf8 = (!sanitized.is_empty()).then_some(range.start..marked_end);
        if let Some(rel) = new_selected_utf16 {
            let base_utf16 = self.offset_to_utf16(range.start);
            let start = self.offset_from_utf16(base_utf16 + rel.start);
            let end = self.offset_from_utf16(base_utf16 + rel.end);
            self.selected_utf8 = start.min(end)..start.max(end);
        } else {
            self.selected_utf8 = marked_end..marked_end;
        }
        self.selection_reversed = false;
    }

    pub(crate) fn backspace(&mut self) -> bool {
        self.marked_utf8 = None;
        if !self.selected_utf8.is_empty() {
            let start = self.selected_utf8.start;
            self.content.replace_range(self.selected_utf8.clone(), "");
            self.selected_utf8 = start..start;
            self.selection_reversed = false;
            return true;
        }
        let cursor = self.selected_utf8.start;
        if cursor == 0 {
            return false;
        }
        let prev = self.prev_char_boundary(cursor);
        self.content.replace_range(prev..cursor, "");
        self.selected_utf8 = prev..prev;
        self.selection_reversed = false;
        true
    }

    pub(crate) fn delete_forward(&mut self) -> bool {
        self.marked_utf8 = None;
        if !self.selected_utf8.is_empty() {
            let start = self.selected_utf8.start;
            self.content.replace_range(self.selected_utf8.clone(), "");
            self.selected_utf8 = start..start;
            self.selection_reversed = false;
            return true;
        }
        let cursor = self.selected_utf8.end;
        if cursor >= self.content.len() {
            return false;
        }
        let next = self.next_char_boundary(cursor);
        self.content.replace_range(cursor..next, "");
        true
    }

    pub(crate) fn move_left(&mut self, keep_selection: bool) {
        if !keep_selection && !self.selected_utf8.is_empty() {
            let start = self.selected_utf8.start;
            self.selected_utf8 = start..start;
            self.selection_reversed = false;
            return;
        }
        self.move_to_utf8(self.prev_char_boundary(self.cursor_utf8()), keep_selection);
    }

    pub(crate) fn move_right(&mut self, keep_selection: bool) {
        if !keep_selection && !self.selected_utf8.is_empty() {
            let end = self.selected_utf8.end;
            self.selected_utf8 = end..end;
            self.selection_reversed = false;
            return;
        }
        self.move_to_utf8(self.next_char_boundary(self.cursor_utf8()), keep_selection);
    }

    pub(crate) fn select_all(&mut self) {
        self.selected_utf8 = 0..self.content.len();
        self.selection_reversed = false;
        self.marked_utf8 = None;
    }

    fn prev_char_boundary(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .char_indices()
            .next_back()
            .map(|(idx, _)| idx)
            .unwrap_or(0)
    }

    fn next_char_boundary(&self, offset: usize) -> usize {
        let clamped = offset.min(self.content.len());
        self.content[clamped..]
            .chars()
            .next()
            .map(|ch| clamped + ch.len_utf8())
            .unwrap_or(self.content.len())
    }

    fn clamp_to_char_boundary(&self, offset: usize) -> usize {
        let mut idx = offset.min(self.content.len());
        while idx > 0 && !self.content.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }
}

fn sanitize_single_line(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            '\n' | '\t' | '\u{2028}' | '\u{2029}' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_collapses_multiline_crlf_tabs_and_control_chars() {
        assert_eq!(sanitize_single_line("line1\r\nline2\n\tline3\x07\u{2028}end"), "line1 line2  line3 end");
        let buf = TextBuffer::new("a音b");
        assert_eq!(buf.char_count(), 3);
        assert_eq!(buf.utf8_to_char_index(4), 2);
        assert_eq!(buf.char_index_to_utf8(2), 4);
    }

    #[test]
    fn utf8_utf16_roundtrip_handles_cjk_and_surrogate_emoji() {
        let buf = TextBuffer::new("a音🎹葉");
        assert_eq!(buf.len_utf16(), 5);
        assert_eq!(buf.offset_to_utf16(0), 0);
        assert_eq!(buf.offset_to_utf16(1), 1);
        assert_eq!(buf.offset_to_utf16(4), 2);
        assert_eq!(buf.offset_to_utf16(8), 4);
        assert_eq!(buf.offset_to_utf16(11), 5);
        assert_eq!(buf.offset_from_utf16(2), 4);
        assert_eq!(buf.offset_from_utf16(4), 8);
        assert_eq!(buf.offset_from_utf16(5), 11);

        let (slice, adjusted) = buf.text_for_utf16_range(1..4);
        assert_eq!(slice, "音🎹");
        assert_eq!(adjusted, 1..4);
    }

    #[test]
    fn ime_preedit_commit_and_cancel_preserve_surrounding_text() {
        let mut buf = TextBuffer::new("hello ");
        buf.replace_and_mark_utf16(None, "おとは", Some(3..3));
        assert_eq!(buf.text(), "hello おとは");
        let marked = buf.marked_utf8().expect("marked range should exist");
        assert_eq!(&buf.text()[marked.clone()], "おとは");
        assert_eq!(buf.range_to_utf16(&marked), 6..9);

        let marked_u16 = buf.range_to_utf16(&marked);
        buf.replace_utf16(Some(marked_u16), "");
        assert_eq!(buf.text(), "hello ");
        assert!(buf.marked_utf8().is_none());

        buf.replace_and_mark_utf16(None, "おとは", None);
        buf.replace_utf16(None, "音葉");
        assert_eq!(buf.text(), "hello 音葉");
        assert!(buf.marked_utf8().is_none());
    }

    #[test]
    fn selection_navigation_and_editing_work_across_multibyte_chars() {
        let mut buf = TextBuffer::new("音葉IME");
        buf.move_left(true);
        buf.move_left(true);
        buf.move_left(true);
        assert_eq!(buf.selected_text(), Some("IME"));
        assert!(buf.backspace());
        assert_eq!(buf.text(), "音葉");
        buf.move_left(false);
        assert!(buf.delete_forward());
        assert_eq!(buf.text(), "音");
    }
}
