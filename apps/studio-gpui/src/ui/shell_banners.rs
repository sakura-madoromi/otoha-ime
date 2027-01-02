//! 全局状态横幅组（隐私常驻条、版本失配提醒、零模型引导、官方签名公告）。
//!
//! 统一在工作区顶部按需展示高优先级运行状态，全部使用矢量 SVG 图标与自适应换行。

use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, icon, mono_text, panel_surface,
    status_badge,
};

use crate::state::{AnnouncementSummary, Route, StudioAction, StudioActionExt};
use crate::ui::StudioAppShell;
use crate::ui::shell_chrome::render_offline_banner;

/// 按当前状态渲染顶部全局状态横幅列表（无告警时返回空容器）。
pub(super) fn render_global_banners(
    shell: &StudioAppShell,
    route: Route,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Vec<Div> {
    let (online, privacy_mode, version_mismatch, runtime_ver, has_models, announcements) =
        shell.controller().with_state(|s| {
            (
                s.snapshot.runtime_online,
                s.snapshot.config.privacy_mode,
                s.snapshot.version_mismatch,
                s.snapshot.runtime_version.clone(),
                !s.snapshot.models.is_empty(),
                s.snapshot.updater_ext.active_announcements.clone(),
            )
        });

    let mut banners = Vec::new();
    if !online {
        banners.push(render_offline_banner(theme, cx));
    }
    if online && privacy_mode {
        banners.push(render_privacy_banner(theme, cx));
    }
    if online && version_mismatch {
        banners.push(render_version_mismatch_banner(&runtime_ver, theme, cx));
    }
    if online && !has_models && route != Route::Models {
        banners.push(render_zero_model_banner(theme, cx));
    }
    for ann in announcements {
        banners.push(render_announcement_banner(ann, theme, cx));
    }
    banners
}

fn render_privacy_banner(theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .border_color(theme.warning)
        .bg(theme.warning_bg)
        .px(px(16.0))
        .py(px(11.0))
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
                .items_center()
                .gap(px(10.0))
                .child(icon(IconName::Shield, px(16.0), theme.warning))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(status_badge("隐私模式 ZDR", BadgeTone::Warning, true, theme))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.5))
                                .text_color(theme.text)
                                .child("已暂停写入自学习词库、输入统计与历史上下文。"),
                        ),
                ),
        )
        .child(
            button("banner-exit-privacy", "退出隐私模式", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::SetPrivacyMode(false));
                    cx.notify();
                })),
        )
}

fn render_version_mismatch_banner(
    runtime_ver: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .border_color(theme.warning)
        .px(px(16.0))
        .py(px(11.0))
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
                .items_center()
                .gap(px(10.0))
                .child(icon(IconName::AlertTriangle, px(16.0), theme.warning))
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
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child("检测到前台 Studio 与后台推理守护进程版本不一致"),
                        )
                        .child(
                            mono_text(theme)
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "Studio v{} · Runtime v{runtime_ver}（建议重启对齐）",
                                    env!("OTOHA_BUILD_VERSION")
                                )),
                        ),
                ),
        )
        .child(
            button("banner-restart-mismatch", "重启守护进程", ButtonVariant::Primary, theme)
                .h(px(28.0))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::RestartRuntime);
                    cx.notify();
                })),
        )
}

fn render_zero_model_banner(theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .px(px(16.0))
        .py(px(12.0))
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
                .items_center()
                .gap(px(10.0))
                .child(icon(IconName::Cpu, px(16.0), theme.primary))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(theme.text_secondary)
                        .child("尚未安装本地 OMP 神经模型包，前往「推理引擎」下载推荐模型或导入本地包即可开始整句推理。"),
                ),
        )
        .child(
            button("banner-go-models", "前往推理引擎", ButtonVariant::Primary, theme)
                .h(px(28.0))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.open_route(Route::Models, cx);
                })),
        )
}

fn render_announcement_banner(
    ann: AnnouncementSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (tone, glyph, fg) = match ann.level.as_str() {
        "critical" => (BadgeTone::Error, IconName::XCircle, theme.error),
        "warn" => (BadgeTone::Warning, IconName::AlertTriangle, theme.warning),
        _ => (BadgeTone::Info, IconName::Info, theme.info),
    };
    let ann_id = ann.id.clone();

    let mut row = panel_surface(theme)
        .w_full()
        .min_w_0()
        .px(px(16.0))
        .py(px(11.0))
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
                .child(icon(glyph, px(16.0), fg))
                .child(
                    div()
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
                                .child(status_badge("官方公告", tone, false, theme))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(ann.title),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child(ann.body),
                        ),
                ),
        );

    if ann.dismissible {
        row = row.child(
            button(
                format!("banner-dismiss-{}", ann.id),
                "知道了",
                ButtonVariant::Ghost,
                theme,
            )
            .h(px(26.0))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                this.controller()
                    .dispatch_ext(StudioActionExt::DismissAnnouncement(ann_id.clone()));
                cx.notify();
            })),
        );
    }

    row
}
