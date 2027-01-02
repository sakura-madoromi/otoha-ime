//! `otohactl` 命令行入口、输出模式与机器可读信封渲染。
//!
//! 职责：定义顶级 `Cli` 参数结构体、`OutputMode` 与结果/进度/错误输出格式化函数，并将命令委派至 `dispatch`。
//! 边界：不直接处理具体子命令业务，仅负责参数解析与 stdout/stderr 输出契约。
//!
//! 许可证：GPL-3.0-or-later

mod args;
mod args_extra;
mod data;
mod dispatch;
mod engine;
mod packs;
mod service;
mod trace;
mod update;

pub use self::args::*;

use crate::{
    error::{CtlError, CtlResult},
    ipc,
};
use clap::Parser;
use otoha_protocol::types::UpdateProgressEvent;
use serde_json::{Value, json};
use std::io::{self, Write};

/// 命令行输出格式模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    /// 人类可读摘要或缩进 JSON。
    Human,
    /// 单行紧凑结构化 JSON。
    Json,
    /// NDJSON 流式进度事件与最终结果信封。
    JsonStream,
}

impl OutputMode {
    /// 返回当前是否处于机器可解析输出模式（`--json` 或 `--json-stream`）。
    pub fn is_machine(self) -> bool {
        matches!(self, Self::Json | Self::JsonStream)
    }
}

/// Otoha 音羽输入法统一命令行控制工具（直连离线 `otoha-runtime` 守护进程 + 控制面 `otoha-updater`）。
#[derive(Debug, Parser)]
#[command(
    name = "otohactl",
    version = env!("OTOHA_BUILD_VERSION"),
    about = "Otoha 音羽输入法命令行控制工具（直连离线 otoha-runtime 守护进程 + 控制面更新与安装器）"
)]
pub struct Cli {
    /// 输出单行结构化 JSON。
    #[arg(long, global = true)]
    pub json: bool,

    /// 输出 NDJSON 流式进度事件与最终结果。
    #[arg(long, global = true)]
    pub json_stream: bool,

    /// 覆盖默认本地 Unix Socket 路径。
    #[arg(long, visible_alias = "socket", global = true)]
    pub endpoint: Option<String>,

    /// 待执行的控制面子命令。
    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// 根据全局标志计算当前输出模式。
    pub fn output_mode(&self) -> OutputMode {
        if self.json_stream {
            OutputMode::JsonStream
        } else if self.json {
            OutputMode::Json
        } else {
            OutputMode::Human
        }
    }

    /// 解析生效的本地守护进程 Unix Socket 端点路径。
    pub fn resolved_endpoint(&self) -> String {
        self.endpoint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(ipc::default_endpoint)
    }
}

pub(crate) fn emit_progress(mode: OutputMode, ev: &UpdateProgressEvent) {
    match mode {
        OutputMode::JsonStream => {
            let line = json!({ "event": "progress", "data": ev });
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
        OutputMode::Human => {
            eprintln!("[{}/{}] {:.1}% {}", ev.kind, ev.stage, ev.percent, ev.message);
        }
        OutputMode::Json => {}
    }
}

pub(crate) fn emit_result(mode: OutputMode, value: &Value, human_summary: Option<&str>) {
    let mut out = io::stdout().lock();
    match mode {
        OutputMode::Json => {
            let _ = writeln!(out, "{value}");
        }
        OutputMode::JsonStream => {
            let line = json!({ "event": "result", "data": value });
            let _ = writeln!(out, "{line}");
        }
        OutputMode::Human => {
            if let Some(text) = human_summary {
                let _ = writeln!(out, "{text}");
            } else {
                let pretty =
                    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
                let _ = writeln!(out, "{pretty}");
            }
        }
    }
    let _ = out.flush();
}

/// 按当前输出模式打印结构化 [`CtlError`]（机器模式输出 JSON 到 stdout，人类模式输出到 stderr）。
pub fn emit_error(mode: OutputMode, err: &CtlError) {
    match mode {
        OutputMode::Json => {
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "{}", err.to_json_value());
            let _ = out.flush();
        }
        OutputMode::JsonStream => {
            let line = json!({
                "event": "error",
                "code": err.code.as_str(),
                "error": err.message,
            });
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
        OutputMode::Human => {
            eprintln!("错误 [{}]: {}", err.code.as_str(), err.message);
        }
    }
}

/// 执行解析后的 `otohactl` 命令行指令并返回结构化结果。
pub fn run_cli(cli: Cli) -> CtlResult<()> {
    dispatch::dispatch(cli)
}
