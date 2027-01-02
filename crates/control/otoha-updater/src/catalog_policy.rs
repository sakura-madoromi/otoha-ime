//! 自动更新目标筛选策略（模型轨道、便携程序通道与 OLP/ORP 扩展包）。
//!
//! 职责：在已验签目录快照上以纯内存逻辑筛选下一批自动更新目标，不发起网络或磁盘写入。
//! 边界：严格遵守用户钉选、失败退避次数上限（3 次）与运行时 SemVer 兼容性边界。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    MAX_AUTO_MODEL_FAILURES, UpdaterInner, UpdaterService,
    platform::{can_auto_update_app, current_arch, current_os},
    types::{
        AppReleaseEntry, BinaryAsset, LexiconReleaseEntry, ModelReleaseEntry, RuleReleaseEntry,
    },
    verify::{
        check_lexicon_runtime_compat, check_model_runtime_compat, check_rule_runtime_compat,
        is_newer_version,
    },
};
use std::path::PathBuf;

impl UpdaterService {
    /// 计算当前需要自动更新的已安装官方 OLP 词库包与 ORP 规则包目标列表。
    pub fn decide_auto_pack_targets(
        &self,
        installed_lexicons: &[(String, String)],
        installed_rules: &[(String, String)],
        runtime_version: &str,
    ) -> (Vec<LexiconReleaseEntry>, Vec<RuleReleaseEntry>) {
        let g = self.inner.lock().unwrap();
        if !g.cfg.auto_update_packs {
            return (Vec::new(), Vec::new());
        }
        let Some(cat) = g.catalog.as_ref() else {
            return (Vec::new(), Vec::new());
        };
        let mut lex_targets = Vec::new();
        for (id, cur_ver) in installed_lexicons {
            if let Some(entry) = cat
                .lexicons
                .releases
                .iter()
                .find(|x| x.lexicon_id == *id && !x.deprecated)
                && is_newer_version(cur_ver, &entry.version)
                && check_lexicon_runtime_compat(entry, runtime_version).is_ok()
            {
                lex_targets.push(entry.clone());
            }
        }
        let mut rule_targets = Vec::new();
        for (id, cur_ver) in installed_rules {
            if let Some(entry) = cat
                .rules
                .releases
                .iter()
                .find(|x| x.rule_id == *id && !x.deprecated)
                && is_newer_version(cur_ver, &entry.version)
                && check_rule_runtime_compat(entry, runtime_version).is_ok()
            {
                rule_targets.push(entry.clone());
            }
        }
        (lex_targets, rule_targets)
    }

    pub(crate) fn decide_auto_model_target_locked(
        &self,
        g: &UpdaterInner,
        active_model_id: &str,
        runtime_version: &str,
    ) -> Option<ModelReleaseEntry> {
        if !g.cfg.auto_update_model || g.cfg.pinned_model_id.is_some() {
            return None;
        }
        let cat = g.catalog.as_ref()?;
        let target_id = if g.cfg.model_update_scope == "current_track" {
            let cur_track = cat
                .models
                .releases
                .iter()
                .find(|m| m.model_id == active_model_id)
                .map(|m| m.track.as_str());
            cur_track
                .and_then(|tr| cat.models.preferred_by_track.get(tr))
                .map(String::as_str)
                .unwrap_or(cat.models.preferred_model_id.as_str())
        } else {
            cat.models.preferred_model_id.as_str()
        };

        if target_id == active_model_id {
            return None;
        }
        if g.state
            .failed_model_attempts
            .get(target_id)
            .copied()
            .unwrap_or(0)
            >= MAX_AUTO_MODEL_FAILURES
        {
            return None;
        }

        let entry = cat
            .models
            .releases
            .iter()
            .find(|m| m.model_id == target_id && !m.deprecated)?;
        if check_model_runtime_compat(entry, runtime_version).is_err() {
            return None;
        }
        Some(entry.clone())
    }

    pub(crate) fn decide_auto_app_download_locked(
        &self,
        g: &UpdaterInner,
    ) -> Option<(AppReleaseEntry, BinaryAsset)> {
        if !can_auto_update_app() || !g.cfg.auto_download_app_update {
            return None;
        }
        let cat = g.catalog.as_ref()?;
        let target_ver = cat
            .apps
            .preferred_by_channel
            .get(&g.cfg.channel)
            .map(String::as_str)
            .unwrap_or(cat.apps.preferred_version.as_str());
        let rel = cat
            .apps
            .releases
            .iter()
            .find(|r| r.version == target_ver && !r.yanked)?;
        if !is_newer_version(&self.app_version, &rel.version) {
            return None;
        }
        let asset_key = format!("{}-{}", current_os(), current_arch());
        let asset = rel.assets.get(&asset_key)?.clone();

        if let Some(staged) = &g.state.staged_app_update
            && staged.version == rel.version
            && staged.sha256 == asset.sha256
            && PathBuf::from(&staged.path).is_file()
        {
            return None;
        }
        Some((rel.clone(), asset))
    }
}
