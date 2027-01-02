//! 便携安装槽位原子切换、健康检查失败回滚与自举委托核心引擎。
//!
//! 职责：将便携包落盘到 `<OTOHA_HOME>/releases/<version>`、翻转 `current` 软链、协调插件同步与旧槽位裁剪。
//! 核心不变量：所有系统副作用回调（提权安装、服务重启校验、回滚重启、前端重载）均通过参数注入，便于离线单测全覆盖。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    ApplyBundleOptions, ApplyBundleOutcome, InstallManifest, InstallModePref,
    archive::{
        safe_extract_tar_gz, sha256_file_hex, unwrap_single_root_if_needed,
        validate_release_version, verify_archive_if_requested,
    },
    delegate::{ApplyEnvPaths, write_manifest_atomic},
    fcitx5_addon::{
        collect_bundle_addons, detect_fcitx5_sys_addondir, sync_user_desktop_and_fcitx5_files,
        write_user_only_env_conf,
    },
};
use anyhow::{Context, Result, bail, ensure};
use chrono::Utc;
use otoha_protocol::fs_util::{atomic_copy_file, atomic_swap_symlink};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_linux_bundle_with<I, F, R, N>(
    env_paths: &ApplyEnvPaths,
    opts: &ApplyBundleOptions,
    sys_addon_dir_override: Option<PathBuf>,
    install_sys_addons: I,
    restart_and_verify: F,
    rollback_restart: R,
    on_success_reload: N,
) -> Result<ApplyBundleOutcome>
where
    I: FnOnce(&[(PathBuf, PathBuf)], bool) -> Result<()>,
    F: FnOnce(&Path) -> Result<()>,
    R: FnOnce(),
    N: FnOnce(bool, bool),
{
    validate_release_version(&opts.version)?;
    let releases_dir = env_paths.otoha_home.join("releases");
    fs::create_dir_all(&releases_dir)?;

    let manifest_path = env_paths.otoha_home.join("install-manifest.json");
    let existing_manifest: Option<InstallManifest> = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    if !opts.bootstrap && existing_manifest.is_none() {
        bail!(
            "未找到自托管安装清单 {}；请通过 install.sh 安装后再使用自动更新",
            manifest_path.display()
        );
    }

    let (staging_dir, own_staging) = if let Some(sd) = &opts.staged_dir {
        ensure!(sd.is_dir(), "暂存目录不存在：{}", sd.display());
        (sd.clone(), false)
    } else {
        let archive = opts
            .archive_path
            .as_deref()
            .context("必须指定 --archive <路径> 或 --staged-dir <目录>")?;
        verify_archive_if_requested(
            archive,
            opts.expected_sha256.as_deref(),
            opts.expected_size_bytes,
        )?;
        let tmp_dir =
            releases_dir.join(format!(".staging-{}-{}", opts.version, uuid::Uuid::new_v4()));
        if let Err(e) = safe_extract_tar_gz(archive, &tmp_dir, false)
            .and_then(|()| unwrap_single_root_if_needed(&tmp_dir, "bin/otoha-runtime"))
        {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(e);
        }
        (tmp_dir, true)
    };

    for rel in ["bin/otoha-runtime", "bin/otohactl"] {
        if !staging_dir.join(rel).is_file() {
            if own_staging {
                let _ = fs::remove_dir_all(&staging_dir);
            }
            bail!("升级归档缺少必需二进制：{rel}");
        }
    }

    let release_dir = releases_dir.join(&opts.version);
    let mut replaced_backup: Option<PathBuf> = None;
    if release_dir.exists() {
        let backup =
            releases_dir.join(format!(".replaced-{}-{}", opts.version, uuid::Uuid::new_v4()));
        fs::rename(&release_dir, &backup)?;
        if let Err(e) = fs::rename(&staging_dir, &release_dir) {
            let _ = fs::rename(&backup, &release_dir);
            if own_staging {
                let _ = fs::remove_dir_all(&staging_dir);
            }
            return Err(e).context("放置新版本目录失败");
        }
        replaced_backup = Some(backup);
    } else if let Err(e) = fs::rename(&staging_dir, &release_dir) {
        if own_staging {
            let _ = fs::remove_dir_all(&staging_dir);
        }
        return Err(e).context("放置新版本目录失败");
    }

    for bin_rel in ["bin/otoha-runtime", "bin/otohactl", "bin/otoha-studio"] {
        let p = release_dir.join(bin_rel);
        if p.is_file() {
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o755));
        }
    }

    let detected_sys_dir = sys_addon_dir_override.or_else(detect_fcitx5_sys_addondir);
    let (mut install_mode, mut addon_dir) = resolve_install_target(
        opts.mode,
        existing_manifest.as_ref(),
        detected_sys_dir.as_ref(),
        &env_paths.otoha_home,
    )?;

    let bundle_addons = collect_bundle_addons(&release_dir);
    let mut updated_addons: Vec<String> = Vec::new();
    let mut user_only_updated_dsts: Vec<(String, PathBuf)> = Vec::new();
    let mut need_relogin = false;

    if !bundle_addons.is_empty() {
        if install_mode == "system_addon" {
            let mut changed_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut changed_names: Vec<String> = Vec::new();
            for (name, src) in &bundle_addons {
                let dst = addon_dir.join(name);
                let changed = !dst.is_file()
                    || sha256_file_hex(&dst).ok().map(|x| x.0)
                        != sha256_file_hex(src).ok().map(|x| x.0);
                if changed {
                    changed_pairs.push((src.clone(), dst));
                    changed_names.push(name.clone());
                }
            }
            if !changed_pairs.is_empty() {
                match install_sys_addons(&changed_pairs, opts.gui) {
                    Ok(()) => updated_addons.extend(changed_names),
                    Err(err) if opts.bootstrap && opts.mode == InstallModePref::Auto => {
                        eprintln!("警告：{err}，自动切换为纯用户态模式（--no-sudo）。");
                        install_mode = "user_only".to_owned();
                        addon_dir = env_paths.otoha_home.join("fcitx5");
                    }
                    Err(err) => {
                        if let Some(backup) = replaced_backup.take() {
                            let _ = fs::remove_dir_all(&release_dir);
                            let _ = fs::rename(&backup, &release_dir);
                        }
                        return Err(err);
                    }
                }
            }
        }

        if install_mode == "user_only" {
            for (name, src) in &bundle_addons {
                let dst = addon_dir.join(name);
                let changed = !dst.is_file()
                    || sha256_file_hex(&dst).ok().map(|x| x.0)
                        != sha256_file_hex(src).ok().map(|x| x.0);
                if changed {
                    atomic_copy_file(src, &dst, 0o755)?;
                    updated_addons.push(name.clone());
                    user_only_updated_dsts.push((name.clone(), dst));
                }
            }
            write_user_only_env_conf(
                &env_paths.xdg_config,
                &addon_dir,
                detected_sys_dir.as_deref(),
            );
            if opts.bootstrap {
                need_relogin = true;
            }
        }
    }

    let addon_updated = !updated_addons.is_empty();
    let current_link = env_paths.otoha_home.join("current");
    let previous_target = fs::read_link(&current_link).ok();
    let new_rel_target = PathBuf::from("releases").join(&opts.version);
    atomic_swap_symlink(&current_link, &new_rel_target)?;

    let themes_updated = sync_user_desktop_and_fcitx5_files(
        &release_dir,
        &env_paths.otoha_home,
        env_paths.bin_dir.as_deref(),
        &env_paths.xdg_data,
    );

    if !opts.skip_service_restart
        && let Err(err) = restart_and_verify(&release_dir)
    {
        rollback_failed_slot(
            &releases_dir,
            &release_dir,
            &mut replaced_backup,
            &opts.version,
            &current_link,
            previous_target.as_ref(),
            &env_paths.otoha_home,
            &user_only_updated_dsts,
            rollback_restart,
        )?;
        bail!(
            "升级至 v{} 后健康检查失败（{err}），已自动回滚至上一版本",
            opts.version
        );
    }

    if let Some(backup) = replaced_backup.take() {
        let _ = fs::remove_dir_all(&backup);
    }

    let manifest = InstallManifest {
        schema_version: 1,
        install_mode: install_mode.clone(),
        current_version: opts.version.clone(),
        fcitx5_addon_dir: Some(addon_dir.to_string_lossy().into_owned()),
        updated_at: Utc::now().to_rfc3339(),
    };
    write_manifest_atomic(&manifest_path, &manifest)?;

    prune_old_releases(&releases_dir, &opts.version, previous_target.as_deref());

    if addon_updated || themes_updated {
        on_success_reload(addon_updated, themes_updated);
    }

    if opts.relaunch_studio {
        let studio_bin = current_link.join("bin/otoha-studio");
        if studio_bin.is_file() {
            let _ = Command::new(&studio_bin)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }

    let message = format_outcome_message(opts.bootstrap, &opts.version, &install_mode, addon_updated, &updated_addons);
    Ok(ApplyBundleOutcome {
        version: opts.version.clone(),
        install_mode,
        fcitx5_addon_dir: addon_dir.to_string_lossy().into_owned(),
        addon_updated,
        updated_addons,
        need_relogin,
        message,
    })
}

