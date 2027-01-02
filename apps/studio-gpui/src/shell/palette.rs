//! `Ctrl+K` 全局命令面板弹窗（`CommandPalette`）。
//!
//! 支持关键词实时过滤 7 个一级路由跳转与常用控制开关，点击即执行并关闭面板，
//! 遵循 `modal_dialog` 淡入/轻落入动效与 `Esc` 快速关闭交互。

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ThemeMode, button, icon, modal_dialog, mono_text,
    sunken_well,
};

use crate::data::{Route, StudioAction};
use crate::shell::StudioAppShell;

#[derive(Clone, Copy)]
enum PaletteAction {
    Navigate(Route),
    ToggleNeural,
    TogglePrivacy,
    ToggleTheme,
    ToggleSidebar,
    CheckUpdates,
    RestartRuntime,
}

struct PaletteEntry {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    badge: &'static str,
    icon: IconName,
    action: PaletteAction,
}

fn palette_entries(neural: bool, privacy: bool, mode: ThemeMode, collapsed: bool) -> Vec<PaletteEntry> {
    vec![
        PaletteEntry { id: "nav-prefs", title: "偏好设置", subtitle: "外观、候选框、标点、矩阵与隐私策略", badge: "页面", icon: IconName::Sliders, action: PaletteAction::Navigate(Route::Preferences) },
        PaletteEntry { id: "nav-models", title: "推理引擎", subtitle: "OMP 模型包、SAE 补丁与 OLP/ORP 扩展", badge: "页面", icon: IconName::Cpu, action: PaletteAction::Navigate(Route::Models) },
        PaletteEntry { id: "nav-schemes", title: "输入方案", subtitle: "全拼、双拼键位图谱、模糊音与自定义双拼", badge: "页面", icon: IconName::Keyboard, action: PaletteAction::Navigate(Route::Schemes) },
        PaletteEntry { id: "nav-lexicon", title: "词库与短语", subtitle: "自定义短语、9 项内置快捷工具与自学习词条", badge: "页面", icon: IconName::BookOpen, action: PaletteAction::Navigate(Route::Lexicon) },
        PaletteEntry { id: "nav-stats", title: "数据统计", subtitle: "本地输入效率、延迟与趋势分析", badge: "页面", icon: IconName::BarChart, action: PaletteAction::Navigate(Route::Stats) },
        PaletteEntry { id: "nav-updates", title: "检查更新", subtitle: "OpenPGP 签名校验更新、公告与历史版本", badge: "页面", icon: IconName::RefreshCw, action: PaletteAction::Navigate(Route::Updates) },
        PaletteEntry { id: "nav-diag", title: "系统诊断", subtitle: "前台与后台守护进程实时体检", badge: "页面", icon: IconName::Activity, action: PaletteAction::Navigate(Route::Diagnostics) },
        PaletteEntry { id: "act-neural", title: if neural { "暂停神经整句推理" } else { "启用神经整句推理" }, subtitle: "切换本地模型前向整句推理状态", badge: "开关", icon: IconName::Sparkles, action: PaletteAction::ToggleNeural },
        PaletteEntry { id: "act-privacy", title: if privacy { "退出隐私无痕模式（ZDR）" } else { "开启隐私无痕模式（ZDR）" }, subtitle: "停止记录统计、自学习与上下文", badge: "隐私", icon: IconName::Shield, action: PaletteAction::TogglePrivacy },
        PaletteEntry { id: "act-theme", title: if mode == ThemeMode::Dark { "切换为浅色主题" } else { "切换为深色主题" }, subtitle: "Graphite 深色与 Alabaster 浅色热切换", badge: "外观", icon: if mode == ThemeMode::Dark { IconName::Sun } else { IconName::Moon }, action: PaletteAction::ToggleTheme },
        PaletteEntry { id: "act-sidebar", title: if collapsed { "展开左侧导航栏" } else { "折叠左侧导航栏" }, subtitle: "快捷键 Ctrl+B", badge: "Ctrl+B", icon: IconName::PanelLeft, action: PaletteAction::ToggleSidebar },
        PaletteEntry { id: "act-check-upd", title: "立即检查更新", subtitle: "向签名目录发起一次版本与模型检查", badge: "操作", icon: IconName::Globe, action: PaletteAction::CheckUpdates },
        PaletteEntry { id: "act-restart", title: "重启后台守护进程", subtitle: "重新拉起 OtohaRuntime 并刷新状态", badge: "运维", icon: IconName::RotateCcw, action: PaletteAction::RestartRuntime },
    ]
}

