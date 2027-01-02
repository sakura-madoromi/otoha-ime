//! 偏好设置页视图局部状态（`gpui::Global`）与输入框主题热同步。
//!
//! 隔离于 `StudioAppShell` 私有字段之外，维护 `ClearLearningModal`、`TraceCaptureSection`
//! 与两步 10 秒倒计时 `TraceCaptureConsentModal` 的局部交互态，并为壳层共享输入框挂载回车提交订阅。

use gpui::{
    AnyElement, App, AppContext, AvailableSpace, Bounds, Context, Div, Entity, FocusHandle, Global,
    IntoElement, ParentElement, Pixels, Styled, Subscription, Task, Window, canvas, div, point, px,
    size,
};
use otoha_fluent_widgets::{FluentTextInput, FluentTheme, TextInputEvent, ThemeMode};

use crate::data::{ExtendedConfigPatch, StudioActionExt, TraceKeyInfo};
use crate::shell::StudioAppShell;

use super::trace_actions::{submit_trace_keyword, validate_key_file};

/// 偏好设置页局部交互状态，注册为 `gpui::Global`。
pub(super) struct PreferencesViewState {
    pub(super) trace_keyword_input: Entity<FluentTextInput>,
    pub(super) trace_keyfile_input: Entity<FluentTextInput>,
    pub(super) trace_key_focus: FocusHandle,
    pub(super) _subscriptions: Vec<Subscription>,
    pub(super) last_theme_mode: Option<ThemeMode>,
    pub(super) last_reduced_motion: bool,

    pub(super) clear_learning_open: bool,
    pub(super) clear_learning_include_stats: bool,

    pub(super) trace_expanded: Option<bool>,
    pub(super) trace_show_plaintext: bool,
    pub(super) trace_keyword_error: String,
    pub(super) trace_decrypt_guide_open: bool,
    pub(super) trace_copied_decrypt: bool,
    pub(super) trace_copy_seq: u64,
    pub(super) trace_copy_task: Option<Task<()>>,
    pub(super) trace_disable_modal_open: bool,
    pub(super) trace_clear_modal_open: bool,

    pub(super) consent_open: bool,
    pub(super) consent_step: u8,
    pub(super) consent_key_raw: String,
    pub(super) consent_validating: bool,
    pub(super) consent_key_error: String,
    pub(super) consent_validated_key: Option<TraceKeyInfo>,
    pub(super) consent_gpg_guide_open: bool,
    pub(super) consent_copied_gpg: bool,
    pub(super) consent_copy_seq: u64,
    pub(super) consent_copy_task: Option<Task<()>>,
    pub(super) consent_remaining_secs: u8,
    pub(super) consent_countdown_seq: u64,
    pub(super) consent_countdown_task: Option<Task<()>>,
    pub(super) consent_checked_manifest: bool,
    pub(super) consent_checked_private_key: bool,
    pub(super) consent_saving: bool,
}

impl Global for PreferencesViewState {}

