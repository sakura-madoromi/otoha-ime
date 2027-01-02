//! 命令面板命令目录构造、关键词过滤与指令执行器（从 `shell/palette.rs` 拆出）。

use gpui::Context;
use otoha_fluent_widgets::ThemeMode;

use crate::data::{
    ExtendedConfigPatch, LexiconTab, Route, StudioAction, StudioActionExt, scheme_display_name,
};
use crate::shell::StudioAppShell;

#[derive(Clone)]
pub(super) enum PaletteAction {
    Navigate(Route),
    OpenLearnedLexicon,
    SwitchScheme(String),
    ToggleNeural,
    ToggleTraditional,
    TogglePrivacy,
    ToggleLearning,
    ToggleTheme,
    ToggleSidebar,
    CheckUpdates,
    RestartRuntime,
}

pub(super) struct PaletteEntry {
    pub(super) id: String,
    pub(super) group: &'static str,
    pub(super) label: String,
    pub(super) hint: String,
    pub(super) keywords: String,
    pub(super) active: bool,
    pub(super) action: PaletteAction,
}

fn nav_entry(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    keywords: &'static str,
    target: Route,
    current: Route,
) -> PaletteEntry {
    PaletteEntry {
        id: id.into(),
        group: "页面",
        label: label.into(),
        hint: hint.into(),
        keywords: keywords.into(),
        active: target == current,
        action: PaletteAction::Navigate(target),
    }
}

fn build_entries(shell: &StudioAppShell) -> Vec<PaletteEntry> {
    let mode = shell.controller().effective_theme_mode();
    let (route, collapsed, online, cfg, schemes) = shell.controller().with_state(|s| {
        (
            s.route,
            s.prefs.sidebar_collapsed,
            s.snapshot.runtime_online,
            s.snapshot.config.clone(),
            s.snapshot.schemes.clone(),
        )
    });

    let mut out = vec![
        nav_entry("nav-stats", "统计概览", "/stats", "dashboard stats 统计 概览", Route::Stats, route),
        nav_entry("nav-schemes", "输入方案", "/schemes", "pinyin shuangpin 方案 双拼 全拼", Route::Schemes, route),
        nav_entry("nav-lexicon", "词库与短语", "/lexicon", "lexicon phrase 词库 短语 工具", Route::Lexicon, route),
        nav_entry("nav-models", "推理引擎", "/models", "models omp sae olp orp 模型 补丁 推理", Route::Models, route),
        nav_entry("nav-prefs", "手感与隐私", "/preferences", "preferences fluent privacy trace 偏好 手感 隐私", Route::Preferences, route),
        nav_entry("nav-updates", "更新与公告", "/updates", "updates catalog announcement 更新 公告", Route::Updates, route),
        nav_entry("nav-diag", "系统诊断", "/diagnostics", "diagnostics doctor 诊断 体检", Route::Diagnostics, route),
    ];

    if online {
        for sc in &schemes {
            out.push(PaletteEntry {
                id: format!("scheme-{}", sc.id),
                group: "方案",
                label: format!("切换至 {}", scheme_display_name(&sc.id)),
                hint: sc.id.clone(),
                keywords: format!("scheme pinyin shuangpin {} {}", sc.id, sc.name),
                active: cfg.input_scheme == sc.id,
                action: PaletteAction::SwitchScheme(sc.id.clone()),
            });
        }
        let learning = cfg.extended.learning_enabled;
        out.extend([
            PaletteEntry {
                id: "act-privacy".into(),
                group: "隐私",
                label: if cfg.privacy_mode { "退出隐私模式（恢复习惯学习）" } else { "开启隐私模式（严格无痕 ZDR）" }.into(),
                hint: if cfg.privacy_mode { "ZDR -> NORMAL" } else { "NORMAL -> ZDR" }.into(),
                keywords: "privacy incognito zdr 隐私 无痕".into(),
                active: cfg.privacy_mode,
                action: PaletteAction::TogglePrivacy,
            },
            PaletteEntry {
                id: "act-learning".into(),
                group: "隐私",
                label: if learning { "暂停用户输入习惯学习" } else { "开启用户输入习惯学习" }.into(),
                hint: if learning { "ON -> OFF" } else { "OFF -> ON" }.into(),
                keywords: "learning habit 习惯 学习".into(),
                active: learning,
                action: PaletteAction::ToggleLearning,
            },
            PaletteEntry {
                id: "nav-learned".into(),
                group: "隐私",
                label: "管理自动学习词条与遗忘记录".into(),
                hint: "/lexicon".into(),
                keywords: "learned lexicon forget clear 学习词条 遗忘 清除".into(),
                active: false,
                action: PaletteAction::OpenLearnedLexicon,
            },
            PaletteEntry {
                id: "act-neural".into(),
                group: "引擎",
                label: if cfg.enabled { "暂停神经解码" } else { "恢复神经解码" }.into(),
                hint: if cfg.enabled { "ON -> OFF" } else { "OFF -> ON" }.into(),
                keywords: "decode neural toggle enable disable 神经 解码".into(),
                active: cfg.enabled,
                action: PaletteAction::ToggleNeural,
            },
            PaletteEntry {
                id: "act-trad".into(),
                group: "引擎",
                label: if cfg.traditional_chinese { "切换为简体输出" } else { "切换为繁体输出" }.into(),
                hint: if cfg.traditional_chinese { "繁 -> 简" } else { "简 -> 繁" }.into(),
                keywords: "traditional simplified opencc 繁简".into(),
                active: cfg.traditional_chinese,
                action: PaletteAction::ToggleTraditional,
            },
        ]);
    }

    out.extend([
        PaletteEntry {
            id: "ui-theme".into(),
            group: "系统",
            label: if mode == ThemeMode::Dark { "切换浅色主题 (Light)" } else { "切换深色主题 (Dark)" }.into(),
            hint: if mode == ThemeMode::Dark { "DARK -> LIGHT" } else { "LIGHT -> DARK" }.into(),
            keywords: "theme dark light 主题 暗色 亮色".into(),
            active: false,
            action: PaletteAction::ToggleTheme,
        },
        PaletteEntry {
            id: "ui-sidebar".into(),
            group: "系统",
            label: if collapsed { "展开侧边导航栏" } else { "收起侧边导航栏" }.into(),
            hint: "Ctrl+B".into(),
            keywords: "sidebar nav collapse expand 侧边栏".into(),
            active: false,
            action: PaletteAction::ToggleSidebar,
        },
        PaletteEntry {
            id: "sys-check-upd".into(),
            group: "系统",
            label: "立即检查程序与模型更新".into(),
            hint: "update".into(),
            keywords: "update upgrade catalog model announcement 更新 公告".into(),
            active: false,
            action: PaletteAction::CheckUpdates,
        },
        PaletteEntry {
            id: "sys-restart".into(),
            group: "系统",
            label: "重启 otoha-runtime 后台服务".into(),
            hint: "daemon".into(),
            keywords: "restart daemon worker service 重启 服务".into(),
            active: false,
            action: PaletteAction::RestartRuntime,
        },
    ]);
    out
}

