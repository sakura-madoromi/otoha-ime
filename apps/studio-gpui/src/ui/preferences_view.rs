//! Magpie 风格偏好设置视图（`PreferencesView`）。
//!
//! 完整对齐旧版 Studio 偏好设置能力并拆分至 `preferences_view/` 子模块：
//! - 外观与 `FluentUiSection`（流畅动效候选框 5 项热同步）；
//! - 托盘与开机自启；
//! - 常用输入手感（标点顶屏 + 8 标点芯片、双拼预编辑、整句轮换键）；
//! - `ChunkMatrixSection`（二维词组修订矩阵）；
//! - 解码、习惯学习、语境消歧与统计；
//! - 隐私无痕（ZDR）、完整 `AppModeSection` 与高级手感/隐私直通折叠区。

#[path = "preferences_view/advanced_section.rs"]
mod advanced_section;
#[path = "preferences_view/app_modes_section.rs"]
mod app_modes_section;
#[path = "preferences_view/chunk_matrix_section.rs"]
mod chunk_matrix_section;
#[path = "preferences_view/fluent_ui_section.rs"]
mod fluent_ui_section;
#[path = "preferences_view/typing_section.rs"]
mod typing_section;

use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, px,
};
use otoha_fluent::{
    FluentTheme, IconName, SegmentOption, ThemeMode, page_header, segmented_control, settings_card,
    settings_group, toggle_switch,
};

use crate::state::StudioAction;
use crate::ui::StudioAppShell;
use crate::ui::preferences_sections::render_decoding_group;

/// 渲染 Magpie 风格完整偏好设置页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (prefs, online, cfg, observed) = shell.controller().with_state(|s| {
        (
            s.prefs.clone(),
            s.snapshot.runtime_online,
            s.snapshot.config.clone(),
            s.snapshot.observed_app_modes.clone(),
        )
    });
    let (adv_expanded, confirm_reset_apps) = shell.pref_ui_flags();

    let shell_for_theme = cx.entity().clone();
    let theme_options = [
        SegmentOption::new("dark", "深色 Graphite"),
        SegmentOption::new("light", "浅色 Alabaster"),
    ];
    let selected_theme = match prefs.theme_mode() {
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
    };

    let appearance_group = settings_group(
        "外观",
        Some("切换 Mica 材质深浅主题与左侧导航栏默认形态".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Palette),
                "界面主题",
                Some("支持中性石墨深色与冷调云白浅色双主题".into()),
                segmented_control(
                    "pref-theme",
                    &theme_options,
                    selected_theme,
                    theme,
                    move |id: SharedString, _w, cx| {
                        let mode = if id.as_ref() == "light" {
                            ThemeMode::Light
                        } else {
                            ThemeMode::Dark
                        };
                        shell_for_theme.update(cx, |s, cx| s.set_theme_mode(mode, cx));
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::PanelLeft),
                "默认折叠左侧导航栏",
                Some("也可随时按 Ctrl+B 切换展开与折叠状态".into()),
                toggle_switch("pref-sidebar-collapsed", prefs.sidebar_collapsed, false, theme)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.controller().update_prefs(|p| {
                            p.sidebar_collapsed = !p.sidebar_collapsed;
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
    );

    let tray_group = settings_group(
        "托盘与开机自启",
        Some("无窗驻留时释放窗口显存，仅保留极低占用的纯 Rust SNI 托盘服务".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Tray),
                "关闭窗口时最小化到系统托盘",
                Some("关闭主窗后继续在托盘常驻，点击托盘图标可随时重建窗口".into()),
                toggle_switch("pref-minimize-tray", prefs.minimize_to_tray, false, theme)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.controller().update_prefs(|p| {
                            p.minimize_to_tray = !p.minimize_to_tray;
                        });
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::RefreshCw),
                "开机自动最小化驻留托盘",
                Some("同步当前用户级 ~/.config/autostart/otoha-studio.desktop 自启入口".into()),
                toggle_switch("pref-autostart-tray", prefs.autostart_tray, false, theme)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.controller().update_prefs(|p| {
                            p.autostart_tray = !p.autostart_tray;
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
    );

    let privacy_mode = cfg.privacy_mode;
    let auto_privacy = cfg.auto_privacy_on_password;
    let privacy_group = settings_group(
        "隐私无痕（ZDR）",
        Some("控制零数据留存策略与敏感场景自动无痕保护".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Shield),
                "全局隐私模式（严格无痕 ZDR）",
                Some("开启后立即停止写入自学习词库、输入统计与历史上下文".into()),
                toggle_switch("pref-privacy-zdr", privacy_mode, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller()
                                .dispatch(StudioAction::SetPrivacyMode(!privacy_mode));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Lock),
                "密码与敏感输入框自动无痕（ComposeNoRecord）",
                Some("检测到敏感输入上下文时自动强制执行单会话零落盘策略".into()),
                toggle_switch("pref-auto-zdr-pwd", auto_privacy, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller()
                                .dispatch(StudioAction::SetAutoPrivacyOnPassword(!auto_privacy));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
        ],
        theme,
    );

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(22.0))
        .child(page_header(
            "偏好设置",
            Some("管理桌面外观、流畅候选框、输入手感、修订矩阵、神经解码与隐私策略".into()),
            None,
            None,
            theme,
        ))
        .child(appearance_group)
        .child(fluent_ui_section::render_fluent_ui_group(&prefs, theme, cx))
        .child(tray_group)
        .child(typing_section::render_typing_group(online, &cfg.extended, theme, cx))
        .child(chunk_matrix_section::render_chunk_matrix_group(online, &cfg.extended, theme, cx))
        .child(render_decoding_group(online, &cfg, theme, cx))
        .child(privacy_group)
        .child(app_modes_section::render_app_modes_group(
            shell,
            online,
            &cfg,
            &observed,
            confirm_reset_apps,
            theme,
            cx,
        ))
        .child(advanced_section::render_advanced_disclosure(
            shell,
            online,
            &cfg.extended,
            adv_expanded,
            theme,
            cx,
        ))
}
