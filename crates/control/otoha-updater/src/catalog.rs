//! 更新目录拉取、OpenPGP 验签、匿名心跳上报与自动更新目标决策模块。
//!
//! 职责：实现 `check_now`、`fetch_and_verify_catalog`、匿名心跳发送及模型/程序/扩展包自动更新目标筛选。
//! 边界：未获用户显式同意时绝不发起网络请求；所有网络响应受体积上限与防回放单调序号保护。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    CheckOutcome, CheckingGuard, MAX_CATALOG_RESPONSE_BYTES, UpdaterService,
    error::UpdaterError,
    platform::{current_arch, current_os},
    state::mutate_persisted_state,
    types::{CatalogPayload, HeartbeatPayload, SignedCatalogEnvelope},
    verify::{is_allowed_url, strip_build_metadata, verify_catalog_envelope_with_keys},
};
use anyhow::{Context, Result, bail};
use chrono::Utc;
use futures_util::StreamExt;
use std::time::Duration;

pub(crate) enum FetchCatalogResult {
    NotModified,
    Updated {
        envelope: SignedCatalogEnvelope,
        catalog: Box<CatalogPayload>,
        new_etag: Option<String>,
    },
}

impl UpdaterService {
    /// 执行一次在线更新目录拉取、OpenPGP 验签、可选匿名心跳上报与自动更新目标决策。
    ///
    /// `force_manual == true` 时未授权直接返回 `CONSENT_REQUIRED`；`false` 时静默跳过。
    pub async fn check_now(
        &self,
        active_model_id: &str,
        runtime_version: &str,
        force_manual: bool,
    ) -> Result<CheckOutcome> {
        let (endpoint, etag, min_seq, telemetry_eligible, telemetry_payload) = {
            let mut g = self.inner.lock().unwrap();
            if !g.cfg.consent_decided || !g.cfg.update_check_enabled {
                if force_manual {
                    return Err(anyhow::Error::new(UpdaterError::consent_required(
                        "当前处于离线模式或尚未授权联网检测，请先运行 otohactl update consent 或在设置中开启「更新检测」",
                    )));
                }
                return Ok(CheckOutcome {
                    skipped_no_consent: true,
                    skipped_no_endpoint: false,
                    telemetry_sent: false,
                    auto_model_target: None,
                    auto_app_target: None,
                });
            }
            let ep = self.effective_endpoint_from(&g.cfg);
            if ep.is_empty() {
                let telemetry = g.cfg.telemetry_enabled;
                drop(g);
                self.persist_last_error(telemetry, Some("尚未配置更新服务端点地址".to_owned()));
                return Ok(CheckOutcome {
                    skipped_no_consent: false,
                    skipped_no_endpoint: true,
                    telemetry_sent: false,
                    auto_model_target: None,
                    auto_app_target: None,
                });
            }
            if !is_allowed_url(&ep, self.allow_loopback_http) {
                let msg = format!("拒绝不安全的更新服务地址（仅允许 https://）：{ep}");
                let telemetry = g.cfg.telemetry_enabled;
                drop(g);
                self.persist_last_error(telemetry, Some(msg.clone()));
                return Err(anyhow::Error::new(UpdaterError::invalid_argument(msg)));
            }
            if g.checking {
                return Err(anyhow::Error::new(UpdaterError::task_busy(
                    "更新检查正在进行中，请稍候",
                )));
            }
            g.checking = true;
            g.last_error = None;

            let today_utc = Utc::now().format("%Y-%m-%d").to_string();
            let send_telemetry = g.cfg.telemetry_enabled
                && g.state.client_id.is_some()
                && g.state.last_telemetry_utc_day.as_deref() != Some(today_utc.as_str());
            let hb = send_telemetry.then(|| HeartbeatPayload {
                client_id: g.state.client_id.clone().unwrap_or_default(),
                os: current_os().to_owned(),
                arch: current_arch().to_owned(),
                app_version: strip_build_metadata(&self.app_version).to_owned(),
                model_id: if active_model_id.trim().is_empty() {
                    "none".to_owned()
                } else {
                    active_model_id.trim().to_owned()
                },
                channel: g.cfg.channel.clone(),
            });
            let effective_etag = g.catalog.as_ref().and_then(|_| g.state.last_etag.clone());
            (
                ep,
                effective_etag,
                g.state.last_verified_seq,
                send_telemetry,
                hb,
            )
        };
        let _checking_guard = CheckingGuard(&self.inner);

        let fetch_res = self
            .fetch_and_verify_catalog(&endpoint, etag.as_deref(), min_seq)
            .await;

        let mut telemetry_sent = false;
        if fetch_res.is_ok()
            && telemetry_eligible
            && let Some(hb) = telemetry_payload
        {
            telemetry_sent = self.send_heartbeat_best_effort(&endpoint, &hb).await;
        }

        match fetch_res {
            Ok(FetchCatalogResult::NotModified) => {
                let now_iso = Utc::now().to_rfc3339();
                let today_utc = Utc::now().format("%Y-%m-%d").to_string();
                let telemetry_now = self.inner.lock().unwrap().cfg.telemetry_enabled;
                let next_state = mutate_persisted_state(
                    &self.state_io_lock,
                    &self.state_path,
                    telemetry_now,
                    |st| {
                        st.last_checked_at = Some(now_iso);
                        st.last_error = None;
                        if telemetry_sent && telemetry_now {
                            st.last_telemetry_utc_day = Some(today_utc);
                        }
                    },
                );
                let mut g = self.inner.lock().unwrap();
                if let Ok(st) = next_state {
                    g.state = st;
                }
                g.last_error = None;
                Ok(CheckOutcome {
                    skipped_no_consent: false,
                    skipped_no_endpoint: false,
                    telemetry_sent,
                    auto_model_target: self.decide_auto_model_target_locked(
                        &g,
                        active_model_id,
                        runtime_version,
                    ),
                    auto_app_target: self.decide_auto_app_download_locked(&g),
                })
            }
            Ok(FetchCatalogResult::Updated {
                envelope,
                catalog,
                new_etag,
            }) => {
                let now_iso = Utc::now().to_rfc3339();
                let today_utc = Utc::now().format("%Y-%m-%d").to_string();
                let cat_seq = catalog.catalog_seq;
                let cat_pub = catalog.published_at.clone();
                let env_for_state = envelope.clone();
                let telemetry_now = self.inner.lock().unwrap().cfg.telemetry_enabled;
                let next_state = mutate_persisted_state(
                    &self.state_io_lock,
                    &self.state_path,
                    telemetry_now,
                    |st| {
                        st.last_verified_seq = cat_seq;
                        st.last_verified_published_at = Some(cat_pub);
                        st.last_checked_at = Some(now_iso);
                        st.last_etag = new_etag;
                        st.cached_envelope = Some(env_for_state);
                        st.last_error = None;
                        if telemetry_sent && telemetry_now {
                            st.last_telemetry_utc_day = Some(today_utc);
                        }
                    },
                );
                let mut g = self.inner.lock().unwrap();
                if let Ok(st) = next_state {
                    g.state = st;
                }
                g.verified_sig_format = Some(envelope.sig_format);
                g.verified_key_id = Some(envelope.key_id);
                g.catalog = Some(*catalog);
                g.last_error = None;
                Ok(CheckOutcome {
                    skipped_no_consent: false,
                    skipped_no_endpoint: false,
                    telemetry_sent,
                    auto_model_target: self.decide_auto_model_target_locked(
                        &g,
                        active_model_id,
                        runtime_version,
                    ),
                    auto_app_target: self.decide_auto_app_download_locked(&g),
                })
            }
            Err(e) => {
                let telemetry_now = self.inner.lock().unwrap().cfg.telemetry_enabled;
                self.persist_last_error(telemetry_now, Some(e.to_string()));
                Err(e)
            }
        }
    }

