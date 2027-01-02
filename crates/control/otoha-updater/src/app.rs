//! 便携程序本体升级包下载、二次验签预备与暂存清理模块。
//!
//! 职责：管理 `download_app_installer`、`prepare_staged_app_update` 与 `clear_staged_app_update`。
//! 边界：仅在受托管便携安装环境下放行，二次校验严格限制待装文件路径位于更新缓存目录之内。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    BusyTaskGuard, UpdaterService,
    download::download_verified_asset,
    error::UpdaterError,
    platform::{can_auto_update_app, current_arch, current_os, unsupported_update_hint},
    state::mutate_persisted_state,
    types::{StagedAppUpdate, UpdateProgressEvent},
    verify::verify_file_sha256_and_size,
};
use anyhow::{Context, Result};
use chrono::Utc;

/// 经签名目录二次校验通过后返回给前台便携安装器的暂存升级包信息。
#[derive(Debug, Clone, serde::Serialize)]
pub struct PreparedAppUpdate {
    /// 已校验待安装的目标版本号。
    pub version: String,
    /// 经过规范化与边界校验的本地 `.tar.gz` 绝对路径。
    pub archive_path: String,
    /// 签名目录声明的期望小写十六进制 SHA-256。
    pub sha256: String,
    /// 签名目录声明的精确字节体积。
    pub size_bytes: u64,
}

impl UpdaterService {
    /// 下载并校验当前平台受托管便携程序升级包，成功后记录为 `staged_app_update`。
    pub async fn download_app_installer<F>(
        &self,
        version: &str,
        on_progress: F,
    ) -> Result<StagedAppUpdate>
    where
        F: FnMut(UpdateProgressEvent),
    {
        if !can_auto_update_app() {
            return Err(anyhow::Error::new(UpdaterError::unsupported(
                unsupported_update_hint(),
            )));
        }

        let (rel, asset) = {
            let mut g = self.inner.lock().unwrap();
            if !g.cfg.consent_decided || !g.cfg.update_check_enabled {
                return Err(anyhow::Error::new(UpdaterError::consent_required(
                    "当前处于离线模式或尚未授权联网检测，请先运行 otohactl update consent 或在设置中开启「更新检测」",
                )));
            }
            if g.busy_task.is_some() {
                return Err(anyhow::Error::new(UpdaterError::task_busy(
                    "已有其他更新下载任务正在执行，请稍候",
                )));
            }
            let cat = g.catalog.as_ref().ok_or_else(|| {
                anyhow::Error::new(UpdaterError::invalid_argument(
                    "尚未获取签名更新目录，请先检查更新",
                ))
            })?;
            let rel = cat
                .apps
                .releases
                .iter()
                .find(|r| r.version == version && !r.yanked)
                .cloned()
                .ok_or_else(|| {
                    anyhow::Error::new(UpdaterError::invalid_argument(format!(
                        "目录中未找到可用程序版本：{version}"
                    )))
                })?;
            let asset_key = format!("{}-{}", current_os(), current_arch());
            let asset = rel.assets.get(&asset_key).cloned().ok_or_else(|| {
                anyhow::Error::new(UpdaterError::invalid_argument(format!(
                    "版本 {version} 未提供 {asset_key} 安装包"
                )))
            })?;
            g.busy_task = Some(format!("app:{version}"));
            (rel, asset)
        };
        let _busy_guard = BusyTaskGuard(&self.inner);

        let dest = self.cache_dir.join(&asset.filename);
        let res = download_verified_asset(
            &self.http,
            "app",
            &rel.version,
            &asset.mirrors,
            &dest,
            asset.size_bytes,
            &asset.sha256,
            self.allow_loopback_http,
            on_progress,
        )
        .await;

        let telemetry_now = self.inner.lock().unwrap().cfg.telemetry_enabled;
        let path = match res {
            Ok(p) => p,
            Err(e) => {
                self.persist_last_error(telemetry_now, Some(e.to_string()));
                return Err(e);
            }
        };

        let staged = StagedAppUpdate {
            version: rel.version,
            filename: asset.filename,
            path: path.to_string_lossy().to_string(),
            sha256: asset.sha256,
            size_bytes: asset.size_bytes,
            staged_at: Utc::now().to_rfc3339(),
        };
        let staged_clone = staged.clone();
        let next_state = mutate_persisted_state(
            &self.state_io_lock,
            &self.state_path,
            telemetry_now,
            |st| {
                st.staged_app_update = Some(staged_clone);
                st.last_error = None;
            },
        )?;
        {
            let mut g = self.inner.lock().unwrap();
            g.state = next_state;
            g.last_error = None;
        }
        Ok(staged)
    }

