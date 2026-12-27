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

    let card: Element<M> = if radii.is_rounded() {
        row()
            .size(Size::auto())
            .fill(palette.crust)
            .border(px(1.0), palette.surface1)
            .corner_radius(px(radii.tooltip))
            .clip(true)
            .child(
                container()
                    .size((px(2.0), Length::Fill))
                    .fill(palette.accent),
            )
            .child(lines_col)
            .into()
    } else {
        lines_col
            .fill(palette.crust)
            .border_sides(BorderSides::per_side(
                Border::new(px(1.0), palette.surface1),
                Border::new(px(1.0), palette.surface1),
                Border::new(px(1.0), palette.surface1),
                Border::new(px(2.0), palette.accent),
            ))
            .into()
    };

    LayerSurface::floating("bar-tooltip", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(anchor)
        .margin(margin)
        .size(Size::auto())
        .input_mode(InputMode::PassThrough)
        .keyboard_interactivity(KeyboardInteractivity::None)
        .background(Color::TRANSPARENT)
        .child(card)
}
