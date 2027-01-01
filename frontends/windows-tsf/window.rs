//! 只在确定的音节边界分窗。已预测的前缀仅用作后续消歧，仍可编辑。
use super::SessionFsm;
use zeroize::Zeroizing;

const WINDOW: usize = 32;
const OVERLAP: usize = 14;

struct Prefix {
    raw: Zeroizing<String>,
    text: Zeroizing<String>,
}

#[derive(Default)]
pub struct PredictionWindows {
    prefixes: Vec<Prefix>,
    seg: usize,
}

impl PredictionWindows {
    pub fn clear(&mut self) {
        self.prefixes.clear();
    }

    pub fn select(&mut self, fsm: &SessionFsm, cycle: bool) -> (usize, &str) {
        if self.seg != fsm.seg_start() || cycle {
            self.clear();
            self.seg = fsm.seg_start();
        }
        self.rewind(fsm.tail(), fsm.cursor().saturating_sub(self.seg));
        self.prefixes
            .last()
            .map_or((0, ""), |p| (p.raw.len(), p.text.as_str()))
    }

    fn rewind(&mut self, raw: &str, cursor: usize) {
        while self
            .prefixes
            .last()
            .is_some_and(|p| !raw.starts_with(p.raw.as_str()) || cursor < p.raw.len() + OVERLAP / 2)
        {
            self.prefixes.pop();
        }
    }

    pub fn advance(&mut self, fsm: &SessionFsm, cut: usize, display: &str, top: &str) {
        if fsm.cursor() != fsm.raw().len() {
            return;
        }
        let raw = fsm.tail();
        let tail = &raw[cut..];
        if tail.len() < WINDOW {
            return;
        }
        let old = self.prefixes.last().map_or("", |p| p.text.as_str());
        let Some(text) = top.strip_prefix(old) else {
            return;
        };
        if let Some((bytes, chars)) = boundary(tail, display, text) {
            let end = old.len() + chars;
            // 与上一键的首选比较，避免把刚发生变化的歧义段固定下来。
            if fsm
                .candidates()
                .first()
                .is_some_and(|c| c.text.starts_with(&top[..end]))
            {
                self.prefixes.push(Prefix {
                    raw: Zeroizing::new(raw[..cut + bytes].to_string()),
                    text: Zeroizing::new(top[..end].to_string()),
                });
            }
        }
    }
}

// 拼音和首选字数无法一一对齐时继续整句推理。分隔符归前窗，不能在音节中间切开。
fn boundary(raw: &str, display: &str, text: &str) -> Option<(usize, usize)> {
    let mut bytes = 0;
    let mut chars = text.chars();
    let mut end = 0;
    let mut best = None;
    for part in display.split('\'').filter(|p| !p.is_empty()) {
        if !raw[bytes..].starts_with(part) {
            return None;
        }
        bytes += part.len();
        while raw.as_bytes().get(bytes) == Some(&b'\'') {
            bytes += 1;
        }
        end += chars.next()?.len_utf8();
        if bytes + OVERLAP <= raw.len() {
            best = Some((bytes, end));
        }
    }
    if bytes != raw.len() || chars.next().is_some() {
        return None;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_at_aligned_syllables() {
        assert_eq!(
            boundary(
                "ni'hao'zhongguorenmin",
                "ni'hao'zhong'guo'ren'min",
                "你好中国人民"
            ),
            Some((7, 6))
        );
        assert_eq!(
            boundary(
                "nihaozhongguorenmin",
                "ni'hao'zhong'guo'ren'min",
                "你好中国人"
            ),
            None
        );
        assert_eq!(boundary("nihao", "xiao", "小"), None);
    }
    #[test]
    fn crossing_boundary_restores_prefix() {
        let mut w = PredictionWindows::default();
        w.prefixes.push(Prefix {
            raw: Zeroizing::new("nihao".into()),
            text: Zeroizing::new("你好".into()),
        });
        w.rewind("nihaozhongguoren", 15);
        assert_eq!(w.prefixes.len(), 1);
        w.rewind("nihaozhongguoren", 3);
        assert!(w.prefixes.is_empty());
    }
}
