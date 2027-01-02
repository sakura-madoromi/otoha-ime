//! 非 Linux 平台回退 `BundleInstaller` 实现。
//!
//! 职责：在非官方自更新平台禁用程序本体自动更新并返回清晰的平台升级提示文案。
//! 边界：不触碰文件系统或系统服务；社区分支可在此目录新增独立实现文件。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    install::{ApplyBundleOptions, ApplyBundleOutcome, BundleInstaller},
    platform::{current_os, linux_upgrade_command_hint},
};
use anyhow::{Result, bail};

pub(super) struct UnsupportedBundleInstaller;

pub(super) static UNSUPPORTED_INSTALLER: UnsupportedBundleInstaller = UnsupportedBundleInstaller;

impl BundleInstaller for UnsupportedBundleInstaller {
    fn can_auto_update(&self) -> bool {
        false
    }

    fn unsupported_update_hint(&self) -> String {
        if current_os() == "macos" {
            "macOS 社区版暂不支持内建程序自动更新，请通过对应的 macOS 发行包或 Homebrew 升级（模型仍支持在推理中心直接热更新）".to_owned()
        } else {
            format!(
                "当前安装方式不支持内建自动更新，请使用官方安装脚本升级：{}",
                linux_upgrade_command_hint()
            )
        }
    }

    fn apply_bundle(&self, _opts: &ApplyBundleOptions) -> Result<ApplyBundleOutcome> {
        bail!("apply-bundle 仅支持 Linux 便携安装环境")
    }
}
