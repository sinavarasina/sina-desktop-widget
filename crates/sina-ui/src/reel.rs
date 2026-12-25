//! Reusable pause-and-slide rotating text slot controller and generic UI primitive.

use std::time::{Duration, Instant};

use sina_core::anim::is_reduced_motion;
use waywi::prelude::*;

use crate::text::truncate_compact;

const REEL_ANIM_DURATION: Duration = Duration::from_millis(360);
const REEL_ANIM_SPEC: TransitionSpec = TransitionSpec::tween(REEL_ANIM_DURATION, Easing::CubicOut);

/// Tracks the visible item index, hold countdown (in seconds), and VSync-paced slide progress.
#[derive(Debug, Clone)]
pub struct ReelState {
    pub index: usize,
    pub hold_secs: u16,
    pub hold_remaining: u16,
    motion: Motion<f32>,
}

impl ReelState {
    #[must_use]
    pub fn new(hold_secs: u16) -> Self {
        let clamped = hold_secs.max(1);
        Self {
            index: 0,
            hold_secs: clamped,
            hold_remaining: clamped,
            motion: Motion::new(0.0),
        }
    }

    pub fn tick_second(&mut self, item_count: usize) {
        if item_count <= 1 {
            self.reset();
            return;
        }
        if self.index >= item_count {
            self.index %= item_count;
        }
        if self.motion.is_active() {
            return;
        }
        if self.hold_remaining > 1 {
            self.hold_remaining -= 1;
        } else if is_reduced_motion() {
            self.index = (self.index + 1) % item_count;
            self.hold_remaining = self.hold_secs;
        } else {
            self.motion.snap_to(0.0);
            self.motion.retarget(1.0, REEL_ANIM_SPEC, Instant::now());
        }
    }

    pub fn advance(&mut self, now: Instant, item_count: usize) {
        if !self.motion.is_active() {
            return;
        }
        if item_count <= 1 {
            self.reset();
            return;
        }
        let tick = self.motion.tick(now);
        if !tick.active {
            self.index = (self.index + 1) % item_count;
            self.motion.snap_to(0.0);
            self.hold_remaining = self.hold_secs;
        }
    }

    pub fn reset(&mut self) {
        self.index = 0;
        self.motion.snap_to(0.0);
        self.hold_remaining = self.hold_secs;
    }

    #[must_use]
    pub const fn is_animating(&self) -> bool {
        self.motion.is_active()
    }

