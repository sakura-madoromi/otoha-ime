//! 便携升级归档安全解压、路径清洗与流式 SHA-256 校验模块。
//!
//! 职责：提供防路径穿越、防符号链接逃逸与防解压炸弹的 `.tar.gz` 流式安全解压及单根解包工具。
//! 核心不变量：严格校验归档条目上限、单文件上限与解压总字节上限，拒绝任何绝对路径或越界符号链接。
//!
//! 许可证：GPL-3.0-or-later

use anyhow::{Context, Result, bail, ensure};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};
use tar::{Archive, EntryType};

const MAX_ARCHIVE_ENTRIES: usize = 2048;
const MAX_SINGLE_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED_BYTES: u64 = 384 * 1024 * 1024;

pub(crate) fn validate_release_version(version: &str) -> Result<()> {
    ensure!(
        !version.is_empty()
            && version.len() <= 64
            && !version.starts_with('.')
            && version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')),
        "版本号包含非法字符：{version}"
    );
    Ok(())
}

fn sanitize_rel_path(path: &Path) -> Result<PathBuf> {
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                ensure!(
                    !s.is_empty() && !s.contains('\\'),
                    "归档内包含非法文件名：{s}"
                );
                clean.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("归档内检测到非法路径穿越：{}", path.display());
            }
        }
    }
    Ok(clean)
}

fn ensure_no_symlink_ancestors(dest_dir: &Path, rel: &Path, check_leaf: bool) -> Result<()> {
    let comps: Vec<_> = rel.components().collect();
    let limit = if check_leaf {
        comps.len()
    } else {
        comps.len().saturating_sub(1)
    };
    let mut cur = dest_dir.to_path_buf();
    for comp in comps.into_iter().take(limit) {
        cur.push(comp);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            ensure!(
                !meta.file_type().is_symlink(),
                "升级归档路径穿越已有符号链接：{}",
                rel.display()
            );
        }
    }
    Ok(())
}

