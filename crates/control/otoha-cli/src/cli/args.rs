//! `otohactl` 全部子命令与参数结构体定义。
//!
//! 职责：作为 `otohactl` CLI 参数契约单一事实源，保持与 `tools/install.sh` 及历史调用方式 100% 兼容。
//! 边界：仅声明 Clap 参数枚举与字段，不包含任何业务逻辑或 I/O。
//!
//! 许可证：GPL-3.0-or-later

use clap::Subcommand;

pub use super::args_extra::*;

/// `otohactl` 顶级子命令枚举。
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// 单次聚合获取引擎、配置、模型、SAE 补丁、词库/规则包、方案、服务与更新状态快照。
    Snapshot {
        /// 是否仅组装托盘菜单所需的精简视图。
        #[arg(long)]
        tray: bool,
    },
    /// 查看本地 `otoha-runtime` 运行状态。
    Status,
    /// 一站式体检（推理引擎、OMP v2.0 模型、内嵌词库、平台前端与服务状态）。
    Doctor,
    /// 管理本地 `otoha-runtime` 后台服务与平台托管单元。
    Service {
        /// 具体服务操作子命令。
        #[command(subcommand)]
        action: ServiceCmd,
    },
    /// 管理本地与在线 OMP v2.0 模型及每模型稀疏 JumpReLU SAE 特征补丁。
    Model {
        /// 具体模型操作子命令。
        #[command(subcommand)]
        action: ModelCmd,
    },
    /// 管理本地与官方在线 `.olp` 扩展词库包。
    Lexicon {
        /// 具体词库包操作子命令。
        #[command(subcommand)]
        action: LexiconCmd,
    },
    /// 管理本地与官方在线 `.orp` 可编程规则包。
    Rule {
        /// 具体规则包操作子命令。
        #[command(subcommand)]
        action: RuleCmd,
    },
    /// 读写主配置 `config.json`。
    Config {
        /// 具体配置读写子命令。
        #[command(subcommand)]
        action: ConfigCmd,
    },
    /// 查看或切换全拼/双拼输入方案及自定义双拼键位。
    Scheme {
        /// 具体输入方案子命令。
        #[command(subcommand)]
        action: SchemeCmd,
    },
    /// 管理用户自定义短语表。
    Phrases {
        /// 具体短语管理子命令。
        #[command(subcommand)]
        action: PhrasesCmd,
    },
    /// 查询、导出或清空本地零明文打字统计。
    Stats {
        /// 具体统计子命令。
        #[command(subcommand)]
        action: StatsCmd,
    },
    /// 查看或切换严格无痕隐私模式（ZDR）。
    Privacy {
        /// 具体隐私模式子命令。
        #[command(subcommand)]
        action: PrivacyCmd,
    },
    /// 管理本地用户输入习惯学习记录。
    Learning {
        /// 具体习惯学习子命令。
        #[command(subcommand)]
        action: LearningCmd,
    },
    /// 管理本地 OpenPGP 加密输入诊断语料采集。
    Trace {
        /// 具体加密诊断追踪子命令。
        #[command(subcommand)]
        action: TraceCmd,
    },
    /// 管理在线更新目录、公告、程序升级包与可选匿名遥测。
    Update {
        /// 具体更新子命令。
        #[command(subcommand)]
        action: UpdateCmd,
    },
    /// 统一部署或原子升级 Linux 便携程序包（供 `install.sh`、`otohactl` 与 Otoha Studio 共用）。
    #[command(visible_alias = "install-bundle")]
    ApplyBundle {
        /// 待部署的 `.tar.gz` 便携压缩包路径。
        #[arg(long)]
        archive: Option<std::path::PathBuf>,
        /// 已安全解压的暂存目录（用于新版自举委托）。
        #[arg(long, hide = true)]
        staged_dir: Option<std::path::PathBuf>,
        /// 目标发布版本号（如 `0.5.0`）。
        #[arg(long)]
        version: String,
        /// 可选：强制校验归档 SHA-256（64 位十六进制）。
        #[arg(long)]
        sha256: Option<String>,
        /// 可选：强制校验归档字节大小。
        #[arg(long)]
        size_bytes: Option<u64>,
        /// 插件安装模式：`auto` | `system` | `user`。
        #[arg(long, default_value = "auto")]
        mode: String,
        /// GUI 桌面会话模式（系统插件提权优先调用 `pkexec`）。
        #[arg(long)]
        gui: bool,
        /// 首次安装或覆盖重装引导模式。
        #[arg(long)]
        bootstrap: bool,
        /// 升级完成后自动拉起新版 Otoha Studio。
        #[arg(long)]
        relaunch_studio: bool,
        /// 跳过后台守护进程重启与健康检查。
        #[arg(long)]
        skip_service_restart: bool,
        /// 覆盖命令软链暴露目录（默认 `~/.local/bin`）。
        #[arg(long)]
        bin_dir: Option<std::path::PathBuf>,
    },
}

