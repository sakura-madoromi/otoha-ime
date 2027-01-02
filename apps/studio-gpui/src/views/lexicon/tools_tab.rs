//! 词库页「输入快捷工具（9 项）」与「内置经典 OLEX 词库详情」区块。
//!
//! 严格对齐 `LexiconView.vue` 的真实触发指令等宽胶囊、功能说明与 6 指标 OLEX 词库折叠区。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    CardTone, FluentTheme, IconName, disclosure_section_toned, mono_text, panel_surface,
    toggle_switch,
};

use super::{LexiconViewState, format_thousands};
use crate::data::{ExtendedConfigPatch, LexiconInfoSummary, StudioActionExt, ToolsConfigSummary};
use crate::shell::StudioAppShell;

struct ToolMeta {
    key: &'static str,
    title: &'static str,
    trigger: &'static str,
    desc: &'static str,
    enabled: bool,
}

/// 渲染 9 项纯本地 Rust 内置快捷输入工具开关卡片（单面板 `border_t_1` 分割，无嵌套卡片）。
pub(super) fn render_tools_section(
    online: bool,
    tools: &ToolsConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let items = [
        ToolMeta {
            key: "datetime",
            title: "日期、时间与时间戳",
            trigger: "date / time / datetime / timestamp / utc · =ts() / =week / =date±N",
            desc: "输出本地日期时间、UTC ISO 时间、Unix 时间戳及双向解码与日期偏移",
            enabled: tools.datetime,
        },
        ToolMeta {
            key: "lunar",
            title: "离线农历与二十四节气",
            trigger: "lunar",
            desc: "本地推算干支纪年、生肖、闰月与当日二十四节气，支持短语模板 $lunar",
            enabled: tools.lunar,
        },
        ToolMeta {
            key: "calculator",
            title: "科学计算与进制",
            trigger: "=sqrt(144) / =0xff+1 / =hex(255)",
            desc: "支持四则、幂、常用数学函数、常量 pi/e 与十六/二/八进制互转",
            enabled: tools.calculator,
        },
        ToolMeta {
            key: "converter",
            title: "单位换算与人民币大写",
            trigger: "=100km>mi / =37c>f / =rmb(1234.56) / =cn(1234)",
            desc: "无空格换算长度/质量/温度/存储/面积/速度，支持财务大写金额与中文数字",
            enabled: tools.converter,
        },
        ToolMeta {
            key: "symbols",
            title: "分类符号快选面板",
            trigger: "=fh / =sx / =jt / =xh / =lm / =xl / =sb / =xb / =dw / =bq / =help",
            desc: "打开标点引号、数学、箭头、序号、希腊字母、上下标与颜文字面板，数字键直接选入",
            enabled: tools.symbols,
        },
        ToolMeta {
            key: "emoji",
            title: "Emoji 与常用符号联想",
            trigger: "自动联想",
            desc: "输入常用词时附带对应 Emoji 或数学/标点符号候选",
            enabled: tools.emoji,
        },
        ToolMeta {
            key: "uuid",
            title: "随机 UUID",
            trigger: "uuid",
            desc: "基于系统安全熵源生成标准与紧凑格式 UUID v4",
            enabled: tools.uuid,
        },
        ToolMeta {
            key: "random",
            title: "随机令牌、ULID 与强密码",
            trigger: "hex / =ulid / =pwd(20) / =rhex(16)",
            desc: "离线生成安全随机 Hex 令牌、时间有序 ULID 与指定长度随机强密码",
            enabled: tools.random,
        },
        ToolMeta {
            key: "unicode",
            title: "Unicode 码点",
            trigger: "u+4e2d",
            desc: "按十六进制码点直接输入指定 Unicode 字符",
            enabled: tools.unicode,
        },
    ];

    let mut card = panel_surface(theme)
        .w_full().min_w_0().overflow_hidden().flex().flex_col()
        .child(
            div().w_full().border_b_1().border_color(theme.border_subtle)
                .bg(theme.bg_sunken.opacity(0.45)).px(px(16.0)).py(px(10.0))
                .text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text)
                .child("输入快捷工具"),
        );

    for (idx, item) in items.into_iter().enumerate() {
        let key_owned = item.key.to_owned();
        let enabled = item.enabled;
        let mut row = div()
            .w_full().min_w_0().px(px(16.0)).py(px(11.0))
            .flex().items_center().justify_between().gap(px(14.0))
            .child(
                div().flex_1().min_w_0().flex().flex_col().gap(px(3.0))
                    .child(
                        div().flex().flex_wrap().items_center().gap(px(8.0))
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(item.title))
                            .child(
                                mono_text(theme)
                                    .rounded(theme.radius.sm).border_1().border_color(theme.border)
                                    .bg(theme.bg_sunken).px(px(7.0)).py(px(1.5))
                                    .text_size(px(11.0)).text_color(theme.primary)
                                    .child(item.trigger),
                            ),
                    )
                    .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(item.desc)),
            )
            .child(
                toggle_switch(format!("lex-tool-{}", item.key), enabled, !online, theme).on_click(
                    cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::SetToolEnabled {
                                    key: key_owned.clone(),
                                    enabled: !enabled,
                                },
                            ));
                            cx.notify();
                        }
                    }),
                ),
            );
        if idx > 0 {
            row = row.border_t_1().border_color(theme.border_subtle);
        }
        card = card.child(row);
    }

    card
}

