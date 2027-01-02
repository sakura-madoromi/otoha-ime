//! 业务动作成功后的轻提示文案与语义色板映射。
//!
//! 从 `data/mod.rs` 拆出以保持每个模块 ≤ 350 行。

use otoha_fluent_widgets::widgets::ToastTone;

use super::{StudioAction, StudioActionExt};

/// 根据已成功完成的 `StudioAction` 返回对应的轻提示文案与语义色板。
pub fn success_toast_for(action: &StudioAction) -> Option<(&'static str, ToastTone)> {
    match action {
        StudioAction::Refresh
        | StudioAction::SetStatsRange(_)
        | StudioAction::SetAutoPrivacyOnPassword(_) => None,
        StudioAction::SetEnabled(_)
        | StudioAction::SetPartialCompletion(_)
        | StudioAction::SetTraditional(_)
        | StudioAction::SetPrivacyMode(_)
        | StudioAction::SetCandidatePageSize(_)
        | StudioAction::SetBeamWidth(_) => Some(("设置已保存并热生效", ToastTone::Info)),
        StudioAction::SetInputScheme(_) => Some(("输入方案已切换并热生效", ToastTone::Signal)),
        StudioAction::SaveCustomKeymap { .. } => Some(("自定义双拼键位已保存并激活", ToastTone::Signal)),
        StudioAction::SwitchModel(_) => Some(("本地模型已切换激活并锁定", ToastTone::Signal)),
        StudioAction::ImportLocalAsset(_) => Some(("本地资源包已导入并完成校验", ToastTone::Signal)),
        StudioAction::ActivateSaePatch(_) => Some(("SAE 特征补丁已启用", ToastTone::Signal)),
        StudioAction::DeactivateSaePatch(_) => Some(("SAE 特征补丁已停用", ToastTone::Info)),
        StudioAction::RemoveSaePatch(_) => Some(("SAE 特征补丁已删除", ToastTone::Info)),
        StudioAction::TogglePack { enabled: true, .. } => Some(("扩展包已启用并热重载", ToastTone::Signal)),
        StudioAction::TogglePack { enabled: false, .. } => Some(("扩展包已停用", ToastTone::Info)),
        StudioAction::SubmitUpdateConsent { allow_updates: true, .. } => {
            Some(("已保存更新检测授权设置", ToastTone::Signal))
        }
        StudioAction::SubmitUpdateConsent { allow_updates: false, .. } => {
            Some(("已设为完全离线模式", ToastTone::Info))
        }
        StudioAction::CheckUpdatesNow => Some(("已完成签名更新目录检查", ToastTone::Info)),
        StudioAction::UpdateUpdaterSettings { .. } => Some(("更新与遥测设置已保存", ToastTone::Info)),
        StudioAction::DownloadLatestModel => Some(("最新推荐模型已下载并切换激活", ToastTone::Signal)),
        StudioAction::RollbackModel => Some(("已回滚至上一版本本地模型并锁定", ToastTone::Info)),
        StudioAction::UnpinModel => Some(("已解除锁定，恢复自动跟随官方首选模型", ToastTone::Info)),
        StudioAction::DownloadAppUpdate => Some(("应用更新包已下载并校验就绪", ToastTone::Signal)),
        StudioAction::ApplyStagedAppUpdate => Some(("正在交由升级程序应用更新并重启…", ToastTone::Signal)),
        StudioAction::AddUserPhrase { .. } => Some(("自定义短语已添加", ToastTone::Signal)),
        StudioAction::RemoveUserPhrase { .. } => Some(("自定义短语已删除", ToastTone::Info)),
        StudioAction::ForgetLearnedPhrase(_) => Some(("已遗忘指定自学习词条", ToastTone::Info)),
        StudioAction::ClearLearnedPhrases => Some(("已清空全部本地自学习词条", ToastTone::Info)),
        StudioAction::ResetStats => Some(("本地统计数据已重置", ToastTone::Info)),
        StudioAction::UpsertAppMode(_) => Some(("应用模式覆盖已保存", ToastTone::Info)),
        StudioAction::RemoveAppMode(_) => Some(("已移除应用模式覆盖", ToastTone::Info)),
        StudioAction::RestartRuntime => Some(("后台推理守护进程已重启并重新连接", ToastTone::Signal)),
        StudioAction::Ext(ext) => success_toast_for_ext(ext),
    }
}