fn execute_entry(
    action: PaletteAction,
    online: bool,
    neural: bool,
    privacy: bool,
    mode: ThemeMode,
    shell: &mut StudioAppShell,
    cx: &mut Context<StudioAppShell>,
) {
    shell.close_command_palette(cx);
    match action {
        PaletteAction::Navigate(route) => shell.open_route(route, cx),
        PaletteAction::ToggleNeural if online => {
            shell.controller().dispatch(StudioAction::SetEnabled(!neural));
            cx.notify();
        }
        PaletteAction::TogglePrivacy if online => {
            shell.controller().dispatch(StudioAction::SetPrivacyMode(!privacy));
            cx.notify();
        }
        PaletteAction::ToggleTheme => {
            let next = if mode == ThemeMode::Dark { ThemeMode::Light } else { ThemeMode::Dark };
            shell.set_theme_mode(next, cx);
        }
        PaletteAction::ToggleSidebar => {
            shell.controller().update_prefs(|p| p.sidebar_collapsed = !p.sidebar_collapsed);
            cx.notify();
        }
        PaletteAction::CheckUpdates => {
            shell.controller().dispatch(StudioAction::CheckUpdatesNow);
            shell.open_route(Route::Updates, cx);
        }
        PaletteAction::RestartRuntime => {
            shell.controller().dispatch(StudioAction::RestartRuntime);
            cx.notify();
        }
        _ => {}
    }
}

/// 渲染 `Ctrl+K` 命令面板浮层。
pub(super) fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, neural, privacy, mode, collapsed) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.config.enabled,
            s.snapshot.config.privacy_mode,
            s.prefs.theme_mode(),
            s.prefs.sidebar_collapsed,
        )
    });
    let query = shell.command_palette_input().read(cx).text().trim().to_lowercase();
    let entries: Vec<PaletteEntry> = palette_entries(neural, privacy, mode, collapsed)
        .into_iter()
        .filter(|e| {
            query.is_empty()
                || e.title.to_lowercase().contains(&query)
                || e.subtitle.to_lowercase().contains(&query)
                || e.badge.to_lowercase().contains(&query)
        })
        .collect();

    let mut list = sunken_well(theme)
        .id(ElementId::Name("cmd-palette-list".into()))
        .w_full()
        .max_h(px(300.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4.0));

    if entries.is_empty() {
        list = list.child(
            div().py(px(14.0)).text_size(px(12.5)).text_color(theme.text_muted).child("未找到匹配的页面或快捷操作。"),
        );
    } else {
        let hover_bg = theme.hover_tint;
        for entry in entries {
            let act = entry.action;
            list = list.child(
                div()
                    .id(ElementId::Name(format!("cmd-item-{}", entry.id).into()))
                    .w_full()
                    .min_w_0()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(theme.radius.sm)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        execute_entry(act, online, neural, privacy, mode, this, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(icon(entry.icon, px(15.0), theme.text_secondary))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(div().truncate().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(entry.title))
                                    .child(div().truncate().text_size(px(11.0)).text_color(theme.text_muted).child(entry.subtitle)),
                            ),
                    )
                    .child(
                        mono_text(theme)
                            .flex_shrink_0()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(theme.radius.xs)
                            .bg(theme.bg_panel)
                            .border_1()
                            .border_color(theme.border_subtle)
                            .text_size(px(10.5))
                            .text_color(theme.text_muted)
                            .child(entry.badge),
                    ),
            );
        }
    }

    let body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(shell.command_palette_input().clone())
        .child(list)
        .into_any_element();

    let footer = button("cmd-palette-close", "关闭 (Esc)", ButtonVariant::Ghost, theme)
        .h(px(28.0))
        .on_click(cx.listener(|this, _ev, _w, cx| this.close_command_palette(cx)))
        .into_any_element();

    let entity = cx.entity().clone();
    modal_dialog(
        "otoha-command-palette",
        "快速命令面板",
        Some("输入关键词直达页面或切换常用设置开关".into()),
        body,
        Some(footer),
        theme,
        move |_w, cx| {
            entity.update(cx, |s, cx| s.close_command_palette(cx));
        },
    )
}
