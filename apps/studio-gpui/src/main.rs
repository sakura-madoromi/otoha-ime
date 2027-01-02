//! Otoha Studio GPUI 入口二进制。
//!
//! 串联真实控制面后端（`LinuxRuntimeBackend` + 6h 后台更新轮询）、单实例防多开、
//! 纯 Rust 系统托盘（`ksni`）与 GPUI 0.3 `QuitMode::Explicit` 无窗驻留：
//! - 支持 `--version`、`--minimized` 静默托盘启动与 `--tab <route>` 直达指定页签；
//! - 窗口关闭时释放表面与 `wgpu` 显存，由前台异步任务响应托盘或二次启动命令按需重建窗口。

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext, AsyncApp, Bounds, QuitMode, Task, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowHandle, WindowId, WindowOptions, px, size,
};

use otoha_studio_gpui::backend::LinuxRuntimeBackend;
use otoha_studio_gpui::platform::{ActivationCommand, DesktopHost, default_host};
use otoha_studio_gpui::state::Route;
use otoha_studio_gpui::state::prefs::StudioUiPrefs;
use otoha_studio_gpui::ui::{ShellController, StudioAppShell};

type ActiveWindowSlot = Rc<RefCell<Option<(WindowId, WindowHandle<StudioAppShell>)>>>;

struct CliLaunchOptions {
    show_version: bool,
    minimized: bool,
    initial_tab: Option<Route>,
}

fn parse_cli_args() -> CliLaunchOptions {
    let mut show_version = false;
    let mut minimized = false;
    let mut initial_tab = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" | "-V" => show_version = true,
            "--minimized" => minimized = true,
            "--tab" => {
                if let Some(val) = args.next() {
                    initial_tab = Route::from_key(&val);
                }
            }
            other => {
                if let Some(val) = other.strip_prefix("--tab=") {
                    initial_tab = Route::from_key(val);
                }
            }
        }
    }
    CliLaunchOptions {
        show_version,
        minimized,
        initial_tab,
    }
}

fn open_studio_window(
    controller: Arc<ShellController>,
    cx: &mut App,
) -> Task<gpui::Result<WindowHandle<StudioAppShell>>> {
    let bounds = Bounds::centered(None, size(px(1080.0), px(720.0)), cx);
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
    if let Some(route) = opts.initial_tab {
        controller.navigate(route);
    }

    if let Ok(Some(tray_handle)) = host.spawn_tray(controller.snapshot(), cmd_tx) {
        controller.attach_tray(tray_handle);
    }

    let active_window: ActiveWindowSlot = Rc::new(RefCell::new(None));
    let start_minimized = opts.minimized && opts.initial_tab.is_none();

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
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
                let task = open_studio_window(Arc::clone(&controller), cx);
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
                            show_or_reopen(&active_cmd, &ctrl_cmd, None, cx).await;
                        }
                        ActivationCommand::SwitchTab(route) => {
                            show_or_reopen(&active_cmd, &ctrl_cmd, Some(route), cx).await;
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
    let open_task = cx.update(|cx| open_studio_window(Arc::clone(controller), cx));
    if let Ok(handle) = open_task.await {
        *active.borrow_mut() = Some((handle.window_id(), handle));
    }
}
