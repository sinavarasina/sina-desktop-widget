//! Generic sharp `0px` floating hover tooltip surface builder.

use sina_core::palette::ThemePalette;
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
    let card = column()
        .size(Size::auto())
        .fill(palette.crust)
        .border_sides(BorderSides::per_side(
            Border::new(px(1.0), palette.surface1),
            Border::new(px(1.0), palette.surface1),
            Border::new(px(1.0), palette.surface1),
            Border::new(px(2.0), palette.accent),
        ))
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
