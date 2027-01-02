//! 推理引擎 OMP 官方在线模型库与已退役归档渲染器。
//!
//! 完整对齐 `ModelsView.vue`：
//! - 离线/空目录引导空态与无现役模型空态；
//! - 中文轨道标签（旗舰/轻量/测试，与推荐徽章共存）；
//! - 准确区分使用中 / 需升级程序 / 已安装有效模型「切换启用」 / 「下载并启用」；
//! - 已退役模型归档折叠区（`superseded_by` 替代提示与次级「下载」按钮）。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, button_with_icon,
    disclosure_section_toned, mono_text, panel_surface, status_badge, CardTone,
};

use super::{ModelsViewState, format_mib, replacement_label, text_tooltip};
use crate::data::{ModelSummary, OnlineModelEntry, StudioAction, StudioActionExt, StudioSnapshot};
use crate::shell::StudioAppShell;

pub(super) fn render_online_catalog(
    snap: &StudioSnapshot,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online = snap.runtime_online;
    let busy = snap.updater_ext.busy_task.is_some();
    let active_id = snap.active_model_id.as_deref().unwrap_or("");
    let all_online = &snap.updater_ext.online_models;
    let (active_online, retired_online): (Vec<&OnlineModelEntry>, Vec<&OnlineModelEntry>) =
        all_online.iter().partition(|m| !m.deprecated);

    let mut out = div().w_full().min_w_0().flex().flex_col().gap(px(12.0));

    if all_online.is_empty() {
        let msg = if snap.updater.update_check_enabled {
            "尚未获取在线模型目录，可点击右上角刷新按钮"
        } else {
            "当前处于离线模式；可在「检查更新」中开启联网检测，或直接「导入 .omp」"
        };
        return out.child(
            panel_surface(theme)
                .w_full()
                .px(px(20.0))
                .py(px(36.0))
                .flex()
                .justify_center()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(msg),
        );
    }

    if active_online.is_empty() {
        out = out.child(
            panel_surface(theme)
                .w_full()
                .px(px(20.0))
                .py(px(30.0))
                .flex()
                .justify_center()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("当前暂无现役在线模型，可展开下方「已退役模型」查看历史归档"),
        );
    } else {
        let mut list = div().w_full().min_w_0().flex().flex_col().gap(px(10.0));
        for (idx, item) in active_online.iter().enumerate() {
            list = list.child(render_active_online_card(
                idx,
                item,
                active_id,
                online,
                busy,
                &snap.models,
                theme,
                cx,
            ));
        }
        out = out.child(list);
    }

    if !retired_online.is_empty() {
        let show_retired = cx.default_global::<ModelsViewState>().show_deprecated_models;
        let mut retired_list = div().w_full().min_w_0().flex().flex_col();
        for (idx, item) in retired_online.iter().enumerate() {
            retired_list = retired_list.child(render_retired_row(
                idx,
                item,
                active_id,
                online,
                busy,
                all_online,
                &snap.models,
                theme,
                cx,
            ));
        }

        out = out.child(disclosure_section_toned(
            "models-retired-fold",
            Some(IconName::Tray),
            format!("已退役模型（{}）", retired_online.len()),
            Some("历史归档版本，建议优先使用现役模型".into()),
            None,
            CardTone::Default,
            show_retired,
            theme,
            |_w, cx| {
                let st = cx.default_global::<ModelsViewState>();
                st.show_deprecated_models = !st.show_deprecated_models;
            },
            retired_list.into_any_element(),
        ));
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn render_active_online_card(
    idx: usize,
    item: &OnlineModelEntry,
    active_id: &str,
    online: bool,
    busy: bool,
    installed: &[ModelSummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_active = item.model_id == active_id;
    let is_installed_valid = installed
        .iter()
        .any(|m| m.id == item.model_id && m.valid && m.compatible);
    let title = if item.display_name.is_empty() {
        item.model_id.as_str()
    } else {
        item.display_name.as_str()
    };

    let mut title_row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(title.to_owned()));
    if item.preferred {
        title_row = title_row.child(status_badge("推荐", BadgeTone::Primary, false, theme));
    }
    title_row = title_row.child(
        mono_text(theme)
            .text_size(px(12.0))
            .text_color(theme.text_muted)
            .child(format!("{} · {}", track_label(&item.track), format_mib(item.size_bytes))),
    );

    let mut left = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0)).child(title_row);
    if !item.summary.is_empty() {
        left = left.child(div().text_size(px(12.0)).text_color(theme.text_muted).child(item.summary.clone()));
    }

    let action = if is_active {
        status_badge("使用中", BadgeTone::Signal, true, theme).into_any_element()
    } else if !item.compatible {
        let reason = item
            .incompatibility_reason
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("需要运行时 >= {}", item.min_runtime_version));
        div()
            .id(format!("online-model-incompat-{idx}"))
            .tooltip(text_tooltip(reason, *theme))
            .child(status_badge("需升级程序", BadgeTone::Error, false, theme))
            .into_any_element()
    } else if is_installed_valid {
        let mid = item.model_id.clone();
        let mut btn = button(format!("online-model-sw-{idx}"), "切换启用", ButtonVariant::Secondary, theme).h(px(30.0));
        if !online {
            btn = btn.opacity(0.45);
        } else {
            btn = btn.on_click(cx.listener(move |this, _ev, _w, cx| {
                this.run_action_async(StudioAction::SwitchModel(mid.clone()), cx);
            }));
        }
        btn.into_any_element()
    } else {
        let mid = item.model_id.clone();
        let mut btn = button_with_icon(
            format!("online-model-dl-{idx}"),
            IconName::Globe,
            "下载并启用",
            ButtonVariant::Primary,
            theme,
        )
        .h(px(30.0));
        if !online || busy {
            btn = btn.opacity(0.45);
        } else {
            btn = btn.on_click(cx.listener(move |this, _ev, _w, cx| {
                this.run_action_ext_async(StudioActionExt::DownloadOnlineModelWithOptions {
                    model_id: mid.clone(),
                    auto_switch: true,
                }, cx);
            }));
        }
        btn.into_any_element()
    };

    let mut tip = format!("模型 ID：{}\n版本：v{}", item.model_id, item.version);
    if !item.license.is_empty() {
        tip.push_str(&format!("\n许可：{}", item.license));
    }

    let mut card = panel_surface(theme).w_full().min_w_0();
    if is_active {
        card = card.border_color(theme.primary.opacity(0.45)).bg(theme.primary_bg.opacity(0.25));
    }
    card.child(
        div()
            .id(format!("online-model-card-{idx}"))
            .w_full()
            .min_w_0()
            .px(px(18.0))
            .py(px(14.0))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .tooltip(text_tooltip(tip, *theme))
            .child(left)
            .child(div().flex_shrink_0().child(action)),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_retired_row(
    idx: usize,
    item: &OnlineModelEntry,
    active_id: &str,
    online: bool,
    busy: bool,
    all_online: &[OnlineModelEntry],
    installed: &[ModelSummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_active = item.model_id == active_id;
    let is_installed_valid = installed
        .iter()
        .any(|m| m.id == item.model_id && m.valid && m.compatible);
    let title = if item.display_name.is_empty() {
        item.model_id.as_str()
    } else {
        item.display_name.as_str()
    };

    let mut left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(title.to_owned()))
                .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text_muted).child(format_mib(item.size_bytes))),
        );
    if let Some(sup) = item.superseded_by.as_deref().filter(|s| !s.is_empty()) {
        let rep = replacement_label(sup, all_online, installed);
        left = left.child(div().text_size(px(11.5)).text_color(theme.text_muted).child(format!("已由 {rep} 替代")));
    }

    let action = if is_active {
        status_badge("使用中", BadgeTone::Signal, true, theme).into_any_element()
    } else if !item.compatible {
        div().text_size(px(12.0)).text_color(theme.text_muted).child("不兼容").into_any_element()
    } else if is_installed_valid {
        let mid = item.model_id.clone();
        let mut btn = button(format!("retired-model-sw-{idx}"), "切换启用", ButtonVariant::Secondary, theme).h(px(28.0));
        if !online {
            btn = btn.opacity(0.45);
        } else {
            btn = btn.on_click(cx.listener(move |this, _ev, _w, cx| {
                this.run_action_async(StudioAction::SwitchModel(mid.clone()), cx);
            }));
        }
        btn.into_any_element()
    } else {
        let mid = item.model_id.clone();
        let mut btn = button(format!("retired-model-dl-{idx}"), "下载", ButtonVariant::Secondary, theme).h(px(28.0));
        if !online || busy {
            btn = btn.opacity(0.45);
        } else {
            btn = btn.on_click(cx.listener(move |this, _ev, _w, cx| {
                this.run_action_ext_async(StudioActionExt::DownloadOnlineModelWithOptions {
                    model_id: mid.clone(),
                    auto_switch: false,
                }, cx);
            }));
        }
        btn.into_any_element()
    };

    let mut row = div()
        .w_full()
        .min_w_0()
        .py(px(10.0))
        .opacity(0.88)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(left)
        .child(div().flex_shrink_0().child(action));
    if idx > 0 {
        row = row.border_t_1().border_color(theme.border_subtle);
    }
    row
}

fn track_label(track: &str) -> &str {
    match track {
        "flagship" => "旗舰",
        "lite" => "轻量",
        "beta" => "测试",
        other if !other.is_empty() => other,
        _ => "标准",
    }
}
