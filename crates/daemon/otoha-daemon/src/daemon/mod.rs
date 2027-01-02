//! 守护进程编排层：统一管理离线生命周期、活跃 OMP v2.0 模型快照、SAE 补丁、抢占式推理线程与本地 IPC 服务。
//!
//! 职责：作为 `otoha-runtime serve` 唯一启动入口，按序完成内存防泄露硬化、模型发现与加载、本地存储装配及监听循环。
//! 边界：本模块严格离线零网络且无异步运行时，不承担任何在线目录拉取、下载或后台轮询更新任务。
//!
//! 许可证：GPL-3.0-or-later

/// 本地环境与运行态结构化体检报告构建器。
pub mod diagnostics;
/// 客户端 IPC 连接主循环、热路径会话与管理面路由分发。
pub mod router;
/// 跨线程共享运行态、活跃模型包快照、SAE 补丁热挂载与抢占任务队列。
pub mod state;
/// 独占神经模型实例的后台抢占式推理工作线程。
pub mod worker;

use crate::{
    BUILD_VERSION,
    composer::ComposeLruCache,
    config::{ConfigStore, RuntimeConfig, default_config_path},
    inference::{LoadedPack, list_models_multi},
    ipc,
    learning::{LearningStore, default_learning_db_path},
    omp_archive::is_omp_archive,
    package::{
        manifest::is_valid_model_id,
        pack_store::{user_lexicons_dir, user_rules_dir},
        store::{
            build_model_search_dirs, find_model_dir_by_id, install_omp_into,
            resolve_model_id_and_dir, unpack_pending_omp_in_dir, user_models_dir,
        },
    },
    paths::default_sae_patches_dir,
    pinyin::default_custom_keymap_path,
    sae_patches::resolve_active_sae_patch_for_model,
    stats::{StatsStore, default_stats_path},
    user_dict::{UserPhraseStore, default_user_phrases_path},
};
use anyhow::Result;
use state::{LRU_CAPACITY, ModelSwap, RuntimeState, SaePatchSwap, unpack_loaded_pack};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, RwLock,
        atomic::{AtomicBool, AtomicUsize},
    },
    time::{Duration, Instant},
};

/// 进程启动时在平台边界层施加防泄露原语（禁止 Core Dump 与同用户 ptrace 转储，失败不阻塞启动）。
fn harden_daemon_process_memory() {
    #[cfg(target_os = "linux")]
    unsafe {
        let _ = libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
        let lim = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        let _ = libc::setrlimit(libc::RLIMIT_CORE, &lim);
    }
}