fn resolve_install_target(
    pref: InstallModePref,
    existing: Option<&InstallManifest>,
    detected_sys: Option<&PathBuf>,
    otoha_home: &Path,
) -> Result<(String, PathBuf)> {
    Ok(match pref {
        InstallModePref::User => ("user_only".to_owned(), otoha_home.join("fcitx5")),
        InstallModePref::System => {
            let dir = detected_sys
                .cloned()
                .context("未检测到系统 Fcitx5 插件目录，无法以 system 模式安装")?;
            ("system_addon".to_owned(), dir)
        }
        InstallModePref::Auto => {
            if let Some(m) = existing {
                let mode_str = m.install_mode.clone();
                let dir = m
                    .fcitx5_addon_dir
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| (mode_str == "system_addon").then(|| detected_sys.cloned()).flatten())
                    .unwrap_or_else(|| otoha_home.join("fcitx5"));
                (mode_str, dir)
            } else if let Some(dir) = detected_sys {
                ("system_addon".to_owned(), dir.clone())
            } else {
                ("user_only".to_owned(), otoha_home.join("fcitx5"))
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn rollback_failed_slot<R: FnOnce()>(
    releases_dir: &Path,
    release_dir: &Path,
    replaced_backup: &mut Option<PathBuf>,
    version: &str,
    current_link: &Path,
    previous_target: Option<&PathBuf>,
    otoha_home: &Path,
    user_only_updated_dsts: &[(String, PathBuf)],
    rollback_restart: R,
) -> Result<()> {
    if let Some(backup) = replaced_backup.take() {
        let failed_dir = releases_dir.join(format!(".failed-{version}-{}", uuid::Uuid::new_v4()));
        if fs::rename(release_dir, &failed_dir).is_ok() {
            if fs::rename(&backup, release_dir).is_ok() {
                let _ = fs::remove_dir_all(&failed_dir);
            } else {
                let _ = fs::rename(&failed_dir, release_dir);
                let _ = fs::remove_dir_all(&backup);
            }
        } else {
            let _ = fs::remove_dir_all(&backup);
        }
    }
    if let Some(prev) = previous_target {
        let _ = atomic_swap_symlink(current_link, prev);
        let prev_dir = if prev.is_absolute() {
            prev.clone()
        } else {
            otoha_home.join(prev)
        };
        for (name, dst) in user_only_updated_dsts {
            let p1 = prev_dir.join("lib/fcitx5").join(name);
            let p2 = prev_dir.join("fcitx5").join(name);
            let prev_so = if p1.is_file() {
                Some(p1)
            } else if p2.is_file() {
                Some(p2)
            } else {
                None
            };
            if let Some(old_so) = prev_so {
                let _ = atomic_copy_file(&old_so, dst, 0o755);
            }
        }
        rollback_restart();
    }
    Ok(())
}

fn prune_old_releases(releases_dir: &Path, version: &str, previous_target: Option<&Path>) {
    let prev_name = previous_target
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .map(ToOwned::to_owned);
    if let Ok(entries) = fs::read_dir(releases_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str == version || prev_name.as_deref() == Some(name_str) {
                continue;
            }
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn format_outcome_message(
    bootstrap: bool,
    version: &str,
    install_mode: &str,
    addon_updated: bool,
    updated_addons: &[String],
) -> String {
    if bootstrap {
        format!(
            "已部署 Otoha v{version}（模式：{install_mode}{}）",
            if addon_updated {
                format!("，已同步 {}", updated_addons.join("、"))
            } else {
                String::new()
            }
        )
    } else if addon_updated {
        format!(
            "已原子升级至 Linux v{version}（已同步 {}）并完成后台服务重启与健康验证",
            updated_addons.join("、")
        )
    } else {
        format!(
            "已原子升级至 Linux v{version}（Fcitx5 插件无变化，免提权）并完成后台服务重启与健康验证"
        )
    }
}
