//! Windows 本地模型库。安装目录只读，导入与选择仅作用于当前用户。
//! 许可证：GPL-3.0-or-later
use anyhow::{Result, ensure};
use otoha_inference::{
    config::RuntimeConfig,
    inference::{LoadedPack, ModelInfo},
    model_spec::{
        OmpManifest, is_valid_model_id, read_and_verify_manifest, validate_for_current_runtime,
    },
    omp_archive::StagedModelDir,
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub fn bundled() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("model.omp"))
}

pub fn selected(dir: &Path) -> Option<String> {
    let id: String = serde_json::from_reader(
        fs::File::open(dir.join("active-model.json"))
            .ok()?
            .take(1024),
    )
    .ok()?;
    is_valid_model_id(&id).then_some(id)
}
fn root(dir: &Path) -> PathBuf {
    dir.join("models")
}
fn local(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && !path.to_string_lossy().starts_with(r"\\"),
        "请使用本机绝对路径"
    );
    #[cfg(windows)]
    {
        use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW,
        };
        let drive: Vec<_> = path
            .ancestors()
            .last()
            .unwrap()
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        ensure!(
            matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3 | 6),
            "仅支持本地磁盘"
        );
        for p in path.ancestors() {
            ensure!(
                p.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
                "不支持重解析点"
            );
        }
    }
    Ok(())
}
pub fn load(path: &Path) -> Result<LoadedPack> {
    let stage = StagedModelDir::open_for_check(path)?;
    LoadedPack::load(stage.path())
}
pub fn user_pack(dir: &Path, id: &str) -> Result<LoadedPack> {
    ensure!(is_valid_model_id(id), "无效模型 ID");
    let path = root(dir).join(id);
    local(&path)?;
    let pack = LoadedPack::load(&path)?;
    ensure!(
        pack.model.manifest.metadata.model_id == id,
        "模型 ID 与清单不一致"
    );
    Ok(pack)
}
fn manifest(path: &Path) -> Result<OmpManifest> {
    let stage = StagedModelDir::open_for_check(path)?;
    read_and_verify_manifest(stage.path())
}
pub fn import(dir: &Path, src: &Path) -> Result<()> {
    local(src)?;
    let dest = root(dir);
    fs::create_dir_all(&dest)?;
    local(&dest)?;
    if src.is_dir() {
        ensure!(src.join("manifest.json").is_file(), "缺少清单");
        for file in fs::read_dir(src)? {
            local(&file?.path())?;
        }
    }
    let stage = StagedModelDir::stage_for_import(src, &dest)?;
    let id = LoadedPack::load(stage.path())?
        .model
        .manifest
        .metadata
        .model_id
        .clone();
    ensure!(
        is_valid_model_id(&id)
            && !dest.join(&id).try_exists()?
            && !id.eq_ignore_ascii_case(&manifest(&bundled()?)?.metadata.model_id),
        "模型 ID 重复或无效"
    );
    fs::rename(stage.path(), dest.join(id))?;
    Ok(())
}
pub fn prepare<'a>(dir: &Path, id: &'a str) -> Result<(&'a str, LoadedPack)> {
    if id == manifest(&bundled()?)?.metadata.model_id {
        Ok(("", load(&bundled()?)?))
    } else {
        Ok((id, user_pack(dir, id)?))
    }
}
pub fn activate(dir: &Path, name: &str) -> Result<()> {
    otoha_protocol::fs_util::atomic_write_bytes(
        &dir.join("active-model.json"),
        &serde_json::to_vec(name)?,
        0o600,
        true,
    )?;
    Ok(())
}

pub fn prefix_limit(m: &OmpManifest) -> u8 {
    m.context
        .as_ref()
        .map_or(0, |c| c.max_ctx_len.min(64) as u8)
}
pub fn apply(cfg: &mut RuntimeConfig, m: &OmpManifest) {
    cfg.context_disambiguation_enabled &= prefix_limit(m) > 0;
    if !m.is_v21_dag() {
        cfg.typo_1edit_enabled = false;
        cfg.fuzzy_pinyin_mask = 0;
    }
    let r = m.recommended_decoding.as_ref();
    cfg.model_recommended_beam_width = r.and_then(|d| d.beam_width).unwrap_or(5).clamp(1, 16);
    cfg.effective_beam_width = if cfg.beam_width == 0 {
        cfg.model_recommended_beam_width
    } else {
        cfg.beam_width
    };
    cfg.effective_beam_prune_gap = if cfg.beam_prune_gap_auto {
        r.and_then(|d| d.beam_prune_gap)
            .unwrap_or(5.5)
            .clamp(0., 12.)
    } else {
        cfg.beam_prune_gap
    };
    cfg.effective_second_sentence_margin = if cfg.second_sentence_margin_auto {
        r.and_then(|d| d.second_sentence_margin)
            .unwrap_or(1.1)
            .clamp(0., 3.)
    } else {
        cfg.second_sentence_margin
    };
}

pub fn catalog(dir: &Path, cfg: &mut RuntimeConfig) -> Result<(Vec<ModelInfo>, String, bool, u8)> {
    let base = bundled()?;
    let mut entries = vec![(base.clone(), manifest(&base)?)];
    let mut active = 0;
    let selected = selected(dir);
    if let Ok(files) = fs::read_dir(root(dir)) {
        for file in files.flatten() {
            let path = file.path();
            if !file.file_name().to_str().is_some_and(is_valid_model_id) || local(&path).is_err() {
                continue;
            }
            let Ok(m) = manifest(&path) else { continue };
            if file.file_name() != m.metadata.model_id.as_str()
                || m.metadata.model_id == entries[0].1.metadata.model_id
            {
                continue;
            }
            if selected.as_ref() == Some(&m.metadata.model_id)
                && validate_for_current_runtime(&m).compatible
            {
                active = entries.len();
            }
            entries.push((path, m));
        }
    }
    let m = &entries[active].1;
    apply(cfg, m);
    let id = m.metadata.model_id.clone();
    let dag = m.is_v21_dag();
    let limit = prefix_limit(m);
    let models = entries
        .into_iter()
        .enumerate()
        .map(|(i, (path, m))| {
            let compat = validate_for_current_runtime(&m);
            let size_bytes = if path.is_file() {
                path.metadata().map_or(0, |m| m.len())
            } else {
                fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|f| f.metadata().ok())
                    .map(|m| m.len())
                    .sum()
            };
            ModelInfo {
                id: m.metadata.model_id,
                path: path.display().to_string(),
                spec_version: m.spec_version,
                display_name: m.metadata.display_name,
                min_runtime_version: m.min_runtime_version,
                compatible: compat.compatible,
                incompatibility_reason: compat.incompatibility_reason,
                required_capabilities: m.required_capabilities,
                license: m.metadata.license,
                lexicon_sha256_prefix: m
                    .lexicon
                    .map(|l| l.sha256.chars().take(12).collect())
                    .unwrap_or_default(),
                format_version: 2,
                checkpoint_sha256: m.checkpoint_sha256,
                step: m.step,
                size_bytes,
                active: i == active,
                valid: compat.compatible,
                source: if i == 0 { "bundled" } else { "user" }.into(),
                read_only: i == 0,
            }
        })
        .collect();
    Ok((models, id, dag, limit))
}
