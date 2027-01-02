//! 强类型业务动作契约（`StudioAction` 与扩展指令）。
//!
//! 视图层与系统托盘通过派发 `StudioAction` 驱动状态机变更，不直接调用底层 IPC 或更新器。

pub mod ext;
pub mod toasts;

pub use ext::{ExtendedConfigPatch, FluentUiPrefsPatch, StudioActionExt};
pub use toasts::success_toast_for;

use crate::data::models::{AppModeRule, StatsRange, UpdateChannel};

/// 由界面控件或托盘动作派发给 `StudioState` 的强类型业务意图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StudioAction {
    /// 刷新全量状态快照与诊断项。
    Refresh,
    /// 更新神经推理总开关。
    SetEnabled(bool),
    /// 更新未完音节续写预览开关。
    SetPartialCompletion(bool),
    /// 更新繁体中文输出开关。
    SetTraditional(bool),
    /// 更新全局隐私无痕（ZDR）开关。
    SetPrivacyMode(bool),
    /// 更新密码框自动无痕策略开关。
    SetAutoPrivacyOnPassword(bool),
    /// 调整每页候选词数量（自动夹紧至 `3..=9`）。
    SetCandidatePageSize(u8),
    /// 调整神经解码束宽（自动夹紧至 `2..=8`）。
    SetBeamWidth(u8),
    /// 热切换输入方案。
    SetInputScheme(String),
    /// 保存自定义双拼三声母映射键（`sh`/`ch`/`zh`）。
    SaveCustomKeymap {
        /// `sh` 声母键（单字符小写 ASCII）。
        sh_key: String,
        /// `ch` 声母键（单字符小写 ASCII）。
        ch_key: String,
        /// `zh` 声母键（单字符小写 ASCII）。
        zh_key: String,
    },
    /// 切换本地模型包。
    SwitchModel(String),
    /// 从本地路径导入 OMP 模型 / SAE 补丁 / OLP / ORP 包。
    ImportLocalAsset(String),
    /// 激活指定 SAE 微调补丁。
    ActivateSaePatch(String),
    /// 停用指定 SAE 微调补丁。
    DeactivateSaePatch(String),
    /// 删除指定 SAE 微调补丁。
    RemoveSaePatch(String),
    /// 启停指定 OLP 词库包或 ORP 规则包。
    TogglePack {
        /// 扩展包唯一标识。
        id: String,
        /// 目标启用状态。
        enabled: bool,
    },
    /// 提交首次联网更新与匿名心跳隐私同意决策。
    SubmitUpdateConsent {
        /// 是否允许联网检查更新。
        allow_updates: bool,
        /// 是否允许每日一次匿名可重置心跳。
        allow_telemetry: bool,
    },
    /// 立即向更新目录发起一次签名检查。
    CheckUpdatesNow,
    /// 修改更新偏好（发布通道、自动追新、匿名心跳、自定义镜像基址）。
    UpdateUpdaterSettings {
        /// 目标发布通道。
        channel: UpdateChannel,
        /// 是否自动追新首选模型。
        auto_update_model: bool,
        /// 是否允许匿名心跳。
        telemetry_enabled: bool,
        /// 可选自定义镜像基址（`None` 恢复官方默认）。
        custom_endpoint: Option<String>,
    },
    /// 下载并热切换到推荐最新模型包。
    DownloadLatestModel,
    /// 回滚至上一槽位模型包。
    RollbackModel,
    /// 解除模型手动钉选以恢复自动追新。
    UnpinModel,
    /// 下载并校验应用更新包至本地暂存槽。
    DownloadAppUpdate,
    /// 应用已通过签名校验的暂存应用更新包。
    ApplyStagedAppUpdate,
    /// 新增一条用户自定义短语。
    AddUserPhrase {
        /// 触发编码。
        code: String,
        /// 展开文本。
        text: String,
    },
    /// 删除指定用户自定义短语。
    RemoveUserPhrase {
        /// 触发编码。
        code: String,
        /// 展开文本。
        text: String,
    },
    /// 遗忘指定自学习词条。
    ForgetLearnedPhrase(String),
    /// 清空全部本地自学习词条。
    ClearLearnedPhrases,
    /// 切换统计时间窗并重新聚合指标。
    SetStatsRange(StatsRange),
    /// 重置本地输入与推理统计数据。
    ResetStats,
    /// 新增或覆盖一条应用模式规则。
    UpsertAppMode(AppModeRule),
    /// 删除指定应用模式规则。
    RemoveAppMode(String),
    /// 重启后台 `otoha-runtime` 守护进程。
    RestartRuntime,
    /// 扩展业务指令（完整偏好、方案、矩阵、模型/扩展包、词库、更新与导出）。
    Ext(Box<StudioActionExt>),
}
