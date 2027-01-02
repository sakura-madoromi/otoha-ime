//! 跨窗口与系统托盘共享的运行时控制句柄（`ShellController`）。
//!
//! 独立于单个 GPUI 窗口实体生命周期：
//! - 窗口关闭释放 GPU 显存后仍由进程主循环持有，保证重开窗口时界面状态连续；
//! - 支持后台非阻塞执行慢操作、`live_progress` 实时进度同步与 `snapshot_epoch` 防竞态覆写；
//! - 支持内存主题覆写（`--theme`）与无托盘模式（`--no-tray`），供自动化视觉自检安全隔离。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use otoha_fluent_widgets::{ThemeMode, ToastTone};

use crate::data::prefs::StudioUiPrefs;
use crate::data::{
    FluentUiPrefsPatch, LiveProgress, Route, StudioAction, StudioActionExt, StudioBackend,
    StudioSnapshot, StudioState, StudioToast, UpdaterProgress, success_toast_for,
};
use crate::platform::{DesktopHost, TrayAction, TrayHandle};

/// 跨窗口与托盘共享的运行时控制句柄。
pub struct ShellController {
    backend: Arc<dyn StudioBackend>,
    host: Arc<dyn DesktopHost>,
    tray: Mutex<Option<Box<dyn TrayHandle>>>,
    prefs_path: PathBuf,
    state: Mutex<StudioState>,
    theme_override: Mutex<Option<ThemeMode>>,
    no_tray: AtomicBool,
    busy_ops: AtomicUsize,
}

impl ShellController {
    /// 加载本地偏好与初始快照，构造共享控制器（默认停留在统计概览路由）。
    pub fn new(
        backend: Arc<dyn StudioBackend>,
        host: Arc<dyn DesktopHost>,
        prefs_path: PathBuf,
    ) -> Self {
        let prefs = StudioUiPrefs::load_from(&prefs_path);
        let mut state = StudioState::load(backend.as_ref(), prefs);
        state.route = Route::Stats;
        Self {
            backend,
            host,
            tray: Mutex::new(None),
            prefs_path,
            state: Mutex::new(state),
            theme_override: Mutex::new(None),
            no_tray: AtomicBool::new(false),
            busy_ops: AtomicUsize::new(0),
        }
    }

    /// 绑定已启动的系统托盘句柄，后续状态变更会自动同步托盘菜单。
    pub fn attach_tray(&self, handle: Box<dyn TrayHandle>) {
        let snapshot = self.state.lock().unwrap().snapshot.clone();
        handle.sync_snapshot(&snapshot);
        *self.tray.lock().unwrap() = Some(handle);
    }

    /// 注销系统托盘（进程显式退出时调用）。
    pub fn shutdown_tray(&self) {
        if let Some(handle) = self.tray.lock().unwrap().take() { handle.shutdown(); }
    }

    /// 设置无托盘运行标志（`--no-tray` 模式关闭窗口时直接退出进程）。
    pub fn set_no_tray(&self, no_tray: bool) { self.no_tray.store(no_tray, Ordering::Relaxed); }

    /// 设置内存级主题覆写（`--theme dark|light`），不修改磁盘 `studio_ui.json`。
    pub fn set_theme_override(&self, mode: Option<ThemeMode>) { *self.theme_override.lock().unwrap() = mode; }

    /// 返回当前实际生效的明暗主题（优先命令行内存覆写，否则取本地持久化偏好）。
    pub fn effective_theme_mode(&self) -> ThemeMode {
        self.theme_override.lock().unwrap().unwrap_or_else(|| self.state.lock().unwrap().prefs.theme_mode())
    }

    /// 查询当前是否存在后台进行中的慢操作（下载/检查更新/重启守护进程等）。
    pub fn is_busy(&self) -> bool { self.busy_ops.load(Ordering::Relaxed) > 0 }

    /// 读取当前完整状态快照副本用于托盘或视图渲染。
    pub fn snapshot(&self) -> StudioSnapshot { self.state.lock().unwrap().snapshot.clone() }

    /// 查询当前是否开启「关闭窗口时最小化到托盘」（无托盘模式始终返回 `false`）。
    pub fn minimize_to_tray(&self) -> bool {
        !self.no_tray.load(Ordering::Relaxed) && self.state.lock().unwrap().prefs.minimize_to_tray
    }

    /// 持有状态只读锁执行闭包，供视图渲染提取快照字段。
    pub fn with_state<R>(&self, f: impl FnOnce(&StudioState) -> R) -> R { f(&self.state.lock().unwrap()) }

    /// 切换当前一级视图路由。
    pub fn navigate(&self, route: Route) { self.state.lock().unwrap().navigate(route); }

    /// 返回当前后端快照写代次（用于防 8s 后台轮询覆盖新写结果）。
    pub fn current_epoch(&self) -> u64 { self.state.lock().unwrap().snapshot_epoch }

    /// 非阻塞读取底层实时下载/导入进度快照。
    pub fn live_progress(&self) -> Option<LiveProgress> { self.backend.live_progress() }

