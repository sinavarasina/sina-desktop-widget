//! Crisp vector Powerline, curve-notch, and slant separators.

use waywi::prelude::*;

use crate::theme::{BAR_HEIGHT, SEP_WIDTH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SepShape {
    /// Solid right-pointing Powerline triangle.
    ArrowR,
    /// Solid left-pointing Powerline triangle.
    ArrowL,
    /// Thin left-pointing chevron.
    ArrowLThin,
    /// Solid block with left-facing triangular notch cutout.
    CurveL,
    /// Solid block with right-facing triangular notch cutout.
    CurveR,
    /// Solid upper-left diagonal triangle.
    SlashR,
    /// Solid lower-left diagonal triangle.
    SlashRInv,
    /// Thin `/` diagonal stroke.
    SlashRThin,
    /// Solid upper-right diagonal triangle.
    SlashL,
    /// Solid lower-right diagonal triangle.
    SlashLInv,
    /// Thin `\` diagonal stroke.
    SlashLThin,
}

/// Renders one separator matching the bar's full `24px` height.
pub fn separator<M: 'static>(
    key: &'static str,
    shape: SepShape,
    fg: Color,
    bg: Color,
) -> Element<M> {
    separator_sized(key, shape, fg, bg, BAR_HEIGHT)
}

/// Renders one separator with a custom logical height (for overlay strips).
pub fn separator_sized<M: 'static>(
    key: &'static str,
    shape: SepShape,
    fg: Color,
    bg: Color,
    height: f32,
) -> Element<M> {
    canvas(Size::new(px(SEP_WIDTH), px(height)), move |p| {
        draw_separator(p, shape, fg, bg, height);
    })
    .cache_key((key, shape, fg, bg, height.to_bits()))
    .key(key)
    .into()
}

/// Renders a seamless `/` diagonal transition between two backgrounds with a thin accent stroke.
pub fn slanted_join<M: 'static>(
    key: (&'static str, usize),
    left_bg: Color,
    right_bg: Color,
    stroke: Color,
) -> Element<M> {
    canvas(Size::new(px(SEP_WIDTH), px(BAR_HEIGHT)), move |p| {
        let w = SEP_WIDTH;
        let h = BAR_HEIGHT;
        fill_poly(p, left_bg, &[(-0.3, 0.0), (w + 0.3, 0.0), (-0.3, h)]);
        fill_poly(p, right_bg, &[(w + 0.3, 0.0), (w + 0.3, h), (-0.3, h)]);
        let mut pb = PathBuilder::new();
        pb.move_to(px(0.6), px(h - 0.4))
            .line_to(px(w - 0.6), px(0.4));
        p.stroke_path(&pb, px(1.1), stroke);
    })
    .cache_key((key, left_bg, right_bg, stroke))
    .key(key)
    .into()
}

fn draw_separator(p: &mut Painter<'_>, shape: SepShape, fg: Color, bg: Color, h: f32) {
    let w = SEP_WIDTH;
    let mid_y = h * 0.5;

    if bg.a > 0 {
        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(w), px(h)), bg);
    }

    match shape {
        SepShape::ArrowR => {
            fill_poly(p, fg, &[(-0.3, 0.0), (w, mid_y), (-0.3, h)]);
        }
        SepShape::ArrowL => {
            fill_poly(p, fg, &[(w + 0.3, 0.0), (0.0, mid_y), (w + 0.3, h)]);
        }
        SepShape::CurveL => {
            fill_poly(
                p,
                fg,
                &[
                    (0.0, 0.0),
                    (w + 0.3, 0.0),
                    (w + 0.3, h),
                    (0.0, h),
                    (w - 0.5, mid_y),
                ],
            );
        }
        SepShape::CurveR => {
            fill_poly(
                p,
                fg,
                &[(-0.3, 0.0), (w, 0.0), (0.5, mid_y), (w, h), (-0.3, h)],
            );
        }
        SepShape::SlashR => {
            fill_poly(p, fg, &[(-0.3, 0.0), (w, 0.0), (-0.3, h)]);
        }
        SepShape::SlashRInv => {
            fill_poly(p, fg, &[(-0.3, 0.0), (w, h), (-0.3, h)]);
        }
        SepShape::SlashL => {
            fill_poly(p, fg, &[(0.0, 0.0), (w + 0.3, 0.0), (w + 0.3, h)]);
        }
        SepShape::SlashLInv => {
            fill_poly(p, fg, &[(w + 0.3, 0.0), (w + 0.3, h), (0.0, h)]);
        }
        SepShape::SlashRThin => {
            let mut pb = PathBuilder::new();
            pb.move_to(px(0.6), px(h - 0.4))
                .line_to(px(w - 0.6), px(0.4));
            p.stroke_path(&pb, px(1.1), fg);
        }
        SepShape::SlashLThin => {
            let mut pb = PathBuilder::new();
            pb.move_to(px(0.6), px(0.4))
                .line_to(px(w - 0.6), px(h - 0.4));
            p.stroke_path(&pb, px(1.1), fg);
        }
        SepShape::ArrowLThin => {
            let mut pb = PathBuilder::new();
            pb.move_to(px(w - 0.6), px(0.6))
                .line_to(px(1.2), px(mid_y))
                .line_to(px(w - 0.6), px(h - 0.6));
            p.stroke_path(&pb, px(1.15), fg);
        }
    }
}

fn fill_poly(p: &mut Painter<'_>, color: Color, pts: &[(f32, f32)]) {
    let Some((first, rest)) = pts.split_first() else {
        return;
    };
    let mut pb = PathBuilder::new();
    pb.move_to(px(first.0), px(first.1));
    for &(x, y) in rest {
        pb.line_to(px(x), px(y));
    }
    pb.close();
    p.fill_path(&pb, color);
}