/// 返回按当前搜索词过滤后的命令列表。
pub(super) fn filtered_entries(
    shell: &StudioAppShell,
    cx: &Context<StudioAppShell>,
) -> Vec<PaletteEntry> {
    let query = shell.command_palette_input().read(cx).text().trim().to_lowercase();
    build_entries(shell)
        .into_iter()
        .filter(|e| {
            query.is_empty()
                || e.group.to_lowercase().contains(&query)
                || e.label.to_lowercase().contains(&query)
                || e.hint.to_lowercase().contains(&query)
                || e.keywords.to_lowercase().contains(&query)
        })
        .collect()
}

/// 执行指定命令并关闭命令面板。
pub(super) fn execute_entry(
    action: PaletteAction,
    shell: &mut StudioAppShell,
    cx: &mut Context<StudioAppShell>,
) {
    let mode = shell.controller().effective_theme_mode();
    let (online, cfg) = shell
        .controller()
        .with_state(|s| (s.snapshot.runtime_online, s.snapshot.config.clone()));
    shell.close_command_palette(cx);
    match action {
        PaletteAction::Navigate(route) => shell.open_route(route, cx),
        PaletteAction::OpenLearnedLexicon => {
            shell.controller().set_lexicon_tab(LexiconTab::LearnedPhrases);
            shell.open_route(Route::Lexicon, cx);
        }
        PaletteAction::SwitchScheme(id) if online => {
            shell.controller().dispatch(StudioAction::SetInputScheme(id));
            cx.notify();
        }
        PaletteAction::ToggleNeural if online => {
            shell.controller().dispatch(StudioAction::SetEnabled(!cfg.enabled));
            cx.notify();
        }
        PaletteAction::ToggleTraditional if online => {
            shell.controller().dispatch(StudioAction::SetTraditional(!cfg.traditional_chinese));
            cx.notify();
        }
        PaletteAction::TogglePrivacy if online => {
            shell.controller().dispatch(StudioAction::SetPrivacyMode(!cfg.privacy_mode));
            cx.notify();
        }
        PaletteAction::ToggleLearning if online => {
            shell.controller().dispatch_ext(StudioActionExt::PatchConfig(
                ExtendedConfigPatch::LearningEnabled(!cfg.extended.learning_enabled),
            ));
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
            shell.open_route(Route::Updates, cx);
            shell.run_action_async(StudioAction::CheckUpdatesNow, cx);
        }
        PaletteAction::RestartRuntime => shell.run_action_async(StudioAction::RestartRuntime, cx),
        _ => {}
    }
}
