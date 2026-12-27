//! Generic sharp `0px` popup surface shell (click-outside backdrop, `Escape` dismissal,
//! and top-down `RevealAnim` clip/slide geometry).

use sina_core::layout::Viewport;
use sina_core::palette::{ThemePalette, current_edge_radii};
use waywi::prelude::*;

use crate::theme::POPUP_TOP_MARGIN;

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