    /// 对照已验签目录二次校验本地暂存程序包，返回已验签路径与校验值供 `install::apply_bundle` 使用。
    pub fn prepare_staged_app_update(&self, version: &str) -> Result<PreparedAppUpdate> {
        if !can_auto_update_app() {
            return Err(anyhow::Error::new(UpdaterError::unsupported(
                unsupported_update_hint(),
            )));
        }
        let (staged, auth_asset) = {
            let g = self.inner.lock().unwrap();
            let staged = g.state.staged_app_update.clone().ok_or_else(|| {
                anyhow::Error::new(UpdaterError::invalid_argument(
                    "当前没有已下载就绪的程序升级包",
                ))
            })?;
            let cat = g.catalog.as_ref().ok_or_else(|| {
                anyhow::Error::new(UpdaterError::invalid_argument(
                    "尚未加载经数字签名核验的目录，拒绝执行程序升级",
                ))
            })?;
            let asset_key = format!("{}-{}", current_os(), current_arch());
            let rel = cat
                .apps
                .releases
                .iter()
                .find(|r| r.version == version && !r.yanked)
                .ok_or_else(|| {
                    anyhow::Error::new(UpdaterError::invalid_argument(format!(
                        "已验签目录中不存在可用版本：{version}"
                    )))
                })?;
            let asset = rel.assets.get(&asset_key).cloned().ok_or_else(|| {
                anyhow::Error::new(UpdaterError::invalid_argument(format!(
                    "已验签目录中缺少 {asset_key} 安装包校验信息"
                )))
            })?;
            (staged, asset)
        };
        if staged.version != version {
            return Err(anyhow::Error::new(UpdaterError::invalid_argument(format!(
                "待安装版本不匹配：请求 {version}，当前已就绪 {}",
                staged.version
            ))));
        }

        let cache_canon = std::fs::canonicalize(&self.cache_dir)
            .with_context(|| format!("定位更新缓存目录失败：{}", self.cache_dir.display()))?;
        let path_canon = std::fs::canonicalize(&staged.path)
            .with_context(|| format!("待安装文件不存在：{}", staged.path))?;
        if !path_canon.starts_with(&cache_canon) {
            return Err(anyhow::Error::new(UpdaterError::signature_invalid(
                "待安装文件路径越界，已拒绝执行升级",
            )));
        }
        verify_file_sha256_and_size(&path_canon, &auth_asset.sha256, auth_asset.size_bytes)
            .context("执行安装前对照已验签目录二次校验 SHA-256 失败，已中止升级")?;

        Ok(PreparedAppUpdate {
            version: version.to_owned(),
            archive_path: path_canon.to_string_lossy().into_owned(),
            sha256: auth_asset.sha256,
            size_bytes: auth_asset.size_bytes,
        })
    }

    /// 升级完成并通过健康检查后，回收暂存目录中的压缩包并清空 `staged_app_update`。
    pub fn clear_staged_app_update(&self, version: Option<&str>) -> Result<()> {
        let (staged, telemetry) = {
            let g = self.inner.lock().unwrap();
            (g.state.staged_app_update.clone(), g.cfg.telemetry_enabled)
        };
        if let Some(st) = staged {
            if let Some(target_ver) = version
                && st.version != target_ver
            {
                return Ok(());
            }
            if let (Ok(cache_canon), Ok(path_canon)) = (
                std::fs::canonicalize(&self.cache_dir),
                std::fs::canonicalize(&st.path),
            ) && path_canon.starts_with(&cache_canon)
            {
                let _ = std::fs::remove_file(&path_canon);
            }
        }
        let next_state =
            mutate_persisted_state(&self.state_io_lock, &self.state_path, telemetry, |st| {
                st.staged_app_update = None;
                st.last_error = None;
            })?;
        let mut g = self.inner.lock().unwrap();
        g.state = next_state;
        g.last_error = None;
        Ok(())
    }
}

#[cfg(test)]
mod platform_hint_tests {
    use crate::platform::{linux_upgrade_command_hint, unsupported_update_hint};

    #[test]
    fn unsupported_update_message_contains_upgrade_hint() {
        let hint = unsupported_update_hint();
        #[cfg(target_os = "linux")]
        assert!(hint.contains(linux_upgrade_command_hint()));
        #[cfg(not(target_os = "linux"))]
        assert!(!hint.is_empty());
    }
}
