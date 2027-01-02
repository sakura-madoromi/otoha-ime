//! Windows 用户习惯。只记录确认上屏的短词与按应用切换的中英文状态。
use otoha_inference::learning::{LearnedPhraseRecord, LearningIndex, types::*};
use otoha_session::session_fsm::{FsmCandidate, FsmCommitKind, FsmCommitRecord};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq, Zeroize)]
#[zeroize(drop)]
struct Word {
    py: String,
    text: String,
    count: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Book {
    words: Vec<Word>,
    apps: BTreeMap<String, bool>,
}

#[cfg(windows)]
fn protect(input: &mut [u8], seal: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let src = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_mut_ptr(),
    };
    let mut dst = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // 使用当前登录用户的 DPAPI 范围。系统分配的缓冲区复制后立即擦除并释放。
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        if ok == 0 || dst.pbData.is_null() {
            return Err(io::Error::last_os_error());
        }
        let data = std::slice::from_raw_parts_mut(dst.pbData, dst.cbData as usize);
        let result = Zeroizing::new(data.to_vec());
        data.zeroize();
        LocalFree(dst.pbData.cast());
        Ok(result)
    }
}

#[cfg(not(windows))]
fn protect(_: &mut [u8], _: bool) -> io::Result<Zeroizing<Vec<u8>>> {
    Err(io::ErrorKind::Unsupported.into())
}

impl Book {
    fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("memory.bin");
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut bytes = Vec::new();
        file.take(2_097_153).read_to_end(&mut bytes)?;
        if bytes.is_empty() || bytes.len() > 2_097_152 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let plain = protect(&mut bytes, false)?;
        Ok(serde_json::from_slice(&plain)?)
    }
    fn save(&self, dir: &Path) -> io::Result<()> {
        let mut plain = Zeroizing::new(serde_json::to_vec(self)?);
        let bytes = protect(&mut plain, true)?;
        let tmp = dir.join("memory.new");
        if tmp.try_exists()? {
            fs::remove_file(&tmp)?;
        }
        let mut file = File::create_new(&tmp)?;
        io::Write::write_all(&mut file, &bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, dir.join("memory.bin"))
    }
    fn index(&self) -> LearningIndex {
        let mut index = LearningIndex::default();
        for w in &self.words {
            index.insert_record(
                LearnedPhraseRecord {
                    pinyin_key: w.py.clone(),
                    word: w.text.clone(),
                    abbr_key: String::new(),
                    explicit_count: w.count,
                    default_count: 0,
                    required_count: 2,
                    reject_count: 0,
                    consecutive_rejects: 0,
                    origin: "explicit".into(),
                    created_at: 0,
                    updated_at: 0,
                },
                unix_now_secs(),
            );
        }
        index
    }
    fn choose(&mut self, word: Word) {
        // 同音改选时削弱旧偏好。保存汇总次数，不保存单次选择的顺序或时间。
        let mut found = false;
        for old in &mut self.words {
            if old.py != word.py {
                continue;
            }
            if old.text == word.text {
                found = true;
                old.count = (old.count + 1).min(MAX_EXPLICIT_COUNT);
            } else {
                old.count = old.count.saturating_sub(1);
            }
        }
        self.words.retain(|w| w.count > 0);
        if !found && self.words.len() < 4096 {
            self.words.push(word);
        }
        self.words
            .sort_unstable_by(|a, b| (&a.py, &a.text).cmp(&(&b.py, &b.text)));
    }
}

fn candidate_key(c: &FsmCandidate) -> Option<String> {
    if !matches!(
        c.source.as_str(),
        "otoha" | "otoha_alt" | "otoha_word" | "otoha_lex"
    ) || !is_all_hanzi(&c.canonical_text)
    {
        return None;
    }
    let parts = normalize_pinyin_syllables(&c.preedit)?;
    if !(2..=6).contains(&parts.len()) || parts.len() != c.canonical_text.chars().count() {
        return None;
    }
    Some(join_pinyin_key(&parts))
}

