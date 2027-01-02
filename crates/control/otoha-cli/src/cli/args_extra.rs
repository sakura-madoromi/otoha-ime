//! `otohactl` 配置、方案、短语、统计、隐私、学习、诊断追踪与在线更新子命令参数定义。
//!
//! 职责：承载 `args.rs` 拆分出的配置、本地数据与在线更新 Clap 参数枚举，保持全部子命令与标志兼容。
//! 边界：纯参数结构定义，不包含任何业务调度或 I/O 逻辑。
//!
//! 许可证：GPL-3.0-or-later

use clap::Subcommand;

/// 主配置读写子命令。
#[derive(Debug, Subcommand)]
pub enum ConfigCmd {
    /// 读取完整配置或指定字段。
    Get {
        /// 可选顶层配置键名。
        key: Option<String>,
    },
    /// 设置单个配置字段（自动尝试按 JSON 解析值，失败回退字符串）。
    Set {
        /// 目标配置键名。
        key: String,
        /// 目标值。
        value: String,
    },
    /// 从标准输入应用 JSON 配置补丁。
    Patch {
        /// 确认从标准输入读取 JSON 补丁。
        #[arg(long)]
        stdin: bool,
    },
}

/// 输入方案与自定义双拼键位子命令。
#[derive(Debug, Subcommand)]
pub enum SchemeCmd {
    /// 列出全部可用全拼与双拼方案。
    List,
    /// 切换当前激活输入方案。
    Use {
        /// 目标方案 ID（如 `full_pinyin` / `flypy`）。
        scheme_id: String,
    },
    /// 读写自定义双拼键位表。
    Keymap {
        /// 键位读写操作。
        #[command(subcommand)]
        action: KeymapCmd,
    },
}

/// 自定义双拼键位读写操作。
#[derive(Debug, Subcommand)]
pub enum KeymapCmd {
    /// 读取当前自定义双拼键位定义。
    Get,
    /// 从标准输入写入自定义双拼键位 JSON。
    Set {
        /// 确认从标准输入读取键位 JSON。
        #[arg(long)]
        stdin: bool,
    },
}

/// 用户自定义短语管理子命令。
#[derive(Debug, Subcommand)]
pub enum PhrasesCmd {
    /// 列出全部用户自定义短语。
    List,
    /// 从标准输入全量替换短语 JSON 数组。
    Save {
        /// 确认从标准输入读取短语 JSON 数组。
        #[arg(long)]
        stdin: bool,
    },
    /// 从标准输入导入纯文本短语表。
    Import {
        /// 确认从标准输入读取文本。
        #[arg(long)]
        stdin: bool,
        /// 是否与现有短语合并（默认覆盖）。
        #[arg(long)]
        merge: bool,
    },
}

/// 零明文打字统计子命令。
#[derive(Debug, Subcommand)]
pub enum StatsCmd {
    /// 查看指定时间范围的统计摘要。
    Show {
        /// 时间范围（如 `today` / `7d` / `30d` / `all`）。
        #[arg(long, default_value = "today")]
        range: String,
    },
    /// 导出统计报表。
    Export {
        /// 时间范围。
        #[arg(long, default_value = "today")]
        range: String,
        /// 导出格式（`json` 或 `csv`）。
        #[arg(long, default_value = "json")]
        format: String,
    },
    /// 清空全部本地统计数据。
    Reset,
}

/// 严格无痕隐私模式（ZDR）子命令。
#[derive(Debug, Subcommand)]
pub enum PrivacyCmd {
    /// 查看隐私模式与学习库状态。
    Status,
    /// 开启全局严格无痕隐私模式。
    On,
    /// 关闭全局隐私模式。
    Off,
}

