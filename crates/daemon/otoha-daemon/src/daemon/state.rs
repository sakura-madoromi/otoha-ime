//! 守护进程共享状态、单一原子活跃模型包快照（`ActivePack`）、SAE 补丁热挂载与抢占任务队列。
//!
//! 职责：作为守护进程跨线程唯一运行态容器，统一持有配置、统计、学习、诊断追踪、短语、扩展包栈与抢占队列。
//! 核心不变量：严格离线零网络且无异步运行时；所有敏感前文与会话缓存在清理或释放时执行易失写零。
//!
//! 许可证：GPL-3.0-or-later

pub use otoha_storage::trace::ActiveModelMeta;

use crate::{
    composer::{ComposeLruCache, SessionComposeState},
    config::ConfigStore,
    engine::rules::{OrpRuleStack, OrpScriptHealth},
    inference::{LoadedPack, Model, SaePatchSet},
    learning::LearningStore,
    lexicon::{Lexicon, LexiconInfo, stack::LexiconStack},
    package::{
        manifest::{LexiconPolicy, RecommendedDecoding},
        rules::LexiconRulesOverlay,
    },
    pinyin::{PinyinEngine, load_custom_double_pinyin, scheme_uses_semicolon_by_def},
    protocol::{ComposeRequest, ComposeResult, PredictRequest, PredictResult, VERSION},
    sae_patches::resolve_active_sae_patch_for_model,
    stats::StatsStore,
    trace::TraceRecorder,
    user_dict::UserPhraseStore,
};
use anyhow::Result;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use zeroize::Zeroize;

/// 跨会话组句结果 LRU 缓存容量上限（条目数）。
pub const LRU_CAPACITY: usize = 256;

/// 将响应序列化为单行 NDJSON 并刷新写入客户端句柄。
pub fn reply_writer<W: Write>(stream: &Arc<Mutex<W>>, v: &impl serde::Serialize) {
    if let Ok(mut b) = serde_json::to_vec(v) {
        b.push(b'\n');
        if let Ok(mut w) = stream.lock() {
            let _ = w.write_all(&b);
            let _ = w.flush();
        }
    }
}

/// 推理结果回包输出槽，屏蔽同步通道测试与真实套接字写端差异。
pub trait ReplySink: Send + Sync {
    /// 写入已编码的完整 NDJSON 帧字节切片。
    fn send_bytes(&self, bytes: &[u8]);
}

impl<W: Write + Send> ReplySink for Mutex<W> {
    fn send_bytes(&self, bytes: &[u8]) {
        if let Ok(mut w) = self.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }
}

/// 单次同步回包适配器，用于测试或同步等待推理结果的场景。
pub struct ChannelSink(
    /// 单发字节通道发送端（发送一次后自动消费置空）。
    pub Mutex<Option<mpsc::SyncSender<Vec<u8>>>>,
);

impl ReplySink for ChannelSink {
    fn send_bytes(&self, bytes: &[u8]) {
        if let Ok(mut guard) = self.0.lock()
            && let Some(tx) = guard.take()
        {
            let _ = tx.send(bytes.to_vec());
        }
    }
}

/// 将任意可序列化对象编码为 NDJSON 单行并投递至 `ReplySink`。
pub fn send_json(sink: &Arc<dyn ReplySink>, v: &impl serde::Serialize) {
    if let Ok(mut b) = serde_json::to_vec(v) {
        b.push(b'\n');
        sink.send_bytes(&b);
    }
}

/// 投递至后台推理工作线程的实时推理请求载荷。
pub enum JobPayload {
    /// 底层音节序列预测请求。
    Predict(PredictRequest),
    /// 端到端组句请求（含切分、候选排序与可选修订矩阵）。
    Compose(ComposeRequest),
}

/// 低优先级、可被实时击键抢占丢弃的焦点切入前文预热任务（释放时自动物理擦除前文文本）。
pub struct WarmupJob {
    /// 发起预热的输入法会话编号。
    pub session: u64,
    /// 光标前已上屏前文文本（`Drop` 时易失写零）。
    pub context_before_cursor: String,
}

impl Drop for WarmupJob {
    fn drop(&mut self) {
        self.context_before_cursor.zeroize();
    }
}

