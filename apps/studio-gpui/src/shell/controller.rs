//! 跨窗口与系统托盘共享的运行时控制句柄（`ShellController`）。
//!
//! 独立于单个 GPUI 窗口实体生命周期：
//! - 窗口关闭释放 GPU 显存后仍由进程主循环持有，保证重开窗口时界面状态连续；
//! - 统一承接视图操作与托盘动作，自动驱动后端变更、原子保存偏好及刷新托盘菜单。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use otoha_fluent_widgets::ToastTone;

use crate::platform::{DesktopHost, TrayAction, TrayHandle};
use crate::data::prefs::StudioUiPrefs;
use crate::data::{Route, StudioAction, StudioBackend, StudioSnapshot, StudioState, StudioToast};

/// 跨窗口与托盘共享的运行时控制句柄。
pub struct ShellController {
    backend: Arc<dyn StudioBackend>,
    host: Arc<dyn DesktopHost>,
    tray: Mutex<Option<Box<dyn TrayHandle>>>,
    prefs_path: PathBuf,
    state: Mutex<StudioState>,
}

impl ShellController {
    /// 加载本地偏好与初始快照，构造共享控制器。
    pub fn new(
        backend: Arc<dyn StudioBackend>,
        host: Arc<dyn DesktopHost>,
        prefs_path: PathBuf,
    ) -> Self {
        let prefs = StudioUiPrefs::load_from(&prefs_path);
        let state = StudioState::load(backend.as_ref(), prefs);
        Self {
            backend,
            host,
            tray: Mutex::new(None),
            prefs_path,
            state: Mutex::new(state),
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
        if let Some(handle) = self.tray.lock().unwrap().take() {
            handle.shutdown();
        }
    }

    /// 读取当前完整状态快照副本用于托盘或视图渲染。
    pub fn snapshot(&self) -> StudioSnapshot {
        self.state.lock().unwrap().snapshot.clone()
    }

    /// 查询当前是否开启「关闭窗口时最小化到托盘」。
    pub fn minimize_to_tray(&self) -> bool {
        self.state.lock().unwrap().prefs.minimize_to_tray
    }

    /// 持有状态只读锁执行闭包，供视图渲染提取快照字段。
    pub fn with_state<R>(&self, f: impl FnOnce(&StudioState) -> R) -> R {
        let guard = self.state.lock().unwrap();
        f(&guard)
    }

    /// 切换当前一级视图路由。
    pub fn navigate(&self, route: Route) {
        self.state.lock().unwrap().navigate(route);
    }

    /// 派发业务动作并在完成后刷新系统托盘状态。
    pub fn dispatch(&self, action: StudioAction) {
        let snapshot = {
            let mut state = self.state.lock().unwrap();
            state.dispatch(self.backend.as_ref(), action);
            state.snapshot.clone()
        };
        if let Some(tray) = self.tray.lock().unwrap().as_ref() {
            tray.sync_snapshot(&snapshot);
        }
    }

    /// 派发 Stage 3 扩展业务指令并在完成后同步系统托盘。
    pub fn dispatch_ext(&self, ext: crate::data::StudioActionExt) {
        self.dispatch(StudioAction::Ext(Box::new(ext)));
    }

    /// 原子更新 `fcitx5-otoha-ui` 流畅动效候选框偏好并持久化到 `studio_ui.json`。
    pub fn update_fluent_ui_prefs(&self, patch: crate::data::FluentUiPrefsPatch) {
        self.update_prefs(|p| patch.apply_to(p));
    }

    /// 静默刷新后端快照（供窗口打开期间 8s 周期同步，不打扰临时确认态与提示）。
    pub fn silent_refresh(&self) {
        let Ok(next) = self.backend.fetch_snapshot() else {
            return;
        };
        let snapshot = {
            let mut state = self.state.lock().unwrap();
            state.snapshot = next;
            state.snapshot.clone()
        };
        if let Some(tray) = self.tray.lock().unwrap().as_ref() {
            tray.sync_snapshot(&snapshot);
        }
    }

    /// 派发托盘快捷动作并立即同步托盘菜单。
    pub fn dispatch_tray(&self, tray_action: TrayAction) {
        let snapshot = {
            let mut state = self.state.lock().unwrap();
            state.dispatch_tray(self.backend.as_ref(), tray_action);
            state.snapshot.clone()
        };
        if let Some(tray) = self.tray.lock().unwrap().as_ref() {
            tray.sync_snapshot(&snapshot);
        }
    }

    /// 原子更新界面私有偏好；当 `autostart_tray` 变化时同步系统自启入口。
    pub fn update_prefs(&self, mutate: impl FnOnce(&mut StudioUiPrefs)) {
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
        }
    }

    /// 切换诊断页「已通过检查项」折叠区展开状态。
    pub fn toggle_diagnostics_passed(&self) {
        let mut state = self.state.lock().unwrap();
        state.diagnostics_passed_expanded = !state.diagnostics_passed_expanded;
    }

    /// 选中双拼键位图中的指定键帽以查看其声母与韵母映射。
    pub fn select_keycap(&self, key: String) {
        self.state.lock().unwrap().selected_keycap = Some(key);
    }

    /// 切换词库页子标签并清除待确认状态。
    pub fn set_lexicon_tab(&self, tab: crate::data::LexiconTab) {
        let mut state = self.state.lock().unwrap();
        state.lexicon_tab = tab;
        state.confirm_clear_learned = false;
    }

    /// 更新词库页实时过滤词。
    pub fn set_lexicon_filter(&self, query: String) {
        self.state.lock().unwrap().lexicon_filter = query;
    }

    /// 切换「清空全部自学习词条」二次确认态。
    pub fn set_confirm_clear_learned(&self, confirm: bool) {
        self.state.lock().unwrap().confirm_clear_learned = confirm;
    }

    /// 切换「重置统计」二次确认态。
    pub fn set_confirm_reset_stats(&self, confirm: bool) {
        self.state.lock().unwrap().confirm_reset_stats = confirm;
    }

    /// 清空当前浮层轻提示。
    pub fn dismiss_toast(&self) {
        self.state.lock().unwrap().toast = None;
    }
}
