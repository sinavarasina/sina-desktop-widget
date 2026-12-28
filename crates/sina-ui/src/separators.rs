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
    let rounded = fillet > 0.05;
    let scale = (h / BAR_HEIGHT).clamp(0.45, 1.6);
    let r_acute = if rounded {
        (fillet * scale).min(w * 0.46)
    } else {
        0.0
    };
    let r_tip = if rounded {
        (fillet * 0.92 * scale).min(w * 0.44)
    } else {
        0.0
    };
    let r_notch = if rounded {
        (fillet * 0.85 * scale).min(w * 0.42)
    } else {
        0.0
    };
    let t = if rounded {
        (fillet * 0.56 * scale).min(w * 0.28)
    } else {
        0.0
    };

    if bg.a > 0 {
        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(w), px(h)), bg);
    }

    match shape {
        SepShape::ArrowR => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((-0.3, 0.0), 0.0),
                        ((t, 0.0), t),
                        ((w, mid_y), r_tip),
                        ((t, h), t),
                        ((-0.3, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[((-0.3, 0.0), 0.0), ((w, mid_y), 0.0), ((-0.3, h), 0.0)],
                );
            }
        }
        SepShape::ArrowL => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((w + 0.3, 0.0), 0.0),
                        ((w - t, 0.0), t),
                        ((0.0, mid_y), r_tip),
                        ((w - t, h), t),
                        ((w + 0.3, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((w + 0.3, 0.0), 0.0),
                        ((0.0, mid_y), 0.0),
                        ((w + 0.3, h), 0.0),
                    ],
                );
            }
        }
        SepShape::CurveL => {
            fill_poly_filleted(
                p,
                fg,
                &[
                    ((0.0, 0.0), r_acute),
                    ((w + 0.3, 0.0), 0.0),
                    ((w + 0.3, h), 0.0),
                    ((0.0, h), r_acute),
                    ((w - 0.5, mid_y), r_notch),
                ],
            );
        }
        SepShape::CurveR => {
            fill_poly_filleted(
                p,
                fg,
                &[
                    ((-0.3, 0.0), 0.0),
                    ((w, 0.0), r_acute),
                    ((0.5, mid_y), r_notch),
                    ((w, h), r_acute),
                    ((-0.3, h), 0.0),
                ],
            );
        }
        SepShape::SlashR => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((-0.3, 0.0), 0.0),
                        ((w, 0.0), r_acute),
                        ((t, h), t),
                        ((-0.3, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[((-0.3, 0.0), 0.0), ((w, 0.0), 0.0), ((-0.3, h), 0.0)],
                );
            }
        }
        SepShape::SlashRInv => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((-0.3, 0.0), 0.0),
                        ((t, 0.0), t),
                        ((w, h), r_acute),
                        ((-0.3, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[((-0.3, 0.0), 0.0), ((w, h), 0.0), ((-0.3, h), 0.0)],
                );
            }
        }
        SepShape::SlashL => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), r_acute),
                        ((w + 0.3, 0.0), 0.0),
                        ((w + 0.3, h), 0.0),
                        ((w - t, h), t),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((w + 0.3, 0.0), 0.0),
                        ((w + 0.3, h), 0.0),
                    ],
                );
            }
        }
        SepShape::SlashLInv => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((w - t, 0.0), t),
                        ((w + 0.3, 0.0), 0.0),
                        ((w + 0.3, h), 0.0),
                        ((0.0, h), r_acute),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[((w + 0.3, 0.0), 0.0), ((w + 0.3, h), 0.0), ((0.0, h), 0.0)],
                );
            }
        }
        SepShape::SlashRThin => {
            let mut pb = PathBuilder::new();
            if rounded {
                let half_dx = ((w - t) / h) * (mid_y - 0.8);
                pb.move_to(px(w * 0.5 - half_dx), px(h - 0.8))
                    .line_to(px(w * 0.5 + half_dx), px(0.8));
            } else {
                pb.move_to(px(0.6), px(h - 0.4))
                    .line_to(px(w - 0.6), px(0.4));
            }
            p.stroke_path(&pb, px(1.1), fg);
        }
        SepShape::SlashLThin => {
            let mut pb = PathBuilder::new();
            if rounded {
                let half_dx = ((w - t) / h) * (mid_y - 0.8);
                pb.move_to(px(w * 0.5 - half_dx), px(0.8))
                    .line_to(px(w * 0.5 + half_dx), px(h - 0.8));
            } else {
                pb.move_to(px(0.6), px(0.4))
                    .line_to(px(w - 0.6), px(h - 0.4));
            }
            p.stroke_path(&pb, px(1.1), fg);
        }
        SepShape::ArrowLThin => {
            let mut pb = PathBuilder::new();
            if rounded {
                let x_edge = w - t.min(1.6) - 0.6;
                let tip_x = 1.4_f32;
                let dx = x_edge - tip_x;
                let dy = mid_y - 0.8;
                let seg_len = (dx * dx + dy * dy).sqrt().max(0.001);
                let d = r_tip.min(seg_len * 0.42);
                let ux = dx / seg_len;
                let uy = dy / seg_len;
                pb.move_to(px(x_edge), px(0.8))
                    .line_to(px(tip_x + ux * d), px(mid_y - uy * d))
                    .quad_to(px(tip_x), px(mid_y), px(tip_x + ux * d), px(mid_y + uy * d))
                    .line_to(px(x_edge), px(h - 0.8));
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

/// Fills a closed polygon while applying an explicit per-vertex quadratic Bézier fillet radius
/// (`r > 0.0`), allowing obtuse corners touching adjacent bar blocks to join tangentially with
/// C1 continuity while keeping flush edges straight.
fn fill_poly_filleted(p: &mut Painter<'_>, color: Color, verts: &[((f32, f32), f32)]) {
    let n = verts.len();
    if n < 3 {
        return;
    }

    let mut pb = PathBuilder::new();
    for i in 0..n {
        let prev = verts[(i + n - 1) % n].0;
        let (cur, req_r) = verts[i];
        let next = verts[(i + 1) % n].0;

        if req_r <= 0.05 {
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
        let r = req_r.min(in_len * 0.98).min(out_len * 0.98);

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