/// 用户输入习惯学习管理子命令。
#[derive(Debug, Subcommand)]
pub enum LearningCmd {
    /// 查看习惯学习运行态。
    Status,
    /// 启用用户输入习惯学习。
    Enable,
    /// 停用用户输入习惯学习。
    Disable,
    /// 分页查询已学习词条。
    List {
        /// 可选筛选关键词。
        #[arg(long)]
        query: Option<String>,
        /// 每页返回上限。
        #[arg(long, default_value_t = 100)]
        limit: usize,
        /// 分页偏移量。
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// 原地遗忘单条自学习词条。
    Forget {
        /// 规范拼音键。
        pinyin_key: String,
        /// 目标词条文本。
        word: String,
    },
    /// 物理清除全部学习记录。
    Clear {
        /// 同时清空本地零明文统计库。
        #[arg(long)]
        include_stats: bool,
        /// 确认不可逆清除操作。
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// 管理按应用记忆的初始中英文模式。
    AppModes {
        /// 应用模式子命令。
        #[command(subcommand)]
        action: AppModeCmd,
    },
}

/// 应用初始中英文模式管理子命令。
#[derive(Debug, Subcommand)]
pub enum AppModeCmd {
    /// 列出全部已观测或钉选的应用模式摘要。
    List,
    /// 钉选指定应用的初始模式（`auto` | `zh` | `en`）。
    Set {
        /// 应用标识。
        app: String,
        /// 目标初始模式。
        mode: String,
    },
    /// 重置单个或全部应用的自动学习记录。
    Reset {
        /// 可选应用标识（省略则重置全部）。
        app: Option<String>,
    },
}

/// 本地 OpenPGP 加密输入诊断语料采集子命令。
#[derive(Debug, Subcommand)]
pub enum TraceCmd {
    /// 查看加密诊断采集运行态与磁盘占用。
    Status,
    /// 离线校验 OpenPGP 接收方公钥。
    ValidateKey {
        /// 公钥文件路径。
        #[arg(long)]
        file: Option<String>,
        /// 从标准输入读取公钥。
        #[arg(long)]
        stdin: bool,
    },
    /// 使用指定公钥文件启用加密诊断采集。
    Enable {
        /// OpenPGP 公钥文件路径。
        #[arg(long)]
        pubkey_file: String,
    },
    /// 关闭加密诊断采集。
    Disable {
        /// 关闭时直接丢弃内存中尚未落盘的缓冲。
        #[arg(long)]
        discard_buffer: bool,
    },
    /// 立即加密落盘当前内存诊断缓冲。
    Flush,
    /// 物理删除全部加密诊断密文文件。
    Clear {
        /// 确认不可逆删除操作。
        #[arg(long)]
        yes: bool,
    },
}

/// 控制面在线更新与匿名遥测子命令。
#[derive(Debug, Subcommand)]
pub enum UpdateCmd {
    /// 查看更新器完整状态快照。
    Status,
    /// 提交首次联网更新授权选择。
    Consent {
        /// 从标准输入读取 `ConsentSubmission` JSON。
        #[arg(long)]
        stdin: bool,
        /// 是否允许联网拉取签名目录。
        #[arg(long)]
        allow_check: bool,
        /// 是否允许每日一次 6 字段匿名活跃心跳。
        #[arg(long)]
        allow_telemetry: bool,
        /// 可选：是否允许自动热更新模型。
        #[arg(long)]
        auto_model: Option<bool>,
        /// 若已完成过授权决策则跳过覆盖。
        #[arg(long)]
        if_undecided: bool,
    },
    /// 拒绝所有联网更新并保持完全离线模式。
    Deny {
        /// 若已完成过授权决策则跳过覆盖。
        #[arg(long)]
        if_undecided: bool,
    },
    /// 从标准输入提交更新设置补丁。
    Settings {
        /// 确认从标准输入读取 JSON 补丁。
        #[arg(long)]
        stdin: bool,
    },
    /// 手动检查签名更新目录（不自动下载应用）。
    Check,
    /// 执行一次更新检查并按用户偏好自动应用模型/扩展包/预下载更新。
    Run {
        /// 强制要求已完成联网授权（未授权返回 `CONSENT_REQUIRED`）。
        #[arg(long)]
        force: bool,
    },
    /// 查询当前更新任务进度快照。
    Progress,
    /// 查看当前命中的官方公告列表。
    Announcements,
    /// 折叠指定官方公告。
    DismissAnnouncement {
        /// 公告 ID。
        id: String,
    },
    /// 从签名目录下载并校验指定版本的便携程序升级包。
    DownloadApp {
        /// 目标发布版本号。
        version: String,
    },
    /// 对照已验签目录二次校验暂存升级包并执行原子安装切槽。
    Apply {
        /// 可选目标版本号（省略时使用当前已暂存版本）。
        version: Option<String>,
        /// 升级完成后自动拉起新版 Otoha Studio。
        #[arg(long)]
        relaunch_studio: bool,
    },
    /// 管理严格 6 字段匿名活跃统计设置。
    Telemetry {
        /// 匿名统计子命令。
        #[command(subcommand)]
        action: TelemetryCmd,
    },
}

/// 匿名活跃统计操作子命令。
#[derive(Debug, Subcommand)]
pub enum TelemetryCmd {
    /// 查看当前匿名统计开关与随机 UUID 状态。
    Status,
    /// 开启每日一次匿名活跃统计（需先开启更新检测）。
    Enable,
    /// 关闭匿名活跃统计并清除本机随机 ID。
    Disable,
    /// 立即重新生成本机随机 UUIDv4。
    ResetId,
    /// 预览 6 字段匿名心跳 JSON 载荷。
    Preview,
}
