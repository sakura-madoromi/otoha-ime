//! 控制面风格推理引擎与扩展包视图（`ModelsView`）。
//!
//! 对齐 `ModelsView.vue` 的三段架构与零卡片嵌套约束：
//! - `PageHeader #actions` 承载 `OMP / OLP / ORP` 分段切换与统一刷新按钮；
//! - 顶部紧凑活跃模型状态条（含零模型警告条、SAE/OLP/ORP 快捷计数、退役提示、回滚上一版与取消锁定）；
//! - OMP（已安装/官方库分段、可折叠 `.omp` 导入、嵌入式 SAE 补丁槽与 6 项高级解码超参）；
//! - OLP / ORP（合并排序、热升级、推荐组合、优先级重排、熔断告警与全类型 ORP 参数编辑器）。

mod active_strip;
mod decoding_section;
mod omp_online;
mod omp_tab;
mod orp_settings;
mod packs_row;
mod packs_tab;
mod sae_well;

use std::collections::BTreeMap;

use gpui::{
    AnyView, App, AppContext, Context, Div, Entity, FontWeight, Global, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, SegmentOption, ThemeMode, icon_button,
    mono_text, page_header, panel_surface, segmented_control, slider_track,
};

use crate::data::{
    ExtensionPackKind, ModelSummary, OnlineModelEntry, StudioAction, UpdaterProgress,
};
use crate::shell::StudioAppShell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum EngineTab {
    #[default]
    Omp,
    Olp,
    Orp,
}

impl EngineTab {
    pub(super) fn as_key(self) -> &'static str {
        match self {
            Self::Omp => "omp",
            Self::Olp => "olp",
            Self::Orp => "orp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum OmpListTab {
    #[default]
    Installed,
    Online,
}

impl OmpListTab {
    pub(super) fn as_key(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Online => "online",
        }
    }
}

pub(super) struct ModelsViewState {
    pub(super) tab: EngineTab,
    pub(super) omp_list_tab: Option<OmpListTab>,
    pub(super) show_omp_import: bool,
    pub(super) omp_import_subscribed: bool,
    pub(super) switching_model_id: Option<String>,
    pub(super) expanded_sae_model: Option<String>,
    pub(super) sae_import_open_model: Option<String>,
    pub(super) sae_auto_activate: bool,
    pub(super) sae_inputs: BTreeMap<String, Entity<FluentTextInput>>,
    pub(super) show_deprecated_models: bool,
    pub(super) decoding_expanded: bool,
    pub(super) show_olp_import: bool,
    pub(super) show_orp_import: bool,
    pub(super) olp_import_input: Option<Entity<FluentTextInput>>,
    pub(super) orp_import_input: Option<Entity<FluentTextInput>>,
    pub(super) expanded_orp_id: Option<String>,
    pub(super) orp_drafts: BTreeMap<String, BTreeMap<String, String>>,
    pub(super) orp_text_inputs: BTreeMap<(String, String), Entity<FluentTextInput>>,
    pub(super) last_theme: Option<(ThemeMode, bool)>,
}

impl Default for ModelsViewState {
    fn default() -> Self {
        Self {
            tab: EngineTab::Omp,
            omp_list_tab: None,
            show_omp_import: false,
            omp_import_subscribed: false,
            switching_model_id: None,
            expanded_sae_model: None,
            sae_import_open_model: None,
            sae_auto_activate: true,
            sae_inputs: BTreeMap::new(),
            show_deprecated_models: false,
            decoding_expanded: false,
            show_olp_import: false,
            show_orp_import: false,
            olp_import_input: None,
            orp_import_input: None,
            expanded_orp_id: None,
            orp_drafts: BTreeMap::new(),
            orp_text_inputs: BTreeMap::new(),
            last_theme: None,
        }
    }
}

impl Global for ModelsViewState {}