    #[must_use]
    pub fn progress(&self) -> f32 {
        self.motion.value().clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReelAlign {
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReelDirection {
    SlideUp,
    SlideLeft,
}

/// Visual parameters for a single rotating reel slot.
#[derive(Debug, Clone)]
pub struct ReelSlotSpec<'a> {
    pub key: &'static str,
    pub width: f32,
    pub height: f32,
    pub font: Font,
    pub font_size: f32,
    pub color: Color,
    pub first_char_palette: Option<&'a [Color]>,
    pub max_chars: usize,
    pub align: ReelAlign,
    pub direction: ReelDirection,
}

/// Renders a single clipped rotating line backed by [`ReelState`].
pub fn build_reel_slot<M: 'static>(
    spec: &ReelSlotSpec<'_>,
    items: &[String],
    reel: &ReelState,
) -> Element<M> {
    let slot = stack()
        .key(spec.key)
        .size((px(spec.width), px(spec.height)))
        .clip(true);

    if items.is_empty() {
        return slot.into();
    }

    let (x_pct, anchor) = match spec.align {
        ReelAlign::Center => (pct(50.0), ElementAnchor::Center),
        ReelAlign::Left => (pct(0.0), ElementAnchor::CenterLeft),
    };

    let idx = reel.index % items.len();
    let current = truncate_compact(&items[idx], spec.max_chars);
    let cur_accent = spec
        .first_char_palette
        .filter(|pal| !pal.is_empty())
        .map(|pal| pal[idx % pal.len()]);

    slot.apply(|slot| {
        if !reel.is_animating() || items.len() <= 1 {
            slot.child(build_reel_line(
                &current,
                spec.font.clone(),
                spec.font_size,
                spec.color,
                cur_accent,
                1.0,
                Position::relative_to_parent(x_pct, pct(50.0)),
                anchor,
            ))
        } else {
            let next_idx = (idx + 1) % items.len();
            let next = truncate_compact(&items[next_idx], spec.max_chars);
            let next_accent = spec
                .first_char_palette
                .filter(|pal| !pal.is_empty())
                .map(|pal| pal[next_idx % pal.len()]);
            let ease = reel.progress();
            let (cur_dx, cur_dy, next_dx, next_dy) = match spec.direction {
                ReelDirection::SlideUp => {
                    (0.0, -ease * spec.height, 0.0, (1.0 - ease) * spec.height)
                }
                ReelDirection::SlideLeft => {
                    (-ease * spec.width, 0.0, (1.0 - ease) * spec.width, 0.0)
                }
            };
            let cur_alpha = 1.0_f32.lerp(&0.45, ease).clamp(0.0, 1.0);
            let next_alpha = 0.45_f32.lerp(&1.0, ease).clamp(0.0, 1.0);

            slot.child(build_reel_line(
                &current,
                spec.font.clone(),
                spec.font_size,
                spec.color,
                cur_accent,
                cur_alpha,
                Position::relative_to_parent(x_pct, pct(50.0)).with_offset(px(cur_dx), px(cur_dy)),
                anchor,
            ))
            .child(build_reel_line(
                &next,
                spec.font.clone(),
                spec.font_size,
                spec.color,
                next_accent,
                next_alpha,
                Position::relative_to_parent(x_pct, pct(50.0))
                    .with_offset(px(next_dx), px(next_dy)),
                anchor,
            ))
        }
    })
    .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper factoring shared text styling between static and animating reel lines"
)]
fn build_reel_line<M: 'static>(
    content: &str,
    font: Font,
    font_size: f32,
    color: Color,
    first_char_accent: Option<Color>,
    alpha: f32,
    position: Position,
    anchor: ElementAnchor,
) -> Element<M> {
    if let Some(accent) = first_char_accent {
        let mut chars = content.chars();
        if let Some(first) = chars.next() {
            let rest = chars.as_str();
            return row()
                .size(Size::auto())
                .align(Align::Center)
                .position(position)
                .anchor(anchor)
                .child(
                    text(first.to_string())
                        .font(font.clone())
                        .font_size(px(font_size))
                        .line_height(1.0)
                        .color(accent.with_opacity(alpha)),
                )
                .child_if(!rest.is_empty(), || {
                    text(rest.to_owned())
                        .font(font)
                        .font_size(px(font_size))
                        .line_height(1.0)
                        .color(color.with_opacity(alpha))
                })
                .into();
        }
    }

    text(content.to_owned())
        .font(font)
        .font_size(px(font_size))
        .line_height(1.0)
        .color(color.with_opacity(alpha))
        .position(position)
        .anchor(anchor)
        .into()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::ReelState;

    #[test]
    fn holds_for_configured_seconds_then_slides_and_wraps() {
        let mut reel = ReelState::new(3);
        reel.tick_second(2);
        assert!(!reel.is_animating());
        assert_eq!(reel.index, 0);

        reel.tick_second(2);
        assert!(!reel.is_animating());

        reel.tick_second(2);
        assert!(reel.is_animating());

        let t0 = Instant::now();
        reel.advance(t0 + Duration::from_millis(180), 2);
        assert!(reel.is_animating());
        assert!(reel.progress() > 0.5);

        reel.advance(t0 + Duration::from_millis(400), 2);
        assert!(!reel.is_animating());
        assert_eq!(reel.index, 1);
        assert_eq!(reel.hold_remaining, 3);
    }
}