/// 确保全局偏好视图状态已初始化，并在深浅主题或动效偏好变更时同步 Trace 输入框主题。
pub(super) fn ensure_state(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) {
    if !cx.has_global::<PreferencesViewState>() {
        let trace_keyword_input = cx.new(|cx| {
            FluentTextInput::new(
                "输入不希望落盘的敏感字符串（如密钥前缀、身份证号、姓名）",
                *theme,
                cx,
            )
            .with_masked(true)
        });
        let trace_keyfile_input = cx.new(|cx| {
            FluentTextInput::new("输入本地 .asc / .pub / .gpg 公钥文件路径", *theme, cx)
        });

        let sub_app =
            cx.subscribe(shell.app_mode_input(), |shell, input, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Submitted(raw) = ev {
                    let online = shell.controller().with_state(|s| s.snapshot.runtime_online);
                    let trimmed = raw.trim();
                    if online
                        && !trimmed.is_empty()
                        && trimmed.len() <= 128
                        && !trimmed.chars().any(char::is_control)
                    {
                        shell.controller().dispatch_ext(StudioActionExt::SetAppModeState {
                            app: trimmed.to_owned(),
                            mode: Some("en".to_owned()),
                        });
                        input.update(cx, |i, cx| i.set_text("", cx));
                        cx.notify();
                    }
                }
            });
        let sub_excl =
            cx.subscribe(shell.excluded_app_input(), |shell, input, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Submitted(raw) = ev {
                    submit_excluded_app(shell, input, raw, false, cx);
                }
            });
        let sub_stats_excl = cx.subscribe(
            shell.stats_excluded_app_input(),
            |shell, input, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Submitted(raw) = ev {
                    submit_excluded_app(shell, input, raw, true, cx);
                }
            },
        );
        let sub_kw = cx.subscribe(&trace_keyword_input, |shell, _in, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submitted(_)) {
                submit_trace_keyword(shell, cx);
            }
        });
        let sub_keyfile =
            cx.subscribe(&trace_keyfile_input, |shell, _in, ev: &TextInputEvent, cx| {
                if matches!(ev, TextInputEvent::Submitted(_)) {
                    validate_key_file(shell, cx);
                }
            });

        let trace_key_focus = cx.focus_handle();
        cx.set_global(PreferencesViewState {
            trace_keyword_input,
            trace_keyfile_input,
            trace_key_focus,
            _subscriptions: vec![sub_app, sub_excl, sub_stats_excl, sub_kw, sub_keyfile],
            last_theme_mode: Some(theme.mode),
            last_reduced_motion: theme.reduced_motion,
            clear_learning_open: false,
            clear_learning_include_stats: false,
            trace_expanded: None,
            trace_show_plaintext: false,
            trace_keyword_error: String::new(),
            trace_decrypt_guide_open: false,
            trace_copied_decrypt: false,
            trace_copy_seq: 0,
            trace_copy_task: None,
            trace_disable_modal_open: false,
            trace_clear_modal_open: false,
            consent_open: false,
            consent_step: 1,
            consent_key_raw: String::new(),
            consent_validating: false,
            consent_key_error: String::new(),
            consent_validated_key: None,
            consent_gpg_guide_open: false,
            consent_copied_gpg: false,
            consent_copy_seq: 0,
            consent_copy_task: None,
            consent_remaining_secs: 10,
            consent_countdown_seq: 0,
            consent_countdown_task: None,
            consent_checked_manifest: false,
            consent_checked_private_key: false,
            consent_saving: false,
        });
        return;
    }

    let needs_sync = {
        let st = cx.global::<PreferencesViewState>();
        st.last_theme_mode != Some(theme.mode) || st.last_reduced_motion != theme.reduced_motion
    };
    if needs_sync {
        let inputs = {
            let st = cx.global_mut::<PreferencesViewState>();
            st.last_theme_mode = Some(theme.mode);
            st.last_reduced_motion = theme.reduced_motion;
            [st.trace_keyword_input.clone(), st.trace_keyfile_input.clone()]
        };
        for entity in inputs {
            entity.update(cx, |i, cx| i.set_theme(*theme, cx));
        }
    }
}

/// 校验并提交一条隐私直通或排除统计应用标识。
pub(super) fn submit_excluded_app(
    shell: &mut StudioAppShell,
    input: Entity<FluentTextInput>,
    raw: &str,
    is_stats_only: bool,
    cx: &mut Context<StudioAppShell>,
) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(char::is_control) {
        return;
    }
    let (online, mut items) = shell.controller().with_state(|s| {
        let list = if is_stats_only {
            s.snapshot.config.extended.stats_excluded_apps.clone()
        } else {
            s.snapshot.config.extended.excluded_apps.clone()
        };
        (s.snapshot.runtime_online, list)
    });
    if !online {
        return;
    }
    if items.iter().any(|item| item == trimmed) {
        input.update(cx, |i, cx| i.set_text("", cx));
        cx.notify();
        return;
    }
    items.push(trimmed.to_owned());
    let patch = if is_stats_only {
        ExtendedConfigPatch::StatsExcludedApps(items)
    } else {
        ExtendedConfigPatch::ExcludedApps(items)
    };
    shell.controller().dispatch_ext(StudioActionExt::PatchConfig(patch));
    input.update(cx, |i, cx| i.set_text("", cx));
    cx.notify();
}

/// 将模态浮层以窗口全视口尺寸延迟绘制于滚动容器之上，避免被 `overflow_y_scroll` 裁切。
pub(super) fn viewport_overlay(modal: Div) -> AnyElement {
    let mut modal_opt = Some(modal);
    canvas(
        move |_bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let Some(modal_div) = modal_opt.take() else {
                return;
            };
            let vp = window.viewport_size();
            let mut root = div().w(vp.width).h(vp.height).relative().child(modal_div).into_any_element();
            root.layout_as_root(
                size(AvailableSpace::Definite(vp.width), AvailableSpace::Definite(vp.height)),
                window,
                cx,
            );
            window.defer_draw(root, point(px(0.0), px(0.0)), 10, None);
        },
        |_bounds, _state, _window, _cx| {},
    )
    .size(px(0.0))
    .into_any_element()
}
