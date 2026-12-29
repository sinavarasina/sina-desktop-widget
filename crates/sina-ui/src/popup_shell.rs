//! Generic popup surface shell (click-outside backdrop, `Escape` dismissal,
//! top-down `RevealAnim` clip/slide geometry, and shared shadow/outline tokens).

use std::time::Duration;

use sina_core::layout::Viewport;
use sina_core::palette::{
    ThemePalette, current_edge_radii, current_shadow_strength, current_theme_is_light,
};
use waywi::prelude::*;

use crate::theme::POPUP_TOP_MARGIN;

/// Outer drop shadow for floating popups, cards, and tooltips, scaled by `[theme] shadow_strength`.
#[must_use]
pub fn popup_drop_shadow() -> BoxShadow {
    let pct = current_shadow_strength();
    if pct == 0 {
        return BoxShadow::new(px(0.0), px(0.0), px(0.0), Color::TRANSPARENT);
    }
    let s = f32::from(pct) / 100.0;
    let light_scale = if current_theme_is_light() { 0.45 } else { 1.0 };
    let offset_y = 2.0 + 6.0 * s;
    let blur = 6.0 + 14.0 * s;
    let spread = (2.0 * s - 0.4).max(0.0);
    let alpha = ((55.0 + 165.0 * s) * light_scale).round().clamp(0.0, 220.0) as u8;
    BoxShadow::new(px(0.0), px(offset_y), px(blur), Color::rgba(0, 0, 0, alpha)).spread(px(spread))
}

/// Tactile inset shadow for recessed text input fields, scaled by `[theme] shadow_strength`.
#[must_use]
pub fn input_inset_shadow() -> BoxShadow {
    let pct = current_shadow_strength();
    if pct == 0 {
        return BoxShadow::inset(px(0.0), px(0.0), px(0.0), Color::TRANSPARENT);
    }
    let s = f32::from(pct) / 100.0;
    let light_scale = if current_theme_is_light() { 0.40 } else { 1.0 };
    let alpha = ((40.0 + 120.0 * s) * light_scale).round().clamp(0.0, 160.0) as u8;
    BoxShadow::inset(
        px(0.0),
        px(1.0 + s),
        px(2.0 + 2.5 * s),
        Color::rgba(0, 0, 0, alpha),
    )
}

/// Recessed inset shadow for slider and progress tracks, scaled by `[theme] shadow_strength`.
#[must_use]
pub fn track_inset_shadow() -> BoxShadow {
    let pct = current_shadow_strength();
    if pct == 0 {
        return BoxShadow::inset(px(0.0), px(0.0), px(0.0), Color::TRANSPARENT);
    }
    let s = f32::from(pct) / 100.0;
    let light_scale = if current_theme_is_light() { 0.42 } else { 1.0 };
    let alpha = ((45.0 + 130.0 * s) * light_scale).round().clamp(0.0, 175.0) as u8;
    BoxShadow::inset(
        px(0.0),
        px(1.0),
        px(1.5 + 2.0 * s),
        Color::rgba(0, 0, 0, alpha),
    )
}

/// High-contrast inline text shadow for labels over images or transparent overlays.
/// Uses a dark drop shadow on dark themes (light text) and a soft light halo on
/// light themes (dark text) so labels remain readable over arbitrary wallpapers.
#[must_use]
pub fn text_readability_shadow() -> TextShadow {
    let pct = current_shadow_strength();
    if pct == 0 {
        return TextShadow::new(px(0.0), px(0.0), px(0.0), Color::TRANSPARENT);
    }
    let s = f32::from(pct) / 100.0;
    if current_theme_is_light() {
        let alpha = (110.0 + 115.0 * s).round().clamp(0.0, 225.0) as u8;
        TextShadow::new(
            px(0.0),
            px(0.5),
            px(2.0 + 2.0 * s),
            Color::rgba(255, 255, 255, alpha),
        )
    } else {
        let alpha = (90.0 + 145.0 * s).round().clamp(0.0, 235.0) as u8;
        TextShadow::new(
            px(0.0),
            px(1.0 + 0.5 * s),
            px(2.0 + 2.0 * s),
            Color::rgba(0, 0, 0, alpha),
        )
    }
}