/// 会话级隐私策略（由前端按输入上下文能力实时同步）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionPrivacy {
    /// 普通输入上下文：遵循全局配置。
    #[default]
    Normal,
    /// 非密码敏感输入框（如浏览器隐私窗口）：允许组词与神经推理，但禁止学习、诊断追踪、统计、前文上下文与跨会话缓存。
    ComposeNoRecord,
    /// 密码框或排除应用：彻底禁止组词/预测并返回 `"private"`。
    Block,
}

impl SessionPrivacy {
    /// 根据前端上报的敏感、排除与允许组词标记计算会话隐私策略。
    pub fn from_flags(sensitive: bool, excluded: bool, allow_compose: bool) -> Self {
        if excluded || (sensitive && !allow_compose) {
            Self::Block
        } else if sensitive {
            Self::ComposeNoRecord
        } else {
            Self::Normal
        }
    }

    /// 返回当前会话是否完全禁止组词与神经推理。
    pub fn blocks_compose(self) -> bool {
        matches!(self, Self::Block)
    }

    /// 返回当前会话是否禁止学习读写、统计落盘、诊断追踪与跨会话缓存。
    pub fn suppresses_recording(self) -> bool {
        !matches!(self, Self::Normal)
    }
}

/// 单个可抢占的实时推理作业，析构时自动擦除前文与诊断明文缓冲。
pub struct Job {
    /// 推理请求载荷（`Predict` 或 `Compose`）。
    pub payload: JobPayload,
    /// 回包目标输出槽。
    pub sink: Arc<dyn ReplySink>,
    /// 被后续击键或 `Cancel` 抢占后置位的取消标记。
    pub cancelled: Arc<AtomicBool>,
    /// 发起方客户端连接存活标记。
    pub client_alive: Arc<AtomicBool>,
    /// 服务端收到请求的时刻，用于统计端到端延迟。
    pub received_at: Instant,
    /// 该请求生效时的会话隐私策略快照。
    pub privacy: SessionPrivacy,
}

impl Drop for Job {
    fn drop(&mut self) {
        match &mut self.payload {
            JobPayload::Predict(req) => {
                if let Some(ctx) = req.context_before_cursor.as_mut() {
                    ctx.zeroize();
                }
            }
            JobPayload::Compose(req) => {
                if let Some(ctx) = req.context_before_cursor.as_mut() {
                    ctx.zeroize();
                }
                if let Some(tc) = req.trace_context.as_mut() {
                    if let Some(l) = tc.host_surrounding_left.as_mut() {
                        l.zeroize();
                    }
                    if let Some(r) = tc.host_surrounding_right.as_mut() {
                        r.zeroize();
                    }
                    tc.ring_history_before.zeroize();
                    tc.ring_draft_before.zeroize();
                    tc.ring_history_after.zeroize();
                    tc.ring_draft_after.zeroize();
                }
            }
        }
    }
}

impl Job {
    /// 返回作业是否已被新请求抢占或客户端连接已断开。
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed) || !self.client_alive.load(Ordering::Relaxed)
    }
}

/// 单一原子活跃模型包快照：将元数据、内嵌词库、拼音切分器、叠加规则与词库策略收敛为同一对象。
pub struct ActivePack {
    /// 当前激活模型的元数据摘要。
    pub meta: ActiveModelMeta,
    /// OMP v2.0 强制内嵌的基础 OLEX 词库。
    pub lexicon: Arc<Lexicon>,
    /// 绑定当前词库与用户自定义双拼方案的拼音切分器。
    pub pinyin: PinyinEngine,
    /// 随模型包附带的词库规则叠加层。
    pub rules: LexiconRulesOverlay,
    /// 模型清单声明的词库融合策略。
    pub policy: LexiconPolicy,
    /// 模型推荐解码参数（用于派生自动束宽与剪枝阈值）。
    pub recommended_decoding: Option<RecommendedDecoding>,
    /// 当前模型是否声明支持自动断句加标点能力。
    pub supports_auto_punct: bool,
}

/// 投递给推理线程的原子模型热切换请求。
pub struct ModelSwap {
    /// 待接管的新神经模型实例。
    pub model: Box<Model>,
    /// 与新模型配套的共享只读资产快照。
    pub pack: ActivePack,
    /// 推理线程完成切换后回执的单次通知通道。
    pub applied_tx: mpsc::SyncSender<()>,
}

/// 投递给推理线程的原子 SAE 补丁热挂载/卸载请求。
pub struct SaePatchSwap {
    /// `Some` 表示热挂载指定补丁，`None` 表示恢复无补丁基线。
    pub patch: Option<Arc<SaePatchSet>>,
    /// 推理线程完成更新后回执的单次通知通道。
    pub applied_tx: mpsc::SyncSender<()>,
}

