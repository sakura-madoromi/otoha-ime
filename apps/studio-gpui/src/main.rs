//! Otoha Studio GPUI 入口二进制。
//!
//! 串联方案 B2 排版初始化、真实控制面后端（`LinuxRuntimeBackend` + 6h 后台更新轮询）、
//! 单实例防多开、纯 Rust 系统托盘（`ksni`）与 GPUI 0.3 `QuitMode::Explicit` 无窗驻留：
//! - 支持 `--version`、`--minimized`、`--tab <route>`、`--theme dark|light`、`--size WxH` 与 `--no-tray`；
//! - 窗口关闭时按托盘偏好释放表面显存或优雅退出，由前台异步任务响应二次激活按需重建窗口。

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext, AsyncApp, Bounds, QuitMode, Task, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowHandle, WindowId, WindowOptions, px, size,
};
use otoha_fluent_widgets::ThemeMode;
use otoha_fluent_widgets::foundation::fonts::init_typography;

use otoha_studio_gpui::data::prefs::StudioUiPrefs;
use otoha_studio_gpui::data::{LinuxRuntimeBackend, Route};
use otoha_studio_gpui::platform::{ActivationCommand, DesktopHost, default_host};
use otoha_studio_gpui::shell::{ShellController, StudioAppShell};

type ActiveWindowSlot = Rc<RefCell<Option<(WindowId, WindowHandle<StudioAppShell>)>>>;

struct CliLaunchOptions {
    show_version: bool,
    minimized: bool,
    no_tray: bool,
    initial_tab: Option<Route>,
    theme_override: Option<ThemeMode>,
    window_size: Option<(f32, f32)>,
}

fn parse_theme(val: &str) -> Option<ThemeMode> {
    match val.trim().to_ascii_lowercase().as_str() {
        "dark" => Some(ThemeMode::Dark),
        "light" => Some(ThemeMode::Light),
        _ => None,
    }
}

fn parse_window_size(val: &str) -> Option<(f32, f32)> {
    let normalized = val.trim().to_ascii_lowercase();
    let (w_str, h_str) = normalized.split_once('x')?;
    let w: f32 = w_str.parse().ok()?;
    let h: f32 = h_str.parse().ok()?;
    if !w.is_finite() || !h.is_finite() {
        return None;
    }
    Some((w.clamp(860.0, 3840.0), h.clamp(580.0, 2160.0)))
}

fn parse_cli_args() -> CliLaunchOptions {
    let mut opts = CliLaunchOptions {
        show_version: false,
        minimized: false,
        no_tray: false,
        initial_tab: None,
        theme_override: None,
        window_size: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" | "-V" => opts.show_version = true,
            "--minimized" => opts.minimized = true,
            "--no-tray" => opts.no_tray = true,
            "--tab" => {
                if let Some(val) = args.next() {
                    opts.initial_tab = Route::from_key(&val);
                }
            }
            "--theme" => {
                if let Some(val) = args.next() {
                    opts.theme_override = parse_theme(&val);
                }
            }
            "--size" => {
                if let Some(val) = args.next() {
                    opts.window_size = parse_window_size(&val);
                }
            }
            other => {
                if let Some(val) = other.strip_prefix("--tab=") {
                    opts.initial_tab = Route::from_key(val);
                } else if let Some(val) = other.strip_prefix("--theme=") {
                    opts.theme_override = parse_theme(val);
                } else if let Some(val) = other.strip_prefix("--size=") {
                    opts.window_size = parse_window_size(val);
                }
            }
        }
    }
    opts
}

fn open_studio_window(
    controller: Arc<ShellController>,
    window_size: (f32, f32),
    cx: &mut App,
) -> Task<gpui::Result<WindowHandle<StudioAppShell>>> {
    let (w, h) = window_size;
    let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(860.0), px(580.0))),
            app_id: Some("otoha-studio".into()),
            titlebar: Some(TitlebarOptions {
                title: Some("Otoha Studio".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: Some(WindowDecorations::Client),
            ..Default::default()
        },
        move |_window, cx| cx.new(|cx| StudioAppShell::new(Arc::clone(&controller), cx)),
    )
}

