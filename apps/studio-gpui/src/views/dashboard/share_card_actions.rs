//! 分享卡片弹窗底部导出与剪贴板操作区（复制 PNG / 保存 2× PNG / 保存 SVG / 打开目录）。

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Div, Image, ImageFormat, ParentElement, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{ButtonVariant, FluentTheme, IconName, button_with_icon};

use crate::data::{
    ShareCardOptions, StatsRange, StatsReport, build_share_card_svg, rasterize_share_card_png,
};
use crate::platform::default_host;
use crate::shell::StudioAppShell;
use crate::views::dashboard::share_card_modal::save_share_card;
use crate::views::dashboard::state::{ShareFeedbackTone, update_ui_state};

/// 渲染分享卡片弹窗底部 4 项导出与目录快捷按钮。
#[allow(clippy::too_many_arguments)]
pub(super) fn render_export_actions(
    report: &StatsReport,
    range: StatsRange,
    opts: &ShareCardOptions,
    has_data: bool,
    copied_png: bool,
    saved_dir: Option<PathBuf>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (report_copy, opts_copy) = (report.clone(), opts.clone());
    let copy_btn = button_with_icon(
        "share-copy-png",
        if copied_png { IconName::Check } else { IconName::Copy },
        if copied_png { "已复制 PNG" } else { "复制 PNG" },
        ButtonVariant::Primary,
        theme,
    )
    .w_full()
    .when(has_data, |b| {
        b.on_click(cx.listener(move |_s, _ev, _w, cx| {
            let svg = build_share_card_svg(&report_copy, &opts_copy);
            match rasterize_share_card_png(&svg, 2.0) {
                Ok(bytes) => {
                    let image = Image::from_bytes(ImageFormat::Png, bytes);
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    let seq = update_ui_state(cx, |st| {
                        st.share_copied_png = true;
                        st.share_copied_seq = st.share_copied_seq.wrapping_add(1);
                        st.share_feedback = Some((
                            ShareFeedbackTone::Ok,
                            "已复制 2× 高清 PNG 到剪贴板，可直接粘贴分享".to_owned(),
                        ));
                        st.share_copied_seq
                    });
                    cx.spawn(async move |shell, cx| {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        let _ = shell.update(cx, |_s, cx| {
                            let cleared = update_ui_state(cx, |st| {
                                if st.share_copied_seq == seq && st.share_copied_png {
                                    st.share_copied_png = false;
                                    true
                                } else {
                                    false
                                }
                            });
                            if cleared {
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
                Err(err) => update_ui_state(cx, |st| {
                    st.share_feedback =
                        Some((ShareFeedbackTone::Error, format!("生成 PNG 失败：{err}")));
                }),
            }
            cx.notify();
        }))
    })
    .when(!has_data, |b| b.opacity(0.45));

    let (report_png, opts_png) = (report.clone(), opts.clone());
    let save_png_btn = button_with_icon(
        "share-save-png",
        IconName::Tray,
        "保存高清 PNG (2×)",
        ButtonVariant::Secondary,
        theme,
    )
    .w_full()
    .text_size(px(12.0))
    .when(has_data, |b| {
        b.on_click(cx.listener(move |_s, _ev, _w, cx| {
            save_share_card(&report_png, range, &opts_png, true, cx);
            cx.notify();
        }))
    })
    .when(!has_data, |b| b.opacity(0.45));

    let (report_svg, opts_svg) = (report.clone(), opts.clone());
    let save_svg_btn = button_with_icon(
        "share-save-svg",
        IconName::Layers,
        "保存 SVG",
        ButtonVariant::Secondary,
        theme,
    )
    .w_full()
    .text_size(px(12.0))
    .when(has_data, |b| {
        b.on_click(cx.listener(move |_s, _ev, _w, cx| {
            save_share_card(&report_svg, range, &opts_svg, false, cx);
            cx.notify();
        }))
    })
    .when(!has_data, |b| b.opacity(0.45));

    let open_dir_btn = button_with_icon(
        "share-open-dir",
        IconName::Package,
        "打开目录",
        ButtonVariant::Ghost,
        theme,
    )
    .w_full()
    .h(px(28.0))
    .text_size(px(12.0))
    .on_click(cx.listener(move |_s, _ev, _w, cx| {
        let host = default_host();
        let target_dir = saved_dir.clone().map(Ok).unwrap_or_else(|| host.share_card_dir());
        if let Err(err) = target_dir.and_then(|dir| {
            std::fs::create_dir_all(&dir)?;
            host.open_local_dir(&dir)
        }) {
            update_ui_state(cx, |st| {
                st.share_feedback =
                    Some((ShareFeedbackTone::Error, format!("打开目录失败：{err}")));
            });
            cx.notify();
        }
    }));

    div()
        .w_full()
        .pt(px(10.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(copy_btn)
        .child(
            div()
                .w_full()
                .grid()
                .grid_cols(2)
                .gap(px(8.0))
                .child(save_png_btn)
                .child(save_svg_btn),
        )
        .child(open_dir_btn)
}