/// 渲染推理引擎、SAE 补丁与 OLP/ORP 扩展包视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let snap = shell.controller().with_state(|s| s.snapshot.clone());
    let online = snap.runtime_online;
    sync_view_input_themes(*theme, cx);

    {
        let st = cx.default_global::<ModelsViewState>();
        if st.switching_model_id.as_deref() == snap.active_model_id.as_deref() {
            st.switching_model_id = None;
        }
    }

    let cur_tab = cx.default_global::<ModelsViewState>().tab;
    let update_check_enabled = snap.updater.update_check_enabled;
    let tab_opts = [
        SegmentOption::new("omp", "模型 (OMP)"),
        SegmentOption::new("olp", "词库 (OLP)"),
        SegmentOption::new("orp", "规则 (ORP)"),
    ];
    let shell_tab = cx.entity().clone();
    let header_actions = div()
        .flex().items_center().gap(px(8.0))
        .child(segmented_control(
            "models-engine-tab",
            &tab_opts,
            cur_tab.as_key(),
            theme,
            move |id: SharedString, _w, cx| {
                cx.default_global::<ModelsViewState>().tab = match id.as_ref() {
                    "olp" => EngineTab::Olp,
                    "orp" => EngineTab::Orp,
                    _ => EngineTab::Omp,
                };
                shell_tab.update(cx, |_s, cx| cx.notify());
            },
        ))
        .child(
            icon_button("models-header-refresh", IconName::RefreshCw, ButtonVariant::Secondary, theme)
                .size(px(32.0))
                .tooltip(text_tooltip("重新扫描本地模型与刷新官方目录", *theme))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        let act = if update_check_enabled {
                            StudioAction::CheckUpdatesNow
                        } else {
                            StudioAction::Refresh
                        };
                        this.run_action_async(act, cx);
                    }
                })),
        )
        .into_any_element();

    let mut page = div()
        .w_full().min_w_0().flex().flex_col().gap(px(16.0))
        .child(page_header(
            "推理引擎",
            Some("管理本地神经模型、单模型 SAE 补丁与跨模型扩展包".into()),
            None,
            Some(header_actions),
            theme,
        ));

    if online && !snap.model_ready {
        page = page.child(active_strip::render_zero_model_banner(theme));
    } else if let Some(active_model) = snap
        .models
        .iter()
        .find(|m| m.active || snap.active_model_id.as_deref() == Some(m.id.as_str()))
    {
        page = page.child(active_strip::render_active_model_strip(active_model, &snap, theme, cx));
    }

    let body = match cur_tab {
        EngineTab::Omp => omp_tab::render_omp_tab(shell, &snap, theme, cx).child(
            decoding_section::render_decoding_section(
                online,
                snap.supports_dag || snap.models.iter().any(|m| m.active && m.supports_dag()),
                &snap.config,
                theme,
                cx,
            ),
        ),
        EngineTab::Olp => packs_tab::render_packs_tab(ExtensionPackKind::Lexicon, &snap, theme, cx),
        EngineTab::Orp => packs_tab::render_packs_tab(ExtensionPackKind::Rule, &snap, theme, cx),
    };

    page.child(body)
}

pub(super) fn render_progress_banner(
    progress: Option<&UpdaterProgress>,
    expected_kind: &str,
    theme: &FluentTheme,
) -> Option<Div> {
    let prog = progress?;
    if prog.stage == "done" || (!prog.kind.is_empty() && prog.kind != expected_kind) {
        return None;
    }
    let pct = if prog.percent > 0.0 { prog.percent } else { f64::from(prog.ratio) * 100.0 }.clamp(0.0, 100.0);
    let label = if prog.target_id.is_empty() {
        prog.detail.clone()
    } else if prog.detail.is_empty() {
        format!("正在获取 {}", prog.target_id)
    } else {
        format!("正在获取 {}：{}", prog.target_id, prog.detail)
    };
    Some(
        panel_surface(theme)
            .w_full().min_w_0().px(px(16.0)).py(px(12.0)).flex().flex_col().gap(px(8.0))
            .child(
                div().w_full().flex().items_center().justify_between().gap(px(10.0))
                    .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(label))
                    .child(mono_text(theme).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.primary).child(format!("{pct:.1}%"))),
            )
            .child(div().w_full().child(slider_track((pct / 100.0) as f32, theme).w_full().h(px(6.0)))),
    )
}

pub(super) fn format_mib(bytes: u64) -> String {
    if bytes == 0 { "—".to_owned() } else { format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)) }
}

pub(super) fn replacement_label(
    superseded_by: &str,
    online: &[OnlineModelEntry],
    local: &[ModelSummary],
) -> String {
    online
        .iter()
        .find(|m| m.model_id == superseded_by && !m.display_name.is_empty())
        .map(|m| m.display_name.clone())
        .or_else(|| local.iter().find(|m| m.id == superseded_by).map(|m| m.title().to_owned()))
        .unwrap_or_else(|| superseded_by.to_owned())
}

pub(super) fn is_semver_newer(remote: &str, local: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let core = s.trim().trim_start_matches('v').split(['-', '+']).next().unwrap_or("");
        let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
    };
    parse(remote) > parse(local)
}

fn sync_view_input_themes(theme: FluentTheme, cx: &mut Context<StudioAppShell>) {
    let key = (theme.mode, theme.reduced_motion);
    if cx.default_global::<ModelsViewState>().last_theme == Some(key) {
        return;
    }
    let entities: Vec<Entity<FluentTextInput>> = {
        let st = cx.default_global::<ModelsViewState>();
        st.last_theme = Some(key);
        let mut v: Vec<Entity<FluentTextInput>> = st.sae_inputs.values().cloned().collect();
        v.extend(st.orp_text_inputs.values().cloned());
        if let Some(e) = &st.olp_import_input { v.push(e.clone()); }
        if let Some(e) = &st.orp_import_input { v.push(e.clone()); }
        v
    };
    for entity in entities {
        entity.update(cx, |i, cx| i.set_theme(theme, cx));
    }
}

struct SimpleTooltip {
    text: SharedString,
    theme: FluentTheme,
}

impl Render for SimpleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(360.0)).px(px(10.0)).py(px(6.0))
            .rounded(self.theme.radius.sm).bg(self.theme.bg_elevated)
            .border_1().border_color(self.theme.border_strong)
            .shadow(self.theme.card_shadows_hover())
            .text_size(px(11.5)).text_color(self.theme.text)
            .child(self.text.clone())
    }
}

pub(super) fn text_tooltip(
    text: impl Into<SharedString>,
    theme: FluentTheme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_w, cx| {
        let t = text.clone();
        cx.new(|_| SimpleTooltip { text: t, theme }).into()
    }
}
