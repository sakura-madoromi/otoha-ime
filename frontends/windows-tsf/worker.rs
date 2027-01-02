//! 各前端只持有自己的组句状态。推理服务按组句固定模型和配置版本。
//! 许可证：GPL-3.0-or-later
use super::{Preferences, memory::Memory, models, preferences};
use anyhow::{Context, Result, ensure};
use otoha_inference::{
    composer::{ComposeLruCache, run_compose},
    config::RuntimeConfig,
    inference::LoadedPack,
    pinyin::{PinyinEngine, builtin_double_pinyin_defs},
    protocol::{ComposeMatrixPayload, ComposeRequest, ComposedCandidate},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub prefs: Preferences,
    pub semicolon: bool,
    pub prefix_limit: u8,
    pub syllables: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Output {
    pub candidates: Vec<ComposedCandidate>,
    pub display_preedit: Option<String>,
    pub prev_syllable_cut: Option<usize>,
    pub sentence_count: usize,
    pub hint_eligible: bool,
    pub hint_delay_ms: u32,
    pub is_partial: bool,
    pub matrix: Option<ComposeMatrixPayload>,
}
#[derive(Serialize, Deserialize)]
pub enum Request {
    Switch(String),
    Begin(bool),
    Compose(Box<ComposeRequest>),
    End,
}
#[derive(Serialize, Deserialize)]
pub enum Reply {
    Ready(Option<Box<Snapshot>>),
    Composed(Box<Output>),
    Done,
}

type Stamp = Option<(SystemTime, u64)>;
struct Core {
    pack: LoadedPack,
    owner: u64,
}
struct Generation {
    stamp: [Stamp; 3],
    core: Arc<Mutex<Core>>,
    snapshot: Snapshot,
    cfg: RuntimeConfig,
    pinyin: PinyinEngine,
}
#[derive(Default)]
pub struct Pool {
    active: Mutex<Option<Arc<Generation>>>,
    learning: Mutex<Option<Memory>>,
}

impl Pool {
    pub fn invalidate_learning(&self) {
        if let Ok(mut learning) = self.learning.lock()
            && let Some(m) = learning.as_mut()
            && m.invalidate_if_cleared()
        {
            *learning = None;
        }
    }
    fn current(&self, switch: Option<&str>) -> Result<Arc<Generation>> {
        // 完整加载可能较慢，先在锁外完成。校验失败不改变磁盘选择及现有会话。
        let home = preferences::home();
        let pending = switch
            .map(|id| models::prepare(home.as_deref().context("缺少模型目录")?, id))
            .transpose()?;
        let mut active = self
            .active
            .lock()
            .map_err(|_| anyhow::anyhow!("推理服务不可用"))?;
        if let Some((name, _)) = &pending {
            models::activate(home.as_deref().context("缺少模型目录")?, name)?;
        }
        let stamp = [
            "settings.json",
            "custom_double_pinyin.json",
            "active-model.json",
        ]
        .map(|file| {
            let m = home.as_ref()?.join(file).metadata().ok()?;
            Some((m.modified().ok()?, m.len()))
        });
        if let Some(old) = active.as_ref()
            && pending.is_none()
            && old.stamp == stamp
        {
            return Ok(old.clone());
        }
        let core = if let Some((_, pack)) = pending {
            Arc::new(Mutex::new(Core { pack, owner: 0 }))
        } else if let Some(old) = active.as_ref()
            && old.stamp[2] == stamp[2]
        {
            old.core.clone()
        } else {
            let loaded = home
                .as_ref()
                .and_then(|d| models::selected(d).and_then(|id| models::user_pack(d, &id).ok()));
            let pack = match loaded {
                Some(p) => p,
                None => models::load(&models::bundled()?)?,
            };
            Arc::new(Mutex::new(Core { pack, owner: 0 }))
        };
        let prefs = Preferences::read();
        let custom = home
            .map(|dir| dir.join("custom_double_pinyin.json"))
            .filter(|_| prefs.scheme == "custom" && stamp[1].is_some_and(|(_, n)| n < 65536))
            .map(|file| otoha_inference::pinyin::load_custom_double_pinyin(&file))
            .unwrap_or_else(|| builtin_double_pinyin_defs().remove(0));
        let mut cfg = prefs.runtime();
        let (syllables, pinyin, prefix_limit) = {
            let c = core.lock().map_err(|_| anyhow::anyhow!("模型不可用"))?;
            models::apply(&mut cfg, &c.pack.model.manifest);
            (
                c.pack.lexicon.all_syllables().to_vec(),
                PinyinEngine::build(&c.pack.lexicon, custom),
                models::prefix_limit(&c.pack.model.manifest),
            )
        };
        let snapshot = Snapshot {
            prefs,
            prefix_limit,
            semicolon: pinyin.scheme_uses_semicolon(&cfg.input_scheme),
            syllables,
        };
        let state = Arc::new(Generation {
            stamp,
            core,
            snapshot,
            cfg,
            pinyin,
        });
        *active = Some(state.clone());
        Ok(state)
    }
}
pub struct Session {
    pool: Arc<Pool>,
    id: u64,
    current: Option<Arc<Generation>>,
    last: std::sync::Weak<Generation>,
    learn: bool,
    personal: bool,
}
impl Session {
    pub fn new(pool: Arc<Pool>, id: u64) -> Self {
        Self {
            pool,
            id,
            current: None,
            last: Default::default(),
            learn: false,
            personal: false,
        }
    }
    fn end(&mut self) {
        if let Some(state) = self.current.take()
            && let Ok(mut c) = state.core.lock()
            && c.owner == self.id
        {
            c.pack.model.clear_all_context_caches();
            c.owner = 0;
        }
    }
    pub fn handle(&mut self, req: Request) -> Result<Reply> {
        match req {
            Request::Switch(id) => {
                self.pool.current(Some(&id))?;
                Ok(Reply::Done)
            }
            Request::End => {
                self.end();
                Ok(Reply::Done)
            }
            Request::Begin(personal) => {
                self.end();
                let state = self.pool.current(None)?;
                let changed = !self.last.ptr_eq(&Arc::downgrade(&state));
                self.last = Arc::downgrade(&state);
                self.personal = personal;
                self.learn = personal && state.snapshot.prefs.learn_words;
                let reply = changed.then(|| {
                    Box::new(Snapshot {
                        prefs: state.snapshot.prefs.clone(),
                        prefix_limit: state.snapshot.prefix_limit,
                        semicolon: state.snapshot.semicolon,
                        syllables: state.snapshot.syllables.clone(),
                    })
                });
                self.current = Some(state);
                Ok(Reply::Ready(reply))
            }
            Request::Compose(mut req) => {
                ensure!(
                    req.raw.len() <= 256
                        && req.full_raw.len() <= 256
                        && req.trace_context.is_none()
                        && req.app.is_none(),
                    "无效组句"
                );
                let state = self.current.as_ref().context("尚未开始组句")?;
                ensure!(
                    req.context_before_cursor
                        .as_ref()
                        .is_none_or(|s| self.personal
                            && state.cfg.context_disambiguation_active()
                            && s.encode_utf16().count() <= state.snapshot.prefix_limit as usize
                            && !s.contains(['\0', '\r', '\n', '\u{2028}', '\u{2029}'])),
                    "未授权或超长的当前句前文"
                );
                let mut c = state
                    .core
                    .lock()
                    .map_err(|_| anyhow::anyhow!("模型不可用"))?;
                if c.owner != self.id {
                    c.pack.model.clear_all_context_caches();
                    c.owner = self.id;
                }
                req.session = self.id;
                let LoadedPack {
                    model,
                    lexicon,
                    rules,
                    policy,
                } = &mut c.pack;
                let mut cfg = state.cfg.clone();
                cfg.learning_enabled = self.learn;
                model.apply_runtime_config(&cfg);
                // 整个服务只保留一份可撤销的学习索引。每次推理重新核对代号。
                let mut learning = self
                    .pool
                    .learning
                    .lock()
                    .map_err(|_| anyhow::anyhow!("学习库不可用"))?;
                let index = if self.learn {
                    let m =
                        learning.get_or_insert_with(|| Memory::open(preferences::home(), true, ""));
                    m.refresh();
                    Some(&m.index)
                } else {
                    None
                };
                let out = run_compose(
                    &req,
                    &cfg,
                    false,
                    model,
                    lexicon,
                    &state.pinyin,
                    rules,
                    policy,
                    &state.snapshot.prefs,
                    index,
                    &mut ComposeLruCache::new(0),
                    &mut HashMap::new(),
                    Instant::now(),
                    &|| false,
                );
                zeroize::Zeroize::zeroize(&mut req.context_before_cursor);
                Ok(Reply::Composed(Box::new(Output {
                    candidates: out.candidates,
                    display_preedit: out.display_preedit,
                    prev_syllable_cut: out.prev_syllable_cut,
                    sentence_count: out.sentence_count,
                    hint_eligible: out.hint_eligible,
                    hint_delay_ms: out.hint_delay_ms,
                    is_partial: out.is_partial,
                    matrix: out.matrix,
                })))
            }
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

pub enum Client {
    #[cfg(windows)]
    Remote(std::fs::File),
    Local(Box<Session>),
}
impl Client {
    pub fn new() -> Result<Self> {
        #[cfg(windows)]
        if models::bundled()?.is_dir() && preferences::home().is_some() {
            return Ok(Self::Remote(super::pipe::connect()?));
        }
        Ok(Self::Local(Box::new(Session::new(
            Arc::new(Pool::default()),
            1,
        ))))
    }
    fn request(&mut self, req: Request) -> Result<Reply> {
        match self {
            Self::Local(session) => session.handle(req),
            #[cfg(windows)]
            Self::Remote(file) => {
                let mut req = req;
                let result = super::pipe::call(file, &req);
                if let Request::Compose(c) = &mut req {
                    zeroize::Zeroize::zeroize(&mut c.context_before_cursor);
                }
                result
            }
        }
    }
    pub fn invalidate_learning(&self) {
        match self {
            Self::Local(session) => session.pool.invalidate_learning(),
            #[cfg(windows)]
            Self::Remote(_) => {}
        }
    }
    pub fn switch(id: String) -> Result<()> {
        ensure!(
            matches!(Self::new()?.request(Request::Switch(id))?, Reply::Done),
            "无法切换模型"
        );
        Ok(())
    }
    pub fn begin(&mut self, personal: bool) -> Result<Option<Box<Snapshot>>> {
        let response = self.request(Request::Begin(personal)).or_else(|_| {
            *self = Self::new()?;
            self.request(Request::Begin(personal))
        })?;
        let Reply::Ready(s) = response else {
            anyhow::bail!("无效启动回复")
        };
        Ok(s)
    }
    pub fn compose(&mut self, req: ComposeRequest) -> Result<Box<Output>> {
        let Reply::Composed(o) = self.request(Request::Compose(Box::new(req)))? else {
            anyhow::bail!("无效候选回复")
        };
        Ok(o)
    }
    pub fn end(&mut self) -> Result<()> {
        ensure!(
            matches!(self.request(Request::End)?, Reply::Done),
            "无效结束回复"
        );
        Ok(())
    }
}
