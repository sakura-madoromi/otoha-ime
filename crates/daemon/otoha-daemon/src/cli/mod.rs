//! 命令行子命令入口与参数分发层。
//!
//! 对外聚焦核心引擎原语（`serve` / `infer` / `check` / `import` / `unpack-omp` / `shutdown`）；
//! 日常管理、模型下载切换、SAE 补丁管理、诊断与更新请使用 `otohactl`。
//!
//! 许可证：GPL-3.0-or-later

mod check;
mod compose_eval;
mod import;
mod infer;
mod olp;
mod rpc;

use crate::{BUILD_VERSION, daemon, transport};
use anyhow::{Result, ensure};
use std::path::PathBuf;

const USAGE: &str = "用法: otoha-runtime serve|infer [--sae-patch <PATH>]|compose-eval <MODEL> [--profile default|neural-clean] [--scheme full_pinyin|flypy] [--sae-patch <PATH>] [--olp <PATH>] [--orp <DIR>] [--no-cache]|check|pack-olp|check-olp|import|unpack-omp|shutdown|--version ...";

/// 解析进程命令行参数并分发至对应子命令。
pub fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    ensure!(args.len() >= 2, "{USAGE}");

    if matches!(args[1].as_str(), "--version" | "-V" | "version") {
        println!("otoha-runtime {BUILD_VERSION}");
        return Ok(());
    }

    if rpc::try_dispatch(&args)? {
        return Ok(());
    }

    ensure!(args.len() >= 3, "缺少 MODEL_DIR / MODEL.omp 或 --auto 参数");
    match args[1].as_str() {
        "check" => check::run(&PathBuf::from(&args[2])),
        "pack-olp" => {
            ensure!(
                args.len() == 5,
                "用法: otoha-runtime pack-olp <INPUT.jsonl> <MANIFEST_TEMPLATE.json> <OUT_DIR>"
            );
            olp::run_pack(
                &PathBuf::from(&args[2]),
                &PathBuf::from(&args[3]),
                &PathBuf::from(&args[4]),
            )
        }
        "check-olp" => {
            let target = PathBuf::from(&args[2]);
            let mut queries = Vec::new();
            let mut idx = 3usize;
            while idx < args.len() {
                match args[idx].as_str() {
                    "--query" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--query 缺少空格分隔的拼音参数");
                        queries.push(args[idx].clone());
                    }
                    other => anyhow::bail!("未知参数 `{other}`；用法: otoha-runtime check-olp <PACK.olp|DIR> [--query \"ni hao\"]"),
                }
                idx += 1;
            }
            olp::run_check(&target, &queries)
        }
        "import" => import::run(&PathBuf::from(&args[2]), args.get(3).map(String::as_str)),
        "unpack-omp" => {
            ensure!(
                args.len() == 4,
                "用法: otoha-runtime unpack-omp <MODEL.omp> <DEST_DIR>"
            );
            import::run_unpack_omp(&PathBuf::from(&args[2]), &PathBuf::from(&args[3]))
        }
        "infer" => {
            let mut model_arg: Option<PathBuf> = None;
            let mut sae_patch_arg: Option<PathBuf> = None;
            let mut threads: usize = 1;
            let mut compact = false;
            let mut idx = 2usize;
            while idx < args.len() {
                match args[idx].as_str() {
                    "--sae-patch" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--sae-patch 缺少文件路径参数");
                        sae_patch_arg = Some(PathBuf::from(&args[idx]));
                    }
                    other if other.starts_with("--sae-patch=") => {
                        let p = other.trim_start_matches("--sae-patch=");
                        ensure!(!p.is_empty(), "--sae-patch 缺少文件路径参数");
                        sae_patch_arg = Some(PathBuf::from(p));
                    }
                    "--threads" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--threads 缺少正整数参数");
                        threads = args[idx]
                            .parse::<usize>()
                            .map_err(|_| anyhow::anyhow!("--threads 参数非法：`{}`", args[idx]))?;
                        ensure!(threads >= 1, "--threads 必须 >= 1");
                    }
                    other if other.starts_with("--threads=") => {
                        let raw = other.trim_start_matches("--threads=");
                        threads = raw
                            .parse::<usize>()
                            .map_err(|_| anyhow::anyhow!("--threads 参数非法：`{raw}`"))?;
                        ensure!(threads >= 1, "--threads 必须 >= 1");
                    }
                    "--compact" => {
                        compact = true;
                    }
                    other => {
                        ensure!(
                            model_arg.is_none(),
                            "多余的位置参数 `{other}`；用法: otoha-runtime infer <MODEL_DIR|MODEL.omp> [--sae-patch <PATH>] [--threads <N>] [--compact]"
                        );
                        model_arg = Some(PathBuf::from(other));
                    }
                }
                idx += 1;
            }
            let model_path = model_arg
                .ok_or_else(|| anyhow::anyhow!("用法: otoha-runtime infer <MODEL_DIR|MODEL.omp> [--sae-patch <PATH>] [--threads <N>] [--compact]"))?;
            infer::run(&model_path, sae_patch_arg.as_deref(), threads, compact)
        }
        "compose-eval" => {
            let mut model_arg: Option<PathBuf> = None;
            let mut profile = compose_eval::EvalProfile::Default;
            let mut default_scheme = "full_pinyin".to_owned();
            let mut sae_patch: Option<PathBuf> = None;
            let mut olp_paths: Vec<PathBuf> = Vec::new();
            let mut orp_paths: Vec<PathBuf> = Vec::new();
            let mut no_cache = false;
            let mut idx = 2usize;
            while idx < args.len() {
                match args[idx].as_str() {
                    "--profile" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--profile 缺少参数（default|neural-clean）");
                        profile = compose_eval::EvalProfile::parse(&args[idx])?;
                    }
                    other if other.starts_with("--profile=") => {
                        profile = compose_eval::EvalProfile::parse(other.trim_start_matches("--profile="))?;
                    }
                    "--scheme" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--scheme 缺少输入方案参数");
                        default_scheme = args[idx].clone();
                    }
                    other if other.starts_with("--scheme=") => {
                        default_scheme = other.trim_start_matches("--scheme=").to_owned();
                    }
                    "--sae-patch" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--sae-patch 缺少文件路径参数");
                        sae_patch = Some(PathBuf::from(&args[idx]));
                    }
                    other if other.starts_with("--sae-patch=") => {
                        let p = other.trim_start_matches("--sae-patch=");
                        ensure!(!p.is_empty(), "--sae-patch 缺少文件路径参数");
                        sae_patch = Some(PathBuf::from(p));
                    }
                    "--olp" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--olp 缺少 OLP 路径参数");
                        olp_paths.push(PathBuf::from(&args[idx]));
                    }
                    other if other.starts_with("--olp=") => {
                        let p = other.trim_start_matches("--olp=");
                        ensure!(!p.is_empty(), "--olp 缺少 OLP 路径参数");
                        olp_paths.push(PathBuf::from(p));
                    }
                    "--orp" => {
                        idx += 1;
                        ensure!(idx < args.len(), "--orp 缺少 ORP 目录参数");
                        orp_paths.push(PathBuf::from(&args[idx]));
                    }
                    other if other.starts_with("--orp=") => {
                        let p = other.trim_start_matches("--orp=");
                        ensure!(!p.is_empty(), "--orp 缺少 ORP 目录参数");
                        orp_paths.push(PathBuf::from(p));
                    }
                    "--no-cache" => {
                        no_cache = true;
                    }
                    other => {
                        ensure!(
                            model_arg.is_none(),
                            "多余的位置参数 `{other}`；用法: otoha-runtime compose-eval <MODEL_DIR|MODEL.omp> [--profile default|neural-clean] [--scheme full_pinyin|flypy] [--sae-patch <PATH>] [--olp <PATH>] [--orp <DIR>] [--no-cache]"
                        );
                        model_arg = Some(PathBuf::from(other));
                    }
                }
                idx += 1;
            }
            let model_path = model_arg.ok_or_else(|| {
                anyhow::anyhow!("用法: otoha-runtime compose-eval <MODEL_DIR|MODEL.omp> [--profile default|neural-clean] [--scheme full_pinyin|flypy]")
            })?;
            compose_eval::run(&compose_eval::ComposeEvalArgs {
                model_path,
                profile,
                default_scheme,
                sae_patch,
                olp_paths,
                orp_paths,
                no_cache,
            })
        }
        "serve" => {
            ensure!(
                args.len() == 3 || args.len() == 4,
                "用法: otoha-runtime serve (--auto | MODEL_DIR | MODEL.omp) [ENDPOINT]"
            );
            let endpoint = args
                .get(3)
                .cloned()
                .unwrap_or_else(transport::default_endpoint);
            daemon::serve(&args[2], endpoint)
        }
        _ => anyhow::bail!("未知子命令 `{}`；{USAGE}", args[1]),
    }
}
