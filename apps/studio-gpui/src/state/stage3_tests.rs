//! Stage 3 扩展状态机、偏好补丁与 `MemoryBackend` 覆盖单元测试。

use std::collections::BTreeMap;

use super::actions_ext::{ExtendedConfigPatch, FluentUiPrefsPatch, StudioActionExt};
use super::memory_backend::MemoryBackend;
use super::prefs::StudioUiPrefs;
use super::types_catalog::{AnnouncementSummary, OrpPackDetail};
use super::types_runtime::{CustomKeymapSummary, FullUserPhraseEntry};
use super::{ExtensionPackKind, StudioAction, StudioState};

#[test]
fn fluent_ui_prefs_patch_clamps_font_and_validates_enums() {
    let mut prefs = StudioUiPrefs::default();
    let patch = FluentUiPrefsPatch {
        enabled: Some(false),
        theme: Some("light".to_owned()),
        palette: Some("sakura".to_owned()),
        font_size_x10: Some(303),
        reduced_motion: Some(true),
    };
    patch.apply_to(&mut prefs);
    assert!(!prefs.fcitx5_fluent_ui_enabled);
    assert_eq!(prefs.fcitx5_fluent_ui_theme, "light");
    assert_eq!(prefs.fcitx5_fluent_ui_palette, "sakura");
    assert_eq!(prefs.fcitx5_fluent_ui_font_size, 28.0);
    assert!(prefs.fcitx5_fluent_ui_reduced_motion);

    // 非法枚举值被忽略，过小字号钳制至 11.0，步进 0.5 对齐。
    FluentUiPrefsPatch {
        enabled: None,
        theme: Some("neon".to_owned()),
        palette: Some("invalid".to_owned()),
        font_size_x10: Some(80),
        reduced_motion: None,
    }
    .apply_to(&mut prefs);
    assert_eq!(prefs.fcitx5_fluent_ui_theme, "light");
    assert_eq!(prefs.fcitx5_fluent_ui_palette, "sakura");
    assert_eq!(prefs.fcitx5_fluent_ui_font_size, 11.0);
}

#[test]
fn stage3_config_tools_matrix_fuzzy_and_decoding_actions_work() {
    let backend = MemoryBackend::sample_online();
    let mut state = StudioState::load(&backend, StudioUiPrefs::default());

    let dispatch_ext = |st: &mut StudioState, ext: StudioActionExt| {
        st.dispatch(&backend, StudioAction::Ext(Box::new(ext)));
    };

    dispatch_ext(&mut state, StudioActionExt::UpdateFluentUiPrefs(FluentUiPrefsPatch {
        enabled: Some(false),
        ..Default::default()
    }));
    assert!(!state.prefs.fcitx5_fluent_ui_enabled);

    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::PunctAutoCommitKeys(vec![",".into(), ".".into()])));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::DoublePinyinPreeditMode("compact".into())));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::ChunkGridTriggerKey("shift_tab".into())));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::ChunkLowMarginThresholdX100(85)));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::FuzzyPinyinMask(0xFFFF)));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::Typo1EditEnabled(true)));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapX100(425)));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::StatsEnabled(false)));
    dispatch_ext(&mut state, StudioActionExt::PatchConfig(ExtendedConfigPatch::SetToolEnabled {
        key: "calculator".into(),
        enabled: false,
    }));

    let ext = &state.snapshot.config.extended;
    assert_eq!(ext.punct_auto_commit_keys, vec![",", "."]);
    assert_eq!(ext.double_pinyin_preedit_mode, "compact");
    assert_eq!(ext.chunk_grid_trigger_key, "shift_tab");
    assert!((ext.chunk_low_margin_threshold - 0.85).abs() < 1e-4);
    assert_eq!(ext.fuzzy_pinyin_mask, 0x07FF);
    assert!(ext.typo_1edit_enabled);
    assert!((ext.beam_prune_gap - 4.25).abs() < 1e-4);
    assert!(!ext.beam_prune_gap_auto);
    assert!(!ext.tools_enabled.calculator);
    assert!(state.snapshot.stats.stats_paused);
}

