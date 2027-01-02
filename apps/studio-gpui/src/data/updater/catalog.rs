//! `otoha-updater` 在线目录、公告、历史版本、OpenPGP 验签与心跳预览映射器。

use otoha_protocol::types::{AnnouncementEntry, UpdaterStateSnapshot};
use otoha_updater::{
    UpdaterService,
    verify::{check_lexicon_runtime_compat, check_model_runtime_compat, check_rule_runtime_compat},
};

use crate::data::{
    AnnouncementSummary, AppReleaseHistoryItem, ExtensionPackKind, OnlineModelEntry,
    OnlinePackEntry, TelemetryPreviewSummary, UpdaterExtendedSummary,
};

fn map_announcement(a: &AnnouncementEntry) -> AnnouncementSummary {
    AnnouncementSummary {
        id: a.id.clone(),
        level: a.level.clone(),
        title: a.title.clone(),
        body: a.body.clone(),
        action_label: a.action_label.clone(),
        action_url: a.action_url.clone(),
        dismissible: a.dismissible,
    }
}

/// 将已验签目录、公告、历史版本、OpenPGP 验签元信息与心跳预览映射为 `UpdaterExtendedSummary`。
pub(crate) fn map_updater_extended(
    raw: &UpdaterStateSnapshot,
    updater: &UpdaterService,
    active_model_id: &str,
    runtime_version: &str,
) -> UpdaterExtendedSummary {
    let compat_ver = if runtime_version.trim().is_empty() {
        raw.app_version.as_str()
    } else {
        runtime_version
    };
    let asset_key = format!("{}-{}", raw.os, raw.arch);
    let preview = updater.preview_telemetry_payload(active_model_id);
    let active_announcements = raw.active_announcements.iter().map(map_announcement).collect();
    let all_matching_announcements = raw
        .all_matching_announcements
        .iter()
        .map(map_announcement)
        .collect();

    let (app_releases, online_models, online_lexicons, online_rules) = match &raw.catalog {
        Some(cat) => {
            let apps = cat
                .apps
                .releases
                .iter()
                .map(|r| AppReleaseHistoryItem {
                    version: r.version.clone(),
                    channel: r.channel.clone(),
                    published_at: r.published_at.clone(),
                    preferred: r.preferred,
                    yanked: r.yanked,
                    security_fix: r.security_fix,
                    notes_md: r.notes_md.clone(),
                    release_page_url: r.release_page_url.clone(),
                    linux_hint: r.linux_hint.clone(),
                    git_commit: r.git_commit.clone(),
                    asset_size_bytes: r.assets.get(&asset_key).map(|a| a.size_bytes),
                })
                .collect();
            let models = cat
                .models
                .releases
                .iter()
                .map(|m| {
                    let compat = check_model_runtime_compat(m, compat_ver);
                    OnlineModelEntry {
                        model_id: m.model_id.clone(),
                        display_name: m.display_name.clone(),
                        version: m.version.clone(),
                        track: m.track.clone(),
                        preferred: m.preferred,
                        recommended_for_track: m.recommended_for_track,
                        deprecated: m.deprecated,
                        superseded_by: m.superseded_by.clone(),
                        compatible: compat.is_ok(),
                        incompatibility_reason: compat.err(),
                        size_bytes: m.size_bytes,
                        summary: m.summary.clone(),
                        notes_md: m.notes_md.clone(),
                        min_runtime_version: m.min_runtime_version.clone(),
                        license: m.license.clone(),
                        required_capabilities: m.required_capabilities.clone(),
                    }
                })
                .collect();
            let lexicons = cat
                .lexicons
                .releases
                .iter()
                .map(|l| OnlinePackEntry {
                    id: l.lexicon_id.clone(),
                    kind: ExtensionPackKind::Lexicon,
                    display_name: l.display_name.clone(),
                    version: l.version.clone(),
                    role: l.role.clone(),
                    deprecated: l.deprecated,
                    size_bytes: l.size_bytes,
                    compatible: check_lexicon_runtime_compat(l, compat_ver).is_ok(),
                    summary: l.summary.clone(),
                    domain_tags: l.domain_tags.clone(),
                    permissions: Vec::new(),
                    license: l.license.clone(),
                    min_runtime_version: l.min_runtime_version.clone(),
                    entry_count: l.entry_count,
                    superseded_by: l.superseded_by.clone(),
                })
                .collect();
            let rules = cat
                .rules
                .releases
                .iter()
                .map(|r| OnlinePackEntry {
                    id: r.rule_id.clone(),
                    kind: ExtensionPackKind::Rule,
                    display_name: r.display_name.clone(),
                    version: r.version.clone(),
                    role: String::new(),
                    deprecated: r.deprecated,
                    size_bytes: r.size_bytes,
                    compatible: check_rule_runtime_compat(r, compat_ver).is_ok(),
                    summary: r.summary.clone(),
                    domain_tags: Vec::new(),
                    permissions: r.permissions.clone(),
                    license: r.license.clone(),
                    min_runtime_version: r.min_runtime_version.clone(),
                    entry_count: None,
                    superseded_by: r.superseded_by.clone(),
                })
                .collect();
            (apps, models, lexicons, rules)
        }
        None => (Vec::new(), Vec::new(), Vec::new(), Vec::new()),
    };

    let preferred_app = raw.preferred_app_release.as_ref();

    UpdaterExtendedSummary {
        auto_update_packs: raw.settings.auto_update_packs,
        model_update_scope: raw.settings.model_update_scope.clone(),
        auto_download_app_update: raw.settings.auto_download_app_update,
        verified_sig_format: raw.verified_sig_format.clone(),
        verified_key_id: raw.verified_key_id.clone(),
        verified_catalog_seq: raw.verified_catalog_seq,
        can_auto_update_app: raw.can_auto_update_app,
        app_update_available: raw.app_update_available,
        endpoint_configured: raw.endpoint_configured,
        effective_endpoint: raw.effective_endpoint.clone(),
        checking: raw.checking,
        busy_task: raw.busy_task.clone(),
        background_poller_active: raw.background_poller_active,
        poll_interval_secs: raw.poll_interval_secs,
        previous_model_id: raw.settings.previous_model_id.clone(),
        last_auto_updated_model_id: raw.settings.last_auto_updated_model_id.clone(),
        preferred_app_security_fix: preferred_app.is_some_and(|r| r.security_fix),
        preferred_app_notes_md: preferred_app.map(|r| r.notes_md.clone()).unwrap_or_default(),
        preferred_app_release_page_url: preferred_app.and_then(|r| r.release_page_url.clone()),
        last_error: raw.last_error.clone(),
        client_id: raw.settings.client_id.clone(),
        last_telemetry_utc_day: raw.settings.last_telemetry_utc_day.clone(),
        telemetry_preview: Some(TelemetryPreviewSummary {
            client_id: preview.client_id,
            os: preview.os,
            arch: preview.arch,
            app_version: preview.app_version,
            model_id: preview.model_id,
            channel: preview.channel,
        }),
        active_announcements,
        all_matching_announcements,
        app_releases,
        online_models,
        online_lexicons,
        online_rules,
        non_self_hosted_upgrade_cmd: preferred_app.and_then(|r| r.linux_hint.clone()),
    }
}