fn success_toast_for_ext(ext: &StudioActionExt) -> Option<(&'static str, ToastTone)> {
    match ext {
        StudioActionExt::UpdateFluentUiPrefs(_) => Some(("流畅候选框偏好已更新", ToastTone::Info)),
        StudioActionExt::PatchConfig(_) => Some(("设置已保存并热生效", ToastTone::Info)),
        StudioActionExt::SetAppModeState { .. } => Some(("应用初始模式已更新", ToastTone::Info)),
        StudioActionExt::ResetAppMode { .. } => Some(("应用模式学习统计已重置", ToastTone::Info)),
        StudioActionExt::SaveFullCustomKeymap(_) => Some(("自定义双拼方案已保存并启用", ToastTone::Signal)),
        StudioActionExt::ImportSaePatchForModel { .. } => Some(("SAE 特征补丁已导入", ToastTone::Signal)),
        StudioActionExt::ActivateSaePatchForModel { .. } => Some(("SAE 特征补丁已启用", ToastTone::Signal)),
        StudioActionExt::DeactivateSaePatchForModel { .. } => Some(("SAE 特征补丁已停用", ToastTone::Info)),
        StudioActionExt::RemoveSaePatchForModel { .. } => Some(("SAE 特征补丁已删除", ToastTone::Info)),
        StudioActionExt::DownloadOnlineModel(_)
        | StudioActionExt::DownloadOnlineModelWithOptions { auto_switch: true, .. } => {
            Some(("官方模型已下载验签并热激活", ToastTone::Signal))
        }
        StudioActionExt::DownloadOnlineModelWithOptions { auto_switch: false, .. } => {
            Some(("官方模型已下载并导入本地库", ToastTone::Signal))
        }
        StudioActionExt::DownloadOnlinePack { .. } => Some(("官方扩展包已下载验签并安装", ToastTone::Signal)),
        StudioActionExt::RemovePack { .. } => Some(("扩展包已卸载", ToastTone::Info)),
        StudioActionExt::ReorderPacks { .. } => Some(("扩展包叠加优先级已保存", ToastTone::Info)),
        StudioActionExt::UpdateOrpSetting { .. }
        | StudioActionExt::UpdateOrpSettingsBatch { .. } => Some(("规则包参数已保存并热生效", ToastTone::Signal)),
        StudioActionExt::SaveFullUserPhrases(_) => Some(("用户自定义短语表已保存", ToastTone::Signal)),
        StudioActionExt::ImportUserPhrasesText { .. } => Some(("自定义短语已批量导入", ToastTone::Signal)),
        StudioActionExt::ForgetLearnedEntry { .. } => Some(("已遗忘指定自学习词条", ToastTone::Info)),
        StudioActionExt::ClearLearning { include_stats: true } => {
            Some(("已清空全部自学习数据与本地打字统计", ToastTone::Info))
        }
        StudioActionExt::ClearLearning { include_stats: false } => {
            Some(("已清空全部本地自学习数据", ToastTone::Info))
        }
        StudioActionExt::SubmitUpdateConsentFull { allow_updates: true, .. } => {
            Some(("已保存更新检测授权设置", ToastTone::Signal))
        }
        StudioActionExt::SubmitUpdateConsentFull { allow_updates: false, .. } => {
            Some(("已设为完全离线模式", ToastTone::Info))
        }
        StudioActionExt::PatchUpdaterSettings { .. }
        | StudioActionExt::SetOfflineMode(_)
        | StudioActionExt::SetAutoUpdatePacks(_) => Some(("更新与遥测设置已保存", ToastTone::Info)),
        StudioActionExt::EnableOnlineAndFetchModel => {
            Some(("已启用在线目录并完成官方推荐模型拉取", ToastTone::Signal))
        }
        StudioActionExt::DownloadAppUpdateVersion(_) => {
            Some(("指定版本应用安装包已下载并校验就绪", ToastTone::Signal))
        }
        StudioActionExt::ApplyAppUpdateVersion(_) => {
            Some(("正在交由升级程序应用更新并重启…", ToastTone::Signal))
        }
        StudioActionExt::DismissAnnouncement(_) => Some(("公告已关闭", ToastTone::Info)),
        StudioActionExt::ResetTelemetryId => Some(("已重置本地匿名 UUID", ToastTone::Info)),
        StudioActionExt::ExportStats { .. } => Some(("脱敏统计报表已生成", ToastTone::Signal)),
        StudioActionExt::OpenExternalUrl(_)
        | StudioActionExt::RefreshTraceStatus
        | StudioActionExt::OpenTraceDir => None,
        StudioActionExt::ValidateTracePublicKey(_) | StudioActionExt::ValidateTracePublicKeyFile(_) => {
            Some(("OpenPGP 公钥校验通过", ToastTone::Signal))
        }
        StudioActionExt::EnableTraceCapture { .. } => {
            Some(("加密输入诊断语料采集已开启", ToastTone::Warning))
        }
        StudioActionExt::DisableTraceCapture { discard_buffer: true } => {
            Some(("已丢弃内存缓冲并停止加密采集", ToastTone::Info))
        }
        StudioActionExt::DisableTraceCapture { discard_buffer: false } => {
            Some(("已加密落盘并停止诊断语料采集", ToastTone::Info))
        }
        StudioActionExt::PatchTraceCapture(_) => Some(("加密采集设置已更新", ToastTone::Info)),
        StudioActionExt::FlushTraceNow => Some(("已将内存诊断缓冲加密落盘", ToastTone::Signal)),
        StudioActionExt::ClearTraceData => Some(("已物理清零并删除全部加密诊断密文", ToastTone::Info)),
    }
}
