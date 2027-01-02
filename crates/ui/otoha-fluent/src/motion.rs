//! Fluent 2 物理弹簧与时间曲线动效原语（基于 `gpui 0.3` 原生动画引擎）。
//!
//! 统一封装「离手即响应、落位轻刹住」的非对称节奏与减弱动效门控：
//! - 侧栏指示条、分段胶囊、开关滑块与折叠面板均通过 `with_spring` 跨帧保留速度；
//! - 页面切换入场（`EntranceNavigationTransition`）与弹窗遮罩使用 `MotionTokens` 采样曲线；
//! - 当系统 `cx.reduce_motion()` 或用户偏好开启减弱动效时，弹簧直接以 `SpringPlayback::Completed`
//!   落位至目标值，单次动画直接渲染终点状态，不调度多余帧。

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, Div, ElementId, IntoElement, ParentElement, SpringAnimation,
    SpringConfig, SpringPlayback, Styled, div, px,
};

use crate::theme::{FluentTheme, MotionTokens};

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

/// 构造 `EntranceNavigationTransition` 页面切换容器（`10px -> 0px` 上浮 + 淡入）。
///
/// 调用方应以包含路由切换代数（`route_generation`）的 `ElementId` 传入，
/// 使每次路由切换均触发一次干净的 `200ms` Decelerate 入场；减弱动效时直接静态呈现。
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
        assert!(effective_reduced_motion(true, true));
    }

    #[test]
    fn spring_helpers_snap_to_completed_when_reduced() {
        let normal = spring_to(24.0, indicator_spring(), false);
        assert!(format!("{normal:?}").contains("Running"));

        let reduced = spring_to(24.0, indicator_spring(), true);
        assert!(format!("{reduced:?}").contains("Completed"));

        let enter_reduced = spring_from_to(14.0, 0.0, toast_spring(), true);
        assert!(format!("{enter_reduced:?}").contains("Completed"));
    }

    #[test]
    fn decelerate_animation_samples_fluent_curve() {
        let tokens = MotionTokens::default();
        let anim = decelerate_animation(tokens.enter_ms, tokens);
        assert_eq!(anim.duration, Duration::from_millis(200));
        assert!(anim.oneshot);
        assert!((anim.easing)(0.3) > 0.7);
        assert!(((anim.easing)(1.0) - 1.0).abs() < 1e-4);
    }
}
