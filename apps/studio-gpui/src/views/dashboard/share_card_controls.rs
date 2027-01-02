//! 分享卡片弹窗右侧配置选项与反馈提示栏。

use std::path::PathBuf;

use gpui::{
    App, ClickEvent, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    FluentTextInput, FluentTheme, IconName, SegmentOption, apply_mono, icon, segmented_control,
    toggle_switch,
};

use crate::data::{
    ShareCardAspect, ShareCardOptions, ShareCardTheme, StatsRange, StatsReport, StudioAction,
};
use crate::shell::StudioAppShell;
use crate::views::dashboard::share_card_actions::render_export_actions;
use crate::views::dashboard::state::{ShareFeedbackTone, update_ui_state};

/// 分享卡片右侧控制列视图输入参数。
pub(super) struct ShareControlsView<'a> {
    /// 当前统计报表。
    pub(super) report: &'a StatsReport,
    /// 当前时间窗。
    pub(super) range: StatsRange,
    /// 当前渲染选项。
    pub(super) opts: &'a ShareCardOptions,
    /// 当前报表是否存在打字数据。
    pub(super) has_data: bool,
    /// 当前卡片主题。
    pub(super) card_theme: ShareCardTheme,
    /// 当前卡片画幅。
    pub(super) aspect: ShareCardAspect,
    /// 是否显示主力输入方案。
    pub(super) show_scheme: bool,
    /// 是否显示主力模型名。
    pub(super) show_model: bool,
    /// 是否附带自定义署名。
    pub(super) show_sig: bool,
    /// 复制 PNG 成功提示态。
    pub(super) copied_png: bool,
    /// 底部反馈消息。
    pub(super) feedback: Option<(ShareFeedbackTone, String)>,
    /// 最近保存的文件路径。
    pub(super) saved_path: Option<PathBuf>,
    /// 最近保存的目录路径。
    pub(super) saved_dir: Option<PathBuf>,
    /// 署名输入框实体。
    pub(super) sig_input: Entity<FluentTextInput>,
}

/// 渲染分享卡片弹窗右侧配置与导出操作栏。
pub(super) fn render_controls_column(
    view: ShareControlsView<'_>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let range_opts = [
        SegmentOption::new("today", "今日"),
        SegmentOption::new("7d", "7 天"),
        SegmentOption::new("30d", "30 天"),
        SegmentOption::new("all", "全部"),
    ];
    let shell_range = cx.entity().clone();
    let show_sig = view.show_sig;
    let show_scheme = view.show_scheme;
    let show_model = view.show_model;

    let mut sig_block = div().w_full().flex().flex_col().gap(px(6.0)).child(toggle_row(
        "share-opt-sig",
        "附带自定义署名",
        show_sig,
        theme,
        cx.listener(move |_s, _ev, _w, cx| {
            update_ui_state(cx, |st| st.share_show_signature = !show_sig);
            cx.notify();
        }),
    ));
    if show_sig {
        sig_block = sig_block.child(view.sig_input);
    }

    let mut top = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            section_block("统计时间范围", theme).child(segmented_control(
                "share-range-seg",
                &range_opts,
                view.range.as_key(),
                theme,
                move |id: SharedString, _w, cx| {
                    if let Some(next) = StatsRange::from_key(id.as_ref()) {
                        shell_range.update(cx, |shell, cx| {
                            shell.controller().dispatch(StudioAction::SetStatsRange(next));
                            cx.notify();
                        });
                    }
                },
            )),
        )
        .child(render_aspect_row(view.aspect, theme, cx))
        .child(render_theme_row(view.card_theme, theme, cx))
        .child(
            div()
                .w_full()
                .pt(px(10.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(toggle_row(
                    "share-opt-scheme",
                    "显示主力输入方案",
                    show_scheme,
                    theme,
                    cx.listener(move |_s, _ev, _w, cx| {
                        update_ui_state(cx, |st| st.share_show_scheme = !show_scheme);
                        cx.notify();
                    }),
                ))
                .child(toggle_row(
                    "share-opt-model",
                    "显示主力模型名",
                    show_model,
                    theme,
                    cx.listener(move |_s, _ev, _w, cx| {
                        update_ui_state(cx, |st| st.share_show_model = !show_model);
                        cx.notify();
                    }),
                ))
                .child(sig_block),
        );

    if let Some((tone, msg)) = view.feedback {
        top = top.child(render_feedback_box(tone, msg, view.saved_path, theme));
    }

    let actions = render_export_actions(
        view.report,
        view.range,
        view.opts,
        view.has_data,
        view.copied_png,
        view.saved_dir,
        theme,
        cx,
    );

    div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(12.0))
        .child(top)
        .child(actions)
}

