//! Crisp vector Powerline, curve-notch, and slant separators supporting both `Sharp` and gentle
//! vertex-filleted `Rounded` edge styles with zero layout shift.

use sina_core::palette::current_edge_style;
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
    let style = current_edge_style();
    let fillet = style.radii().sep_fillet;
    canvas(Size::new(px(SEP_WIDTH), px(height)), move |p| {
        draw_separator(p, shape, fg, bg, height, fillet);
    })
    .cache_key((key, shape, fg, bg, height.to_bits(), style.id_u8()))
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
    let style = current_edge_style();
    let fillet = style.radii().sep_fillet;
    canvas(Size::new(px(SEP_WIDTH), px(BAR_HEIGHT)), move |p| {
        let w = SEP_WIDTH;
        let h = BAR_HEIGHT;
        fill_poly(p, left_bg, &[(-0.3, 0.0), (w + 0.3, 0.0), (-0.3, h)], 0.0);
        fill_poly(p, right_bg, &[(w + 0.3, 0.0), (w + 0.3, h), (-0.3, h)], 0.0);
        let mut pb = PathBuilder::new();
        if fillet > 0.0 {
            pb.move_to(px(0.8), px(h - 0.6)).quad_to(
                px(w * 0.5),
                px(h * 0.5),
                px(w - 0.8),
                px(0.6),
            );
        } else {
            pb.move_to(px(0.6), px(h - 0.4))
                .line_to(px(w - 0.6), px(0.4));
        }
        p.stroke_path(&pb, px(1.1), stroke);
    })
    .cache_key((key, left_bg, right_bg, stroke, style.id_u8()))
    .key(key)
    .into()
}

fn draw_separator(p: &mut Painter<'_>, shape: SepShape, fg: Color, bg: Color, h: f32, fillet: f32) {
    let w = SEP_WIDTH;
    let mid_y = h * 0.5;

    if bg.a > 0 {
        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(w), px(h)), bg);
    }

    match shape {
        SepShape::ArrowR => {
            fill_poly_selective(
                p,
                fg,
                &[((-0.3, 0.0), false), ((w, mid_y), true), ((-0.3, h), false)],
                fillet,
            );
        }
        SepShape::ArrowL => {
            fill_poly_selective(
                p,
                fg,
                &[
                    ((w + 0.3, 0.0), false),
                    ((0.0, mid_y), true),
                    ((w + 0.3, h), false),
                ],
                fillet,
            );
        }
        SepShape::CurveL => {
            fill_poly_selective(
                p,
                fg,
                &[
                    ((0.0, 0.0), true),
                    ((w + 0.3, 0.0), false),
                    ((w + 0.3, h), false),
                    ((0.0, h), true),
                    ((w - 0.5, mid_y), true),
                ],
                fillet,
            );
        }
        SepShape::CurveR => {
            fill_poly_selective(
                p,
                fg,
                &[
                    ((-0.3, 0.0), false),
                    ((w, 0.0), true),
                    ((0.5, mid_y), true),
                    ((w, h), true),
                    ((-0.3, h), false),
                ],
                fillet,
            );
        }
        SepShape::SlashR => {
            fill_poly_selective(
                p,
                fg,
                &[((-0.3, 0.0), false), ((w, 0.0), true), ((-0.3, h), false)],
                fillet,
            );
        }
        SepShape::SlashRInv => {
            fill_poly_selective(
                p,
                fg,
                &[((-0.3, 0.0), false), ((w, h), true), ((-0.3, h), false)],
                fillet,
            );
        }
        SepShape::SlashL => {
            fill_poly_selective(
                p,
                fg,
                &[
                    ((0.0, 0.0), true),
                    ((w + 0.3, 0.0), false),
                    ((w + 0.3, h), false),
                ],
                fillet,
            );
        }
        SepShape::SlashLInv => {
            fill_poly_selective(
                p,
                fg,
                &[
                    ((w + 0.3, 0.0), false),
                    ((w + 0.3, h), false),
                    ((0.0, h), true),
                ],
                fillet,
            );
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
            if fillet > 0.0 {
                let d = fillet.min(3.0);
                pb.move_to(px(w - 0.6), px(0.6))
                    .line_to(px(1.2 + d * 0.7), px(mid_y - d))
                    .quad_to(px(1.2), px(mid_y), px(1.2 + d * 0.7), px(mid_y + d))
                    .line_to(px(w - 0.6), px(h - 0.6));
            } else {
                pb.move_to(px(w - 0.6), px(0.6))
                    .line_to(px(1.2), px(mid_y))
                    .line_to(px(w - 0.6), px(h - 0.6));
            }
            p.stroke_path(&pb, px(1.15), fg);
        }
    }
}

fn fill_poly(p: &mut Painter<'_>, color: Color, pts: &[(f32, f32)], _fillet: f32) {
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

/// Fills a closed polygon while applying a gentle quadratic Bézier fillet to vertices marked
/// `round == true`, keeping flush edges touching adjacent bar blocks completely straight.
fn fill_poly_selective(
    p: &mut Painter<'_>,
    color: Color,
    verts: &[((f32, f32), bool)],
    fillet: f32,
) {
    let n = verts.len();
    if n < 3 {
        return;
    }
    if fillet <= 0.05 {
        let mut pb = PathBuilder::new();
        pb.move_to(px(verts[0].0.0), px(verts[0].0.1));
        for &((x, y), _) in &verts[1..] {
            pb.line_to(px(x), px(y));
        }
        pb.close();
        p.fill_path(&pb, color);
        return;
    }

    let mut pb = PathBuilder::new();
    for i in 0..n {
        let prev = verts[(i + n - 1) % n].0;
        let (cur, round) = verts[i];
        let next = verts[(i + 1) % n].0;

        if !round {
            if i == 0 {
                pb.move_to(px(cur.0), px(cur.1));
            } else {
                pb.line_to(px(cur.0), px(cur.1));
            }
            continue;
        }

        let in_dx = prev.0 - cur.0;
        let in_dy = prev.1 - cur.1;
        let in_len = (in_dx * in_dx + in_dy * in_dy).sqrt().max(0.001);
        let out_dx = next.0 - cur.0;
        let out_dy = next.1 - cur.1;
        let out_len = (out_dx * out_dx + out_dy * out_dy).sqrt().max(0.001);
        let r = fillet.min(in_len * 0.38).min(out_len * 0.38);

        let p_in = (cur.0 + in_dx * (r / in_len), cur.1 + in_dy * (r / in_len));
        let p_out = (
            cur.0 + out_dx * (r / out_len),
            cur.1 + out_dy * (r / out_len),
        );

        if i == 0 {
            pb.move_to(px(p_in.0), px(p_in.1));
        } else {
            pb.line_to(px(p_in.0), px(p_in.1));
        }
        pb.quad_to(px(cur.0), px(cur.1), px(p_out.0), px(p_out.1));
    }
    pb.close();
    p.fill_path(&pb, color);
}
