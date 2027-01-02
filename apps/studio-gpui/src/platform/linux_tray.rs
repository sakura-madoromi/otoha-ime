//! Linux 纯 Rust D-Bus StatusNotifierItem 系统托盘实现（`ksni 0.4`）。
//!
//! 零 GTK3 / AppIndicator / Tokio 依赖，默认启用 `.assume_sni_available(true)` 以容忍
//! 登录自启阶段面板托盘宿主晚于应用就绪；菜单完整覆盖状态摘要、打开主窗、
//! 隐私无痕/神经推理/续写/繁体开关、9 种输入方案热切子菜单、模型切换子菜单与退出。

use anyhow::Result;
use async_channel::Sender;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem, Submenu};

use super::{ActivationCommand, TrayAction, TrayHandle};
use crate::state::{Route, StudioSnapshot, scheme_display_name};

const ALL_SCHEME_IDS: [&str; 9] = [
    "full_pinyin",
    "flypy",
    "zrm",
    "mspy",
    "sogou",
    "abc",
    "ziguang",
    "jiajia",
    "custom",
];

struct OtohaLinuxTray {
    snapshot: StudioSnapshot,
    cmd_tx: Sender<ActivationCommand>,
}

impl OtohaLinuxTray {
    fn status_line(&self) -> String {
        let snap = &self.snapshot;
        let scheme = scheme_display_name(&snap.config.input_scheme);
        if !snap.runtime_online {
            "状态：OtohaRuntime 离线".to_owned()
        } else if !snap.model_ready {
            format!("待机中 · 未安装模型包 · {scheme}")
        } else if snap.config.privacy_mode {
            format!("隐私无痕中（ZDR） · {scheme} · {}", snap.active_model_label())
        } else if snap.config.enabled {
            format!("运行中 · {scheme} · {}", snap.active_model_label())
        } else {
            format!("神经已暂停 · {scheme}")
        }
    }

    fn send(&self, cmd: ActivationCommand) {
        let _ = self.cmd_tx.send_blocking(cmd);
    }
}

impl ksni::Tray for OtohaLinuxTray {
    fn id(&self) -> String {
        "space.xyber-nova.otoha.studio".to_owned()
    }

    fn title(&self) -> String {
        "Otoha Studio".to_owned()
    }

    fn icon_name(&self) -> String {
        "otoha-studio".to_owned()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Otoha Studio".to_owned(),
            description: self.status_line(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        self.send(ActivationCommand::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let online = self.snapshot.runtime_online;
        let cfg = &self.snapshot.config;

        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem {
                label: self.status_line(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "打开 Otoha Studio".to_owned(),
                activate: Box::new(|this: &mut Self, _| this.send(ActivationCommand::Show)),
                ..Default::default()
            }
            .into(),
        ];

        if let Some(version) = &self.snapshot.available_update_version {
            items.push(
                StandardItem {
                    label: format!("发现新版本 v{version}（点击查看）"),
                    activate: Box::new(|this: &mut Self, _| {
                        this.send(ActivationCommand::SwitchTab(Route::Updates));
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);
        items.push(
            CheckmarkItem {
                label: "隐私模式（严格无痕 ZDR）".to_owned(),
                enabled: online,
                checked: cfg.privacy_mode,
                activate: Box::new(|this: &mut Self, _| {
                    this.send(ActivationCommand::Tray(TrayAction::TogglePrivacy));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "启用神经整句推理".to_owned(),
                enabled: online,
                checked: cfg.enabled,
                activate: Box::new(|this: &mut Self, _| {
                    this.send(ActivationCommand::Tray(TrayAction::ToggleEnabled));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "未完音节续写预览".to_owned(),
                enabled: online,
                checked: cfg.partial_completion_enabled,
                activate: Box::new(|this: &mut Self, _| {
                    this.send(ActivationCommand::Tray(TrayAction::TogglePartialCompletion));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "繁体中文输出".to_owned(),
                enabled: online,
                checked: cfg.traditional_chinese,
                activate: Box::new(|this: &mut Self, _| {
                    this.send(ActivationCommand::Tray(TrayAction::ToggleTraditional));
                }),
                ..Default::default()
            }
            .into(),
        );

        let scheme_submenu: Vec<MenuItem<Self>> = ALL_SCHEME_IDS
            .iter()
            .map(|&sid| {
                let active = cfg.input_scheme == sid;
                let target_id = sid.to_owned();
                CheckmarkItem {
                    label: scheme_display_name(sid).to_owned(),
                    enabled: online && !active,
                    checked: active,
                    activate: Box::new(move |this: &mut Self, _| {
                        this.send(ActivationCommand::Tray(TrayAction::SwitchScheme(
                            target_id.clone(),
                        )));
                    }),
                    ..Default::default()
                }
                .into()
            })
            .collect();

        items.push(
            Submenu {
                label: "输入方案（热切）".to_owned(),
                enabled: online,
                submenu: scheme_submenu,
                ..Default::default()
            }
            .into(),
        );

        let model_submenu: Vec<MenuItem<Self>> = if !online {
            vec![
                StandardItem {
                    label: "推理服务离线".to_owned(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            ]
        } else if self.snapshot.models.is_empty() {
            vec![
                StandardItem {
                    label: "未发现可用模型包".to_owned(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            ]
        } else {
            self.snapshot
                .models
                .iter()
                .map(|m| {
                    let mid = m.id.clone();
                    CheckmarkItem {
                        label: m.id.clone(),
                        enabled: m.valid && m.compatible && !m.active,
                        checked: m.active,
                        activate: Box::new(move |this: &mut Self, _| {
                            this.send(ActivationCommand::Tray(TrayAction::SwitchModel(
                                mid.clone(),
                            )));
                        }),
                        ..Default::default()
                    }
                    .into()
                })
                .collect()
        };

        items.push(
            Submenu {
                label: "切换模型包".to_owned(),
                enabled: online,
                submenu: model_submenu,
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "退出 Otoha Studio".to_owned(),
                icon_name: "application-exit".to_owned(),
                activate: Box::new(|this: &mut Self, _| this.send(ActivationCommand::Quit)),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}

struct LinuxTrayHandle {
    handle: Handle<OtohaLinuxTray>,
}

impl TrayHandle for LinuxTrayHandle {
    fn sync_snapshot(&self, snapshot: &StudioSnapshot) {
        let next = snapshot.clone();
        let _ = self.handle.update(move |tray| {
            tray.snapshot = next;
        });
    }

    fn shutdown(&self) {
        self.handle.shutdown();
    }
}

pub(super) fn spawn_linux_tray(
    initial_snapshot: StudioSnapshot,
    cmd_tx: Sender<ActivationCommand>,
) -> Result<Option<Box<dyn TrayHandle>>> {
    let tray = OtohaLinuxTray {
        snapshot: initial_snapshot,
        cmd_tx,
    };
    match tray.assume_sni_available(true).spawn() {
        Ok(handle) => Ok(Some(Box::new(LinuxTrayHandle { handle }))),
        Err(_) => Ok(None),
    }
}
