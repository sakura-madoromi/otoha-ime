//! Fluent 2 物理弹簧、时间曲线与浮层退场状态机动效原语（基于 `gpui 0.3`）。
//!
//! 统一封装「离手即响应、落位轻刹住」的非对称节奏与减弱动效门控：
//! - 侧栏指示条、分段胶囊、开关滑块与折叠面板均通过弹簧跨帧保留速度；
//! - 页面切换入场（`EntranceNavigationTransition`）使用 `200ms` Decelerate 曲线；
//! - 模态弹窗与命令面板退场通过 [`OverlayTransition`] 驱动 `110ms` Accelerate 退场后再卸载。

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, Context, Div, ElementId, IntoElement, ParentElement, SpringAnimation,
    SpringConfig, SpringPlayback, Styled, Task, div, px,
};

use super::theme::{FluentTheme, MotionTokens};

/// 侧栏主色竖条与分段选择器高亮胶囊的物理弹簧参数（利落、无多余回弹）。
pub const fn indicator_spring() -> SpringConfig {
    SpringConfig::new(420.0, 34.0, 1.0)
}

/// 胶囊开关滑块的物理弹簧参数（跟手、干脆刹住）。
pub const fn toggle_spring() -> SpringConfig {
    SpringConfig::new(480.0, 34.0, 0.9)
}

/// 渐进披露折叠面板与箭头旋转的物理弹簧参数（顺滑舒展）。
pub const fn disclosure_spring() -> SpringConfig {
    SpringConfig::new(340.0, 32.0, 1.0)
}

/// 浮层轻提示（Toast）入场滑升的物理弹簧参数。
pub const fn toast_spring() -> SpringConfig {
    SpringConfig::new(320.0, 28.0, 1.0)
}

/// 合并系统减弱动效与用户本地减弱动效偏好。
#[inline]
pub const fn effective_reduced_motion(system_reduced: bool, user_reduced: bool) -> bool {
    system_reduced || user_reduced
}

/// 构造指向 `target` 的物理弹簧；当 `reduce_motion` 为真时直接落位终点。
pub fn spring_to(target: f32, config: SpringConfig, reduce_motion: bool) -> SpringAnimation<f32> {
    let anim = SpringAnimation::new(config).to(target).with_epsilon(0.01);
    if reduce_motion {
        anim.playback(SpringPlayback::Completed)
    } else {
        anim
    }
}

/// 构造带初始坐标 `initial` 的入场弹簧（适用于首次挂载时滑入的 Toast 等浮层）。
pub fn spring_from_to(
    initial: f32,
    target: f32,
    config: SpringConfig,
    reduce_motion: bool,
) -> SpringAnimation<f32> {
    let anim = SpringAnimation::new(config)
        .to(target)
        .from(initial)
        .with_epsilon(0.01);
    if reduce_motion {
        anim.playback(SpringPlayback::Completed)
    } else {
        anim
    }
}

/// 基于 `MotionTokens::decelerate_bezier` 构造单次入场动画。
pub fn decelerate_animation(duration_ms: u64, motion: MotionTokens) -> Animation {
    let control = motion.decelerate_bezier;
    Animation::new(Duration::from_millis(duration_ms))
        .with_easing(move |t| MotionTokens::sample_cubic_bezier(control, t))
}

/// 构造短加速退场动画（`t²` ease-in，默认搭配 `110ms` 用于模态框与命令面板退场）。
pub fn accelerate_exit_animation(duration_ms: u64) -> Animation {
    Animation::new(Duration::from_millis(duration_ms)).with_easing(|t| {
        let clamped = t.clamp(0.0, 1.0);
        clamped * clamped
    })
}

/// 浮层可见性生命周期阶段（支持先播 `110ms` 退场动画再卸载）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayPhase {
    /// 已完全关闭并卸载。
    #[default]
    Closed,
    /// 打开中或已完全打开。
    Open,
    /// 正在播放退场动画，结束后自动切回 `Closed`。
    Closing,
}

/// 浮层入场/退场状态机，用于在视图实体中驱动模态弹窗与命令面板平滑关闭。
#[derive(Default)]
pub struct OverlayTransition {
    phase: OverlayPhase,
    generation: u64,
    close_task: Option<Task<()>>,
}

