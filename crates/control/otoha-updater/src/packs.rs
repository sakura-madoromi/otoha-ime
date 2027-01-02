//! 官方模型包（`.omp`）、词库包（`.olp`）与规则包（`.orp`）暂存下载与核验模块。
//!
//! 职责：校验授权门控、并发任务占位与运行时兼容性，调用多镜像流式下载器将校验通过的资产落盘至暂存目录。
//! 边界：只负责下载与校验，返回 [`BusyTaskGuard`] 交由调用方在热导入完成后释放并发锁。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    BusyTaskGuard, UpdaterService,
    download::download_verified_asset,
    error::UpdaterError,
    types::{
        CatalogPayload, LexiconReleaseEntry, MirrorUrl, ModelReleaseEntry, RuleReleaseEntry,
        UpdateProgressEvent,
    },
    verify::{
        check_lexicon_runtime_compat, check_model_runtime_compat, check_rule_runtime_compat,
    },
};
use anyhow::Result;
use std::path::PathBuf;

struct ResolvedAsset<'a> {
    kind: &'static str,
    target_id: &'a str,
    filename: &'a str,
    size_bytes: u64,
    sha256: &'a str,
    mirrors: &'a [MirrorUrl],
}

impl UpdaterService {
    async fn download_catalog_asset<T, S, M, F>(
        &self,
        task_tag: String,
        select_entry: S,
        as_asset: M,
        on_progress: F,
    ) -> Result<(T, PathBuf, BusyTaskGuard<'_>)>
    where
        S: FnOnce(&CatalogPayload) -> Result<T>,
        M: FnOnce(&T) -> ResolvedAsset<'_>,
        F: FnMut(UpdateProgressEvent),
    {
        let entry = {
            let mut g = self.inner.lock().unwrap();
            if !g.cfg.consent_decided || !g.cfg.update_check_enabled {
                return Err(anyhow::Error::new(UpdaterError::consent_required(
                    "当前处于离线模式或尚未授权联网检测，请先运行 otohactl update consent 或在设置中开启「更新检测」",
                )));
            }
            if g.busy_task.is_some() {
                return Err(anyhow::Error::new(UpdaterError::task_busy(
                    "已有其他更新下载任务正在执行，请稍候",
                )));
            }
            let cat = g.catalog.as_ref().ok_or_else(|| {
                anyhow::Error::new(UpdaterError::invalid_argument(
                    "尚未获取签名更新目录，请先检查更新",
                ))
            })?;
            let found = select_entry(cat)?;
            g.busy_task = Some(task_tag);
            found
        };
        let busy_guard = BusyTaskGuard(&self.inner);

        let asset = as_asset(&entry);
        let dest = self.cache_dir.join(asset.filename);
        let res = download_verified_asset(
            &self.http,
            asset.kind,
            asset.target_id,
            asset.mirrors,
            &dest,
            asset.size_bytes,
            asset.sha256,
            self.allow_loopback_http,
            on_progress,
        )
        .await;

        if let Err(e) = &res {
            let telemetry = self.inner.lock().unwrap().cfg.telemetry_enabled;
            self.persist_last_error(telemetry, Some(e.to_string()));
        }

        let verified_path = res?;
        Ok((entry, verified_path, busy_guard))
    }

    /// 查找并下载指定官方 `.omp` 模型包至暂存目录，完成体积与 SHA-256 校验。
    pub async fn download_model_to_cache<F>(
        &self,
        model_id: &str,
        runtime_version: &str,
        on_progress: F,
    ) -> Result<(ModelReleaseEntry, PathBuf, BusyTaskGuard<'_>)>
    where
        F: FnMut(UpdateProgressEvent),
    {
        self.download_catalog_asset(
            format!("model:{model_id}"),
            |cat| {
                let m = cat
                    .models
                    .releases
                    .iter()
                    .find(|x| x.model_id == model_id)
                    .cloned()
                    .ok_or_else(|| {
                        anyhow::Error::new(UpdaterError::invalid_argument(format!(
                            "在线目录中未找到模型：{model_id}"
                        )))
                    })?;
                if let Err(reason) = check_model_runtime_compat(&m, runtime_version) {
                    return Err(anyhow::Error::new(UpdaterError::invalid_argument(format!(
                        "模型 {model_id} 与当前运行时不兼容：{reason}"
                    ))));
                }
                Ok(m)
            },
            |m| ResolvedAsset {
                kind: "model",
                target_id: &m.model_id,
                filename: &m.filename,
                size_bytes: m.size_bytes,
                sha256: &m.sha256,
                mirrors: &m.mirrors,
            },
            on_progress,
        )
        .await
    }

    /// 查找并下载指定官方 `.olp` 扩展词库包至暂存目录，完成体积与 SHA-256 校验。
    pub async fn download_lexicon_to_cache<F>(
        &self,
        lexicon_id: &str,
        runtime_version: &str,
        on_progress: F,
    ) -> Result<(LexiconReleaseEntry, PathBuf, BusyTaskGuard<'_>)>
    where
        F: FnMut(UpdateProgressEvent),
    {
        self.download_catalog_asset(
            format!("lexicon:{lexicon_id}"),
            |cat| {
                let found = cat
                    .lexicons
                    .releases
                    .iter()
                    .find(|x| x.lexicon_id == lexicon_id)
                    .cloned()
                    .ok_or_else(|| {
                        anyhow::Error::new(UpdaterError::invalid_argument(format!(
                            "官方目录中未找到扩展词库包：{lexicon_id}"
                        )))
                    })?;
                if let Err(reason) = check_lexicon_runtime_compat(&found, runtime_version) {
                    return Err(anyhow::Error::new(UpdaterError::invalid_argument(format!(
                        "词库包 {lexicon_id} 与当前运行时不兼容：{reason}"
                    ))));
                }
                Ok(found)
            },
            |e| ResolvedAsset {
                kind: "lexicon",
                target_id: &e.lexicon_id,
                filename: &e.filename,
                size_bytes: e.size_bytes,
                sha256: &e.sha256,
                mirrors: &e.mirrors,
            },
            on_progress,
        )
        .await
    }

    /// 查找并下载指定官方 `.orp` 规则包至暂存目录，完成体积与 SHA-256 校验。
    pub async fn download_rule_to_cache<F>(
        &self,
        rule_id: &str,
        runtime_version: &str,
        on_progress: F,
    ) -> Result<(RuleReleaseEntry, PathBuf, BusyTaskGuard<'_>)>
    where
        F: FnMut(UpdateProgressEvent),
    {
        self.download_catalog_asset(
            format!("rule:{rule_id}"),
            |cat| {
                let found = cat
                    .rules
                    .releases
                    .iter()
                    .find(|x| x.rule_id == rule_id)
                    .cloned()
                    .ok_or_else(|| {
                        anyhow::Error::new(UpdaterError::invalid_argument(format!(
                            "官方目录中未找到规则包：{rule_id}"
                        )))
                    })?;
                if let Err(reason) = check_rule_runtime_compat(&found, runtime_version) {
                    return Err(anyhow::Error::new(UpdaterError::invalid_argument(format!(
                        "规则包 {rule_id} 与当前运行时不兼容：{reason}"
                    ))));
                }
                Ok(found)
            },
            |e| ResolvedAsset {
                kind: "rule",
                target_id: &e.rule_id,
                filename: &e.filename,
                size_bytes: e.size_bytes,
                sha256: &e.sha256,
                mirrors: &e.mirrors,
            },
            on_progress,
        )
        .await
    }
}