/// 后台服务与前端托管子命令。
#[derive(Debug, Subcommand)]
pub enum ServiceCmd {
    /// 确保 `otoha-runtime` 在线（离线时按上限自动拉起并重试）。
    Ensure {
        /// 失败时不触发桌面弹窗通知。
        #[arg(long)]
        quiet: bool,
    },
    /// 启动 `otoha-runtime`。
    Start,
    /// 平滑停止 `otoha-runtime`。
    Stop,
    /// 平滑重启 `otoha-runtime`。
    Restart,
    /// 查看本地服务托管状态。
    Status,
    /// 安装并启用用户级后台服务单元。
    Install,
    /// 停用并清理用户级后台服务单元。
    Uninstall,
    /// 安全重载或冷重启平台输入法前端。
    ReloadFrontend {
        /// `.so` 插件变更时执行安全冷重启。
        #[arg(long)]
        restart: bool,
    },
}

/// 模型与 SAE 补丁管理子命令。
#[derive(Debug, Subcommand)]
pub enum ModelCmd {
    /// 列出本地已安装模型。
    List,
    /// 列出已验签在线目录中的官方模型。
    Remote,
    /// 导入本地 `.omp` 模型包或目录。
    Import {
        /// 本地 `.omp` 文件或解压目录路径。
        path: String,
        /// 导入完成后立即热切换启用。
        #[arg(long)]
        switch: bool,
    },
    /// 从签名目录下载指定模型（省略 `model_id` 取官方首选）并导入。
    Install {
        /// 可选目标模型 ID。
        model_id: Option<String>,
        /// 仅下载导入，不自动切换活跃模型。
        #[arg(long)]
        no_switch: bool,
    },
    /// 热切换活跃模型。
    Switch {
        /// 目标模型 ID。
        model_id: String,
    },
    /// 回滚至上次自动更新前的上一版本模型。
    Rollback,
    /// 解除手动模型钉选，恢复跟随官方首选。
    Unpin,
    /// 管理每 OMP v2.0 模型专属稀疏 JumpReLU SAE 特征补丁。
    Patch {
        /// SAE 补丁操作子命令。
        #[command(subcommand)]
        action: ModelPatchCmd,
    },
}

/// Per-OMP SAE 特征补丁操作子命令。
#[derive(Debug, Subcommand)]
pub enum ModelPatchCmd {
    /// 列出已安装的 SAE 特征补丁。
    List {
        /// 仅列出指定 OMP 模型的补丁；省略则返回全部已安装模型。
        #[arg(long)]
        model: Option<String>,
    },
    /// 校验并导入 `.sae_patch.safetensors` 到对应 OMP 模型的受管目录。
    Import {
        /// 源 `.sae_patch.safetensors` 文件路径。
        path: String,
        /// 目标 OMP 模型 ID（省略时自动按 `checkpoint_sha256` 匹配）。
        #[arg(long)]
        model: Option<String>,
        /// 仅导入暂不激活。
        #[arg(long)]
        no_activate: bool,
    },
    /// 为指定模型热激活某条 SAE 补丁。
    Use {
        /// 目标补丁 ID（或 `__embedded__`）。
        patch_id: String,
        /// 目标 OMP 模型 ID（省略时使用当前活跃模型）。
        #[arg(long)]
        model: Option<String>,
    },
    /// 停用指定模型的 SAE 特征补丁。
    Disable {
        /// 目标 OMP 模型 ID（省略时使用当前活跃模型）。
        #[arg(long)]
        model: Option<String>,
    },
    /// 删除指定模型的一条外部 SAE 补丁。
    Remove {
        /// 待删除外部补丁 ID。
        patch_id: String,
        /// 目标 OMP 模型 ID（省略时使用当前活跃模型）。
        #[arg(long)]
        model: Option<String>,
    },
}

/// 扩展词库包（OLP）操作子命令。
#[derive(Debug, Subcommand)]
pub enum LexiconCmd {
    /// 列出本地已安装扩展词库包。
    List,
    /// 列出在线目录中的官方扩展词库包。
    Remote,
    /// 导入本地 `.olp` 词库包或目录。
    Import {
        /// 本地 `.olp` 路径。
        path: String,
        /// 仅导入不自动启用。
        #[arg(long)]
        no_enable: bool,
    },
    /// 从签名目录下载并安装指定官方 `.olp` 词库包。
    Install {
        /// 目标词库包 ID。
        lexicon_id: String,
        /// 仅安装不自动启用。
        #[arg(long)]
        no_enable: bool,
    },
    /// 卸载指定扩展词库包。
    Remove {
        /// 目标词库包 ID。
        lexicon_id: String,
    },
}

/// 规则包（ORP）操作子命令。
#[derive(Debug, Subcommand)]
pub enum RuleCmd {
    /// 列出本地已安装规则包。
    List,
    /// 列出在线目录中的官方规则包。
    Remote,
    /// 导入本地 `.orp` 规则包或目录。
    Import {
        /// 本地 `.orp` 路径。
        path: String,
        /// 仅导入不自动启用。
        #[arg(long)]
        no_enable: bool,
    },
    /// 从签名目录下载并安装指定官方 `.orp` 规则包。
    Install {
        /// 目标规则包 ID。
        rule_id: String,
        /// 仅安装不自动启用。
        #[arg(long)]
        no_enable: bool,
    },
    /// 卸载指定规则包。
    Remove {
        /// 目标规则包 ID。
        rule_id: String,
    },
}
