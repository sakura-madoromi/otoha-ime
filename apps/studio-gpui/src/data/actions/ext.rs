//! 扩展业务指令（`StudioActionExt`）与流畅候选框偏好补丁。
//!
//! 全部类型保持 `PartialEq + Eq`（浮点参数以整数定标或 JSON 字符串传递），
//! 通过 `StudioAction::Ext(Box<StudioActionExt>)` 接入状态机，不破坏任何既有变体。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::data::models::{
    CustomKeymapSummary, ExtensionPackKind, FullUserPhraseEntry, TraceCaptureConfigPatch,
    UpdateChannel,
};
use crate::data::prefs::StudioUiPrefs;

/// `fcitx5-otoha-ui` 流畅动效候选框 5 项偏好增量补丁。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FluentUiPrefsPatch {
    /// 是否启用流畅动效候选框。
    pub enabled: Option<bool>,
    /// 候选框主题模式（`"auto"` / `"dark"` / `"light"`）。
    pub theme: Option<String>,
    /// 候选框配色方案（`"otoha"` / `"sakura"`）。
    pub palette: Option<String>,
    /// 候选框字号（以 `0.1px` 定标，如 `175` 代表 `17.5px`，自动钳制至 `11.0..=28.0`）。
    pub font_size_x10: Option<u16>,
    /// 候选框是否开启减弱动效（兼容旧调用；与 `motion_mode` 双向同步）。
    pub reduced_motion: Option<bool>,
    /// 候选框动效模式（`"auto"` / `"full"` / `"reduced"`；优先于 `reduced_motion`）。
    pub motion_mode: Option<String>,
}

impl FluentUiPrefsPatch {
    /// 将本补丁应用到 `StudioUiPrefs` 并按三端统一规则钳制字号与枚举值。
    pub fn apply_to(&self, prefs: &mut StudioUiPrefs) {
        if let Some(v) = self.enabled {
            prefs.fcitx5_fluent_ui_enabled = v;
        }
        if let Some(theme) = &self.theme
            && matches!(theme.as_str(), "auto" | "dark" | "light")
        {
            prefs.fcitx5_fluent_ui_theme = theme.clone();
        }
        if let Some(palette) = &self.palette
            && matches!(palette.as_str(), "otoha" | "sakura")
        {
            prefs.fcitx5_fluent_ui_palette = palette.clone();
        }
        if let Some(size_x10) = self.font_size_x10 {
            let raw = f64::from(size_x10) / 10.0;
            let snapped = (raw * 2.0).round() / 2.0;
            prefs.fcitx5_fluent_ui_font_size = snapped.clamp(11.0, 28.0);
        }
        if let Some(mode) = &self.motion_mode {
            if matches!(mode.as_str(), "auto" | "full" | "reduced") {
                prefs.fcitx5_fluent_ui_motion_mode = Some(mode.clone());
                prefs.fcitx5_fluent_ui_reduced_motion = mode == "reduced";
            }
        } else if let Some(v) = self.reduced_motion {
            prefs.fcitx5_fluent_ui_reduced_motion = v;
            prefs.fcitx5_fluent_ui_motion_mode =
                Some(if v { "reduced" } else { "auto" }.to_owned());
        }
    }
}