/// 计算当前模型词表与音节表的 SHA-256 指纹，供前端与缓存判别版本变更。
pub fn compute_vocab_version(model: &Model) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&json!({
            "tokens": model.manifest.tokens,
            "syllables": model.manifest.syllables,
        }))?)
    ))
}

/// 从已加载的 OMP v2.0 模型构建对外公开的活跃模型元数据快照。
pub fn build_active_meta(model_id: String, model: &Model) -> Result<ActiveModelMeta> {
    Ok(ActiveModelMeta {
        ready: true,
        model_id,
        display_name: model.manifest.metadata.display_name.clone(),
        spec_version: model.manifest.spec_version.clone(),
        min_runtime_version: model.manifest.min_runtime_version.clone(),
        model_version: model.manifest.checkpoint_sha256.clone(),
        vocabulary_version: compute_vocab_version(model)?,
        format_version: 2,
        step: model.manifest.step,
        inference_backend: model.backend_name().to_owned(),
        supports_dag: model.is_v21_dag(),
    })
}

/// 将 `LoadedPack` 拆解为推理线程独占的 `Model` 与供多读共享的 `ActivePack` 快照。
pub fn unpack_loaded_pack(
    pack: LoadedPack,
    model_id: String,
    custom_keymap_path: &Path,
) -> Result<(Model, ActivePack)> {
    let meta = build_active_meta(model_id, &pack.model)?;
    let custom_def = load_custom_double_pinyin(custom_keymap_path);
    let pinyin = PinyinEngine::build(&pack.lexicon, custom_def);
    let recommended_decoding = pack.model.manifest.recommended_decoding.clone();
    let supports_auto_punct = pack.model.manifest.supports_auto_punct();
    let active_pack = ActivePack {
        meta,
        lexicon: pack.lexicon,
        pinyin,
        rules: pack.rules,
        policy: pack.policy,
        recommended_decoding,
        supports_auto_punct,
    };
    Ok((pack.model, active_pack))
}

/// 守护进程跨线程共享状态容器（严格离线零网络、零异步）。
pub struct RuntimeState {
    /// 当前监听的本地 Unix Domain Socket 端点路径。
    pub endpoint: String,
    /// 单槽抢占式实时推理队列与条件变量。
    pub queue: Arc<(Mutex<Option<Job>>, Condvar)>,
    /// 可被实时击键抢占丢弃的焦点前文预热槽。
    pub pending_warmup: Arc<Mutex<Option<WarmupJob>>>,
    /// 待推理线程消费的原子模型热切换槽。
    pub pending_swap: Arc<Mutex<Option<ModelSwap>>>,
    /// 待推理线程消费的原子 SAE 补丁热挂载槽。
    pub pending_sae_patch: Arc<Mutex<Option<SaePatchSwap>>>,
    /// 串行化模型与 SAE 补丁热切换请求的互斥锁。
    pub swap_lock: Arc<Mutex<()>>,
    /// 跨会话非敏感组句结果 LRU 缓存。
    pub cache: Arc<Mutex<ComposeLruCache>>,
    /// 按输入会话隔离的前缀增量组句缓存。
    pub compose_sessions: Arc<Mutex<HashMap<u64, SessionComposeState>>>,
    /// 全局前文缓存失效纪元号（清空全量缓存时递增）。
    pub ctx_clear_epoch: Arc<AtomicU64>,
    /// 待推理线程清理前文状态的会话编号队列。
    pub ctx_clear_sessions: Arc<Mutex<Vec<u64>>>,
    /// 主配置持久化存储。
    pub config_store: Arc<ConfigStore>,
    /// 零明文聚合统计存储。
    pub stats_store: Arc<StatsStore>,
    /// 私有用户输入习惯学习存储（`0600`）。
    pub learning_store: Arc<LearningStore>,
    /// 可选本地 OpenPGP 加密诊断语料采集器。
    pub trace_recorder: Arc<TraceRecorder>,
    /// 用户自定义短语只读与编辑存储。
    pub user_phrases: Arc<UserPhraseStore>,
    /// 当前活跃 OMP v2.0 模型包快照（无模型待机态时为 `None`）。
    pub active_pack: Arc<RwLock<Option<ActivePack>>>,
    /// 挂载外部 OLP 扩展词库后的分层词库栈。
    pub active_lexicon_stack: Arc<RwLock<Option<Arc<LexiconStack>>>>,
    /// 挂载外部 ORP 规则包后的 Rhai 规则栈。
    pub active_rule_stack: Arc<RwLock<Arc<OrpRuleStack>>>,
    /// 用户自定义双拼方案文件路径。
    pub custom_keymap_path: PathBuf,
    /// 用户模型安装根目录。
    pub user_models_dir: PathBuf,
    /// 按模型隔离存储的外部 SAE 补丁根目录。
    pub user_sae_patches_dir: PathBuf,
    /// 用户 OLP 扩展词库安装根目录。
    pub user_lexicons_dir: PathBuf,
    /// 用户 ORP 规则包安装根目录。
    pub user_rules_dir: PathBuf,
    /// 按优先级排列的本地模型搜索目录列表。
    pub model_search_dirs: Vec<PathBuf>,
    /// 当前活跃的本地 IPC 客户端连接计数。
    pub active_clients: Arc<AtomicUsize>,
    /// 守护进程停机广播标记。
    pub shutdown_flag: Arc<AtomicBool>,
    /// 守护进程启动时刻，用于体检运行时间统计。
    pub started_at: Instant,
}

