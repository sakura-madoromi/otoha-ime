//! 分享卡片纯 Rust 2× PNG 光栅化（`usvg` + `resvg` + `tiny-skia`）与安全落盘。

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};

use super::svg::ShareCardAspect;

/// 分享卡片单文件最大允许体积（8 MiB）。
pub const MAX_SHARE_CARD_BYTES: usize = 8 * 1024 * 1024;

/// PNG 文件头 8 字节魔数。
pub const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

struct CachedFontDb {
    db: Arc<usvg::fontdb::Database>,
    default_sans: String,
}

static SYSTEM_FONT_DB: OnceLock<CachedFontDb> = OnceLock::new();

fn cached_font_db() -> &'static CachedFontDb {
    SYSTEM_FONT_DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        for font_bytes in otoha_fluent_widgets::foundation::fonts::embedded_ofl_fonts() {
            db.load_font_data(font_bytes.into_owned());
        }

        let preferred_sans = [
            "HarmonyOS Sans SC",
            "Geist",
            "PingFang SC",
            "MiSans",
            "Noto Sans CJK SC",
            "Source Han Sans SC",
            "Microsoft YaHei",
            "DejaVu Sans",
        ];
        let preferred_mono = [
            "Geist Mono",
            "JetBrains Mono",
            "Fira Code",
            "Cascadia Code",
            "DejaVu Sans Mono",
        ];

        let has_family = |name: &str| {
            db.faces()
                .any(|face| face.families.iter().any(|(fam, _)| fam.eq_ignore_ascii_case(name)))
        };

        let chosen_sans = preferred_sans
            .iter()
            .copied()
            .find(|name| has_family(name))
            .unwrap_or("sans-serif")
            .to_owned();
        let chosen_mono = preferred_mono
            .iter()
            .copied()
            .find(|name| has_family(name))
            .map(str::to_owned);
        if chosen_sans != "sans-serif" {
            db.set_sans_serif_family(chosen_sans.clone());
        }
        if let Some(mono) = chosen_mono {
            db.set_monospace_family(mono);
        }

        CachedFontDb {
            db: Arc::new(db),
            default_sans: chosen_sans,
        }
    })
}

/// 将自包含 SVG 字符串按指定倍率（常用 `1.0` 预览、`2.0` 高清导出）光栅化为 PNG 字节流。
pub fn rasterize_share_card_png(svg: &str, scale: f32) -> Result<Vec<u8>> {
    if !scale.is_finite() || !(0.25..=4.0).contains(&scale) {
        bail!("光栅化倍率超出允许范围（0.25..=4.0）: {scale}");
    }
    let fonts = cached_font_db();
    let mut opts = usvg::Options {
        fontdb: Arc::clone(&fonts.db),
        font_family: fonts.default_sans.clone(),
        ..usvg::Options::default()
    };
    opts.languages = vec!["zh-CN".to_owned(), "zh".to_owned(), "en".to_owned()];

    let tree = usvg::Tree::from_str(svg, &opts).context("解析分享卡片 SVG 失败")?;
    let size = tree.size();
    let width = ((size.width() * scale).round() as u32).max(1);
    let height = ((size.height() * scale).round() as u32).max(1);

    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| anyhow!("分配 {width}×{height} 离屏像素缓冲失败"))?;
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    pixmap.encode_png().context("编码分享卡片 PNG 失败")
}

/// 生成标准导出文件名：`otoha-stats-{range}-{16x9|3x4}-{YYYYMMDD}.{ext}`。
pub fn share_card_filename(range: &str, aspect: ShareCardAspect, ext: &str) -> String {
    let clean_range: String = range
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let r = if clean_range.is_empty() { "7d" } else { clean_range.as_str() };
    let clean_ext = if ext.eq_ignore_ascii_case("svg") { "svg" } else { "png" };
    let (y, m, d) = today_utc_ymd();
    format!("otoha-stats-{r}-{}-{y:04}{m:02}{d:02}.{clean_ext}", aspect.ratio_tag())
}

/// 严格校验导出分享卡片文件名与字节载荷（对齐 `commands.rs:955-985`）。
pub fn validate_share_card_payload(filename: &str, bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_SHARE_CARD_BYTES {
        bail!("分享卡片体积超出允许范围（需在 1 B 至 8 MiB 之间）");
    }
    if filename.len() < 5
        || filename.len() > 120
        || filename.starts_with('.')
        || filename.contains("..")
        || !filename
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        bail!("分享卡片文件名包含非法字符");
    }
    if filename.ends_with(".png") {
        if !bytes.starts_with(PNG_MAGIC) {
            bail!("PNG 文件头校验失败");
        }
    } else if filename.ends_with(".svg") {
        let text = std::str::from_utf8(bytes).map_err(|_| anyhow!("SVG 内容不是合法 UTF-8"))?;
        if !text.trim_start().starts_with("<svg") {
            bail!("SVG 文件头校验失败");
        }
    } else {
        bail!("仅允许导出 .png 或 .svg 分享卡片");
    }
    Ok(())
}

/// 以防覆盖、防符号链接劫持的 `create_new(true)` 原子方式写入唯一分享卡片文件。
pub fn write_unique_share_card(dir: &Path, filename: &str, bytes: &[u8]) -> Result<PathBuf> {
    validate_share_card_payload(filename, bytes)?;
    fs::create_dir_all(dir)
        .with_context(|| format!("创建分享卡片目录失败: {}", dir.display()))?;

    let (stem, ext) = filename
        .rsplit_once('.')
        .ok_or_else(|| anyhow!("缺少文件扩展名"))?;

    for idx in 1u32..=999 {
        let cand_name = if idx == 1 {
            filename.to_owned()
        } else {
            format!("{stem}-{idx}.{ext}")
        };
        let target = dir.join(&cand_name);
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    let _ = fs::remove_file(&target);
                    return Err(err).context("写入分享卡片文件失败");
                }
                return Ok(target);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err).context("创建分享卡片文件失败"),
        }
    }
    bail!("目标目录同名分享卡片数量过多，请清理后重试");
}

fn today_utc_ymd() -> (i64, u64, u64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m, d)
}
