//! `fcitx5-otoha-ui` 流畅动效候选框（Fluent 2）5 项偏好热同步设置分组。
//!
//! 1:1 对齐 `FluentUiSection.vue`：
//! - 关闭总开关时条件隐藏下方 4 项子配置；
//! - 配色顺序严格为「跟随 Studio / 深色 / 浅色」；
//! - 色调分段选项附带 `SegmentOption::with_dot` 色点（音羽青蓝 `#24c4b6` / 朦胧微樱 `#e6a4b5`）；
//! - 字号整数按 `14 px` 显示、半像素按 `17.5 px` 显示；
//! - 动效模式采用三态分段选择器（自动 / 完整 / 减弱），仅作用于候选框，不影响 Studio 自身界面。

use gpui::{
    Context, Div, Hsla, IntoElement, ParentElement, Rgba, SharedString, StatefulInteractiveElement,
    Styled, div,
};
use otoha_fluent_widgets::{
    FluentTheme, IconName, SegmentOption, segmented_control, settings_card, settings_group,
    slider_row, toggle_switch,
};

use crate::data::FluentUiPrefsPatch;
use crate::data::prefs::StudioUiPrefs;
use crate::shell::StudioAppShell;

fn swatch_hsla(r: u8, g: u8, b: u8) -> Hsla {
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    }
    .into()
}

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
    let motion_mode = prefs.effective_fluent_ui_motion_mode();

    let mut rows = vec![
        settings_card(
            Some(IconName::Sparkles),
            "启用 Fluent 2 流畅候选框",
            Some("关闭后立即切回经典静态候选窗，无需重启输入法".into()),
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
    ];

    if enabled {
        let theme_opts = [
            SegmentOption::new("auto", "跟随 Studio"),
            SegmentOption::new("dark", "深色"),
            SegmentOption::new("light", "浅色"),
        ];
        let palette_opts = [
            SegmentOption::new("otoha", "音羽青蓝").with_dot(swatch_hsla(0x24, 0xc4, 0xb6)),
            SegmentOption::new("sakura", "朦胧微樱").with_dot(swatch_hsla(0xe6, 0xa4, 0xb5)),
        ];
        let motion_opts = [
            SegmentOption::new("auto", "自动"),
            SegmentOption::new("full", "完整"),
            SegmentOption::new("reduced", "减弱"),
        ];

        let shell_theme = cx.entity().clone();
        let shell_palette = cx.entity().clone();
        let shell_dec = cx.entity().clone();
        let shell_inc = cx.entity().clone();
        let shell_motion = cx.entity().clone();

        let ratio = ((f32::from(font_size_x10) - 110.0) / (280.0 - 110.0)).clamp(0.0, 1.0);
        let font_label = if font_size_x10 % 10 == 0 {
            format!("{} px", font_size_x10 / 10)
        } else {
            format!("{:.1} px", f32::from(font_size_x10) / 10.0)
        };

        rows.push(
            settings_card(
                Some(IconName::Palette),
                "候选框配色",
                Some("默认自动跟随 Otoha Studio 当前深浅主题（96% 不透明 Mica 材质）".into()),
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
        );

        rows.push(
            settings_card(
                Some(IconName::Layers),
                "候选框色调",
                Some(
                    "仅调整桌面输入法候选框风格（夜樱 / 雾樱自动随明暗切换），不影响 Otoha Studio 界面配色"
                        .into(),
                ),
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
        );

        rows.push(
            settings_card(
                Some(IconName::Hash),
                "候选框字号",
                Some("逻辑像素字号，在分数缩放显示器下自动按物理分辨率高清光栅化".into()),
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
        );

        rows.push(
            settings_card(
                Some(IconName::Sliders),
                "候选框动效模式",
                Some(
                    "自动：笔记本优先读取 TLP 档位（平衡轻量 / 省电瞬切），无 TLP 时按交流电源切换；台式机保持完整动效"
                        .into(),
                ),
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .child(segmented_control(
                        "pref-fluent-motion-mode",
                        &motion_opts,
                        motion_mode,
                        theme,
                        move |id: SharedString, _w, cx| {
                            shell_motion.update(cx, |s, cx| {
                                s.controller().update_fluent_ui_prefs(FluentUiPrefsPatch {
                                    motion_mode: Some(id.to_string()),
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
        );
    }

    settings_group(
        "流畅动效候选框（Fluent 2）",
        Some(
            "由纯 Rust 动效渲染器（otoha-ui-renderer）驱动，支持 macOS 与 Linux（KDE Wayland / X11）；关闭后即时回退经典静态 UI"
                .into(),
        ),
        None,
        rows,
        theme,
    )
}
