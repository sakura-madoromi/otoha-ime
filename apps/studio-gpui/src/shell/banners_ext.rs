//! 零模型引导卡、官方签名公告条与 Trace 删密文快捷确认弹窗（从 `shell/banners.rs` 拆出）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px, relative,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ModalOptions, button, button_with_icon, icon,
    icon_button, modal_dialog_with_options, panel_surface,
};

use crate::data::{
    AnnouncementSummary, OnlineModelEntry, Route, StudioAction, StudioActionExt, UpdaterProgress,
};
use crate::shell::{StudioAppShell, lock_overlay_scroll};

/// 渲染首次安装「零模型」引导卡（支持实时模型下载进度条、联网拉取与本地导入）。
pub(super) fn render_zero_model_banner(
    update_check_enabled: bool,
    recommended: Option<OnlineModelEntry>,
    progress: Option<UpdaterProgress>,
    busy: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let model_progress = progress.filter(|p| p.kind == "model");
    let detail_text = if let Some(ref p) = model_progress {
        if p.mirror_name.is_empty() {
            p.detail.clone()
        } else {
            format!("{}（镜像：{}）", p.detail, p.mirror_name)
        }
    } else if let Some(ref m) = recommended {
        format!(
            "一键下载官方推荐模型「{}」（约 {:.1} MiB，经 GPG 验签与 SHA-256 核验）即可开始打字。",
            m.display_name,
            m.size_bytes as f64 / 1_048_576.0
        )
    } else if !update_check_enabled {
        "当前处于完全离线模式，可导入本地 .omp 模型包，或临时开启联网获取官方模型。".to_owned()
    } else {
        "正在等待模型目录就绪，可立即拉取官方签名目录并一键安装推荐模型，或直接导入本地 .omp 文件。".to_owned()
    };

    let mut top = div()
        .w_full()
        .flex()
        .flex_wrap()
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
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("首次使用引导：尚未安装神经网络模型包（.omp）"),
                )
                .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(detail_text)),
        );

    if model_progress.is_none() {
        let mut actions = div().flex_shrink_0().flex().flex_wrap().items_center().gap(px(8.0));
        if let Some(m) = recommended {
            let model_id = m.model_id;
            actions = actions.child(
                button(
                    "banner-download-rec-model",
                    if busy { "安装中…" } else { "一键下载并启用" },
                    ButtonVariant::Primary,
                    theme,
                )
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !busy {
                        this.run_action_ext_async(
                            StudioActionExt::DownloadOnlineModel(model_id.clone()),
                            cx,
                        );
                    }
                })),
            );
        } else if update_check_enabled {
            actions = actions.child(
                button(
                    "banner-fetch-catalog",
                    if busy { "获取目录中…" } else { "获取官方推荐模型" },
                    ButtonVariant::Primary,
                    theme,
                )
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !busy {
                        this.run_action_async(StudioAction::CheckUpdatesNow, cx);
                    }
                })),
            );
        } else {
            actions = actions.child(
                button(
                    "banner-enable-online-fetch",
                    if busy { "获取中…" } else { "联网获取官方模型" },
                    ButtonVariant::Primary,
                    theme,
                )
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !busy {
                        this.run_action_ext_async(StudioActionExt::EnableOnlineAndFetchModel, cx);
                    }
                })),
            );
        }

        actions = actions.child(
            button("banner-go-models", "导入本地 .omp", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.open_route(Route::Models, cx);
                })),
        );
        top = top.child(actions);
    }

    let mut card = panel_surface(theme)
        .w_full()
        .min_w_0()
        .border_color(theme.primary.opacity(0.32))
        .bg(theme.primary_bg)
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(top);

    if let Some(p) = model_progress {
        let ratio = p.ratio.clamp(0.02, 1.0);
        card = card.child(
            div()
                .w_full()
                .h(px(6.0))
                .rounded(px(999.0))
                .bg(theme.bg_sunken)
                .overflow_hidden()
                .child(div().h_full().w(relative(ratio)).rounded(px(999.0)).bg(theme.primary)),
        );
    }
    card
}

/// 渲染官方签名公告条（支持级别着色、安全外链与一键折叠）。
pub(super) fn render_announcement_banner(
    ann: AnnouncementSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (bg, border, glyph, fg) = match ann.level.as_str() {
        "critical" => (theme.error_bg, theme.error.opacity(0.32), IconName::Shield, theme.error),
        "warning" | "warn" => {
            (theme.warning_bg, theme.warning.opacity(0.35), IconName::AlertTriangle, theme.warning)
        }
        _ => (theme.info_bg, theme.info.opacity(0.28), IconName::Info, theme.info),
    };
    let ann_id = ann.id.clone();

    let mut actions = div().flex_shrink_0().flex().items_center().gap(px(6.0));
    if let Some(url) = ann.action_url {
        let label = ann.action_label.unwrap_or_else(|| "查看详情".to_owned());
        actions = actions.child(
            button(format!("banner-ann-url-{}", ann.id), label, ButtonVariant::Secondary, theme)
                .h(px(26.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::OpenExternalUrl(url.clone()));
                    cx.notify();
                })),
        );
    }
    if ann.dismissible {
        actions = actions.child(
            icon_button(
                format!("banner-dismiss-{}", ann.id),
                IconName::X,
                ButtonVariant::Ghost,
                theme,
            )
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                this.controller()
                    .dispatch_ext(StudioActionExt::DismissAnnouncement(ann_id.clone()));
                cx.notify();
            })),
        );
    }

    panel_surface(theme)
        .w_full()
        .min_w_0()
        .bg(bg)
        .border_color(border)
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_start()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_start()
                .gap(px(10.0))
                .child(div().pt(px(2.0)).child(icon(glyph, px(16.0), fg)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(ann.title),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child(ann.body),
                        ),
                ),
        )
        .child(actions)
}

/// 渲染 Trace 顶栏横幅「一键删除密文」快捷二次确认弹窗。
pub(super) fn render_clear_trace_confirm_modal(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let busy = shell.controller().is_busy();
    let tr = shell.trace_clear_transition();
    let body = div()
        .text_size(px(12.5))
        .text_color(theme.text_secondary)
        .child("将立即清零内存待落盘缓冲，并物理删除本机密文目录内全部 .jsonl.pgp 文件。此操作不可恢复，不会更改当前开关配置。")
        .into_any_element();

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            button("trace-clear-cancel", "取消", ButtonVariant::Secondary, theme)
                .on_click(cx.listener(|this, _ev, _w, cx| this.close_trace_clear_confirm(cx))),
        )
        .child(
            button_with_icon(
                "trace-clear-confirm",
                IconName::Trash,
                if busy { "删除中…" } else { "确认彻底删除" },
                ButtonVariant::Danger,
                theme,
            )
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if !busy {
                    this.close_trace_clear_confirm(cx);
                    this.run_action_ext_async(StudioActionExt::ClearTraceData, cx);
                }
            })),
        )
        .into_any_element();

    let entity = cx.entity().clone();
    let opts = ModalOptions::default()
        .with_max_w(px(440.0))
        .with_transition(tr.is_closing(), tr.generation());
    lock_overlay_scroll(modal_dialog_with_options(
        "otoha-trace-clear-confirm",
        "确认一键删除全部加密诊断密文",
        None,
        body,
        Some(footer),
        opts,
        theme,
        move |_w, cx| {
            entity.update(cx, |s, cx| s.close_trace_clear_confirm(cx));
        },
    ))
}