/// 渲染渐进披露折叠区「内置经典词库详情」（OLEX 6 项统计指标 + 路径 + SHA-256 前缀）。
pub(super) fn render_builtin_lexicon_section(
    lex_info: Option<&LexiconInfoSummary>,
    theme: &FluentTheme,
    _cx: &mut Context<StudioAppShell>,
) -> Div {
    let open = _cx.default_global::<LexiconViewState>().lexicon_info_open;
    let summary = match lex_info {
        Some(li) if li.loaded => {
            let total = li.single_chars.saturating_add(li.phrases_2_4);
            format!(
                "已就绪 · 约 {:.1} 万词条 · {:.2} MiB",
                total as f64 / 10_000.0,
                li.size_bytes as f64 / 1_048_576.0
            )
        }
        _ => "未加载（请先导入 .omp 模型）".to_owned(),
    };

    let body = match lex_info {
        Some(li) if li.loaded => {
            let tiles = [
                ("文件体积", format!("{:.2} MiB", li.size_bytes as f64 / 1_048_576.0)),
                ("有效音节", format_thousands(li.syllables)),
                ("单字表", format_thousands(li.single_chars)),
                ("2–4 字词", format_thousands(li.phrases_2_4)),
                ("繁简映射", format_thousands(li.s2t_entries)),
                ("Emoji 条目", format_thousands(li.emoji_entries)),
            ];
            let mut grid = div().w_full().min_w_0().flex().flex_wrap().gap(px(12.0));
            for (label, value) in tiles {
                grid = grid.child(
                    div().flex_1().min_w(px(110.0)).py(px(6.0)).flex().flex_col().gap(px(2.0))
                        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(label))
                        .child(mono_text(theme).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(value)),
                );
            }
            div().w_full().min_w_0().flex().flex_col().gap(px(10.0))
                .child(grid)
                .child(
                    div().w_full().min_w_0().border_t_1().border_color(theme.border_subtle).pt(px(8.0))
                        .flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                        .child(mono_text(theme).min_w_0().truncate().text_size(px(11.5)).text_color(theme.text_muted).child(if li.path.is_empty() { "—".to_owned() } else { li.path.clone() }))
                        .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text_muted).child(format!("SHA-256 前缀：{}", if li.sha256_prefix.is_empty() { "—" } else { li.sha256_prefix.as_str() }))),
                )
        }
        _ => div().w_full().py(px(12.0)).flex().justify_center()
            .text_size(px(12.0)).text_color(theme.text_muted)
            .child("经典词库随 .omp 模型包一同加载，请先前往「推理引擎」下载或导入模型。"),
    };

    div().w_full().min_w_0().child(disclosure_section_toned(
        "lex-builtin-info-fold",
        Some(IconName::BookOpen),
        "内置经典词库详情",
        Some(summary.into()),
        None,
        CardTone::Default,
        open,
        theme,
        |_w, cx| {
            let st = cx.default_global::<LexiconViewState>();
            st.lexicon_info_open = !st.lexicon_info_open;
        },
        body.into_any_element(),
    ))
}
