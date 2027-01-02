//! Linux 便携程序包 `BundleInstaller` 实现（自举委托、5 秒健康检查与本地暂存包清理）。
//!
//! 职责：将 `BundleInstaller` trait 桥接至 `slot`/`archive`/`fcitx5_addon` 与 `otoha_host` 服务重启及前端重载。
//! 核心不变量：升级成功后直接调用本地 `UpdaterService::open_default` 清理 `staged_app_update`，绝不向离线守护进程发更新 RPC。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    UpdaterService,
    install::{
        ApplyBundleOptions, ApplyBundleOutcome, BundleInstaller,
        archive::{
            safe_extract_tar_gz, unwrap_single_root_if_needed, validate_release_version,
            verify_archive_if_requested,
        },
        delegate::{ApplyEnvPaths, DELEGATED_ENV, try_delegate_to_extracted_ctl},
        fcitx5_addon::install_system_fcitx5_addons,
        slot::apply_linux_bundle_with,
    },
    platform::linux_upgrade_command_hint,
    portable::is_self_managed_linux_install,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) struct LinuxBundleInstaller;

pub(super) static LINUX_INSTALLER: LinuxBundleInstaller = LinuxBundleInstaller;

impl BundleInstaller for LinuxBundleInstaller {
    fn can_auto_update(&self) -> bool {
        is_self_managed_linux_install()
    }

    fn unsupported_update_hint(&self) -> String {
        format!(
            "当前安装方式不支持内建自动更新，请使用官方安装脚本升级：{}",
            linux_upgrade_command_hint()
        )
    }

    fn apply_bundle(&self, opts: &ApplyBundleOptions) -> Result<ApplyBundleOutcome> {
        let env_paths = ApplyEnvPaths::from_env(opts.bin_dir.as_deref())?;

        // 传入 `.tar.gz` 且尚未委托过时，先安全解压并尝试由新版 `bin/otohactl apply-bundle` 自举执行。
        if opts.staged_dir.is_none()
            && std::env::var(DELEGATED_ENV).as_deref() != Ok("1")
            && let Some(archive) = opts.archive_path.as_deref()
        {
            validate_release_version(&opts.version)?;
            verify_archive_if_requested(
                archive,
                opts.expected_sha256.as_deref(),
                opts.expected_size_bytes,
            )?;
            let releases_dir = env_paths.otoha_home.join("releases");
            fs::create_dir_all(&releases_dir)?;
            let tmp_dir =
                releases_dir.join(format!(".staging-{}-{}", opts.version, uuid::Uuid::new_v4()));
            if let Err(e) = safe_extract_tar_gz(archive, &tmp_dir, false)
                .and_then(|()| unwrap_single_root_if_needed(&tmp_dir, "bin/otoha-runtime"))
            {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err(e);
            }
            if let Some(delegated_res) = try_delegate_to_extracted_ctl(&tmp_dir, opts) {
                if tmp_dir.exists() {
                    let _ = fs::remove_dir_all(&tmp_dir);
                }
                return delegated_res;
            }
            let mut local_opts = opts.clone();
            local_opts.staged_dir = Some(tmp_dir.clone());
            let res = apply_linux_bundle_in_process(&env_paths, &local_opts);
            if tmp_dir.exists() {
                let _ = fs::remove_dir_all(&tmp_dir);
            }
            return res;
        }

        apply_linux_bundle_in_process(&env_paths, opts)
    }
}

fn apply_linux_bundle_in_process(
    env_paths: &ApplyEnvPaths,
    opts: &ApplyBundleOptions,
) -> Result<ApplyBundleOutcome> {
    let endpoint_verify = opts.endpoint.clone();
    let endpoint_rollback = opts.endpoint.clone();
    let version_for_clear = opts.version.clone();
    let archive_to_cleanup = if opts.bootstrap {
        None
    } else {
        opts.archive_path.clone()
    };

    let outcome = apply_linux_bundle_with(
        env_paths,
        opts,
        None,
        install_system_fcitx5_addons,
        move |release_dir| {
            let new_rt = release_dir.join("bin/otoha-runtime");
            let status = Command::new(&new_rt)
                .arg("--version")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .with_context(|| format!("无法执行新版二进制：{}", new_rt.display()))?;
            ensure!(status.success(), "新版 otoha-runtime --version 预检失败");

            otoha_host::service::restart_runtime(&endpoint_verify)
                .context("重启 otoha-runtime 服务失败")?;
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if otoha_host::ipc::call_rpc(
                    &endpoint_verify,
                    &serde_json::json!({"type": "status"}),
                    Duration::from_secs(1),
                )
                .is_ok()
                {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            bail!("新版 otoha-runtime 重启后 5 秒内未通过健康检查")
        },
        move || {
            let _ = otoha_host::service::restart_runtime(&endpoint_rollback);
        },
        move |addon_updated, _themes_updated| {
            let _ = otoha_host::service::reload_frontend(addon_updated);
        },
    )?;

    // 升级成功后直接在本地控制面清理暂存升级记录与压缩包（离线守护进程不再持有更新状态）。
    if !opts.bootstrap && !opts.skip_service_restart {
        if let Ok(svc) = UpdaterService::open_default(env!("CARGO_PKG_VERSION").to_owned()) {
            let _ = svc.clear_staged_app_update(Some(&version_for_clear));
        }
        if let Some(p) = archive_to_cleanup {
            let _ = fs::remove_file(p);
        }
    }

    Ok(outcome)
}