fn main() {
    let opts = parse_cli_args();
    if opts.show_version {
        println!("otoha-studio {}", env!("OTOHA_BUILD_VERSION"));
        return;
    }

    let initial_cmd = if let Some(route) = opts.initial_tab {
        ActivationCommand::SwitchTab(route)
    } else if opts.minimized {
        ActivationCommand::IgnoreMinimized
    } else {
        ActivationCommand::Show
    };

    let (cmd_tx, cmd_rx) = async_channel::unbounded::<ActivationCommand>();
    let host: Arc<dyn DesktopHost> = Arc::from(default_host());

    let _instance_guard = match host.acquire_single_instance(initial_cmd, cmd_tx.clone()) {
        Ok(Some(guard)) => guard,
        Ok(None) => return,
        Err(err) => {
            eprintln!("otoha-studio single-instance lock failed: {err}");
            return;
        }
    };

    let backend = match LinuxRuntimeBackend::open_default() {
        Ok(b) => Arc::new(b),
        Err(err) => {
            eprintln!("otoha-studio backend init failed: {err}");
            return;
        }
    };
    backend.start_background_poller();

    let controller = Arc::new(ShellController::new(
        backend,
        Arc::clone(&host),
        StudioUiPrefs::default_path(),
    ));
    controller.set_no_tray(opts.no_tray);
    if let Some(mode) = opts.theme_override {
        controller.set_theme_override(Some(mode));
    }
    controller.navigate(opts.initial_tab.unwrap_or(Route::Stats));

    if !opts.no_tray
        && let Ok(Some(tray_handle)) = host.spawn_tray(controller.snapshot(), cmd_tx)
    {
        controller.attach_tray(tray_handle);
    }

    let active_window: ActiveWindowSlot = Rc::new(RefCell::new(None));
    let start_minimized = opts.minimized && opts.initial_tab.is_none() && !opts.no_tray;
    let window_size = opts.window_size.unwrap_or((1080.0, 720.0));

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            // 必须在首个窗口打开前启用方案 B2 静态 OFL 字体栈与灰度抗锯齿渲染。
            let _ = init_typography(cx);

            let active_on_close = Rc::clone(&active_window);
            let ctrl_on_close = Arc::clone(&controller);
            cx.on_window_closed(move |cx, closed_id| {
                let mut slot = active_on_close.borrow_mut();
                if slot.as_ref().is_some_and(|(id, _)| *id == closed_id) {
                    *slot = None;
                }
                if !ctrl_on_close.minimize_to_tray() {
                    ctrl_on_close.shutdown_tray();
                    cx.quit();
                }
            })
            .detach();

            if !start_minimized {
                let active_init = Rc::clone(&active_window);
                let task = open_studio_window(Arc::clone(&controller), window_size, cx);
                cx.spawn(async move |_cx: &mut AsyncApp| {
                    if let Ok(handle) = task.await {
                        *active_init.borrow_mut() = Some((handle.window_id(), handle));
                    }
                })
                .detach();
            }

            let active_cmd = Rc::clone(&active_window);
            let ctrl_cmd = Arc::clone(&controller);
            cx.spawn(async move |cx: &mut AsyncApp| {
                while let Ok(cmd) = cmd_rx.recv().await {
                    match cmd {
                        ActivationCommand::IgnoreMinimized => {}
                        ActivationCommand::Show => {
                            show_or_reopen(&active_cmd, &ctrl_cmd, None, window_size, cx).await;
                        }
                        ActivationCommand::SwitchTab(route) => {
                            show_or_reopen(&active_cmd, &ctrl_cmd, Some(route), window_size, cx)
                                .await;
                        }
                        ActivationCommand::Tray(action) => {
                            ctrl_cmd.dispatch_tray(action);
                            if let Some((_, handle)) = *active_cmd.borrow() {
                                cx.update(|cx| {
                                    let _ = handle.update(cx, |_view, _w, cx| cx.notify());
                                });
                            }
                        }
                        ActivationCommand::Quit => {
                            ctrl_cmd.shutdown_tray();
                            cx.update(|cx| cx.quit());
                            break;
                        }
                    }
                }
            })
            .detach();
        });
}

async fn show_or_reopen(
    active: &ActiveWindowSlot,
    controller: &Arc<ShellController>,
    route: Option<Route>,
    window_size: (f32, f32),
    cx: &mut AsyncApp,
) {
    if let Some(target) = route {
        controller.navigate(target);
    }
    let existing = *active.borrow();
    let activated = existing.is_some_and(|(_, handle)| {
        cx.update(|cx| {
            handle
                .update(cx, |view, window, cx| {
                    if let Some(target) = route {
                        view.open_route(target, cx);
                    }
                    window.activate_window();
                })
                .is_ok()
        })
    });
    if activated {
        return;
    }
    let open_task = cx.update(|cx| open_studio_window(Arc::clone(controller), window_size, cx));
    if let Ok(handle) = open_task.await {
        *active.borrow_mut() = Some((handle.window_id(), handle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parsers_handle_theme_and_window_size() {
        assert_eq!(parse_theme("dark"), Some(ThemeMode::Dark));
        assert_eq!(parse_theme("LIGHT"), Some(ThemeMode::Light));
        assert_eq!(parse_theme("auto"), None);
        assert_eq!(parse_window_size("1280x800"), Some((1280.0, 800.0)));
        assert_eq!(parse_window_size("640X480"), Some((860.0, 580.0)));
        assert_eq!(parse_window_size("invalid"), None);
    }
}
