//! Reusable single-line text field viewport with pixel-accurate horizontal panning and caret.

use waywi::prelude::*;

/// Computes `(pan_x, caret_x)` for a single-line text input of visible width `inner_w` given the
/// measured caret offset `cursor_x` in logical pixels.
#[must_use]
pub fn compute_input_pan(cursor_x: f32, inner_w: f32) -> (f32, f32) {
    let safe_w = inner_w.max(4.0);
    let max_visible = (safe_w - 4.0).max(0.0);
    let pan_x = (cursor_x - max_visible).max(0.0);
    let caret_x = (cursor_x - pan_x).clamp(0.0, (safe_w - 2.0).max(0.0));
    (pan_x, caret_x)
}

/// Visual parameters for [`build_panned_text_field`].
#[derive(Debug, Clone)]
pub struct PannedTextFieldSpec<'a> {
    pub display_text: &'a str,
    pub placeholder: &'a str,
    pub font: Font,
    pub font_size: f32,
    pub text_color: Color,
    pub placeholder_color: Color,
    pub caret_color: Color,
    pub inner_width: f32,
    pub height: f32,
    pub cursor_x: f32,
    pub focused: bool,
}

/// Renders a clipped single-line text viewport that smoothly pans horizontally to keep the caret
/// visible without truncating the underlying text buffer.
pub fn build_panned_text_field<M: 'static>(spec: PannedTextFieldSpec<'_>) -> Element<M> {
    let is_empty = spec.display_text.is_empty();
    let (pan_x, caret_x) = if spec.focused {
        compute_input_pan(spec.cursor_x, spec.inner_width)
    } else {
        (0.0, 0.0)
    };
    let caret_h = (spec.font_size * 1.25).clamp(10.0, (spec.height - 4.0).max(10.0));
    let caret_y = ((spec.height - caret_h) * 0.5).max(1.0);

    let shown = if is_empty {
        spec.placeholder.to_owned()
    } else {
        spec.display_text.to_owned()
    };

    stack()
        .size((px(spec.inner_width.max(4.0)), px(spec.height)))
        .clip(true)
        .child(
            text(shown)
                .font(spec.font)
                .font_size(px(spec.font_size))
                .max_lines(1)
                .color(if is_empty {
                    spec.placeholder_color
                } else {
                    spec.text_color
                })
                .position(Position::absolute(px(-pan_x), px(spec.height * 0.5)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child_if(spec.focused, || {
            container()
                .position(Position::absolute(px(caret_x), px(caret_y)))
                .size((px(1.5), px(caret_h)))
                .fill(spec.caret_color)
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::compute_input_pan;

    #[test]
    fn input_pan_tracks_caret_accurately_across_overflow_and_rewind() {
        // Fits inside viewport: zero pan, caret matches measured x.
        assert_eq!(compute_input_pan(42.0, 156.0), (0.0, 42.0));

        // Overflows right edge: pans right so caret sits at inner_w - 4.0.
        let (pan, caret) = compute_input_pan(210.0, 156.0);
        assert!((pan - 58.0).abs() < 0.01);
        assert!((caret - 152.0).abs() < 0.01);

        // Moving caret back to start resets pan to 0.
        assert_eq!(compute_input_pan(0.0, 156.0), (0.0, 0.0));
    }
}
