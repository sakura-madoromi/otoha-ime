//! 纯 Rust 零外链本地打字统计分享卡片生成器（SVG + `resvg` 2× PNG 光栅化 + 安全落盘）。
//!
//! 1:1 移植旧版 `apps/studio/src/utils/shareCardSvg.ts` 与 `commands.rs` 落盘校验逻辑：
//! - 支持横版 `1200×675`（2× PNG `2400×1350`）与竖版 `900×1200`（2× PNG `1800×2400`）；
//! - 支持极光暗夜（`dark`）与宣纸浅青（`light`）双主题；
//! - 条件切换第 4 格 KPI（`tab_cycles_total >= 5` 显示「Tab 整句救回」，否则显示「缓存命中率」）；
//! - 通过 `usvg` + `resvg` + `tiny-skia::Pixmap::encode_png` 纯 Rust 离屏光栅化，加载系统字体与内嵌 OFL 字体；
//! - 通过魔数校验 + `OpenOptions::create_new` 防覆盖/防符号链接安全写入 `~/Pictures/Otoha/`。

mod charts;
mod layouts;
mod palette;
mod raster;
mod svg;

pub use palette::{format_readable_model_name, sanitize_signature};
pub use raster::{
    MAX_SHARE_CARD_BYTES, PNG_MAGIC, rasterize_share_card_png, share_card_filename,
    validate_share_card_payload, write_unique_share_card,
};
pub use svg::{
    CARD_LANDSCAPE, CARD_PORTRAIT, ShareCardAspect, ShareCardDimensions, ShareCardOptions,
    ShareCardTheme, build_share_card_svg,
};