/// 流式安全解压 `.tar.gz` 到目录 `dest_dir`，拒绝路径穿越、解压炸弹与越界符号链接。
///
/// `allow_rel_symlinks` 为 `false` 时拒绝所有符号链接条目；为 `true` 时仅允许指向 `dest_dir` 内部的相对链接。
pub fn safe_extract_tar_gz(
    archive_path: &Path,
    dest_dir: &Path,
    allow_rel_symlinks: bool,
) -> Result<()> {
    ensure!(
        archive_path.is_file(),
        "升级归档文件不存在：{}",
        archive_path.display()
    );
    fs::create_dir_all(dest_dir)?;

    let file = File::open(archive_path)
        .with_context(|| format!("无法打开升级归档：{}", archive_path.display()))?;
    let gz = GzDecoder::new(BufReader::new(file));
    let mut archive = Archive::new(gz);

    let mut entry_count: usize = 0;
    let mut total_bytes: u64 = 0;

    for entry_res in archive.entries().context("读取升级归档条目失败")? {
        let mut entry = entry_res.context("解析升级归档条目失败")?;
        entry_count += 1;
        ensure!(
            entry_count <= MAX_ARCHIVE_ENTRIES,
            "升级归档条目数超过安全上限（最多 {MAX_ARCHIVE_ENTRIES} 项）"
        );

        let etype = entry.header().entry_type();
        let raw_path = entry.path().context("读取归档条目路径失败")?.into_owned();
        let rel = sanitize_rel_path(&raw_path)?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dest_dir.join(&rel);

        match etype {
            EntryType::Directory => {
                ensure_no_symlink_ancestors(dest_dir, &rel, true)?;
                fs::create_dir_all(&target)?;
            }
            EntryType::Regular => {
                ensure_no_symlink_ancestors(dest_dir, &rel, true)?;
                let declared_size = entry.size();
                ensure!(
                    declared_size <= MAX_SINGLE_FILE_BYTES,
                    "升级归档单文件体积超限：{} ({declared_size} 字节)",
                    rel.display()
                );
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)
                    .with_context(|| format!("创建解压文件失败：{}", target.display()))?;
                let remaining = MAX_TOTAL_UNCOMPRESSED_BYTES.saturating_sub(total_bytes);
                let cap = remaining.min(MAX_SINGLE_FILE_BYTES);
                let mut limited = (&mut entry).take(cap.saturating_add(1));
                let written = io::copy(&mut limited, &mut out_file)?;
                ensure!(
                    written <= cap,
                    "升级归档解压总体积超过安全上限（最多 {} MiB）",
                    MAX_TOTAL_UNCOMPRESSED_BYTES / (1024 * 1024)
                );
                total_bytes = total_bytes.saturating_add(written);
                if let Ok(mode) = entry.header().mode() {
                    let safe_mode = mode & 0o777;
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(safe_mode));
                }
            }
            EntryType::Symlink if allow_rel_symlinks => {
                ensure_no_symlink_ancestors(dest_dir, &rel, false)?;
                ensure!(
                    fs::symlink_metadata(&target).is_err(),
                    "升级归档重复写入符号链接路径：{}",
                    rel.display()
                );
                let link_target = entry
                    .link_name()
                    .context("读取符号链接目标失败")?
                    .context("符号链接目标为空")?
                    .into_owned();
                ensure!(
                    !link_target.is_absolute(),
                    "升级归档拒绝绝对路径符号链接：{}",
                    link_target.display()
                );
                let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
                let mut depth: i32 = parent_rel
                    .components()
                    .filter(|c| matches!(c, Component::Normal(_)))
                    .count() as i32;
                for c in link_target.components() {
                    match c {
                        Component::Normal(_) => depth += 1,
                        Component::CurDir => {}
                        Component::ParentDir => {
                            depth -= 1;
                            ensure!(
                                depth >= 0,
                                "升级归档符号链接越界：{} -> {}",
                                rel.display(),
                                link_target.display()
                            );
                        }
                        Component::RootDir | Component::Prefix(_) => {
                            bail!("升级归档符号链接非法：{}", link_target.display());
                        }
                    }
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                std::os::unix::fs::symlink(&link_target, &target)?;
            }
            other => {
                bail!(
                    "升级归档包含不支持的条目类型：{other:?}（{}）",
                    rel.display()
                );
            }
        }
    }

    Ok(())
}

pub(crate) fn unwrap_single_root_if_needed(dir: &Path, anchor_rel: &str) -> Result<()> {
    if dir.join(anchor_rel).exists() {
        return Ok(());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        entries.push(item?.path());
    }
    if entries.len() == 1 && entries[0].is_dir() && entries[0].join(anchor_rel).exists() {
        let inner = entries.pop().unwrap();
        let tmp_inner = dir.join(format!(".otoha-unwrap-stage-{}", uuid::Uuid::new_v4()));
        fs::rename(&inner, &tmp_inner)?;
        for child in fs::read_dir(&tmp_inner)? {
            let src = child?.path();
            let name = src.file_name().context("无效子条目名")?;
            fs::rename(&src, dir.join(name))?;
        }
        fs::remove_dir_all(&tmp_inner)?;
    }
    Ok(())
}

pub(crate) fn sha256_file_hex(path: &Path) -> Result<(String, u64)> {
    let f = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, f);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((format!("{:x}", hasher.finalize()), total))
}

pub(crate) fn verify_archive_if_requested(
    archive: &Path,
    expected_sha256: Option<&str>,
    expected_size: Option<u64>,
) -> Result<()> {
    if expected_sha256.is_none() && expected_size.is_none() {
        return Ok(());
    }
    let (actual_sha, actual_size) = sha256_file_hex(archive)
        .with_context(|| format!("计算升级包哈希失败：{}", archive.display()))?;
    if let Some(size) = expected_size {
        ensure!(
            actual_size == size,
            "升级包字节长度不匹配：预期 {size}，实际 {actual_size}"
        );
    }
    if let Some(sha) = expected_sha256 {
        let expect = sha.trim().to_ascii_lowercase();
        ensure!(
            actual_sha == expect,
            "升级包 SHA-256 校验失败：预期 {expect}，实际 {actual_sha}"
        );
    }
    Ok(())
}
