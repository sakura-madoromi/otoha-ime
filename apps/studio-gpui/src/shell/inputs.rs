//! 窗口级 `FluentTextInput` 实体集中管理与主题同步辅助。
//!
//! 将分散在命令面板、偏好设置、模型导入、镜像地址、双拼自定义与词库短语页的单行输入框实体
//! 收敛到 `ShellInputs`，便于切换深浅主题时统一广播更新。

use gpui::{AppContext, Context, Entity};
use otoha_fluent_widgets::{FluentTextInput, FluentTheme};

use crate::shell::StudioAppShell;

pub(crate) struct ShellInputs {
    pub(crate) command_palette: Entity<FluentTextInput>,
    pub(crate) app_mode: Entity<FluentTextInput>,
    pub(crate) excluded_app: Entity<FluentTextInput>,
    pub(crate) stats_excluded_app: Entity<FluentTextInput>,
    pub(crate) model_import: Entity<FluentTextInput>,
    pub(crate) mirror_endpoint: Entity<FluentTextInput>,
    pub(crate) custom_scheme: Entity<FluentTextInput>,
    pub(crate) lexicon_filter: Entity<FluentTextInput>,
    pub(crate) phrase_code: Entity<FluentTextInput>,
    pub(crate) phrase_text: Entity<FluentTextInput>,
}

impl ShellInputs {
    pub(crate) fn new(theme: FluentTheme, cx: &mut Context<StudioAppShell>) -> Self {
        Self {
            command_palette: cx.new(|cx| {
                FluentTextInput::new("搜索页面、开关或快捷操作…", theme, cx)
            }),
            app_mode: cx.new(|cx| {
                FluentTextInput::new("输入进程名或窗口类（如 kitty / Firefox）", theme, cx)
            }),
            excluded_app: cx.new(|cx| {
                FluentTextInput::new("添加隐私直通应用（如 KeePassXC / bitwarden）", theme, cx)
            }),
            stats_excluded_app: cx.new(|cx| {
                FluentTextInput::new("添加仅排除统计的应用进程名", theme, cx)
            }),
            model_import: cx.new(|cx| {
                FluentTextInput::new("输入本地 .omp / .sae / .olp / .orp 文件路径", theme, cx)
            }),
            mirror_endpoint: cx.new(|cx| {
                FluentTextInput::new("https://mirror.example.org（留空恢复官方源）", theme, cx)
            }),
            custom_scheme: cx.new(|cx| {
                FluentTextInput::with_value("uiv", "3 字符 sh/ch/zh（如 uiv）", theme, cx)
            }),
            lexicon_filter: cx.new(|cx| FluentTextInput::new("搜索编码、拼音或词组…", theme, cx)),
            phrase_code: cx.new(|cx| FluentTextInput::new("编码（如 otoha）", theme, cx)),
            phrase_text: cx.new(|cx| FluentTextInput::new("展开短语文本…", theme, cx)),
        }
    }

    pub(crate) fn apply_theme(&self, theme: FluentTheme, cx: &mut Context<StudioAppShell>) {
        for entity in [
            &self.command_palette,
            &self.app_mode,
            &self.excluded_app,
            &self.stats_excluded_app,
            &self.model_import,
            &self.mirror_endpoint,
            &self.custom_scheme,
            &self.lexicon_filter,
            &self.phrase_code,
            &self.phrase_text,
        ] {
            entity.update(cx, |input, cx| input.set_theme(theme, cx));
        }
    }
}