    /// 将底层 `live_progress()` 同步写入 `state.snapshot.updater.progress`，返回是否发生变化。
    pub fn sync_live_progress(&self) -> bool {
        let next = self.backend.live_progress().map(|lp| UpdaterProgress::from(&lp));
        let mut state = self.state.lock().unwrap();
        if state.snapshot.updater.progress == next {
            return false;
        }
        state.snapshot.updater.progress = next;
        true
    }

    /// 判断动作是否可能阻塞超过 100ms（应在后台执行器线程中运行以保持 60 FPS）。
    pub fn is_slow_action(action: &StudioAction) -> bool {
        match action {
            StudioAction::Refresh
            | StudioAction::RestartRuntime
            | StudioAction::CheckUpdatesNow
            | StudioAction::DownloadLatestModel
            | StudioAction::DownloadAppUpdate
            | StudioAction::ApplyStagedAppUpdate
            | StudioAction::ImportLocalAsset(_)
            | StudioAction::ResetStats => true,
            StudioAction::Ext(ext) => matches!(
                ext.as_ref(),
                StudioActionExt::DownloadOnlineModel(_)
                    | StudioActionExt::DownloadOnlineModelWithOptions { .. }
                    | StudioActionExt::DownloadOnlinePack { .. }
                    | StudioActionExt::EnableOnlineAndFetchModel
                    | StudioActionExt::DownloadAppUpdateVersion(_)
                    | StudioActionExt::ApplyAppUpdateVersion(_)
                    | StudioActionExt::SubmitUpdateConsentFull { .. }
                    | StudioActionExt::ImportSaePatchForModel { .. }
                    | StudioActionExt::FlushTraceNow
                    | StudioActionExt::ClearTraceData
                    | StudioActionExt::ValidateTracePublicKeyFile(_)
                    | StudioActionExt::ClearLearning { .. }
            ),
            _ => false,
        }
    }

    /// 在后台工作线程安全执行单次后端请求（全程不持有 `state` 锁，不阻塞 UI 渲染）。
    pub fn run_backend_blocking(&self, action: &StudioAction) -> Result<StudioSnapshot, String> {
        self.busy_ops.fetch_add(1, Ordering::Relaxed);
        let result = match action {
            StudioAction::Refresh => self.backend.fetch_snapshot(),
            StudioAction::RestartRuntime => self.backend.restart_runtime(),
            other => self.backend.apply_action(other),
        }
        .map_err(|err| err.to_string());
        self.busy_ops.fetch_sub(1, Ordering::Relaxed);
        result
    }

    /// 在启动异步写操作前递增 `snapshot_epoch` 防止并发旧轮询覆盖。
    pub fn begin_async_write(&self, action: &StudioAction) -> u64 {
        let mut state = self.state.lock().unwrap();
        if !matches!(action, StudioAction::Refresh) {
            state.bump_snapshot_epoch()
        } else {
            state.snapshot_epoch
        }
    }

    /// 将后台异步操作结果原子提交至状态机并刷新托盘，返回是否要求优雅退出进程。
    pub fn commit_async_result(
        &self,
        action: &StudioAction,
        result: Result<StudioSnapshot, String>,
    ) -> bool {
        let (snapshot, exit_requested) = {
            let mut state = self.state.lock().unwrap();
            match result {
                Ok(mut next) => {
                    next.updater.progress =
                        self.backend.live_progress().map(|lp| UpdaterProgress::from(&lp));
                    let exit = next.exit_requested;
                    state.snapshot = next;
                    state.confirm_clear_learned = false;
                    state.confirm_reset_stats = false;
                    if let Some((msg, tone)) = success_toast_for(action) {
                        state.toast = Some(StudioToast { message: msg.to_owned(), tone });
                    }
                    (Some(state.snapshot.clone()), exit)
                }
                Err(err) => {
                    state.snapshot.updater.progress = None;
                    state.toast = Some(StudioToast {
                        message: format!("操作失败：{err}"),
                        tone: ToastTone::Error,
                    });
                    (None, false)
                }
            }
        };
        if let Some(snap) = snapshot {
            self.sync_tray_snapshot(&snap);
        }
        exit_requested
    }

    /// 后台静默拉取快照（不持状态锁），返回 `(expected_epoch, Option<StudioSnapshot>)`。
    pub fn fetch_polled_snapshot_blocking(&self) -> (u64, Option<StudioSnapshot>) {
        let expected_epoch = self.current_epoch();
        let next = self.backend.fetch_snapshot().ok();
        (expected_epoch, next)
    }

    /// 仅当 `snapshot_epoch` 未递增时应用静默轮询快照，避免旧快照覆写新写操作。
    pub fn apply_polled_snapshot(&self, expected_epoch: u64, mut next: StudioSnapshot) -> bool {
        next.updater.progress = self.backend.live_progress().map(|lp| UpdaterProgress::from(&lp));
        let applied_snap = {
            let mut state = self.state.lock().unwrap();
            if state.apply_polled_snapshot(expected_epoch, next) {
                Some(state.snapshot.clone())
            } else {
                None
            }
        };
        if let Some(snap) = applied_snap {
            self.sync_tray_snapshot(&snap);
            return true;
        }
        false
    }