/// 启动 `otoha-runtime serve` 零网络离线守护进程并阻塞至收到停机信号或监听异常退出。
///
/// `target` 支持 `--auto`（自动发现兼容 OMP v2.0 模型，缺失时进入无模型待机态）、模型目录或 `.omp` 归档路径。
/// 副作用：初始化本地配置/统计/学习/诊断存储、启动推理与统计落盘线程并绑定 `endpoint` 本地套接字；
/// 退出前自动刷盘所有待写入存储并清零内存缓存。
pub fn serve(target: &str, endpoint: String) -> Result<()> {
    harden_daemon_process_memory();
    let auto_mode = target == "--auto";
    let config_path = default_config_path();
    let custom_keymap_path = default_custom_keymap_path();
    let saved_cfg = fs::read(&config_path)
        .ok()
        .and_then(|b| serde_json::from_slice::<RuntimeConfig>(&b).ok());
    let saved_model_id = saved_cfg
        .as_ref()
        .map(|c| c.active_model_id.clone())
        .filter(|id| is_valid_model_id(id));

    let user_dir = user_models_dir();
    let user_sae_patches_dir = default_sae_patches_dir();
    let (model_search_dirs, mut model_opt, active_pack_opt, active_model_dir) = if auto_mode {
        unpack_pending_omp_in_dir(&user_dir);
        let search_dirs = build_model_search_dirs(&user_dir, None);

        let mut candidates: Vec<(String, PathBuf)> = Vec::new();
        let mut push_cand = |id: String, dir: PathBuf| {
            if !candidates.iter().any(|(existing, _)| existing == &id) {
                candidates.push((id, dir));
            }
        };
        if let Some(ref sid) = saved_model_id
            && let Some(dir) = find_model_dir_by_id(&search_dirs, sid)
        {
            push_cand(sid.clone(), dir);
        }
        for item in list_models_multi(&search_dirs, "", "")
            .into_iter()
            .filter(|m| m.compatible)
        {
            push_cand(item.id, PathBuf::from(item.path));
        }

        let mut loaded_triple = None;
        for (mid, mdir) in candidates {
            match LoadedPack::load(&mdir)
                .and_then(|pack| unpack_loaded_pack(pack, mid.clone(), &custom_keymap_path))
            {
                Ok((mdl, pack)) => {
                    loaded_triple = Some((mdl, pack, mdir));
                    break;
                }
                Err(e) => {
                    eprintln!(
                        "警告：跳过无法加载或版本不兼容的模型包 {}（{e}）",
                        mdir.display()
                    );
                }
            }
        }
        match loaded_triple {
            Some((mdl, pack, mdir)) => (search_dirs, Some(mdl), Some(pack), Some(mdir)),
            None => {
                eprintln!(
                    "提示：未发现兼容当前 OtohaRuntime v{} 的 OMP v2.0 模型包，守护进程已进入无模型待机模式（请在 Otoha Studio 导入 .omp 模型包）",
                    BUILD_VERSION
                );
                (search_dirs, None, None, None)
            }
        }
    } else {
        let model_arg = PathBuf::from(target);
        if is_omp_archive(&model_arg) {
            let (pack, model_id, dst) = install_omp_into(&model_arg, &user_dir)?;
            let search_dirs = build_model_search_dirs(&user_dir, dst.parent());
            let (mdl, active_pack) = unpack_loaded_pack(pack, model_id, &custom_keymap_path)?;
            (search_dirs, Some(mdl), Some(active_pack), Some(dst))
        } else {
            let (arg_model_id, extra_dir) = resolve_model_id_and_dir(&model_arg);
            let search_dirs = build_model_search_dirs(&user_dir, Some(&extra_dir));
            let (pack, model_id, chosen_dir) =
                (LoadedPack::load(&model_arg)?, arg_model_id, model_arg);
            let (mdl, active_pack) = unpack_loaded_pack(pack, model_id, &custom_keymap_path)?;
            (
                search_dirs,
                Some(mdl),
                Some(active_pack),
                Some(chosen_dir),
            )
        }
    };

    let initial_model_id = active_pack_opt
        .as_ref()
        .map(|p| p.meta.model_id.clone())
        .unwrap_or_default();
    let config_store = Arc::new(ConfigStore::load(config_path, initial_model_id.clone()));
    let (_, initial_cfg) = config_store.snapshot();
    if let Some(ref mut mdl) = model_opt {
        mdl.apply_runtime_config(&initial_cfg);
        if let Some(ref mdir) = active_model_dir {
            match resolve_active_sae_patch_for_model(
                &user_sae_patches_dir,
                mdir,
                &initial_model_id,
                &mdl.manifest,
                &initial_cfg.active_sae_patches,
            ) {
                Ok((_, patch_opt)) => mdl.set_sae_patch(patch_opt),
                Err(e) => {
                    eprintln!(
                        "警告：启动时加载模型 {initial_model_id} 的活跃 SAE 补丁失败，已回退无补丁模式：{e}"
                    );
                }
            }
        }
    }

    let user_phrases = Arc::new(UserPhraseStore::load(default_user_phrases_path()));
    let stats_store = Arc::new(StatsStore::open(&default_stats_path())?);
    StatsStore::spawn_periodic_flusher(stats_store.clone(), Duration::from_secs(5));
    let learning_store = Arc::new(LearningStore::open(
        default_learning_db_path(),
        initial_cfg.privacy_mode,
    ));
    let trace_recorder = Arc::new(crate::trace::TraceRecorder::open_with_version(
        crate::trace::default_trace_dir(),
        &initial_cfg,
        BUILD_VERSION.to_owned(),
    ));

    let initial_meta = active_pack_opt
        .as_ref()
        .map(|p| p.meta.clone())
        .unwrap_or_default();
    let shared = Arc::new(RuntimeState {
        endpoint: endpoint.clone(),
        queue: Arc::new((Mutex::new(None), Condvar::new())),
        pending_warmup: Arc::new(Mutex::new(None)),
        pending_swap: Arc::new(Mutex::new(None::<ModelSwap>)),
        pending_sae_patch: Arc::new(Mutex::new(None::<SaePatchSwap>)),
        swap_lock: Arc::new(Mutex::new(())),
        cache: Arc::new(Mutex::new(ComposeLruCache::new(LRU_CAPACITY))),
        compose_sessions: Arc::new(Mutex::new(HashMap::new())),
        ctx_clear_epoch: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        ctx_clear_sessions: Arc::new(Mutex::new(Vec::new())),
        config_store,
        stats_store,
        learning_store,
        trace_recorder,
        user_phrases,
        active_pack: Arc::new(RwLock::new(active_pack_opt)),
        active_lexicon_stack: Arc::new(RwLock::new(None)),
        active_rule_stack: Arc::new(RwLock::new(Arc::new(
            crate::engine::rules::OrpRuleStack::empty(),
        ))),
        custom_keymap_path,
        user_models_dir: user_dir,
        user_sae_patches_dir,
        user_lexicons_dir: user_lexicons_dir(),
        user_rules_dir: user_rules_dir(),
        model_search_dirs,
        active_clients: Arc::new(AtomicUsize::new(0)),
        shutdown_flag: Arc::new(AtomicBool::new(false)),
        started_at: Instant::now(),
    });
    shared.sync_scheme_semicolon_flag();
    shared.sync_decoding_derived_flags();
    shared.reload_extension_stacks();
    worker::spawn_inference_worker(model_opt, initial_meta, shared.clone());

    let server_res = ipc::run_server(&endpoint, shared.clone());
    shared
        .shutdown_flag
        .store(true, std::sync::atomic::Ordering::SeqCst);
    shared.clear_all_caches();
    shared.queue.1.notify_all();
    shared.stats_store.shutdown_flush();
    shared.learning_store.shutdown_flush();
    shared.trace_recorder.shutdown_flush();
    server_res
}