/// 扩展 `RuntimeConfig` 单字段更新指令（涵盖偏好、矩阵、自动标点、方案、高级解码与 9 工具）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtendedConfigPatch {
    /// 高频标点一键顶屏总开关。
    PunctAutoCommit(bool),
    /// 允许一键顶屏的标点按键集合。
    PunctAutoCommitKeys(Vec<String>),
    /// 数字后智能半角 `.` / `:`。
    SmartNumberPunct(bool),
    /// `,` / `.` 候选翻页开关。
    CommaPeriodPaging(bool),
    /// `[` / `]` 以词定字开关。
    SelectCharBrackets(bool),
    /// 中文标点态花括号风格（`"corner"` / `"double_corner"` / `"halfwidth"`）。
    BracePunctMode(String),
    /// 双拼顶部预编辑模式（`"expanded"` / `"compact"`）。
    DoublePinyinPreeditMode(String),
    /// 神经预测候选下划线标识。
    CandidateUnderline(bool),
    /// 按首选整句长度逐步精简同页其余候选数量开关。
    AdaptiveCandidateCount(bool),
    /// Tab / 反引号整句轮换深搜束宽（`0` 表示关闭，`1..=16`）。
    TabBeamWidth(u8),
    /// 整句轮换键（`"tab"` / `"grave"` / `"off"`）。
    SentenceCycleKey(String),
    /// 整句轮换差异角标开关。
    SentenceCycleDiffBadge(bool),
    /// 整句轮换提示分差阈值（`×100` 定标，`0..=300`）。
    SentenceCycleHintMarginX100(u16),
    /// 整句轮换提示延迟（毫秒，`0..=2000`）。
    SentenceCycleHintDelayMs(u32),
    /// 二维词组修订矩阵开关。
    ChunkGridEnabled(bool),
    /// 修订矩阵触发键。
    ChunkGridTriggerKey(String),
    /// 修订矩阵确认后重预测策略。
    ChunkRepredictMode(String),
    /// 修订矩阵低置信度阈值（`×100` 定标，`0..=500`）。
    ChunkLowMarginThresholdX100(u16),
    /// 自动断句加标点上屏开关（`auto_punct_v1`）。
    AutoPunctEnabled(bool),
    /// 自动断句加标点触发热键（`"ctrl_enter"` / `"shift_space"` / `"off"`）。
    AutoPunctCommitKey(String),
    /// 自动断句加标点幽灵预览开关。
    AutoPunctGhostPreview(bool),
    /// 本地统计总开关。
    StatsEnabled(bool),
    /// 本地习惯学习开关。
    LearningEnabled(bool),
    /// 前文上下文消歧开关。
    ContextDisambiguationEnabled(bool),
    /// 按应用自动学习初始模式开关。
    AutoAppModeEnabled(bool),
    /// 隐私直通应用列表（完全禁用输入法与统计）。
    ExcludedApps(Vec<String>),
    /// 仅排除统计的应用列表。
    StatsExcludedApps(Vec<String>),
    /// 全拼简码/混拼开关。
    AbbrPinyinEnabled(bool),
    /// V2.1 11 位模糊音掩码。
    FuzzyPinyinMask(u16),
    /// V2.1 全拼邻键 1-edit 纠错开关。
    Typo1EditEnabled(bool),
    /// 自适应 Beam 剪枝阈值（`×100` 定标，`0..=1200`）。
    BeamPruneGapX100(u16),
    /// 是否自动跟随模型清单剪枝阈值。
    BeamPruneGapAuto(bool),
    /// 最大切分路径数（`1..=4`）。
    MaxSegmentationPaths(u8),
    /// 第二整句展示分差上限（`×100` 定标，`0..=300`）。
    SecondSentenceMarginX100(u16),
    /// 是否自动跟随模型清单第二整句分差上限。
    SecondSentenceMarginAuto(bool),
    /// 最大词候选数（`0..=8`）。
    MaxWordCandidates(u8),
    /// 切换单个内置快捷工具（键名同 `ToolsConfig`）。
    SetToolEnabled {
        /// 工具键名（如 `"calculator"` / `"lunar"`）。
        key: String,
        /// 目标启用状态。
        enabled: bool,
    },
}