fn render_aspect_row(
    aspect: ShareCardAspect,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    section_block("画幅比例", theme).child(
        div()
            .w_full()
            .grid()
            .grid_cols(2)
            .gap(px(8.0))
            .child(choice_pill(
                "share-aspect-landscape",
                IconName::AppWindow,
                "横版 16:9",
                aspect == ShareCardAspect::Landscape,
                theme,
                cx.listener(|_s, _ev, _w, cx| {
                    update_ui_state(cx, |st| st.share_aspect = ShareCardAspect::Landscape);
                    cx.notify();
                }),
            ))
            .child(choice_pill(
                "share-aspect-portrait",
                IconName::PanelLeft,
                "竖版 3:4",
                aspect == ShareCardAspect::Portrait,
                theme,
                cx.listener(|_s, _ev, _w, cx| {
                    update_ui_state(cx, |st| st.share_aspect = ShareCardAspect::Portrait);
                    cx.notify();
                }),
            )),
    )
}

fn render_theme_row(
    card_theme: ShareCardTheme,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    section_block("卡片配色", theme).child(
        div()
            .w_full()
            .grid()
            .grid_cols(2)
            .gap(px(8.0))
            .child(choice_pill(
                "share-theme-dark",
                IconName::Moon,
                "极光暗夜",
                card_theme == ShareCardTheme::Dark,
                theme,
                cx.listener(|_s, _ev, _w, cx| {
                    update_ui_state(cx, |st| st.share_theme = ShareCardTheme::Dark);
                    cx.notify();
                }),
            ))
            .child(choice_pill(
                "share-theme-light",
                IconName::Sun,
                "宣纸浅青",
                card_theme == ShareCardTheme::Light,
                theme,
                cx.listener(|_s, _ev, _w, cx| {
                    update_ui_state(cx, |st| st.share_theme = ShareCardTheme::Light);
                    cx.notify();
                }),
            )),
    )
}

fn render_feedback_box(
    tone: ShareFeedbackTone,
    msg: String,
    saved_path: Option<PathBuf>,
    theme: &FluentTheme,
) -> Div {
    let (bdr, bg, fg) = match tone {
        ShareFeedbackTone::Ok => (theme.primary.opacity(0.40), theme.primary_bg, theme.primary),
        ShareFeedbackTone::Warn => (theme.warning.opacity(0.45), theme.warning_bg, theme.warning),
        ShareFeedbackTone::Error => (theme.error.opacity(0.45), theme.error_bg, theme.error),
    };
    let mut box_el = div()
        .w_full()
        .rounded(theme.radius.sm)
        .border_1()
        .border_color(bdr)
        .bg(bg)
        .px(px(10.0))
        .py(px(8.0))
        .text_size(px(11.0))
        .text_color(fg)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(msg);
    if let Some(path) = saved_path {
        box_el = box_el.child(
            apply_mono(div())
                .text_size(px(10.0))
                .opacity(0.88)
                .child(path.display().to_string()),
        );
    }
    box_el
}

fn section_block(label: &str, theme: &FluentTheme) -> Div {
    div().w_full().flex().flex_col().gap(px(6.0)).child(
        div()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_secondary)
            .child(label.to_owned()),
    )
}

fn choice_pill(
    id: &'static str,
    ico: IconName,
    label: &'static str,
    active: bool,
    theme: &FluentTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let fg = if active { theme.primary } else { theme.text_secondary };
    let (hover_border, hover_fg) = (theme.border_strong, theme.text);
    div()
        .id(id)
        .h(px(32.0))
        .px(px(10.0))
        .rounded(theme.radius.sm)
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_size(px(12.0))
        .when(active, |d| {
            d.border_color(theme.primary)
                .bg(theme.primary_bg)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.primary)
        })
        .when(!active, |d| {
            d.border_color(theme.border)
                .bg(theme.bg_sunken)
                .text_color(theme.text_secondary)
                .hover(move |s| s.border_color(hover_border).text_color(hover_fg))
        })
        .on_click(on_click)
        .child(icon(ico, px(14.0), fg))
        .child(label)
}

fn toggle_row(
    id: &'static str,
    label: &'static str,
    checked: bool,
    theme: &FluentTheme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(label))
        .child(toggle_switch(id, checked, false, theme).on_click(on_click))
}