/// Smooth retained transition spec for non-layout keyboard focus outlines.
#[must_use]
pub fn focus_outline_transition() -> TransitionSpec {
    TransitionSpec::tween(Duration::from_millis(120), Easing::CubicOut)
}

/// Positioning and interaction parameters for a standard bar dropdown popup surface.
#[derive(Debug, Clone)]
pub struct PopupShellSpec<M> {
    pub surface_name: &'static str,
    pub box_key: &'static str,
    pub backdrop_key: &'static str,
    pub left_x: f32,
    pub top_margin: f32,
    pub width: f32,
    pub full_height: f32,
    pub progress: f32,
    pub close_msg: M,
    pub keyboard_interactivity: KeyboardInteractivity,
}

impl<M> PopupShellSpec<M> {
    #[must_use]
    pub fn new(
        surface_name: &'static str,
        box_key: &'static str,
        backdrop_key: &'static str,
        close_msg: M,
    ) -> Self {
        Self {
            surface_name,
            box_key,
            backdrop_key,
            left_x: 8.0,
            top_margin: POPUP_TOP_MARGIN,
            width: 300.0,
            full_height: 200.0,
            progress: 1.0,
            close_msg,
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
        }
    }

    #[must_use]
    pub const fn left_x(mut self, x: f32) -> Self {
        self.left_x = x;
        self
    }

    #[must_use]
    pub const fn top_margin(mut self, y: f32) -> Self {
        self.top_margin = y;
        self
    }

    #[must_use]
    pub const fn size(mut self, width: f32, full_height: f32) -> Self {
        self.width = width;
        self.full_height = full_height;
        self
    }

    #[must_use]
    pub const fn progress(mut self, progress: f32) -> Self {
        self.progress = progress;
        self
    }

    #[must_use]
    pub const fn keyboard(mut self, mode: KeyboardInteractivity) -> Self {
        self.keyboard_interactivity = mode;
        self
    }
}

/// Wraps a popup body element in a full-viewport transparent click-outside backdrop with
/// smooth slide + opacity + subtle scale reveal animation, rounded/sharp clip, and `Escape`
/// dismissal.
pub fn build_popup_surface<M: Clone + 'static>(
    viewport: Viewport,
    spec: PopupShellSpec<M>,
    content: Element<M>,
) -> LayerSurface<M> {
    let radii = current_edge_radii();
    let ease = spec.progress.clamp(0.0, 1.0);
    let animated_h = (spec.full_height * (0.28 + 0.72 * ease)).max(1.0);
    let slide_offset = (1.0 - ease) * -10.0;
    let scale_val = 0.975 + 0.025 * ease;
    let animated_y = (spec.top_margin + slide_offset).max(0.0);
    let max_left = (viewport.bar_width - spec.width - 8.0).max(8.0);
    let clamped_x = spec.left_x.clamp(8.0, max_left);

    let animated_box = stack()
        .key(spec.box_key)
        .position(Position::absolute(px(clamped_x), px(animated_y)))
        .size((px(spec.width), px(animated_h)))
        .corner_radius(px(radii.card))
        .shadow(popup_drop_shadow())
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(content);

    let close_backdrop = spec.close_msg.clone();
    let backdrop = stack()
        .key(spec.backdrop_key)
        .size(Size::fill())
        .on_pointer_down(move |_| Some(close_backdrop.clone()))
        .child(animated_box);

    let close_esc = spec.close_msg;
    LayerSurface::floating(spec.surface_name, Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(spec.keyboard_interactivity)
        .background(Color::TRANSPARENT)
        .on_key(move |kev| (kev.key == Key::Escape).then(|| close_esc.clone()))
        .child(backdrop)
}

/// Standard themed card container (`crust` fill + `1px surface1` border, honoring `EdgeStyle`).
pub fn sharp_card_column<M: 'static>(
    palette: &ThemePalette,
    width: f32,
    height: Length,
) -> Container<M> {
    let radii = current_edge_radii();
    column()
        .size((px(width), height))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
}
