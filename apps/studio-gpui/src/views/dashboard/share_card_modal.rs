//! 纯 Rust 本地打字统计分享卡片弹窗外壳、实时预览舞台与安全落盘。
//!
//! 对齐 `ShareCardModal.vue`：
//! - `modal_dialog_with_options`（`max_w(px(760.0))`）；
//! - 左侧实时预览：`gpui::img` 直接渲染 `rasterize_share_card_png(&svg, 1.0)` 缓存位图；
//! - 右侧控制与导出由 `share_card_controls` 子模块协同渲染。

use gpui::{
    App, Context, Div, FontWeight, ImageSource, IntoElement, ObjectFit, ParentElement, Styled,
    StyledImage, div, img, px,
};
use otoha_fluent_widgets::{FluentTheme, ModalOptions, apply_mono, modal_dialog_with_options};

use crate::data::{
    ShareCardAspect, ShareCardOptions, StatsRange, StatsReport, build_share_card_svg,
    rasterize_share_card_png, share_card_filename, write_unique_share_card,
};
use crate::platform::default_host;
use crate::shell::{StudioAppShell, lock_overlay_scroll};
use crate::views::dashboard::share_card_controls::{ShareControlsView, render_controls_column};
use crate::views::dashboard::state::{
    ShareFeedbackTone, cached_share_preview, current_share_options, ensure_signature_input,
    update_ui_state, with_ui_state,
};

/// 渲染本地打字统计分享卡片预览与导出弹窗。
pub(super) fn render(
    report: &StatsReport,
    range: StatsRange,
    runtime_version: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let sig_input = ensure_signature_input(theme, cx);
    let (
        modal_seq,
        card_theme,
        aspect,
        show_scheme,
        show_model,
        show_sig,
        copied_png,
        feedback,
        saved_path,
        saved_dir,
        opts,
    ) = with_ui_state(cx, |st| {
        (
            st.share_seq,
            st.share_theme,
            st.share_aspect,
            st.share_show_scheme,
            st.share_show_model,
            st.share_show_signature,
            st.share_copied_png,
            st.share_feedback.clone(),
            st.share_saved_path.clone(),
            st.share_saved_dir.clone(),
            current_share_options(st, runtime_version),
        )
    });

    let has_data = report.overview.chars_total > 0;
    let preview_stage = render_preview_stage(report, &opts, has_data, aspect, theme, cx);
    let controls_col = render_controls_column(
        ShareControlsView {
            report,
            range,
            opts: &opts,
            has_data,
            card_theme,
            aspect,
            show_scheme,
            show_model,
            show_sig,
            copied_png,
            feedback,
            saved_path,
            saved_dir,
            sig_input,
        },
        theme,
        cx,
    );

    let body = div()
        .w_full()
        .grid()
        .grid_cols(12)
        .gap(px(16.0))
        .child(div().col_span(7).min_w_0().child(preview_stage))
        .child(div().col_span(5).min_w_0().child(controls_col))
        .into_any_element();

    let shell_close = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "dash-share-card-modal",
        "生成本地打字统计分享图",
        Some("仅聚合本机零明文统计数值，绝不包含任何汉字、拼音或应用原文".into()),
        body,
        None,
        ModalOptions::default()
            .with_max_w(px(760.0))
            .with_close_button(true)
            .with_transition(false, modal_seq),
        theme,
        move |_w, cx| {
            update_ui_state(cx, |st| st.share_open = false);
            shell_close.update(cx, |_s, cx| cx.notify());
        },
    ))
}

fn render_preview_stage(
    report: &StatsReport,
    opts: &ShareCardOptions,
    has_data: bool,
    aspect: ShareCardAspect,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let preview_content = if !has_data {
        div()
            .w_full()
            .h(px(320.0))
            .rounded(theme.radius.md)
            .border_1()
            .border_dashed()
            .border_color(theme.border_strong)
            .bg(theme.bg_panel.opacity(0.75))
            .px(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("当前时间范围内暂无打字数据"),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("可切换右侧时间范围为「30 天」或「全部」，或打字后再试。"),
            )
    } else {
        match cached_share_preview(report, opts, cx) {
            Ok(image) => {
                let (w_px, h_px) = match aspect {
                    ShareCardAspect::Landscape => (px(396.0), px(223.0)),
                    ShareCardAspect::Portrait => (px(255.0), px(340.0)),
                };
                div()
                    .w_full()
                    .h(px(360.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .rounded(theme.radius.md)
                            .border_1()
                            .border_color(theme.border_strong)
                            .overflow_hidden()
                            .shadow(theme.modal_shadows())
                            .child(
                                img(ImageSource::Image(image))
                                    .w(w_px)
                                    .h(h_px)
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
            }
            Err(err) => div()
                .w_full()
                .h(px(320.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme.error)
                .child(err),
        }
    };

    let res_label = match aspect {
        ShareCardAspect::Landscape => "2400 × 1350 (2× PNG)",
        ShareCardAspect::Portrait => "1800 × 2400 (2× PNG)",
    };

    div()
        .w_full()
        .h_full()
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_sunken)
        .p(px(14.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(preview_content)
        .child(
            apply_mono(div())
                .text_size(px(10.5))
                .text_color(theme.text_muted)
                .child(format!("输出分辨率：{res_label} · 原生矢量 SVG 同步可用")),
        )
}

/// 将分享卡片按 2× PNG 或无损 SVG 写入系统分享卡片目录并更新反馈状态。
pub(super) fn save_share_card(
    report: &StatsReport,
    range: StatsRange,
    opts: &ShareCardOptions,
    as_png: bool,
    cx: &mut App,
) {
    let host = default_host();
    let svg = build_share_card_svg(report, opts);
    let result = host.share_card_dir().and_then(|dir| {
        let (ext, bytes) = if as_png {
            ("png", rasterize_share_card_png(&svg, 2.0)?)
        } else {
            ("svg", svg.into_bytes())
        };
        let filename = share_card_filename(range.as_key(), opts.aspect, ext);
        let path = write_unique_share_card(&dir, &filename, &bytes)?;
        Ok((dir, path))
    });
    match result {
        Ok((dir, path)) => update_ui_state(cx, |st| {
            st.share_saved_dir = Some(dir);
            st.share_saved_path = Some(path);
            st.share_feedback = Some((
                ShareFeedbackTone::Ok,
                if as_png {
                    "已保存 2× 高清 PNG 分享卡片".to_owned()
                } else {
                    "已保存无损矢量 SVG 分享卡片".to_owned()
                },
            ));
        }),
        Err(err) => update_ui_state(cx, |st| {
            st.share_feedback = Some((ShareFeedbackTone::Error, format!("保存失败：{err}")));
        }),
    }
}