impl OverlayTransition {
    /// 创建初始为关闭状态的浮层控制器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 返回当前生命周期阶段。
    pub const fn phase(&self) -> OverlayPhase {
        self.phase
    }

    /// 返回当前开关代数（用于构造区分每次入场与退场的 `ElementId`）。
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// 浮层是否应挂载渲染（`Open` 或 `Closing` 阶段均保持挂载）。
    pub const fn is_mounted(&self) -> bool {
        !matches!(self.phase, OverlayPhase::Closed)
    }

    /// 浮层是否正处于打开交互态。
    pub const fn is_open(&self) -> bool {
        matches!(self.phase, OverlayPhase::Open)
    }

    /// 浮层是否正处于退场动画阶段。
    pub const fn is_closing(&self) -> bool {
        matches!(self.phase, OverlayPhase::Closing)
    }

    /// 立即切换为打开态，取消尚未结束的退场卸载定时器。
    pub fn open(&mut self) {
        self.close_task = None;
        if self.phase != OverlayPhase::Open {
            self.generation = self.generation.wrapping_add(1);
            self.phase = OverlayPhase::Open;
        }
    }

    /// 触发关闭；正常模式下延迟 `110ms` 播完 Accelerate 退场后卸载，减弱动效时立即卸载。
    pub fn close<V: 'static>(
        &mut self,
        reduced_motion: bool,
        cx: &mut Context<V>,
        get: fn(&mut V) -> &mut Self,
    ) {
        if self.phase != OverlayPhase::Open {
            return;
        }
        if reduced_motion {
            self.phase = OverlayPhase::Closed;
            self.close_task = None;
            cx.notify();
            return;
        }
        self.phase = OverlayPhase::Closing;
        let current_gen = self.generation;
        self.close_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(110)).await;
            let _ = this.update(cx, |view, cx| {
                let tr = get(view);
                if tr.generation == current_gen && tr.phase == OverlayPhase::Closing {
                    tr.phase = OverlayPhase::Closed;
                    tr.close_task = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// 立即重置为关闭态（不经退场动画）。
    pub fn reset_closed(&mut self) {
        self.close_task = None;
        self.phase = OverlayPhase::Closed;
    }
}

/// 构造 `EntranceNavigationTransition` 页面切换容器（`10px -> 0px` 上浮 + 淡入）。
pub fn entrance_transition(
    id: impl Into<ElementId>,
    content: Div,
    theme: &FluentTheme,
) -> impl IntoElement {
    let wrapper = div().w_full().min_w_0().child(content);
    if theme.reduced_motion {
        return wrapper.into_any_element();
    }
    wrapper
        .with_animation(
            id.into(),
            decelerate_animation(theme.motion.enter_ms, theme.motion),
            |el, delta| {
                let offset_y = (1.0 - delta) * 10.0;
                el.opacity(delta).mt(px(offset_y))
            },
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_combines_system_and_user_flags() {
        assert!(!effective_reduced_motion(false, false));
        assert!(effective_reduced_motion(true, false));
        assert!(effective_reduced_motion(false, true));
    }

    #[test]
    fn spring_helpers_snap_to_completed_when_reduced() {
        assert!(format!("{:?}", spring_to(24.0, indicator_spring(), false)).contains("Running"));
        assert!(format!("{:?}", spring_to(24.0, indicator_spring(), true)).contains("Completed"));
        assert!(format!("{:?}", spring_from_to(14.0, 0.0, toast_spring(), true)).contains("Completed"));
    }

    #[test]
    fn curves_and_overlay_transition_behave_as_expected() {
        let tokens = MotionTokens::default();
        let enter = decelerate_animation(tokens.enter_ms, tokens);
        assert!((enter.easing)(0.3) > 0.7);

        let exit = accelerate_exit_animation(tokens.exit_ms);
        assert_eq!(exit.duration, Duration::from_millis(110));
        assert!(((exit.easing)(0.5) - 0.25).abs() < 1e-4);

        let mut tr = OverlayTransition::new();
        assert!(!tr.is_mounted());
        tr.open();
        assert!(tr.is_open() && tr.is_mounted() && tr.generation() == 1);
        tr.reset_closed();
        assert!(!tr.is_mounted());
    }
}
