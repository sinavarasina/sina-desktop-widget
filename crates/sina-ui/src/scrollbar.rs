//! Shared thin vertical scrollbar thumb primitive.

use sina_core::palette::{ThemePalette, current_edge_radii};
use waywi::prelude::*;

/// Renders a crisp `2px` themed vertical scrollbar thumb inside a scrollable viewport.
pub fn build_scrollbar_thumb<M: 'static>(
    palette: &ThemePalette,
    x: f32,
    top_y: f32,
    view_h: f32,
    content_h: f32,
    scroll_y: f32,
) -> Element<M> {
    let radii = current_edge_radii();
    let safe_content = content_h.max(1.0);
    let ratio = (view_h / safe_content).clamp(0.15, 1.0);
    let thumb_h = (view_h * ratio).max(18.0);
    let max_scroll = (content_h - view_h).max(1.0);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = top_y + frac * (view_h - thumb_h).max(0.0);

    container()
        .position(Position::absolute(px(x), px(thumb_y)))
        .size((px(2.0), px(thumb_h)))
        .corner_radius(px(radii.chip * 0.5))
        .fill(palette.accent.with_opacity(0.75))
        .into()
}