#[test]
fn stage3_app_modes_keymap_packs_phrases_updater_and_export() {
    let backend = MemoryBackend::sample_online();
    let mut state = StudioState::load(&backend, StudioUiPrefs::default());

    let dispatch_ext = |st: &mut StudioState, ext: StudioActionExt| {
        st.dispatch(&backend, StudioAction::Ext(Box::new(ext)));
    };

    dispatch_ext(&mut state, StudioActionExt::SetAppModeState {
        app: "kitty".into(),
        mode: Some("en".into()),
    });
    assert!(state.snapshot.observed_app_modes.iter().any(|e| e.app == "kitty" && e.override_mode.as_deref() == Some("en")));
    dispatch_ext(&mut state, StudioActionExt::ResetAppMode { app: Some("kitty".into()) });
    assert_eq!(state.snapshot.observed_app_modes[0].learned_mode, "neutral");

    let mut finals = BTreeMap::new();
    finals.insert("ang".to_owned(), vec!["h".to_owned()]);
    dispatch_ext(&mut state, StudioActionExt::SaveFullCustomKeymap(CustomKeymapSummary {
        id: "custom".into(),
        name: "自定义".into(),
        description: "测试".into(),
        zero_initial_mode: "fixed_o".into(),
        sh_key: "u".into(),
        ch_key: "i".into(),
        zh_key: "v".into(),
        finals,
    }));
    assert_eq!(state.snapshot.config.input_scheme, "custom");
    assert!(state.snapshot.custom_keymap.is_some());

    dispatch_ext(&mut state, StudioActionExt::ImportSaePatchForModel {
        model_id: "otoha-zh-q4_k_m".into(),
        source_path: "/tmp/code.sae".into(),
        auto_activate: true,
    });
    assert!(state.snapshot.sae_patches.iter().any(|p| p.id == "code.sae" && p.active));

    dispatch_ext(&mut state, StudioActionExt::DownloadOnlineModel("otoha-zh-v3".into()));
    assert_eq!(state.snapshot.active_model_id.as_deref(), Some("otoha-zh-v3"));

    dispatch_ext(&mut state, StudioActionExt::DownloadOnlinePack {
        kind: ExtensionPackKind::Lexicon,
        id: "olp-med".into(),
    });
    dispatch_ext(&mut state, StudioActionExt::ReorderPacks {
        kind: ExtensionPackKind::Lexicon,
        ordered_ids: vec!["olp-med".into(), "olp-zh-core".into()],
    });
    assert_eq!(
        state.snapshot.packs.iter().find(|p| p.id == "olp-med").and_then(|p| p.order_index),
        Some(0)
    );
    dispatch_ext(&mut state, StudioActionExt::RemovePack {
        kind: ExtensionPackKind::Lexicon,
        id: "olp-med".into(),
    });
    assert!(!state.snapshot.packs.iter().any(|p| p.id == "olp-med"));

    // ORP detail update noop-safe check when absent; phrases save & import.
    assert_eq!(state.snapshot.orp_details, Vec::<OrpPackDetail>::new());
    dispatch_ext(&mut state, StudioActionExt::SaveFullUserPhrases(vec![FullUserPhraseEntry {
        id: "p1".into(),
        code: "sig".into(),
        text: "祝好".into(),
        weight: 200,
        scheme_filter: "flypy".into(),
        enabled: true,
    }]));
    dispatch_ext(&mut state, StudioActionExt::ImportUserPhrasesText {
        raw_text: "addr\t上海市".into(),
        merge: true,
    });
    assert_eq!(state.snapshot.user_phrases_full.len(), 2);

    // Offline toggle, auto update packs, announcement dismiss, telemetry reset, stats export.
    state.snapshot.updater_ext.active_announcements.push(AnnouncementSummary {
        id: "ann-1".into(),
        level: "info".into(),
        title: "通知".into(),
        body: "正文".into(),
        action_label: None,
        action_url: None,
        dismissible: true,
    });
    dispatch_ext(&mut state, StudioActionExt::SetOfflineMode(true));
    assert!(!state.snapshot.updater.update_check_enabled);
    dispatch_ext(&mut state, StudioActionExt::SetAutoUpdatePacks(true));
    assert!(state.snapshot.updater_ext.auto_update_packs);
    dispatch_ext(&mut state, StudioActionExt::ResetTelemetryId);
    assert!(state.snapshot.updater_ext.client_id.is_some());
    dispatch_ext(&mut state, StudioActionExt::ExportStats { format: "csv".into() });
    assert!(state.snapshot.last_export_content.as_deref().unwrap_or("").starts_with("day,chars"));
}