impl RuntimeState {
    /// 获取当前活跃模型的元数据快照（待机态返回默认值）。
    pub fn snapshot_meta(&self) -> ActiveModelMeta {
        self.active_pack
            .read()
            .unwrap()
            .as_ref()
            .map(|p| p.meta.clone())
            .unwrap_or_default()
    }

    /// 返回当前内嵌基础词库统计摘要及是否携带词库规则叠加层。
    pub fn snapshot_lexicon_info(&self) -> (Option<LexiconInfo>, bool) {
        let guard = self.active_pack.read().unwrap();
        match guard.as_ref() {
            Some(p) => (Some(p.lexicon.info()), !p.rules.is_empty()),
            None => (None, false),
        }
    }

    /// 返回当前是否已加载可用模型（`false` 表示无模型待机态）。
    pub fn is_model_ready(&self) -> bool {
        self.active_pack.read().unwrap().is_some()
    }

    /// 获取当前所有已挂载 ORP 规则包的运行健康与熔断状态快照。
    pub fn snapshot_rule_health(&self) -> Vec<OrpScriptHealth> {
        self.active_rule_stack.read().unwrap().health_snapshot()
    }

    /// 按当前配置重新挂载全部已启用的 OLP 扩展词库栈与 ORP 规则栈，并清空组句缓存。
    pub fn reload_extension_stacks(&self) {
        let (_, cfg) = self.config_store.snapshot();

        let next_lex_stack = if cfg.enabled_lexicon_packs.is_empty() {
            None
        } else {
            let embedded = self
                .active_pack
                .read()
                .unwrap()
                .as_ref()
                .map(|p| p.lexicon.clone());
            let mut stack = match embedded {
                Some(emb) => LexiconStack::from_embedded_v1(emb),
                None => LexiconStack::empty(),
            };
            let mut mounted_any = false;
            for (idx, lex_id) in cfg.enabled_lexicon_packs.iter().enumerate() {
                let dir = self.user_lexicons_dir.join(lex_id);
                if !dir.is_dir() {
                    continue;
                }
                let prio = 1000i32.saturating_sub((idx as i32) * 10);
                match stack.mount_olp_dir(&dir, None, Some(prio), 0.0, true, false) {
                    Ok(_) => mounted_any = true,
                    Err(e) => {
                        eprintln!("警告：挂载 OLP 扩展词库 {lex_id} 失败，已跳过：{e}");
                    }
                }
            }
            mounted_any.then(|| Arc::new(stack))
        };
        *self.active_lexicon_stack.write().unwrap() = next_lex_stack;

        let mut next_rule_stack = OrpRuleStack::empty();
        for (idx, rule_id) in cfg.enabled_rule_packs.iter().enumerate() {
            let dir = self.user_rules_dir.join(rule_id);
            if !dir.is_dir() {
                continue;
            }
            let prio = 1000i32.saturating_sub((idx as i32) * 10);
            let overrides: HashMap<String, serde_json::Value> = cfg
                .rule_pack_settings
                .get(rule_id)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            let empty_toggles = HashMap::new();
            if let Err(e) =
                next_rule_stack.mount_orp_dir(&dir, Some(prio), &overrides, &empty_toggles)
            {
                eprintln!("警告：挂载 ORP 规则包 {rule_id} 失败，已跳过：{e}");
            }
        }
        *self.active_rule_stack.write().unwrap() = Arc::new(next_rule_stack);
        self.clear_all_caches();
    }