fn selected(r: &FsmCommitRecord, code: u8) -> Option<Word> {
    if r.kind != FsmCommitKind::Candidate
        || r.chunk_grid_used
        || !r.pieces.is_empty()
        || !(matches!(code,b'1'..=b'9'|0x81..=0x89) || (code == b' ' && !r.was_top1))
    {
        return None;
    }
    let c = r.picked.as_ref()?;
    if r.body_text != c.text || c.start != 0 {
        return None;
    }
    Some(Word {
        py: candidate_key(c)?,
        text: c.canonical_text.clone(),
        count: 1,
    })
}

#[derive(Default)]
pub struct Memory {
    dir: Option<PathBuf>,
    pub index: LearningIndex,
    epoch: Vec<u8>,
    pending: Option<Word>,
    app: String,
    pub initial: Option<bool>,
    learn: bool,
    modified: Option<std::time::SystemTime>,
}

fn guard(dir: &Path) -> io::Result<(File, Vec<u8>)> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    // 与设置窗口共用独占锁。清空时更换代号，拒绝清空之前尚未确认的提交。
    for _ in 0..20 {
        match options.open(dir.join("memory.lock")) {
            Ok(mut file) => {
                let mut epoch = Vec::new();
                (&mut file).take(16).read_to_end(&mut epoch)?;
                return Ok((file, epoch));
            }
            Err(e) if e.raw_os_error() == Some(32) => {
                std::thread::sleep(std::time::Duration::from_millis(2))
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::WouldBlock.into())
}

// 只有用户进入自学习页才读取词条，不向界面发送应用标识。
pub fn studio_words(
    dir: &Path,
    forget: Option<(&str, &str)>,
) -> io::Result<Vec<serde_json::Value>> {
    if !dir.join("memory.bin").try_exists()? {
        return Ok(Vec::new());
    }
    let (_lock, _) = guard(dir)?;
    let mut book = Book::load(dir)?;
    if let Some((key, word)) = forget {
        book.words.retain(|w| w.py != key || w.text != word);
        book.save(dir)?;
    }
    Ok(book.words.iter().map(|w|serde_json::json!({
        "pinyin_key": w.py,"word": w.text,"explicit_count":w.count,"required_count":2,
        "stage":if w.count>=2 {"active"} else {"observing"},"origin":"explicit",
        "updated_at":0,"created_at":0,"default_count":0,"reject_count":0,"consecutive_rejects":0,"abbr_key":""
    })).collect())
}
pub fn studio_clear(dir: &Path) -> io::Result<()> {
    use rand_core::{OsRng, RngCore};
    use std::io::{Seek, Write};
    fs::create_dir_all(dir)?;
    let (mut lock, _) = guard(dir)?;
    let mut epoch = [0u8; 16];
    OsRng.fill_bytes(&mut epoch);
    lock.rewind()?;
    lock.write_all(&epoch)?;
    lock.sync_all()?;
    for name in ["memory.new", "memory.bin"] {
        let path = dir.join(name);
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

impl Memory {
    pub fn open(dir: Option<PathBuf>, learn: bool, app: &str) -> Self {
        use sha2::{Digest, Sha256};
        if !learn && app.is_empty() {
            return Self::default();
        }
        let mut m = Self {
            dir,
            learn,
            ..Default::default()
        };
        if !app.is_empty()
            && !app.contains(['\\', '/'])
            && app.to_ascii_lowercase().ends_with(".exe")
        {
            m.app = format!("{:x}", Sha256::digest(app.to_lowercase().as_bytes()));
        }
        m.refresh();
        m
    }
    pub fn watching(&self) -> bool {
        self.dir.is_some()
    }
    // 清空标记独立于词库的修改时间。连未回执的选择也必须一起作废。
    pub fn invalidate_if_cleared(&mut self) -> bool {
        let Some(dir) = &self.dir else { return false };
        let Ok((_lock, epoch)) = guard(dir) else {
            self.pending = None;
            self.initial = None;
            self.modified = None;
            let stale = !self.index.is_empty();
            self.index.clear_zeroize();
            return stale;
        };
        if self.epoch == epoch {
            return false;
        }
        self.epoch = epoch;
        self.initial = None;
        self.pending = None;
        self.modified = None;
        self.index.clear_zeroize();
        true
    }
    pub fn refresh(&mut self) {
        let Some(dir) = self.dir.as_ref() else { return };
        let Ok((_lock, epoch)) = guard(dir) else {
            self.index.clear_zeroize();
            self.modified = None;
            return;
        };
        let modified = dir
            .join("memory.bin")
            .metadata()
            .and_then(|m| m.modified())
            .ok();
        if self.epoch == epoch && modified.is_some() && modified == self.modified {
            return;
        }
        if self.epoch != epoch {
            self.pending = None;
        }
        self.epoch = epoch;
        self.modified = None;
        self.index.clear_zeroize();
        self.initial = None;
        if let Ok(b) = Book::load(dir) {
            self.modified = modified;
            if self.learn {
                self.index = b.index();
            }
            self.initial = b.apps.get(&self.app).copied();
        }
    }
    fn change(&mut self, words: bool, update: impl FnOnce(&mut Book)) -> bool {
        let Some(dir) = self.dir.as_ref() else {
            return false;
        };
        let Ok((_lock, epoch)) = guard(dir) else {
            return false;
        };
        if epoch != self.epoch {
            self.index.clear_zeroize();
            self.modified = None;
            return false;
        }
        // 开关被关闭后，已启动的旧进程也不能再写入。
        let prefs = super::Preferences::read_from(dir);
        if (words && !prefs.learn_words) || (!words && !prefs.remember_apps) {
            return false;
        }
        let Ok(mut b) = Book::load(dir) else {
            return false;
        };
        update(&mut b);
        if b.save(dir).is_err() {
            return false;
        }
        self.modified = dir
            .join("memory.bin")
            .metadata()
            .and_then(|m| m.modified())
            .ok();
        if self.learn {
            self.index.clear_zeroize();
            self.index = b.index();
        }
        true
    }
    pub fn stage(&mut self, r: &FsmCommitRecord, k: u8, lex: &[String]) {
        self.pending = if self.learn {
            selected(r, k).filter(|w| w.py.split(' ').all(|p| lex.iter().any(|v| v == p)))
        } else {
            None
        };
    }
    pub fn accept(&mut self) {
        if let Some(word) = self.pending.take() {
            self.change(true, |b| b.choose(word));
        }
    }
    pub fn set_mode(&mut self, english: bool) {
        if self.app.is_empty() {
            return;
        }
        let app = self.app.clone();
        self.change(false, |b| {
            if b.apps.len() < 512 || b.apps.contains_key(&app) {
                b.apps.insert(app, english);
            }
        });
    }
    pub fn forget(&mut self, c: &FsmCandidate) -> bool {
        self.learn
            && c.is_learned()
            && self.change(true, |b| {
                b.words
                    .retain(|w| w.py != c.learned_pinyin_key || w.text != c.learned_word);
            })
    }
    pub fn rank(&self, items: &mut [FsmCandidate], end: usize, promote: bool) {
        if !self.learn || self.index.is_empty() {
            return;
        }
        let mut best = None;
        for (i, c) in items.iter_mut().enumerate() {
            if c.end != end || c.start != 0 {
                continue;
            }
            let Some(key) = candidate_key(c) else {
                continue;
            };
            let Some(w) = self
                .index
                .lookup_exact(&key)
                .iter()
                .find(|w| w.word == c.canonical_text)
            else {
                continue;
            };
            c.learned_pinyin_key = key;
            c.learned_word = w.word.clone();
            if w.is_active() && best.is_none_or(|(_, count)| count < w.explicit_count) {
                best = Some((i, w.explicit_count));
            }
        }
        if promote && let Some((i, _)) = best {
            let target = items
                .iter()
                .take_while(|c| c.source == "otoha_user")
                .count();
            if i > target {
                items[target..=i].rotate_right(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(text: &str) -> FsmCandidate {
        FsmCandidate {
            text: text.into(),
            canonical_text: text.into(),
            preedit: "gong shi".into(),
            source: "otoha_lex".into(),
            end: 7,
            ..Default::default()
        }
    }
    #[test]
    fn only_explicit_hanzi_picks() {
        let mut r = FsmCommitRecord {
            kind: FsmCommitKind::Candidate,
            was_top1: true,
            body_text: "公示".into(),
            picked: Some(sample("公示")),
            ..Default::default()
        };
        assert!(selected(&r, b' ').is_none());
        assert!(selected(&r, 0x81).is_some());
        assert!(selected(&r, b'2').is_some());
        r.was_top1 = false;
        assert!(selected(&r, b' ').is_some());
        r.picked.as_mut().unwrap().source = "otoha_tool".into();
        assert!(selected(&r, b'2').is_none());
        assert!(candidate_key(&sample("a1")).is_none());
        assert!(candidate_key(&sample("长句不能原样保存")).is_none());
        assert!(!super::super::Preferences::default().learn_words);
        assert!(!super::super::Preferences::default().remember_apps);
    }
    #[test]
    fn promote_exact_repeat_unless_disabled() {
        let mut book = Book::default();
        let w = Word {
            py: "gong shi".into(),
            text: "公示".into(),
            count: 1,
        };
        book.choose(w.clone());
        let mut m = Memory {
            learn: true,
            index: book.index(),
            ..Default::default()
        };
        let mut list = vec![sample("公式"), sample("公示")];
        m.rank(&mut list, 7, true);
        assert_eq!(list[0].text, "公式");
        book.choose(w);
        m.index = book.index();
        m.rank(&mut list, 7, false);
        assert_eq!(list[0].text, "公式");
        m.rank(&mut list, 7, true);
        assert_eq!(list[0].text, "公示");
    }
    #[cfg(windows)]
    #[test]
    fn encrypted_restart_merge_forget_and_clear() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("otoha-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        let cfg = dir.join("settings.json");
        fs::write(&cfg, br#"{"learn_words":true,"remember_apps":true}"#)?;
        let open = |app| Memory::open(Some(dir.clone()), true, app);
        let mut a = open("TestA.exe");
        let mut b = open("TestB.exe");
        let w = Word {
            py: "gong shi".into(),
            text: "公示".into(),
            count: 1,
        };
        a.pending = Some(w.clone());
        let path = dir.join("memory.bin");
        assert!(!path.exists());
        a.accept();
        b.set_mode(true);
        a.pending = Some(w.clone());
        a.accept();
        assert_eq!(open("testb.exe").initial, Some(true));
        let mut c = open("testa.exe");
        assert_eq!(c.initial, None);
        assert!(c.index.lookup_exact("gong shi")[0].is_active());
        let data = fs::read(&path)?;
        for value in ["gong shi", "公示", "TestB.exe"] {
            assert!(
                !data
                    .windows(value.len())
                    .any(|slice| slice == value.as_bytes())
            );
        }
        let mut list = vec![sample("公示")];
        c.rank(&mut list, 7, true);
        assert!(c.forget(&list[0]));
        assert!(open("TestA.exe").index.is_empty());
        fs::write(&cfg, b"{}")?;
        a.pending = Some(w.clone());
        a.accept();
        assert!(open("TestA.exe").index.is_empty());
        fs::write(&cfg, br#"{"learn_words":true,"remember_apps":true}"#)?;
        a.pending = Some(w);
        let lock = dir.join("memory.lock");
        let mut idle = open("testb.exe");
        assert_eq!(idle.initial, Some(true));
        studio_clear(&dir)?;
        assert!(idle.invalidate_if_cleared());
        assert!(idle.initial.is_none());
        assert!(a.invalidate_if_cleared());
        assert!(a.pending.is_none() && a.index.is_empty());
        a.accept();
        b.set_mode(true);
        assert!(!path.exists());
        a.refresh();
        assert!(a.index.is_empty());
        fs::remove_file(lock)?;
        fs::remove_file(cfg)?;
        fs::remove_dir(dir)
    }
}