    pub(crate) async fn fetch_and_verify_catalog(
        &self,
        endpoint: &str,
        etag: Option<&str>,
        min_seq: u64,
    ) -> Result<FetchCatalogResult> {
        let url = format!("{endpoint}/v1/catalog");
        let mut req = self.http.get(&url).timeout(Duration::from_secs(15));
        if let Some(tag) = etag {
            req = req.header(reqwest::header::IF_NONE_MATCH, tag);
        }
        let resp = req
            .send()
            .await
            .with_context(|| format!("连接更新服务失败：{url}"))?;

        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(FetchCatalogResult::NotModified);
        }
        if !resp.status().is_success() {
            bail!("更新目录拉取失败（HTTP {}）", resp.status());
        }

        let new_etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        if let Some(cl) = resp.content_length()
            && cl > MAX_CATALOG_RESPONSE_BYTES as u64
        {
            bail!("更新目录响应超过安全大小上限（{MAX_CATALOG_RESPONSE_BYTES} 字节）");
        }
        let mut body_bytes = Vec::with_capacity(
            resp.content_length()
                .and_then(|cl| usize::try_from(cl).ok())
                .map(|cl| cl.min(MAX_CATALOG_RESPONSE_BYTES))
                .unwrap_or(8 * 1024),
        );
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.context("读取更新目录响应体失败")?;
            if body_bytes.len().saturating_add(chunk.len()) > MAX_CATALOG_RESPONSE_BYTES {
                bail!("更新目录响应超过安全大小上限（{MAX_CATALOG_RESPONSE_BYTES} 字节）");
            }
            body_bytes.extend_from_slice(&chunk);
        }
        let envelope: SignedCatalogEnvelope = serde_json::from_slice(&body_bytes)
            .context("解析更新目录签名信封 JSON 失败")?;
        let catalog = verify_catalog_envelope_with_keys(
            &envelope,
            &self.trusted_keys,
            min_seq,
            self.allow_loopback_http,
        )?;
        Ok(FetchCatalogResult::Updated {
            envelope,
            catalog: Box::new(catalog),
            new_etag,
        })
    }

    pub(crate) async fn send_heartbeat_best_effort(
        &self,
        endpoint: &str,
        payload: &HeartbeatPayload,
    ) -> bool {
        let url = format!("{endpoint}/v1/telemetry/heartbeat");
        match self
            .http
            .post(&url)
            .timeout(Duration::from_secs(8))
            .json(payload)
            .send()
            .await
        {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }
}
