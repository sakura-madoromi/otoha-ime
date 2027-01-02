//! 词库页「内置工具」分页（9 项原生快捷工具开关 + 内置经典 OLEX 词库详情折叠区）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    BadgeTone, FluentTheme, IconName, disclosure_section, settings_card, settings_group,
    status_badge, sunken_well, toggle_switch,
};

use super::LexiconViewState;
use crate::data::{
    ExtendedConfigPatch, LexiconInfoSummary, StudioAction, StudioActionExt, ToolsConfigSummary,
};
use crate::shell::StudioAppShell;

pub(super) fn render_tools_tab(
    online: bool,
    tools: &ToolsConfigSummary,
    lex_info: Option<&LexiconInfoSummary>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let items: [(&str, &str, &str, bool, IconName); 9] = [
        ("datetime", "日期与时间", "输入 rq / sj 或 =date 快速展开", tools.datetime, IconName::RefreshCw),
        ("lunar", "农历与节气", "公历农历互转与二十四节气提示", tools.lunar, IconName::Moon),
        ("calculator", "科学计算器", "以 = 前缀实时求值数学表达式", tools.calculator, IconName::Hash),
        ("converter", "单位与进制换算", "长度、温度、存储与二进制/十六进制换算", tools.converter, IconName::ArrowLeftRight),
        ("symbols", "特殊符号面板", "常用箭头、数学与排版符号速查", tools.symbols, IconName::Sparkles),
        ("emoji", "Emoji 联想面板", "根据中文关键词实时匹配常用表情", tools.emoji, IconName::Palette),
        ("uuid", "UUID 生成", "一键生成随机 UUIDv4 标识符", tools.uuid, IconName::Copy),
        ("random", "随机密码与随机数", "离线安全随机字符串与数字生成", tools.random, IconName::Lock),
        ("unicode", "Unicode 码点", "按 U+XXXX 码点反查或输出字符", tools.unicode, IconName::Terminal),
    ];

    let rows = items
        .into_iter()
        .map(|(key, title, desc, enabled, ic)| {
            let key_owned = key.to_owned();
            settings_card(
                Some(ic),
                title,
                Some(desc.into()),
                toggle_switch(format!("tool-{key}"), enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::PatchConfig(ExtendedConfigPatch::SetToolEnabled {
                                    key: key_owned.clone(),
                                    enabled: !enabled,
                                }),
                            )));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element()
        })
        .collect();

    let tools_group = settings_group(
        "内置快捷输入工具",
        Some("全部为纯本地 Rust 实现，零网络、零外部脚本依赖".into()),
        None,
        rows,
        theme,
    );

    let open = cx.default_global::<LexiconViewState>().lexicon_info_open;
    let info_body = match lex_info {
        Some(li) => sunken_well(theme)
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(meta_row("状态", if li.loaded { "已常驻内存" } else { "未加载" }, theme))
            .child(meta_row("体积", &format!("{:.2} MiB", li.size_bytes as f64 / 1_048_576.0), theme))
            .child(meta_row("SHA-256 前缀", &li.sha256_prefix, theme))
            .child(meta_row("音节 / 单字 / 词组", &format!("{} / {} / {}", li.syllables, li.single_chars, li.phrases_2_4), theme))
            .child(meta_row("简繁映射 / Emoji", &format!("{} / {}", li.s2t_entries, li.emoji_entries), theme)),
        None => sunken_well(theme)
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child("尚未加载 OMP 内嵌 OLEX 基础词库（导入并激活模型包后自动就绪）。"),
            ),
    };

    let info_fold = disclosure_section(
        "lex-builtin-info-fold",
        "内置经典 OLEX 基础词库详情",
        Some("随当前 OMP 模型包一体化常驻内存的基础词典元数据".into()),
        Some(
            status_badge(
                if lex_info.is_some_and(|l| l.loaded) { "已就绪" } else { "待加载" },
                if lex_info.is_some_and(|l| l.loaded) { BadgeTone::Signal } else { BadgeTone::Warning },
                true,
                theme,
            )
            .into_any_element(),
        ),
        open,
        theme,
        |_w, cx| {
            let st = cx.default_global::<LexiconViewState>();
            st.lexicon_info_open = !st.lexicon_info_open;
        },
        info_body.into_any_element(),
    );

    div().w_full().min_w_0().flex().flex_col().gap(px(16.0)).child(tools_group).child(info_fold)
}

fn meta_row(label: &str, value: &str, theme: &FluentTheme) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(label.to_owned()))
        .child(
            div()
                .font_family(theme.font_mono)
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(value.to_owned()),
        )
}
