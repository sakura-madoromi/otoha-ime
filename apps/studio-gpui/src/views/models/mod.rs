//! 控制面风格推理引擎与扩展包视图（`ModelsView`）。
//!
//! 采用 OMP / OLP / ORP 三段分栏：
//! - OMP：本地模型、每模型独立折叠 SAE 补丁、官方在线目录、已退役归档与 6 项高级解码超参；
//! - OLP / ORP：已装包启停、上下优先级排序、卸载、在线下载与 ORP 动态参数/熔断告警。

mod decoding_section;
mod omp_online;
mod omp_tab;
mod packs_tab;

use std::collections::BTreeMap;

use gpui::{
    Context, Div, Entity, FontWeight, Global, ParentElement, SharedString, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, FluentTextInput, FluentTheme, SegmentOption, page_header, panel_surface,
    segmented_control, slider_track, status_badge, sunken_well,
};

use crate::data::ExtensionPackKind;
use crate::shell::StudioAppShell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum EngineTab {
    #[default]
    Omp,
    Olp,
    Orp,
}

impl EngineTab {
    fn as_key(self) -> &'static str {
        match self {
            Self::Omp => "omp",
            Self::Olp => "olp",
            Self::Orp => "orp",
        }
    }
}

#[derive(Default)]
struct ModelsViewState {
    tab: EngineTab,
    expanded_sae_model: Option<String>,
    show_deprecated_models: bool,
    decoding_expanded: bool,
    expanded_orp_id: Option<String>,
    sae_inputs: BTreeMap<String, Entity<FluentTextInput>>,
}

impl Global for ModelsViewState {}

/// 渲染推理引擎、SAE 补丁与 OLP/ORP 扩展包视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (
        online,
        active_label,
        pinned,
        cfg,
        models,
        patches,
        packs,
        orp_details,
        updater_progress,
        updater_ext,
    ) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.active_model_label().to_owned(),
            s.snapshot.updater.pinned_model_id.clone(),
            s.snapshot.config.clone(),
            s.snapshot.models.clone(),
            s.snapshot.sae_patches.clone(),
            s.snapshot.packs.clone(),
            s.snapshot.orp_details.clone(),
            s.snapshot.updater.progress.clone(),
            s.snapshot.updater_ext.clone(),
        )
    });

    let active_patches = patches.iter().filter(|p| p.active).count();
    let olp_count = packs.iter().filter(|p| p.kind == ExtensionPackKind::Lexicon).count();
    let orp_count = packs.iter().filter(|p| p.kind == ExtensionPackKind::Rule).count();
    let enabled_packs = packs.iter().filter(|p| p.enabled).count();

    let summary_strip = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .gap(px(12.0))
        .child(summary_tile(
            "当前激活模型",
            if online { "在线" } else { "离线" },
            &active_label,
            if pinned.is_some() { "已手动钉选" } else { "随目录自动追新" },
            if online { BadgeTone::Signal } else { BadgeTone::Error },
            theme,
        ))
        .child(summary_tile(
            "SAE 微调补丁",
            if active_patches > 0 { "已挂载" } else { "未挂载" },
            &format!("{active_patches} / {}", patches.len()),
            "按基础模型独立绑定与热切换",
            BadgeTone::Primary,
            theme,
        ))
        .child(summary_tile(
            "扩展词库与规则包",
            if enabled_packs > 0 { "已启用" } else { "未启用" },
            &format!("{enabled_packs} / {}", packs.len()),
            &format!("OLP {olp_count} · ORP {orp_count}"),
            BadgeTone::Info,
            theme,
        ));

    let cur_tab = cx.default_global::<ModelsViewState>().tab;
    let tab_opts = [
        SegmentOption::new("omp", format!("OMP 模型包 ({})", models.len())),
        SegmentOption::new("olp", format!("OLP 词库包 ({olp_count})")),
        SegmentOption::new("orp", format!("ORP 规则包 ({orp_count})")),
    ];
    let shell_tab = cx.entity().clone();
    let tab_bar = segmented_control(
        "models-engine-tab",
        &tab_opts,
        cur_tab.as_key(),
        theme,
        move |id: SharedString, _w, cx| {
            let next = match id.as_ref() {
                "olp" => EngineTab::Olp,
                "orp" => EngineTab::Orp,
                _ => EngineTab::Omp,
            };
            cx.default_global::<ModelsViewState>().tab = next;
            shell_tab.update(cx, |_s, cx| cx.notify());
        },
    );

    let mut page = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(page_header(
            "推理引擎",
            Some("管理本地离线 OMP 模型包、按模型 SAE 补丁、高级解码超参与 OLP/ORP 扩展资源".into()),
            None,
            None,
            theme,
        ))
        .child(summary_strip);

    if let Some(progress) = updater_progress {
        page = page.child(
            sunken_well(theme)
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(progress.stage))
                        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(progress.detail)),
                )
                .child(div().flex_shrink_0().child(slider_track(progress.ratio, theme))),
        );
    }

    let body = match cur_tab {
        EngineTab::Omp => omp_tab::render_omp_tab(
            shell,
            omp_tab::OmpTabCtx {
                online,
                pinned: pinned.as_deref(),
                models: &models,
                patches: &patches,
                online_models: &updater_ext.online_models,
            },
            theme,
            cx,
        )
        .child(decoding_section::render_decoding_section(online, &cfg, theme, cx)),
        EngineTab::Olp => packs_tab::render_packs_tab(
            ExtensionPackKind::Lexicon,
            online,
            &packs,
            &orp_details,
            &updater_ext.online_lexicons,
            theme,
            cx,
        ),
        EngineTab::Orp => packs_tab::render_packs_tab(
            ExtensionPackKind::Rule,
            online,
            &packs,
            &orp_details,
            &updater_ext.online_rules,
            theme,
            cx,
        ),
    };

    page.child(tab_bar).child(body)
}

fn summary_tile(
    label: &str,
    badge: &str,
    figure: &str,
    sub: &str,
    tone: BadgeTone,
    theme: &FluentTheme,
) -> Div {
    panel_surface(theme)
        .flex_1()
        .min_w(px(200.0))
        .px(px(16.0))
        .py(px(14.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(label.to_owned()))
                .child(status_badge(badge.to_owned(), tone, true, theme)),
        )
        .child(div().font_family(theme.font_mono).w_full().min_w_0().truncate().text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(figure.to_owned()))
        .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(theme.text_muted).child(sub.to_owned()))
}
