//! 系统桌面通知与自动拉起失败冷却去重封装。
//!
//! 职责：控制连续自动拉起失败的 60 秒冷却时间戳，并将实际桌面通知下发委托给当前 [`crate::platform::PlatformHost`]。
//! 边界：本模块不含 `#[cfg(target_os)]`，`OTOHA_NO_NOTIFY=1` 时静默跳过所有通知。
//!
//! 许可证：GPL-3.0-or-later

use crate::platform;
use otoha_protocol::paths::{env_flag_enabled, xdg_state_home};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const AUTOSTART_NOTIFY_COOLDOWN_SECS: u64 = 60;

fn autostart_stamp_path() -> PathBuf {
    let base = xdg_state_home().unwrap_or_else(std::env::temp_dir);
    base.join("otoha").join("autostart-notify.stamp")
}

pub(crate) fn claim_notify_slot_at(stamp_path: &Path, now_secs: u64, cooldown_secs: u64) -> bool {
    if let Ok(raw) = std::fs::read_to_string(stamp_path)
        && let Ok(prev) = raw.trim().parse::<u64>()
        && now_secs >= prev
        && now_secs - prev < cooldown_secs
    {
        return false;
    }
    if let Some(parent) = stamp_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(stamp_path, format!("{now_secs}\n"));
    true
}

/// 经由当前平台宿主发送一条系统桌面通知（`OTOHA_NO_NOTIFY=1` 或平台不支持时静默跳过）。
pub fn send_desktop_notification(title: &str, body: &str, urgent: bool) {
    if env_flag_enabled("OTOHA_NO_NOTIFY") {
        return;
    }
    platform::current_host().send_desktop_notification(title, body, urgent);
}

/// 在守护进程连续自动拉起失败超阈值后发送带 60 秒冷却去重的告警桌面通知。
///
/// 副作用：向 `$XDG_STATE_HOME/otoha/autostart-notify.stamp` 写入上次通知时间戳。
pub fn send_autostart_failure_notification(failures: u32, last_error: &str) {
    if env_flag_enabled("OTOHA_NO_NOTIFY") {
        return;
    }
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if now_secs > 0
        && !claim_notify_slot_at(
            &autostart_stamp_path(),
            now_secs,
            AUTOSTART_NOTIFY_COOLDOWN_SECS,
        )
    {
        return;
    }
    let detail = if last_error.is_empty() {
        String::new()
    } else {
        format!("（最后错误：{last_error}）")
    };
    let body = format!(
        "已连续 {failures} 次自动拉起 otoha-runtime 失败，中文候选暂时不可用{detail}。请运行 otohactl doctor 或打开 Otoha Studio 查看「环境体检」排查。"
    );
    send_desktop_notification("Otoha 后台推理服务启动失败", &body, true);
}

#[cfg(test)]
mod tests {
    use super::claim_notify_slot_at;

    #[test]
    fn notify_stamp_deduplicates_within_cooldown() {
        let dir = std::env::temp_dir().join(format!("otoha-notify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stamp = dir.join("autostart-notify.stamp");
        let _ = std::fs::remove_file(&stamp);

        assert!(claim_notify_slot_at(&stamp, 1_000, 60));
        assert!(!claim_notify_slot_at(&stamp, 1_010, 60));
        assert!(!claim_notify_slot_at(&stamp, 1_059, 60));
        assert!(claim_notify_slot_at(&stamp, 1_060, 60));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