    /// 根据当前活跃双拼/全拼方案同步 `scheme_uses_semicolon` 派生配置标记。
    pub fn sync_scheme_semicolon_flag(&self) {
        let (_, cfg) = self.config_store.snapshot();
        let guard = self.active_pack.read().unwrap();
        let uses = match guard.as_ref() {
            Some(p) => p.pinyin.scheme_uses_semicolon(&cfg.input_scheme),
            None => {
                let custom = load_custom_double_pinyin(&self.custom_keymap_path);
                scheme_uses_semicolon_by_def(&cfg.input_scheme, &custom)
            }
        };
        drop(guard);
        self.config_store.set_scheme_uses_semicolon(uses);
    }

    /// 根据当前模型推荐解码参数与用户配置同步有效束宽、剪枝阈值与标点能力标记。
    pub fn sync_decoding_derived_flags(&self) {
        let (_, cfg) = self.config_store.snapshot();
        let rec = self
            .active_pack
            .read()
            .unwrap()
            .as_ref()
            .and_then(|p| p.recommended_decoding.clone());
        let rec_beam = rec
            .as_ref()
            .and_then(|r| r.beam_width)
            .map(|w| w.clamp(1, 16))
            .unwrap_or(5);
        let rec_gap = rec
            .as_ref()
            .and_then(|r| r.beam_prune_gap)
            .filter(|g| g.is_finite())
            .map(|g| g.clamp(0.0, 12.0))
            .unwrap_or(5.5);
        let rec_margin = rec
            .as_ref()
            .and_then(|r| r.second_sentence_margin)
            .filter(|m| m.is_finite())
            .map(|m| m.clamp(0.0, 3.0))
            .unwrap_or(1.1);
        let eff_beam = if cfg.beam_width > 0 {
            cfg.beam_width.clamp(1, 16)
        } else {
            rec_beam
        };
        let eff_gap = if cfg.beam_prune_gap_auto {
            rec_gap
        } else {
            cfg.beam_prune_gap
        };
        let eff_margin = if cfg.second_sentence_margin_auto {
            rec_margin
        } else {
            cfg.second_sentence_margin
        };
        self.config_store
            .sync_decoding_derived_fields(eff_beam, rec_beam, eff_gap, eff_margin);
        let supports_auto_punct = self
            .active_pack
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.supports_auto_punct);
        self.config_store
            .set_model_supports_auto_punct(supports_auto_punct);
    }

    /// 将新校验通过的模型包原子投递给推理线程（自动挂载该 OMP 模型对应的活跃 SAE 补丁），并阻塞等待切换完成。
    pub fn apply_swap_blocking(
        &self,
        mut pack: LoadedPack,
        model_id: String,
        target_dir: &Path,
    ) -> Result<ActiveModelMeta> {
        let _swap_guard = self.swap_lock.lock().unwrap();
        let (_, cfg) = self.config_store.snapshot();
        pack.model.apply_runtime_config(&cfg);
        match resolve_active_sae_patch_for_model(
            &self.user_sae_patches_dir,
            target_dir,
            &model_id,
            &pack.model.manifest,
            &cfg.active_sae_patches,
        ) {
            Ok((_, patch_opt)) => pack.model.set_sae_patch(patch_opt),
            Err(e) => {
                eprintln!("警告：加载模型 {model_id} 的活跃 SAE 补丁失败，已安全回退无补丁模式：{e}");
                pack.model.set_sae_patch(None);
            }
        }
        let (model, active_pack) =
            unpack_loaded_pack(pack, model_id.clone(), &self.custom_keymap_path)?;
        let meta = active_pack.meta.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let _q = self.queue.0.lock().unwrap();
            let mut slot = self.pending_swap.lock().unwrap();
            *slot = Some(ModelSwap {
                model: Box::new(model),
                pack: active_pack,
                applied_tx: tx,
            });
        }
        self.queue.1.notify_one();
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| anyhow::anyhow!("推理工作线程未在超时内完成模型热切换"))?;
        let _ = self.config_store.set_active_model_id(model_id);
        self.sync_decoding_derived_flags();
        Ok(meta)
    }

    /// 原子热挂载或卸载当前活跃模型的 SAE 特征补丁，并清空推理/组句缓存。
    pub fn apply_sae_patch_blocking(&self, patch: Option<Arc<SaePatchSet>>) -> Result<()> {
        let _swap_guard = self.swap_lock.lock().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let _q = self.queue.0.lock().unwrap();
            let mut slot = self.pending_sae_patch.lock().unwrap();
            *slot = Some(SaePatchSwap {
                patch,
                applied_tx: tx,
            });
        }
        self.queue.1.notify_one();
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| anyhow::anyhow!("推理工作线程未在超时内完成 SAE 补丁热挂载"))?;
        Ok(())
    }

    /// 清理并易失写零指定会话的前缀增量组句缓存。
    pub fn clear_session_compose(&self, session: u64) {
        if let Some(mut st) = self.compose_sessions.lock().unwrap().remove(&session) {
            st.clear_zeroize();
        }
    }

    /// 丢弃指定会话的待执行前文预热并通知推理线程清空其前文编码缓存。
    pub fn clear_context_session(&self, session: u64) {
        {
            let _q = self.queue.0.lock().unwrap();
            let mut pw = self.pending_warmup.lock().unwrap();
            if pw.as_ref().is_some_and(|w| w.session == session) {
                let _ = pw.take();
            }
            let mut q = self.ctx_clear_sessions.lock().unwrap();
            if !q.contains(&session) {
                q.push(session);
            }
        }
        self.queue.1.notify_one();
    }

    /// 清空并易失写零跨会话 LRU 缓存、全部会话组句缓存及待执行前文预热。
    pub fn clear_all_caches(&self) {
        self.cache.lock().unwrap().clear_zeroize();
        let mut sessions = self.compose_sessions.lock().unwrap();
        for st in sessions.values_mut() {
            st.clear_zeroize();
        }
        sessions.clear();
        {
            let _q = self.queue.0.lock().unwrap();
            let _ = self.pending_warmup.lock().unwrap().take();
            self.ctx_clear_epoch.fetch_add(1, Ordering::Release);
            self.ctx_clear_sessions.lock().unwrap().clear();
        }
        self.queue.1.notify_one();
    }
}

