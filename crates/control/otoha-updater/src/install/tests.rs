//! 便携包安全解压、单次提权合并、免提权跳过与 5 秒健康检查回滚单元测试。
//!
//! 职责：离线验证 `install::{archive, slot}` 的核心安全与原子回滚不变量。
//! 边界：所有测试均在系统临时目录隔离执行，绝不触碰真实 `~/.otoha` 或系统插件目录。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    ApplyBundleOptions, InstallManifest, InstallModePref,
    archive::safe_extract_tar_gz,
    delegate::{ApplyEnvPaths, write_manifest_atomic},
    slot::apply_linux_bundle_with,
};
use anyhow::bail;
use otoha_protocol::fs_util::atomic_copy_file;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use tar::EntryType;

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("otoha-upd-inst-{tag}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn build_test_tar_gz(path: &Path, files: &[(&str, &[u8], u32)]) {
    use flate2::{Compression, write::GzEncoder};
    let file = File::create(path).unwrap();
    let gz = GzEncoder::new(file, Compression::fast());
    let mut builder = tar::Builder::new(gz);
    for (rel, data, mode) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(*mode);
        header.set_cksum();
        builder.append_data(&mut header, *rel, *data).unwrap();
    }
    let gz = builder.into_inner().unwrap();
    gz.finish().unwrap();
}

fn make_env(root: &Path) -> ApplyEnvPaths {
    ApplyEnvPaths {
        otoha_home: root.join("otoha_home"),
        bin_dir: Some(root.join("local_bin")),
        xdg_data: root.join("xdg_data"),
        xdg_config: root.join("xdg_config"),
    }
}

