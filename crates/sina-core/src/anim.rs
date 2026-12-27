//! Reusable VSync animation controller backed by `waywi::animation::{Motion, TransitionSpec}`.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant};

use waywi::prelude::*;

static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);
static ANIMATIONS_ENABLED: AtomicBool = AtomicBool::new(true);
static POPUP_ANIM_MS: AtomicU16 = AtomicU16::new(180);

/// Global animation configuration persisted under `[general]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimConfig {
    pub animations_enabled: bool,
    pub respect_reduced_motion: bool,
    pub popup_anim_ms: u16,
}

impl Default for AnimConfig {
    fn default() -> Self {
        Self {
            animations_enabled: true,
            respect_reduced_motion: true,
            popup_anim_ms: 180,
        }
    }
}

/// Updates the global reduced-motion preference applied to all [`RevealAnim`] transitions.
pub fn set_reduced_motion(enabled: bool) {
    REDUCED_MOTION.store(enabled, Ordering::Relaxed);
}

/// Returns whether reduced motion is currently active (either portal reduced-motion or animations disabled).
#[inline]
#[must_use]
pub fn is_reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed) || !ANIMATIONS_ENABLED.load(Ordering::Relaxed)
}

/// Updates whether UI transitions animate or snap immediately.
pub fn set_animations_enabled(enabled: bool) {
    ANIMATIONS_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Updates the configured popup reveal duration in milliseconds (`80..=400`).
pub fn set_popup_anim_ms(ms: u16) {
    POPUP_ANIM_MS.store(ms.clamp(80, 400), Ordering::Relaxed);
}

/// Returns the active popup animation duration.
#[inline]
#[must_use]
pub fn popup_anim_duration() -> Duration {
    Duration::from_millis(u64::from(POPUP_ANIM_MS.load(Ordering::Relaxed)))
}

/// Default popup/panel reveal duration (`180ms`).
pub const POPUP_ANIM_DURATION: Duration = Duration::from_millis(180);

/// Expandable right-bar drawer reveal duration (`260ms`).
pub const DRAWER_ANIM_DURATION: Duration = Duration::from_millis(260);

/// Default reveal transition specification (`180ms` quintic ease-out).
pub const POPUP_ANIM_SPEC: TransitionSpec =
    TransitionSpec::tween(POPUP_ANIM_DURATION, Easing::QuartOut);

/// Smooth `0.0..=1.0` open/close controller backed by `waywi::animation::Motion<f32>` and
/// driven by monitor-synchronized `Animation::frames` VSync callbacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevealAnim {
    motion: Motion<f32>,
    spec: TransitionSpec,
    use_dynamic_popup_ms: bool,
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
            use_dynamic_popup_ms: false,
            open: false,
        }
    }

    #[must_use]
    pub fn popup() -> Self {
        Self {
            motion: Motion::new(0.0),
            spec: POPUP_ANIM_SPEC,
            use_dynamic_popup_ms: true,
            open: false,
        }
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
            let spec = if self.use_dynamic_popup_ms {
                let dur = popup_anim_duration();
                if open {
                    TransitionSpec::tween(dur, Easing::QuartOut)
                } else {
                    let close_ms = ((dur.as_millis() as f32) * 0.72).round().max(60.0) as u64;
                    TransitionSpec::tween(Duration::from_millis(close_ms), Easing::CubicIn)
                }
            } else {
                self.spec
            };
            self.motion.retarget(target, spec, Instant::now());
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
