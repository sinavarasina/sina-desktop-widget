//! Theme-aware floating hover tooltip surface builder honoring global `EdgeStyle`.

use sina_core::palette::{ThemePalette, current_edge_radii};
use sina_core::types::ThemeFonts;
use waywi::prelude::*;

/// Builds a pass-through floating hover tooltip surface positioned at `(anchor, margin)`.
pub fn build_tooltip_surface<M: 'static>(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    body: &str,
    anchor: Anchor,
    margin: Edges,
) -> LayerSurface<M> {
    let radii = current_edge_radii();
    let lines_col = column()
        .size(Size::auto())
        .padding((px(7.0), px(10.0)))
        .gap(px(2.0))
        .children(body.lines().enumerate().map(|(line_idx, line)| {
            let display_line = if line.is_empty() { " " } else { line };
            let is_title = line_idx == 0;
            text(display_line.to_owned())
                .font(if is_title {
                    fonts.ui_semibold.clone()
                } else {
                    fonts.ui.clone()
                })
                .font_size(px(11.0))
                .line_height(1.2)
                .color(if is_title {
                    palette.text
                } else {
                    palette.subtext1
                })
        }));

    let card: Element<M> = lines_col
        .fill(palette.crust)
        .border_sides(BorderSides::per_side(
            Border::new(px(1.0), palette.surface1),
            Border::new(px(1.0), palette.surface1),
            Border::new(px(1.0), palette.surface1),
            Border::new(px(2.0), palette.accent),
        ))
        .corner_radius(px(radii.tooltip))
        .shadow(crate::popup_shell::popup_drop_shadow())
        .into();

    // Reserve transparent breathing room inside the auto-sized Wayland surface so outer drop
    // shadows are never clipped at the surface edge.
    let pad_top = 8.0_f32;
    let pad_side = 16.0_f32;
    let pad_bottom = 22.0_f32;
    let adjusted_margin = Edges::new(
        px((margin.top.get() - pad_top).max(0.0)),
        px((margin.right.get() - pad_side).max(0.0)),
        px((margin.bottom.get() - pad_bottom).max(0.0)),
        px((margin.left.get() - pad_side).max(0.0)),
    );
    let wrapper = container()
        .size(Size::auto())
        .padding(Edges::new(
            px(pad_top),
            px(pad_side),
            px(pad_bottom),
            px(pad_side),
        ))
        .child(card);

    LayerSurface::floating("bar-tooltip", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(anchor)
        .margin(adjusted_margin)
        .size(Size::auto())
        .input_mode(InputMode::PassThrough)
        .keyboard_interactivity(KeyboardInteractivity::None)
        .background(Color::TRANSPARENT)
        .child(wrapper)
}