#[test]
fn unchanged_addons_skip_elevation_flip_symlink_and_prune_old() {
    let root = unique_tmp_dir("skip-elev");
    let env = make_env(&root);
    let fake_sys = root.join("sys_fcitx5");
    fs::create_dir_all(env.otoha_home.join("releases/0.3.0/bin")).unwrap();
    fs::create_dir_all(env.otoha_home.join("releases/0.5.0-rc.1/bin")).unwrap();
    fs::create_dir_all(&fake_sys).unwrap();

    let so1 = b"same-libotoha-elf";
    let so2 = b"same-libotohaui-elf";
    fs::write(fake_sys.join("libotoha.so"), so1).unwrap();
    fs::write(fake_sys.join("libotohaui.so"), so2).unwrap();
    std::os::unix::fs::symlink("releases/0.5.0-rc.1", env.otoha_home.join("current")).unwrap();
    write_manifest_atomic(
        &env.otoha_home.join("install-manifest.json"),
        &InstallManifest {
            schema_version: 1,
            install_mode: "system_addon".into(),
            current_version: "0.5.0-rc.1".into(),
            fcitx5_addon_dir: Some(fake_sys.to_string_lossy().into_owned()),
            updated_at: "2026-12-18T00:00:00Z".into(),
        },
    )
    .unwrap();

    let tar_path = root.join("otoha-0.5.0-rc.2.tar.gz");
    build_test_tar_gz(
        &tar_path,
        &[
            ("otoha-0.5.0-rc.2/bin/otoha-runtime", b"rt-new", 0o755),
            ("otoha-0.5.0-rc.2/bin/otohactl", b"ctl-new", 0o755),
            ("otoha-0.5.0-rc.2/bin/otoha-studio", b"studio-new", 0o755),
            ("otoha-0.5.0-rc.2/lib/fcitx5/libotoha.so", so1, 0o755),
            ("otoha-0.5.0-rc.2/lib/fcitx5/libotohaui.so", so2, 0o755),
            (
                "otoha-0.5.0-rc.2/share/fcitx5/addon/otoha.conf",
                b"[Addon]",
                0o644,
            ),
            (
                "otoha-0.5.0-rc.2/share/fcitx5/addon/otohaui.conf",
                b"[AddonUI]",
                0o644,
            ),
            (
                "otoha-0.5.0-rc.2/share/applications/otoha-studio.desktop",
                b"[Desktop Entry]\nExec=otoha-studio\n",
                0o644,
            ),
        ],
    );

    let opts = ApplyBundleOptions {
        archive_path: Some(tar_path),
        staged_dir: None,
        version: "0.5.0-rc.2".into(),
        expected_sha256: None,
        expected_size_bytes: None,
        mode: InstallModePref::Auto,
        gui: true,
        bootstrap: false,
        relaunch_studio: false,
        skip_service_restart: false,
        endpoint: String::new(),
        bin_dir: None,
    };

    let out = apply_linux_bundle_with(
        &env,
        &opts,
        Some(fake_sys.clone()),
        |_, _| panic!("插件哈希一致时绝不应调用提权安装"),
        |rel| {
            assert!(rel.join("bin/otoha-runtime").is_file());
            Ok(())
        },
        || panic!("正常升级不应回滚"),
        |_, _| {},
    )
    .unwrap();

    assert!(!out.addon_updated);
    assert!(out.message.contains("免提权"));
    assert_eq!(
        fs::read_link(env.otoha_home.join("current")).unwrap(),
        PathBuf::from("releases/0.5.0-rc.2")
    );
    assert!(env.otoha_home.join("releases/0.5.0-rc.1").is_dir());
    assert!(!env.otoha_home.join("releases/0.3.0").exists());
    assert!(env.xdg_data.join("fcitx5/addon/otohaui.conf").is_file());
    let desktop =
        fs::read_to_string(env.xdg_data.join("applications/otoha-studio.desktop")).unwrap();
    assert!(desktop.contains(&format!(
        "Exec={}/otoha-studio",
        env.bin_dir.as_ref().unwrap().display()
    )));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn system_mode_batches_both_libotoha_and_libotohaui_in_single_elevation() {
    let root = unique_tmp_dir("single-elev");
    let env = make_env(&root);
    let fake_sys = root.join("sys_fcitx5");
    fs::create_dir_all(env.otoha_home.join("releases/0.5.0-rc.1/bin")).unwrap();
    fs::create_dir_all(&fake_sys).unwrap();
    fs::write(fake_sys.join("libotoha.so"), b"old-im").unwrap();
    fs::write(fake_sys.join("libotohaui.so"), b"old-ui").unwrap();
    std::os::unix::fs::symlink("releases/0.5.0-rc.1", env.otoha_home.join("current")).unwrap();
    write_manifest_atomic(
        &env.otoha_home.join("install-manifest.json"),
        &InstallManifest {
            schema_version: 1,
            install_mode: "system_addon".into(),
            current_version: "0.5.0-rc.1".into(),
            fcitx5_addon_dir: Some(fake_sys.to_string_lossy().into_owned()),
            updated_at: "2026-12-18T00:00:00Z".into(),
        },
    )
    .unwrap();

    let tar_path = root.join("otoha-0.5.0-rc.2.tar.gz");
    build_test_tar_gz(
        &tar_path,
        &[
            ("bin/otoha-runtime", b"rt", 0o755),
            ("bin/otohactl", b"ctl", 0o755),
            ("lib/fcitx5/libotoha.so", b"new-im", 0o755),
            ("lib/fcitx5/libotohaui.so", b"new-ui", 0o755),
        ],
    );

    let elev_calls = Arc::new(AtomicUsize::new(0));
    let elev_calls_cb = Arc::clone(&elev_calls);
    let opts = ApplyBundleOptions {
        archive_path: Some(tar_path),
        staged_dir: None,
        version: "0.5.0-rc.2".into(),
        expected_sha256: None,
        expected_size_bytes: None,
        mode: InstallModePref::Auto,
        gui: true,
        bootstrap: false,
        relaunch_studio: false,
        skip_service_restart: false,
        endpoint: String::new(),
        bin_dir: None,
    };

    let out = apply_linux_bundle_with(
        &env,
        &opts,
        Some(fake_sys.clone()),
        move |pairs, gui| {
            elev_calls_cb.fetch_add(1, Ordering::SeqCst);
            assert!(gui);
            assert_eq!(pairs.len(), 2, "两个变更的 .so 必须合并为单次提权安装");
            for (src, dst) in pairs {
                atomic_copy_file(src, dst, 0o755)?;
            }
            Ok(())
        },
        |_| Ok(()),
        || panic!("不应回滚"),
        |addon_updated, _| assert!(addon_updated),
    )
    .unwrap();

    assert_eq!(elev_calls.load(Ordering::SeqCst), 1);
    assert_eq!(out.updated_addons, vec!["libotoha.so", "libotohaui.so"]);
    assert_eq!(fs::read(fake_sys.join("libotoha.so")).unwrap(), b"new-im");
    assert_eq!(fs::read(fake_sys.join("libotohaui.so")).unwrap(), b"new-ui");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn user_only_rollback_restores_both_addons_and_current_symlink() {
    let root = unique_tmp_dir("rb-both");
    let env = make_env(&root);
    let old_rel = env.otoha_home.join("releases/0.5.0-rc.1");
    let user_addons = env.otoha_home.join("fcitx5");
    fs::create_dir_all(old_rel.join("lib/fcitx5")).unwrap();
    fs::create_dir_all(&user_addons).unwrap();
    fs::write(old_rel.join("lib/fcitx5/libotoha.so"), b"OLD-IM").unwrap();
    fs::write(old_rel.join("lib/fcitx5/libotohaui.so"), b"OLD-UI").unwrap();
    fs::write(user_addons.join("libotoha.so"), b"OLD-IM").unwrap();
    fs::write(user_addons.join("libotohaui.so"), b"OLD-UI").unwrap();
    std::os::unix::fs::symlink("releases/0.5.0-rc.1", env.otoha_home.join("current")).unwrap();
    write_manifest_atomic(
        &env.otoha_home.join("install-manifest.json"),
        &InstallManifest {
            schema_version: 1,
            install_mode: "user_only".into(),
            current_version: "0.5.0-rc.1".into(),
            fcitx5_addon_dir: Some(user_addons.to_string_lossy().into_owned()),
            updated_at: "2026-12-18T00:00:00Z".into(),
        },
    )
    .unwrap();

    let tar_path = root.join("otoha-0.5.0-rc.2.tar.gz");
    build_test_tar_gz(
        &tar_path,
        &[
            ("bin/otoha-runtime", b"bad-rt", 0o755),
            ("bin/otohactl", b"bad-ctl", 0o755),
            ("lib/fcitx5/libotoha.so", b"NEW-IM", 0o755),
            ("lib/fcitx5/libotohaui.so", b"NEW-UI", 0o755),
        ],
    );

    let rolled_back = Arc::new(AtomicBool::new(false));
    let rb_cb = Arc::clone(&rolled_back);
    let opts = ApplyBundleOptions {
        archive_path: Some(tar_path),
        staged_dir: None,
        version: "0.5.0-rc.2".into(),
        expected_sha256: None,
        expected_size_bytes: None,
        mode: InstallModePref::Auto,
        gui: false,
        bootstrap: false,
        relaunch_studio: false,
        skip_service_restart: false,
        endpoint: String::new(),
        bin_dir: None,
    };

    let err = apply_linux_bundle_with(
        &env,
        &opts,
        None,
        |_, _| panic!("user_only 不应触发系统提权"),
        |_| bail!("模拟健康检查失败"),
        move || rb_cb.store(true, Ordering::SeqCst),
        |_, _| panic!("失败时不应触发成功重载"),
    )
    .unwrap_err();

    assert!(err.to_string().contains("自动回滚"));
    assert!(rolled_back.load(Ordering::SeqCst));
    assert_eq!(
        fs::read_link(env.otoha_home.join("current")).unwrap(),
        PathBuf::from("releases/0.5.0-rc.1")
    );
    assert_eq!(fs::read(user_addons.join("libotoha.so")).unwrap(), b"OLD-IM");
    assert_eq!(
        fs::read(user_addons.join("libotohaui.so")).unwrap(),
        b"OLD-UI"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn safe_extract_rejects_traversal_and_symlink_escape() {
    let root = unique_tmp_dir("evil-tar");
    let evil_tar = root.join("evil.tar.gz");
    {
        use flate2::{Compression, write::GzEncoder};
        let file = File::create(&evil_tar).unwrap();
        let gz = GzEncoder::new(file, Compression::fast());
        let mut builder = tar::Builder::new(gz);
        let mut header = tar::Header::new_gnu();
        let payload = b"pwned";
        header.set_size(payload.len() as u64);
        header.set_mode(0o644);
        let raw_name = b"../escape.txt";
        header.as_gnu_mut().unwrap().name[..raw_name.len()].copy_from_slice(raw_name);
        header.set_cksum();
        builder.append(&header, &payload[..]).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
    }
    assert!(safe_extract_tar_gz(&evil_tar, &root.join("out"), false).is_err());

    let chain_tar = root.join("chain.tar.gz");
    {
        use flate2::{Compression, write::GzEncoder};
        let file = File::create(&chain_tar).unwrap();
        let gz = GzEncoder::new(file, Compression::fast());
        let mut builder = tar::Builder::new(gz);
        let mut h1 = tar::Header::new_gnu();
        h1.set_entry_type(EntryType::Symlink);
        h1.set_size(0);
        builder.append_link(&mut h1, "a", "b").unwrap();
        let mut h2 = tar::Header::new_gnu();
        h2.set_size(1);
        h2.set_mode(0o644);
        builder.append_data(&mut h2, "a/pwn.txt", &b"x"[..]).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
    }
    assert!(safe_extract_tar_gz(&chain_tar, &root.join("out2"), true).is_err());

    let _ = fs::remove_dir_all(&root);
}