    /// 同步派发轻量业务动作并在完成后刷新系统托盘状态。
    pub fn dispatch(&self, action: StudioAction) {
        let snapshot = {
            let mut state = self.state.lock().unwrap();
            state.dispatch(self.backend.as_ref(), action);
            state.snapshot.clone()
        };
        self.sync_tray_snapshot(&snapshot);
    }

    /// 派发扩展业务指令并在完成后同步系统托盘。
    pub fn dispatch_ext(&self, ext: StudioActionExt) {
        self.dispatch(StudioAction::Ext(Box::new(ext)));
    }

    /// 原子更新 `fcitx5-otoha-ui` 流畅动效候选框偏好、持久化至 `studio_ui.json` 并提示反馈。
    pub fn update_fluent_ui_prefs(&self, patch: FluentUiPrefsPatch) {
        let message = match patch.enabled {
            Some(true) => "已启用 Fluent 2 流畅候选框（即时生效）",
            Some(false) => "已切回经典静态候选框",
            None => "流畅候选框偏好已保存并同步",
        };
        self.update_prefs_with_toast(|p| patch.apply_to(p), Some(message));
    }

    /// 同步静默刷新后端快照（保留供兼容调用）。
    pub fn silent_refresh(&self) {
        let (epoch, Some(next)) = self.fetch_polled_snapshot_blocking() else {
            return;
        };
        self.apply_polled_snapshot(epoch, next);
    }

    /// 派发托盘快捷动作并立即同步托盘菜单。
    pub fn dispatch_tray(&self, tray_action: TrayAction) {
        let snapshot = {
            let mut state = self.state.lock().unwrap();
            state.dispatch_tray(self.backend.as_ref(), tray_action);
            state.snapshot.clone()
        };
        self.sync_tray_snapshot(&snapshot);
    }

    /// 原子更新界面私有偏好；当 `autostart_tray` 变化时同步系统自启入口。
    pub fn update_prefs(&self, mutate: impl FnOnce(&mut StudioUiPrefs)) {
        self.update_prefs_with_toast(mutate, None);
    }

    fn update_prefs_with_toast(
        &self,
        mutate: impl FnOnce(&mut StudioUiPrefs),
        success_msg: Option<&str>,
    ) {
        let mut state = self.state.lock().unwrap();
        let prev_autostart = state.prefs.autostart_tray;
        mutate(&mut state.prefs);
        if let Err(err) = state.prefs.save_to(&self.prefs_path) {
            state.toast = Some(StudioToast {
                message: format!("保存界面偏好失败：{err}"),
                tone: ToastTone::Error,
            });
            return;
        }
        if state.prefs.autostart_tray != prev_autostart
            && let Err(err) = self.host.sync_autostart(state.prefs.autostart_tray)
        {
            state.toast = Some(StudioToast {
                message: format!("同步开机自启失败：{err}"),
                tone: ToastTone::Warning,
            });
            return;
        }
        if let Some(msg) = success_msg {
            state.toast = Some(StudioToast { message: msg.to_owned(), tone: ToastTone::Signal });
        }
    }

    /// 切换诊断页「已通过检查项」折叠区展开状态。
    pub fn toggle_diagnostics_passed(&self) {
        let mut s = self.state.lock().unwrap();
        s.diagnostics_passed_expanded = !s.diagnostics_passed_expanded;
    }

    /// 选中双拼键位图中的指定键帽以查看其声母与韵母映射。
    pub fn select_keycap(&self, key: String) { self.state.lock().unwrap().selected_keycap = Some(key); }

    /// 切换词库页子标签并清除待确认状态。
    pub fn set_lexicon_tab(&self, tab: crate::data::LexiconTab) {
        let mut s = self.state.lock().unwrap();
        s.lexicon_tab = tab;
        s.confirm_clear_learned = false;
    }

    /// 更新词库页实时过滤词。
    pub fn set_lexicon_filter(&self, query: String) { self.state.lock().unwrap().lexicon_filter = query; }

    /// 切换「清空全部自学习词条」二次确认态。
    pub fn set_confirm_clear_learned(&self, confirm: bool) { self.state.lock().unwrap().confirm_clear_learned = confirm; }

    /// 切换「重置统计」二次确认态。
    pub fn set_confirm_reset_stats(&self, confirm: bool) { self.state.lock().unwrap().confirm_reset_stats = confirm; }

    /// 清空当前浮层轻提示。
    pub fn dismiss_toast(&self) { self.state.lock().unwrap().toast = None; }

    fn sync_tray_snapshot(&self, snapshot: &StudioSnapshot) {
        if let Some(tray) = self.tray.lock().unwrap().as_ref() { tray.sync_snapshot(snapshot); }
    }
}
