//! 非 Linux 平台的默认占位宿主实现。
//!
//! 保持零未用代码与清晰错误契约，便于 macOS / Windows 社区贡献者参照
//! `DesktopHost` trait 在独立文件中实现各自平台的单实例锁、开机自启与托盘集成。

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use async_channel::Sender;

use super::{ActivationCommand, DesktopHost, InstanceGuard, TrayHandle};
use crate::data::StudioSnapshot;

/// 非 Linux 平台的最小占位宿主实现。
#[derive(Debug, Default)]
pub struct UnsupportedDesktopHost;

struct NoopInstanceGuard;
impl InstanceGuard for NoopInstanceGuard {}

impl DesktopHost for UnsupportedDesktopHost {
    fn acquire_single_instance(
        &self,
        _initial_cmd: ActivationCommand,
        _cmd_tx: Sender<ActivationCommand>,
    ) -> Result<Option<Box<dyn InstanceGuard>>> {
        Ok(Some(Box::new(NoopInstanceGuard)))
    }

    fn sync_autostart(&self, _enabled: bool) -> Result<()> {
        bail!("当前平台尚未实现用户级开机自启同步，请参考 platform/linux.rs 补充适配器")
    }

    fn open_external_url(&self, _url: &str) -> Result<()> {
        bail!("当前平台尚未实现外部链接打开，请参考 platform/linux.rs 补充适配器")
    }

    fn open_local_dir(&self, _dir: &Path) -> Result<()> {
        bail!("当前平台尚未实现本地目录打开，请参考 platform/linux.rs 补充适配器")
    }

    fn share_card_dir(&self) -> Result<PathBuf> {
        super::default_share_card_dir()
    }

    fn spawn_tray(
        &self,
        _initial_snapshot: StudioSnapshot,
        _cmd_tx: Sender<ActivationCommand>,
    ) -> Result<Option<Box<dyn TrayHandle>>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_host_allows_startup_and_reports_unimplemented_actions() {
        let host = UnsupportedDesktopHost;
        let (tx, _rx) = async_channel::unbounded();
        assert!(
            host.acquire_single_instance(ActivationCommand::Show, tx.clone())
                .unwrap()
                .is_some()
        );
        assert!(host.sync_autostart(true).is_err());
        assert!(host.open_external_url("https://example.com").is_err());
        assert!(host.open_local_dir(Path::new(".")).is_err());
        assert!(
            host.spawn_tray(StudioSnapshot::default(), tx)
                .unwrap()
                .is_none()
        );
    }
}