/// 扩展业务指令集合（全部支持 `PartialEq + Eq`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StudioActionExt {
    /// 修改并保存 `fcitx5-otoha-ui` 流畅候选框 5 项偏好。
    UpdateFluentUiPrefs(FluentUiPrefsPatch),
    /// 修改扩展 `RuntimeConfig` 字段。
    PatchConfig(ExtendedConfigPatch),
    /// 三态设置应用模式覆盖（`None` 或 `"auto"` 表示恢复自动）。
    SetAppModeState {
        /// 应用标识。
        app: String,
        /// 目标模式（`Some("zh" | "en")` 或 `None` 恢复自动）。
        mode: Option<String>,
    },
    /// 重置单个或全部应用的自动中英文模式学习统计。
    ResetAppMode {
        /// `None` 重置全部，否则重置指定应用。
        app: Option<String>,
    },
    /// 保存完整 27 键自定义双拼定义（并切换为 `custom`）。
    SaveFullCustomKeymap(CustomKeymapSummary),
    /// 为指定基础模型导入 SAE 微调补丁。
    ImportSaePatchForModel {
        /// 目标基础模型 ID。
        model_id: String,
        /// 本地 `.sae` / `.sae.json` / `.safetensors` 文件路径。
        source_path: String,
        /// 是否自动激活。
        auto_activate: bool,
    },
    /// 显式按 `model_id` 激活指定 SAE 补丁。
    ActivateSaePatchForModel {
        /// 目标模型 ID。
        model_id: String,
        /// 目标补丁 ID。
        patch_id: String,
    },
    /// 显式按 `model_id` 停用该模型的 SAE 补丁。
    DeactivateSaePatchForModel {
        /// 目标模型 ID。
        model_id: String,
    },
    /// 显式按 `model_id` 删除指定外挂 SAE 补丁。
    RemoveSaePatchForModel {
        /// 目标模型 ID。
        model_id: String,
        /// 目标补丁 ID。
        patch_id: String,
    },
    /// 从官方在线目录下载并热切换指定模型。
    DownloadOnlineModel(String),
    /// 从官方在线目录下载指定模型（可选是否自动切换激活，如退役模型仅下载不切换）。
    DownloadOnlineModelWithOptions {
        /// 目标模型 ID。
        model_id: String,
        /// 是否下载导入后自动热切换激活。
        auto_switch: bool,
    },
    /// 从官方在线目录下载或热升级指定 OLP 或 ORP 扩展包（升级时自动保留原有启停状态）。
    DownloadOnlinePack {
        /// 包类别。
        kind: ExtensionPackKind,
        /// 扩展包唯一标识。
        id: String,
    },
    /// 卸载指定 OLP 或 ORP 扩展包。
    RemovePack {
        /// 包类别。
        kind: ExtensionPackKind,
        /// 扩展包唯一标识。
        id: String,
    },
    /// 调整已启用 OLP 或 ORP 扩展包的叠加优先级顺序。
    ReorderPacks {
        /// 包类别。
        kind: ExtensionPackKind,
        /// 新顺序的已启用包 ID 列表。
        ordered_ids: Vec<String>,
    },
    /// 合并更新指定 ORP 规则包的单个动态参数（保留该包其余参数不被覆盖）。
    UpdateOrpSetting {
        /// 规则包 ID。
        rule_id: String,
        /// 参数键名。
        key: String,
        /// JSON 序列化后的参数值。
        value_json: String,
    },
    /// 批量合并保存指定 ORP 规则包的全部动态参数草稿。
    UpdateOrpSettingsBatch {
        /// 规则包 ID。
        rule_id: String,
        /// 参数键值对（值为合法 JSON 字符串）。
        settings: BTreeMap<String, String>,
    },
    /// 批量替换保存完整用户自定义短语表（支持编辑、单条启停、权重、方案过滤）。
    SaveFullUserPhrases(Vec<FullUserPhraseEntry>),
    /// 批量导入文本格式用户短语（支持合并或覆盖）。
    ImportUserPhrasesText {
        /// 原始导入文本（TSV/每行一条）。
        raw_text: String,
        /// `true` 为合并，`false` 为替换。
        merge: bool,
    },
    /// 精确按 `(pinyin_key, word)` 遗忘单条自学习词条。
    ForgetLearnedEntry {
        /// 拼音键。
        pinyin_key: String,
        /// 词条正文。
        word: String,
    },
    /// 清空全部本地自学习数据（可选同步清空 `stats.sqlite3`）。
    ClearLearning {
        /// 是否同时清空零明文打字统计数据库。
        include_stats: bool,
    },
    /// 完整首次联网授权提交（支持 `auto_update_model` 开关并自动触发首次目录检查）。
    SubmitUpdateConsentFull {
        /// 是否允许联网检查更新与公告。
        allow_updates: bool,
        /// 是否允许匿名可重置 UUID 心跳。
        allow_telemetry: bool,
        /// 是否允许自动追新官方推荐模型。
        auto_update_model: bool,
    },
    /// 细粒度增量更新设置补丁（支持 `model_update_scope` 与 `auto_download_app_update`）。
    PatchUpdaterSettings {
        /// 目标发布通道。
        channel: Option<UpdateChannel>,
        /// 是否允许联网检查更新。
        update_check_enabled: Option<bool>,
        /// 是否自动追新模型。
        auto_update_model: Option<bool>,
        /// 是否自动更新 OLP/ORP 扩展包。
        auto_update_packs: Option<bool>,
        /// 模型跟踪范围（`"preferred"` / `"current_track"`）。
        model_update_scope: Option<String>,
        /// 是否后台预下载程序安装包。
        auto_download_app_update: Option<bool>,
        /// 是否启用匿名心跳。
        telemetry_enabled: Option<bool>,
        /// 自定义镜像基址（`Some("")` 表示恢复官方默认）。
        custom_endpoint: Option<String>,
    },
    /// 零模型引导一键开启联网并拉取官方推荐模型。
    EnableOnlineAndFetchModel,
    /// 按指定版本号下载并校验应用安装包。
    DownloadAppUpdateVersion(String),
    /// 按指定版本号应用已暂存的应用更新包（交由 `otohactl apply-bundle --gui --relaunch-studio`）。
    ApplyAppUpdateVersion(String),
    /// 随时切换纯离线总开关（`update_check_enabled`）。
    SetOfflineMode(bool),
    /// 切换后台自动更新 OLP/ORP 扩展包开关。
    SetAutoUpdatePacks(bool),
    /// 折叠/关闭指定官方签名公告。
    DismissAnnouncement(String),
    /// 重置本地匿名可重置 UUIDv4 心跳标识。
    ResetTelemetryId,
    /// 导出纯数值脱敏统计数据（格式：`"json"` 或 `"csv"`）。
    ExportStats {
        /// 导出格式（`"json"` / `"csv"`）。
        format: String,
    },
    /// 通过安全校验打开外部 `https://` 链接。
    OpenExternalUrl(String),
    /// 刷新 OpenPGP 加密诊断语料采集运行态与磁盘占用。
    RefreshTraceStatus,
    /// 校验 ASCII Armored OpenPGP 公钥文本（前端先拦截私钥块）。
    ValidateTracePublicKey(String),
    /// 从本地 `.asc` / `.pub` / `.gpg` 路径读取并校验 OpenPGP 公钥（1..=256KiB UTF-8）。
    ValidateTracePublicKeyFile(String),
    /// 完成 10 秒高危知情确认后启用加密输入诊断语料采集（携带全部 4 项必填字段）。
    EnableTraceCapture {
        /// 已通过校验的 ASCII Armored OpenPGP 公钥。
        recipient_public_key: String,
        /// 完成确认时的 RFC3339 UTC 时间戳。
        consented_at: String,
        /// 知情清单版本号（须等于 `TRACE_CONSENT_MANIFEST_VERSION`）。
        consent_manifest_version: u32,
    },
    /// 停止加密输入诊断语料采集（`discard_buffer: true` 丢弃内存缓冲，`false` 加密落盘后停止）。
    DisableTraceCapture {
        /// 是否丢弃未落盘内存缓冲。
        discard_buffer: bool,
    },
    /// 更新加密诊断语料采集配置项（`max_disk_mib` / `record_intermediate_composes` / `blocked_keywords` 等）。
    PatchTraceCapture(TraceCaptureConfigPatch),
    /// 立即将内存中的诊断缓冲加密落盘。
    FlushTraceNow,
    /// 一键物理清零并删除全部加密诊断缓冲与磁盘 `.jsonl.pgp` 密文文件。
    ClearTraceData,
    /// 校验非符号链接与 `0o700` 权限后在系统文件管理器中打开密文目录。
    OpenTraceDir,
}