/// 向被新请求抢占或取消的客户端作业回发 `"superseded"` 响应。
pub fn reply_superseded(job: &Job, shared: &RuntimeState) {
    if !job.client_alive.load(Ordering::Relaxed) {
        return;
    }
    let (cfg_ver, cfg_now) = shared.config_store.snapshot();
    let meta = shared.snapshot_meta();
    match &job.payload {
        JobPayload::Predict(req) => {
            let attach_cfg = req.client_config_version != cfg_ver;
            send_json(
                &job.sink,
                &PredictResult {
                    version: VERSION,
                    session: req.session,
                    request: req.request,
                    hypotheses: vec![],
                    elapsed_ms: job.received_at.elapsed().as_secs_f64() * 1000.0,
                    error: Some("superseded".into()),
                    config_version: Some(cfg_ver),
                    config: if attach_cfg {
                        Some(cfg_now.redacted_for_frontend())
                    } else {
                        None
                    },
                    model_version: Some(meta.model_version),
                    vocabulary_version: Some(meta.vocabulary_version),
                },
            );
        }
        JobPayload::Compose(req) => {
            let attach_cfg = req.client_config_version != cfg_ver;
            send_json(
                &job.sink,
                &ComposeResult {
                    version: VERSION,
                    session: req.session,
                    request: req.request,
                    candidates: vec![],
                    display_preedit: None,
                    prev_syllable_cut: None,
                    sentence_count: 0,
                    hint_eligible: false,
                    hint_delay_ms: cfg_now.sentence_cycle_hint_delay_ms,
                    is_partial: false,
                    top1_margin: None,
                    elapsed_ms: job.received_at.elapsed().as_secs_f64() * 1000.0,
                    error: Some("superseded".into()),
                    config_version: Some(cfg_ver),
                    config: if attach_cfg {
                        Some(cfg_now.redacted_for_frontend())
                    } else {
                        None
                    },
                    model_version: Some(meta.model_version),
                    vocabulary_version: Some(meta.vocabulary_version),
                    matrix: None,
                },
            );
        }
    }
}

