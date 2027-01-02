//! `fcitx5-otoha-ui` 流畅动效候选框 5 项偏好热同步设置分组。

use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div,
};
use otoha_fluent_widgets::{
    FluentTheme, IconName, SegmentOption, segmented_control, settings_card, settings_group,
    slider_row, toggle_switch,
};

use crate::data::FluentUiPrefsPatch;
use crate::data::prefs::StudioUiPrefs;
use crate::shell::StudioAppShell;

/// 渲染 `fcitx5-otoha-ui` 流畅动效候选框 5 项偏好分组。
pub(super) fn render_fluent_ui_group(
    prefs: &StudioUiPrefs,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let enabled = prefs.fcitx5_fluent_ui_enabled;
    let ui_theme = prefs.fcitx5_fluent_ui_theme.clone();
    let palette = prefs.fcitx5_fluent_ui_palette.clone();
    let font_size_x10 = (prefs.fcitx5_fluent_ui_font_size * 10.0).round() as u16;
    let reduced = prefs.fcitx5_fluent_ui_reduced_motion;

    let theme_opts = [
        SegmentOption::new("auto", "自动"),
        SegmentOption::new("light", "浅色"),
        SegmentOption::new("dark", "深色"),
    ];
    let palette_opts = [
        SegmentOption::new("otoha", "音羽青蓝"),
        SegmentOption::new("sakura", "朦胧微樱"),
    ];

    let shell_theme = cx.entity().clone();
    let shell_palette = cx.entity().clone();
    let shell_dec = cx.entity().clone();
    let shell_inc = cx.entity().clone();

    let ratio = ((f32::from(font_size_x10) - 110.0) / (280.0 - 110.0)).clamp(0.0, 1.0);
    let font_label = format!("{:.1} px", f32::from(font_size_x10) / 10.0);

    settings_group(
        "流畅动效候选框",
        Some("热同步配置到 fcitx5-otoha-ui（写入 studio_ui.json）".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Sparkles),
                "启用流畅动效候选框",
                Some("开启基于物理弹簧与分层材质的候选浮层渲染".into()),
                toggle_switch("pref-fluent-enabled", enabled, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                            enabled: Some(!enabled),
                            ..Default::default()
                        });
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Palette),
                "候选框明暗模式",
                Some("自动跟随系统深浅色或强制锁定浅色/深色外观".into()),
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .child(segmented_control(
                        "pref-fluent-theme",
                        &theme_opts,
                        &ui_theme,
                        theme,
                        move |id: SharedString, _w, cx| {
                            shell_theme.update(cx, |s, cx| {
                                s.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                                    theme: Some(id.to_string()),
                                    ..Default::default()
                                });
                                cx.notify();
                            });
                        },
                    ))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Layers),
                "候选框主色调",
                Some("在音羽青蓝（Otoha Teal）与朦胧微樱（Sakura）间切换".into()),
                segmented_control(
                    "pref-fluent-palette",
                    &palette_opts,
                    &palette,
                    theme,
                    move |id: SharedString, _w, cx| {
                        shell_palette.update(cx, |s, cx| {
                            s.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                                palette: Some(id.to_string()),
                                ..Default::default()
                            });
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Hash),
                "候选框基础字号",
                Some("按 0.5 px 步进调节候选词显示大小（范围 11.0–28.0 px）".into()),
                slider_row(
                    "pref-fluent-fontsize",
                    font_label,
                    ratio,
                    font_size_x10 > 110,
                    font_size_x10 < 280,
                    theme,
                    move |_w, cx| {
                        shell_dec.update(cx, |s, cx| {
                            s.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                                font_size_x10: Some(font_size_x10.saturating_sub(5)),
                                ..Default::default()
                            });
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        shell_inc.update(cx, |s, cx| {
                            s.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                                font_size_x10: Some((font_size_x10 + 5).min(280)),
                                ..Default::default()
                            });
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::EyeOff),
                "减弱动效",
                Some("同时应用于 Otoha Studio 界面与流畅动效候选框".into()),
                toggle_switch("pref-fluent-reduced", reduced, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                            reduced_motion: Some(!reduced),
                            ..Default::default()
                        });
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
        ],
        theme,
    )
}
