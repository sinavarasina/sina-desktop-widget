//! Reusable VSync animation controller backed by `waywi::animation::{Motion, TransitionSpec}`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use waywi::prelude::*;

static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

/// Updates the global reduced-motion preference applied to all [`RevealAnim`] transitions.
pub fn set_reduced_motion(enabled: bool) {
    REDUCED_MOTION.store(enabled, Ordering::Relaxed);
}

/// Returns whether reduced motion is currently active for [`RevealAnim`] transitions.
#[inline]
#[must_use]
pub fn is_reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed)
}

/// Standard popup/panel reveal duration matching the sharp Catppuccin Mocha feel.
pub const POPUP_ANIM_DURATION: Duration = Duration::from_millis(180);

/// Default reveal transition specification (`180ms` cubic ease-out).
pub const POPUP_ANIM_SPEC: TransitionSpec =
    TransitionSpec::tween(POPUP_ANIM_DURATION, Easing::CubicOut);

/// Smooth `0.0..=1.0` open/close controller backed by `waywi::animation::Motion<f32>` and
/// driven by monitor-synchronized `Animation::frames` VSync callbacks (zero wakeups once settled).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevealAnim {
    motion: Motion<f32>,
    spec: TransitionSpec,
    open: bool,
}

impl Default for RevealAnim {
    fn default() -> Self {
        Self::popup()
    }
}

impl RevealAnim {
    #[must_use]
    pub fn new(spec: TransitionSpec) -> Self {
        Self {
            motion: Motion::new(0.0),
            spec,
            open: false,
        }
    }

    #[must_use]
    pub fn popup() -> Self {
        Self::new(POPUP_ANIM_SPEC)
    }

    pub fn set_open(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        let target = if open { 1.0 } else { 0.0 };
        if is_reduced_motion() {
            self.motion.snap_to(target);
        } else {
            self.motion.retarget(target, self.spec, Instant::now());
        }
    }

    pub fn toggle(&mut self) -> bool {
        let next = !self.open;
        self.set_open(next);
        next
    }

    pub fn snap_closed(&mut self) {
        self.open = false;
        self.motion.snap_to(0.0);
    }

    pub fn advance(&mut self, now: Instant) -> f32 {
        self.motion.tick(now).value
    }

    #[inline]
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    #[inline]
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.open || *self.motion.value() > 0.001
    }

    #[inline]
    #[must_use]
    pub const fn is_animating(&self) -> bool {
        self.motion.is_active()
    }

    /// Returns the eased `0.0..=1.0` visual progress value.
    #[inline]
    #[must_use]
    pub fn progress(&self) -> f32 {
        self.motion.value().clamp(0.0, 1.0)
    }
}