/// 将新实时推理作业入队并抢占丢弃尚未开始执行的旧作业与待预热前文。
pub fn enqueue_job(shared: &RuntimeState, job: Job) {
    let displaced = {
        let mut pending = shared.queue.0.lock().unwrap();
        let _ = shared.pending_warmup.lock().unwrap().take();
        pending.replace(job)
    };
    if let Some(prev) = displaced {
        prev.cancelled.store(true, Ordering::Relaxed);
        reply_superseded(&prev, shared);
    }
    shared.queue.1.notify_one();
}

/// 仅当实时队列空闲时投递低优先级前文预热任务，绝不阻塞实时击键。
pub fn enqueue_warmup(shared: &RuntimeState, warmup: WarmupJob) {
    let pending_guard = shared.queue.0.lock().unwrap();
    if pending_guard.is_some() {
        return;
    }
    *shared.pending_warmup.lock().unwrap() = Some(warmup);
    drop(pending_guard);
    shared.queue.1.notify_one();
}

/// 取消指定客户端最近一次投递的在途推理作业，若仍在队列中则立即出队回发 `"superseded"`。
pub fn cancel_client_job(shared: &RuntimeState, last_cancel: &mut Option<Arc<AtomicBool>>) {
    if let Some(flag) = last_cancel.take() {
        flag.store(true, Ordering::Relaxed);
    }
    let displaced = {
        let mut pending = shared.queue.0.lock().unwrap();
        if pending.as_ref().is_some_and(Job::is_cancelled) {
            pending.take()
        } else {
            None
        }
    };
    if let Some(prev) = displaced {
        reply_superseded(&prev, shared);
    }
    shared.queue.1.notify_one();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    pub(crate) fn make_test_runtime_state(tag: &str) -> (RuntimeState, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "otoha-daemon-state-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let config_store = Arc::new(ConfigStore::load(dir.join("config.json"), String::new()));
        let (_, cfg) = config_store.snapshot();
        let stats_store = Arc::new(StatsStore::open(&dir.join("stats.sqlite3")).unwrap());
        let learning_store = Arc::new(LearningStore::open(dir.join("learning.db"), true));
        let trace_recorder = Arc::new(TraceRecorder::open(dir.join("traces"), &cfg));
        let user_phrases = Arc::new(UserPhraseStore::load(dir.join("phrases.json")));
        let state = RuntimeState {
            endpoint: "test".into(),
            queue: Arc::new((Mutex::new(None), Condvar::new())),
            pending_warmup: Arc::new(Mutex::new(None)),
            pending_swap: Arc::new(Mutex::new(None)),
            pending_sae_patch: Arc::new(Mutex::new(None)),
            swap_lock: Arc::new(Mutex::new(())),
            cache: Arc::new(Mutex::new(ComposeLruCache::new(8))),
            compose_sessions: Arc::new(Mutex::new(HashMap::new())),
            ctx_clear_epoch: Arc::new(AtomicU64::new(0)),
            ctx_clear_sessions: Arc::new(Mutex::new(Vec::new())),
            config_store,
            stats_store,
            learning_store,
            trace_recorder,
            user_phrases,
            active_pack: Arc::new(RwLock::new(None)),
            active_lexicon_stack: Arc::new(RwLock::new(None)),
            active_rule_stack: Arc::new(RwLock::new(Arc::new(OrpRuleStack::empty()))),
            custom_keymap_path: dir.join("custom.json"),
            user_models_dir: dir.join("models"),
            user_sae_patches_dir: dir.join("sae_patches"),
            user_lexicons_dir: dir.join("lexicons"),
            user_rules_dir: dir.join("rules"),
            model_search_dirs: Vec::new(),
            active_clients: Arc::new(AtomicUsize::new(0)),
            shutdown_flag: Arc::new(AtomicBool::new(false)),
            started_at: Instant::now(),
        };
        (state, dir)
    }

    #[test]
    fn clear_context_session_drops_matching_pending_warmup_only() {
        let (state, dir) = make_test_runtime_state("warmup-clear");
        enqueue_warmup(
            &state,
            WarmupJob {
                session: 42,
                context_before_cursor: "敏感前文".into(),
            },
        );
        state.clear_context_session(99);
        assert!(state.pending_warmup.lock().unwrap().is_some());

        state.clear_context_session(42);
        assert!(state.pending_warmup.lock().unwrap().is_none());
        assert!(state.ctx_clear_sessions.lock().unwrap().contains(&42));

        state.learning_store.shutdown_flush();
        state.trace_recorder.shutdown_flush();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
