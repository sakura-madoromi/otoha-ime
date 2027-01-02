//! Linux Fcitx5 与 Wayland 环境变量专项环境体检模块。
//!
//! 职责：只读采集 Fcitx5 进程状态、`libotoha.so` 映像一致性、官方候选主题与 Wayland `QT_IM_MODULE`/`GTK_IM_MODULE` 体检项。
//! 边界：严禁修改系统或用户文件，不重启任何进程，不发起网络请求。
//!
//! 许可证：GPL-3.0-or-later

use super::fcitx5_probe::{
    find_fcitx5_pid, inspect_fcitx5_process, should_use_kwin_wayland_restart,
};
use otoha_protocol::paths::{home_dir, otoha_home_dir, xdg_data_home};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn binary_supports_native_comment(path: &Path) -> Option<bool> {
    let bytes = fs::read(path).ok()?;
    let needle = b"_ZN5fcitx13CandidateWord10setCommentENS_4TextE";
    Some(bytes.windows(needle.len()).any(|w| w == needle))
}

fn locate_installed_libotoha_so(mapped_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = mapped_path {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let mut candidates = Vec::new();
    if let Some(otoha_home) = otoha_home_dir() {
        candidates.push(otoha_home.join("fcitx5/libotoha.so"));
    }
    if let Some(h) = home_dir() {
        candidates.push(h.join(".local/lib/fcitx5/libotoha.so"));
    }
    for sys in [
        "/usr/lib/fcitx5/libotoha.so",
        "/usr/lib64/fcitx5/libotoha.so",
        "/usr/lib/x86_64-linux-gnu/fcitx5/libotoha.so",
        "/usr/lib/aarch64-linux-gnu/fcitx5/libotoha.so",
        "/usr/local/lib/fcitx5/libotoha.so",
    ] {
        candidates.push(PathBuf::from(sys));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// 检测 Wayland 会话下是否误设了会覆写原生 `text-input-v3` 的旧式 `QT_IM_MODULE` / `GTK_IM_MODULE`。
fn build_wayland_im_env_doctor_check(
    is_wayland: bool,
    qt_im_module: Option<&str>,
    qt_im_modules: Option<&str>,
    gtk_im_module: Option<&str>,
) -> Option<Value> {
    if !is_wayland {
        return None;
    }

    let norm = |raw: Option<&str>| -> Option<String> {
        raw.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let is_legacy_fcitx = |val: &str| {
        let low = val.to_ascii_lowercase();
        low == "fcitx" || low == "fcitx5"
    };

    let qt_val = norm(qt_im_module);
    let qt_list_val = norm(qt_im_modules);
    let gtk_val = norm(gtk_im_module);

    let qt_legacy = qt_val.as_deref().is_some_and(is_legacy_fcitx);
    let gtk_legacy = gtk_val.as_deref().is_some_and(is_legacy_fcitx);

    if qt_legacy {
        let mut legacy_items = vec![format!(
            "QT_IM_MODULE={}",
            qt_val.as_deref().unwrap_or("fcitx")
        )];
        if gtk_legacy {
            legacy_items.push(format!(
                "GTK_IM_MODULE={}",
                gtk_val.as_deref().unwrap_or("fcitx")
            ));
        }
        let override_note = match qt_list_val.as_deref() {
            Some(list) => format!("（会覆盖已设置的 QT_IM_MODULES={list}）"),
            None => String::new(),
        };
        Some(json!({
            "id": "linux_wayland_im_env",
            "title": "Wayland 输入法环境变量（QT_IM_MODULE / GTK_IM_MODULE）",
            "status": "warn",
            "detail": format!(
                "当前 Wayland 会话设置了旧式 {}{}，会导致微信等 Qt 原生 Wayland 应用强制退回 Fcitx5 D-Bus 客户端自绘白框，丢失 Fluent 2 候选框、神经预测下划线与 SurroundingText 上下文",
                legacy_items.join("、"),
                override_note
            ),
            "hint": "建议从 /etc/environment 或用户环境配置中移除 QT_IM_MODULE=fcitx（保留 QT_IM_MODULES=wayland;fcitx 与 XMODIFIERS=@im=fcitx）后注销重登；若仅修复单个软件，可先用 env -u QT_IM_MODULE 启动测试或覆写其桌面入口。",
        }))
    } else if gtk_legacy {
        Some(json!({
            "id": "linux_wayland_im_env",
            "title": "Wayland 输入法环境变量（QT_IM_MODULE / GTK_IM_MODULE）",
            "status": "warn",
            "detail": format!(
                "当前 Wayland 会话设置了旧式 GTK_IM_MODULE={}，可能使部分 GTK 应用绕过 Wayland 原生 text-input 协议",
                gtk_val.as_deref().unwrap_or("fcitx")
            ),
            "hint": "Wayland 会话下通常无需全局设置 GTK_IM_MODULE=fcitx，可从 /etc/environment 移除后注销重登。",
        }))
    } else {
        let detail = match qt_list_val.as_deref() {
            Some(list) => format!(
                "Wayland 原生通道未受旧式 QT_IM_MODULE / GTK_IM_MODULE 覆写（QT_IM_MODULES={list}）"
            ),
            None => "Wayland 原生通道未受旧式 QT_IM_MODULE / GTK_IM_MODULE 覆写".to_owned(),
        };
        Some(json!({
            "id": "linux_wayland_im_env",
            "title": "Wayland 输入法环境变量（QT_IM_MODULE / GTK_IM_MODULE）",
            "status": "ok",
            "detail": detail,
            "hint": "",
        }))
    }
}

/// 采集 Linux Fcitx5 / Wayland 专项体检条目列表（供 `otohactl doctor` 展示）。
pub fn collect_linux_fcitx5_doctor_checks() -> Vec<Value> {
    let mut checks = Vec::new();
    let proc_info = find_fcitx5_pid().map(inspect_fcitx5_process);

    match &proc_info {
        None => {
            checks.push(json!({
                "id": "linux_fcitx5_wayland",
                "title": "Fcitx5 进程与 Wayland 协议接入",
                "status": "warn",
                "detail": "未检测到当前用户的 fcitx5 运行进程",
                "hint": "请在桌面输入法设置中启用 Fcitx5 后再测试输入。",
            }));
        }
        Some(info) => {
            if should_use_kwin_wayland_restart(info) {
                if info.parent_comm.as_deref() == Some("kwin_wayland") && info.has_wayland_socket {
                    checks.push(json!({
                        "id": "linux_fcitx5_wayland",
                        "title": "Fcitx5 进程与 Wayland 协议接入",
                        "status": "ok",
                        "detail": format!(
                            "fcitx5 (PID {}) 由 kwin_wayland 托管，已持有原生 WAYLAND_SOCKET",
                            info.pid
                        ),
                        "hint": "",
                    }));
                } else {
                    checks.push(json!({
                        "id": "linux_fcitx5_wayland",
                        "title": "Fcitx5 进程与 Wayland 协议接入",
                        "status": "error",
                        "detail": format!(
                            "fcitx5 (PID {}, 父进程 {}) 未持有 KWin 颁发的 WAYLAND_SOCKET，KDE Wayland 应用可能无法输入",
                            info.pid,
                            info.parent_comm.as_deref().unwrap_or("未知")
                        ),
                        "hint": "请运行 otohactl service reload-frontend --restart 通过 KWin 安全重建连接。",
                    }));
                }
            } else {
                checks.push(json!({
                    "id": "linux_fcitx5_wayland",
                    "title": "Fcitx5 进程与 Wayland 协议接入",
                    "status": "ok",
                    "detail": format!(
                        "fcitx5 (PID {}) 运行中（会话：{}，桌面：{}）",
                        info.pid,
                        if info.xdg_session_type.is_empty() { "未知" } else { &info.xdg_session_type },
                        if info.xdg_current_desktop.is_empty() { "未知" } else { &info.xdg_current_desktop },
                    ),
                    "hint": "",
                }));
            }
        }
    }

    let mapped_path = proc_info.as_ref().and_then(|i| i.mapped_otoha_so.as_deref());
    let mapped_deleted = proc_info.as_ref().is_some_and(|i| i.mapped_otoha_deleted);
    let disk_so = locate_installed_libotoha_so(mapped_path);
    if mapped_deleted {
        checks.push(json!({
            "id": "linux_fcitx5_addon",
            "title": "Fcitx5 插件加载状态（libotoha.so）",
            "status": "warn",
            "detail": format!(
                "磁盘 libotoha.so 已被替换，但运行中的 fcitx5 仍在加载已删除的旧映像（{} (deleted)）",
                mapped_path.unwrap_or("libotoha.so")
            ),
            "hint": "请运行 otohactl service reload-frontend --restart 使新版插件立即生效。",
        }));
    } else if let Some(so_path) = disk_so {
        let supports_comment = binary_supports_native_comment(&so_path).unwrap_or(false);
        let loaded_note = if mapped_path.is_some() {
            "已加载至运行中 fcitx5"
        } else {
            "磁盘就绪（尚未触发加载或 fcitx5 未切入 Otoha）"
        };
        if supports_comment {
            checks.push(json!({
                "id": "linux_fcitx5_addon",
                "title": "Fcitx5 插件加载状态（libotoha.so）",
                "status": "ok",
                "detail": format!(
                    "{} · {} · 支持原生 comment 注解渲染",
                    so_path.display(),
                    loaded_note
                ),
                "hint": "",
            }));
        } else {
            checks.push(json!({
                "id": "linux_fcitx5_addon",
                "title": "Fcitx5 插件加载状态（libotoha.so）",
                "status": "warn",
                "detail": format!(
                    "{} · {} · 缺少原生 CandidateWord::setComment 支持，Tab 替换注解字号与透明度将不生效",
                    so_path.display(),
                    loaded_note
                ),
                "hint": "请升级或重新编译新版 libotoha.so 并运行 otohactl service reload-frontend --restart。",
            }));
        }
    } else {
        checks.push(json!({
            "id": "linux_fcitx5_addon",
            "title": "Fcitx5 插件加载状态（libotoha.so）",
            "status": "error",
            "detail": "未在标准 Fcitx5 插件目录中检测到 libotoha.so",
            "hint": "请重新运行官方安装脚本 tools/install.sh 或系统包管理器安装 fcitx5-otoha。",
        }));
    }

    let user_theme_root = xdg_data_home().map(|d| d.join("fcitx5/themes"));
    let sys_theme_root = PathBuf::from("/usr/share/fcitx5/themes");

    let mut installed_sources = Vec::new();
    let mut missing_factor = Vec::new();
    for theme in ["otoha-light", "otoha-dark"] {
        let user_conf = user_theme_root
            .as_ref()
            .map(|r| r.join(theme).join("theme.conf"))
            .filter(|p| p.is_file());
        let sys_conf = Some(sys_theme_root.join(theme).join("theme.conf")).filter(|p| p.is_file());
        if let Some(active) = user_conf.as_ref().or(sys_conf.as_ref()) {
            let scope = if user_conf.is_some() { "用户目录" } else { "系统目录" };
            installed_sources.push(format!("{theme}（{scope}）"));
            let has_factor = fs::read_to_string(active)
                .map(|c| c.contains("CommentTextSizeFactor="))
                .unwrap_or(false);
            if !has_factor {
                missing_factor.push(theme);
            }
        }
    }

    if installed_sources.is_empty() {
        checks.push(json!({
            "id": "linux_fcitx5_themes",
            "title": "Fcitx5 官方候选主题（otoha-light / otoha-dark）",
            "status": "warn",
            "detail": "未检测到 otoha-light 或 otoha-dark 主题目录",
            "hint": "可重新运行 install.sh 或执行 otohactl 更新以自动部署至 ~/.local/share/fcitx5/themes/。",
        }));
    } else if !missing_factor.is_empty() {
        checks.push(json!({
            "id": "linux_fcitx5_themes",
            "title": "Fcitx5 官方候选主题（otoha-light / otoha-dark）",
            "status": "warn",
            "detail": format!(
                "已安装 {}，但 {} 缺少 CommentTextSizeFactor 配置（Tab 注解字号可能偏大）",
                installed_sources.join("、"),
                missing_factor.join("、")
            ),
            "hint": "请更新主题文件至 ~/.local/share/fcitx5/themes/ 并运行 otohactl service reload-frontend。",
        }));
    } else {
        checks.push(json!({
            "id": "linux_fcitx5_themes",
            "title": "Fcitx5 官方候选主题（otoha-light / otoha-dark）",
            "status": "ok",
            "detail": format!(
                "已就绪：{}（已启用 CommentTextSizeFactor 注解字号缩放）",
                installed_sources.join("、")
            ),
            "hint": "",
        }));
    }

    let is_wayland = proc_info
        .as_ref()
        .is_some_and(|i| i.xdg_session_type.eq_ignore_ascii_case("wayland"))
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
        || std::env::var_os("WAYLAND_DISPLAY").is_some();
    let qt_im_module = std::env::var("QT_IM_MODULE").ok();
    let qt_im_modules = std::env::var("QT_IM_MODULES").ok();
    let gtk_im_module = std::env::var("GTK_IM_MODULE").ok();
    if let Some(env_check) = build_wayland_im_env_doctor_check(
        is_wayland,
        qt_im_module.as_deref(),
        qt_im_modules.as_deref(),
        gtk_im_module.as_deref(),
    ) {
        checks.push(env_check);
    }

    checks
}

#[cfg(test)]
mod tests {
    use super::build_wayland_im_env_doctor_check;

    #[test]
    fn wayland_im_env_doctor_check_warns_only_on_legacy_wayland_vars() {
        assert!(
            build_wayland_im_env_doctor_check(
                false,
                Some("fcitx"),
                Some("wayland;fcitx"),
                Some("fcitx")
            )
            .is_none()
        );

        let ok = build_wayland_im_env_doctor_check(true, None, Some("wayland;fcitx"), None)
            .expect("Wayland 下应返回体检项");
        assert_eq!(ok["id"], "linux_wayland_im_env");
        assert_eq!(ok["status"], "ok");
        assert!(
            ok["detail"]
                .as_str()
                .unwrap()
                .contains("QT_IM_MODULES=wayland;fcitx")
        );

        let warn_qt = build_wayland_im_env_doctor_check(
            true,
            Some("fcitx"),
            Some("wayland;fcitx"),
            None,
        )
        .expect("应返回告警");
        assert_eq!(warn_qt["status"], "warn");
        let detail = warn_qt["detail"].as_str().unwrap();
        assert!(detail.contains("QT_IM_MODULE=fcitx"));
        assert!(detail.contains("QT_IM_MODULES=wayland;fcitx"));
        assert!(warn_qt["hint"].as_str().unwrap().contains("env -u QT_IM_MODULE"));

        let warn_both =
            build_wayland_im_env_doctor_check(true, Some("fcitx5"), None, Some("fcitx"))
                .expect("应返回告警");
        assert_eq!(warn_both["status"], "warn");
        let detail_both = warn_both["detail"].as_str().unwrap();
        assert!(detail_both.contains("QT_IM_MODULE=fcitx5"));
        assert!(detail_both.contains("GTK_IM_MODULE=fcitx"));

        let warn_gtk = build_wayland_im_env_doctor_check(true, Some("wayland"), None, Some("fcitx"))
            .expect("应返回告警");
        assert_eq!(warn_gtk["status"], "warn");
        assert!(warn_gtk["detail"].as_str().unwrap().contains("GTK_IM_MODULE=fcitx"));
    }
}
