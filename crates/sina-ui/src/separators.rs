//! Crisp vector Powerline, curve-notch, and slant separators supporting both `Sharp` and
//! `Rounded Power`-scaled vertex-filleted edge styles with zero layout shift and seamless
//! 1px flush overlap (preventing GPU/CPU subpixel hairline seams against adjacent modules).

use sina_core::palette::current_edge_radii;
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

/// Returns `(bleed_left, bleed_right)` overlap in logical pixels on flush sides that join
/// adjacent solid containers, keeping total flex layout advance equal to `SEP_WIDTH`.
#[must_use]
const fn sep_bleed(shape: SepShape, bg: Color) -> (f32, f32) {
    let has_bg = bg.a > 0;
    match shape {
        SepShape::ArrowR | SepShape::CurveR | SepShape::SlashR | SepShape::SlashRInv => {
            (1.0, if has_bg { 1.0 } else { 0.0 })
        }
        SepShape::ArrowL | SepShape::CurveL | SepShape::SlashL | SepShape::SlashLInv => {
            (if has_bg { 1.0 } else { 0.0 }, 1.0)
        }
        SepShape::SlashRThin | SepShape::SlashLThin | SepShape::ArrowLThin => {
            if has_bg {
                (1.0, 1.0)
            } else {
                (0.0, 0.0)
            }
        }
    }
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
    let fillet = current_edge_radii().sep_fillet;
    let (bleed_l, bleed_r) = sep_bleed(shape, bg);
    let total_w = SEP_WIDTH + bleed_l + bleed_r;
    canvas(Size::new(px(total_w), px(height)), move |p| {
        draw_separator(p, shape, fg, bg, height, fillet, bleed_l, bleed_r);
    })
    .margin(Edges::new(px(0.0), px(-bleed_r), px(0.0), px(-bleed_l)))
    .cache_key((key, shape, fg, bg, height.to_bits(), fillet.to_bits()))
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
    let fillet = current_edge_radii().sep_fillet;
    let bleed = 1.0_f32;
    let total_w = SEP_WIDTH + bleed * 2.0;
    canvas(Size::new(px(total_w), px(BAR_HEIGHT)), move |p| {
        let x0 = bleed;
        let x1 = bleed + SEP_WIDTH;
        let h = BAR_HEIGHT;
        // Fill full canvas with `right_bg` first, then `left_bg` on top so the shared diagonal
        // and both flush edges have zero anti-alias seam.
        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(total_w), px(h)), right_bg);
        fill_poly(p, left_bg, &[(0.0, 0.0), (x1, 0.0), (x0, h), (0.0, h)]);
        let mut pb = PathBuilder::new();
        if fillet > 0.05 {
            pb.move_to(px(x0 + 0.8), px(h - 0.6)).quad_to(
                px((x0 + x1) * 0.5),
                px(h * 0.5),
                px(x1 - 0.8),
                px(0.6),
            );
        } else {
            pb.move_to(px(x0 + 0.6), px(h - 0.6))
                .line_to(px(x1 - 0.6), px(0.6));
        }
        p.stroke_path(&pb, px(1.1), stroke);
    })
    .margin(Edges::new(px(0.0), px(-bleed), px(0.0), px(-bleed)))
    .cache_key((key, left_bg, right_bg, stroke, fillet.to_bits()))
    .key(key)
    .into()
}

/// Renders a compact `SEP_WIDTH` parallel `/` diagonal Powerline gap between two adjacent solid
/// modules (`3px` transparent diagonal slit, zero seams on flush edges).
pub fn slanted_gap<M: 'static>(key: &'static str, left_bg: Color, right_bg: Color) -> Element<M> {
    let fillet = current_edge_radii().sep_fillet;
    let bleed = 1.0_f32;
    let total_w = SEP_WIDTH + bleed * 2.0;
    canvas(Size::new(px(total_w), px(BAR_HEIGHT)), move |p| {
        let x0 = bleed;
        let x1 = bleed + SEP_WIDTH;
        let h = BAR_HEIGHT;
        let gap = 3.0_f32;
        let rounded = fillet > 0.05;
        let r_acute = if rounded {
            (fillet * 0.85).min(SEP_WIDTH * 0.52)
        } else {
            0.0
        };
        let t = if rounded {
            (fillet * 0.42).min(SEP_WIDTH * 0.28)
        } else {
            0.0
        };

        // Left upper-left diagonal wedge (flush to `x = 0.0`).
        if rounded {
            fill_poly_filleted(
                p,
                left_bg,
                &[
                    ((0.0, 0.0), 0.0),
                    ((x1 - gap, 0.0), r_acute),
                    ((x0 + t * 0.4, h), t),
                    ((0.0, h), 0.0),
                ],
            );
        } else {
            fill_poly_filleted(
                p,
                left_bg,
                &[
                    ((0.0, 0.0), 0.0),
                    ((x1 - gap, 0.0), 0.0),
                    ((x0, h), 0.0),
                    ((0.0, h), 0.0),
                ],
            );
        }

        // Right lower-right diagonal wedge (flush to `x = total_w`).
        if rounded {
            fill_poly_filleted(
                p,
                right_bg,
                &[
                    ((x1 - t * 0.4, 0.0), t),
                    ((total_w, 0.0), 0.0),
                    ((total_w, h), 0.0),
                    ((x0 + gap, h), r_acute),
                ],
            );
        } else {
            fill_poly_filleted(
                p,
                right_bg,
                &[
                    ((x1, 0.0), 0.0),
                    ((total_w, 0.0), 0.0),
                    ((total_w, h), 0.0),
                    ((x0 + gap, h), 0.0),
                ],
            );
        }
    })
    .margin(Edges::new(px(0.0), px(-bleed), px(0.0), px(-bleed)))
    .cache_key((key, left_bg, right_bg, fillet.to_bits()))
    .key(key)
    .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal separator geometry renderer"
)]
fn draw_separator(
    p: &mut Painter<'_>,
    shape: SepShape,
    fg: Color,
    bg: Color,
    h: f32,
    fillet: f32,
    bleed_l: f32,
    bleed_r: f32,
) {
    let w = SEP_WIDTH;
    let x0 = bleed_l;
    let x1 = bleed_l + w;
    let total_w = x1 + bleed_r;
    let mid_y = h * 0.5;
    let rounded = fillet > 0.05;
    let scale = (h / BAR_HEIGHT).clamp(0.45, 1.6);
    let r_acute = if rounded {
        (fillet * scale).min(w * 0.72)
    } else {
        0.0
    };
    let r_tip = if rounded {
        (fillet * 0.92 * scale).min(w * 0.65)
    } else {
        0.0
    };
    let r_notch = if rounded {
        (fillet * 0.85 * scale).min(w * 0.60)
    } else {
        0.0
    };
    let t = if rounded {
        (fillet * 0.52 * scale).min(w * 0.36)
    } else {
        0.0
    };

    if bg.a > 0 {
        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(total_w), px(h)), bg);
    }

    match shape {
        SepShape::ArrowR => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((x0 + t, 0.0), t),
                        ((x1, mid_y), r_tip),
                        ((x0 + t, h), t),
                        ((0.0, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((x0, 0.0), 0.0),
                        ((x1, mid_y), 0.0),
                        ((x0, h), 0.0),
                        ((0.0, h), 0.0),
                    ],
                );
            }
        }
        SepShape::ArrowL => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((total_w, 0.0), 0.0),
                        ((x1 - t, 0.0), t),
                        ((x0, mid_y), r_tip),
                        ((x1 - t, h), t),
                        ((total_w, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((total_w, 0.0), 0.0),
                        ((x1, 0.0), 0.0),
                        ((x0, mid_y), 0.0),
                        ((x1, h), 0.0),
                        ((total_w, h), 0.0),
                    ],
                );
            }
        }
        SepShape::CurveL => {
            fill_poly_filleted(
                p,
                fg,
                &[
                    ((x0, 0.0), r_acute),
                    ((total_w, 0.0), 0.0),
                    ((total_w, h), 0.0),
                    ((x0, h), r_acute),
                    ((x1 - 0.5, mid_y), r_notch),
                ],
            );
        }
        SepShape::CurveR => {
            fill_poly_filleted(
                p,
                fg,
                &[
                    ((0.0, 0.0), 0.0),
                    ((x1, 0.0), r_acute),
                    ((x0 + 0.5, mid_y), r_notch),
                    ((x1, h), r_acute),
                    ((0.0, h), 0.0),
                ],
            );
        }
        SepShape::SlashR => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((x1, 0.0), r_acute),
                        ((x0 + t, h), t),
                        ((0.0, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((x1, 0.0), 0.0),
                        ((x0, h), 0.0),
                        ((0.0, h), 0.0),
                    ],
                );
            }
        }
        SepShape::SlashRInv => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((x0 + t, 0.0), t),
                        ((x1, h), r_acute),
                        ((0.0, h), 0.0),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((0.0, 0.0), 0.0),
                        ((x0, 0.0), 0.0),
                        ((x1, h), 0.0),
                        ((0.0, h), 0.0),
                    ],
                );
            }
        }
        SepShape::SlashL => {
            if rounded {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((x0, 0.0), r_acute),
                        ((total_w, 0.0), 0.0),
                        ((total_w, h), 0.0),
                        ((x1 - t, h), t),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((x0, 0.0), 0.0),
                        ((total_w, 0.0), 0.0),
                        ((total_w, h), 0.0),
                        ((x1, h), 0.0),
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
                        ((x1 - t, 0.0), t),
                        ((total_w, 0.0), 0.0),
                        ((total_w, h), 0.0),
                        ((x0, h), r_acute),
                    ],
                );
            } else {
                fill_poly_filleted(
                    p,
                    fg,
                    &[
                        ((x1, 0.0), 0.0),
                        ((total_w, 0.0), 0.0),
                        ((total_w, h), 0.0),
                        ((x0, h), 0.0),
                    ],
                );
            }
        }
        SepShape::SlashRThin => {
            let mut pb = PathBuilder::new();
            if rounded {
                let half_dx = ((w - t) / h) * (mid_y - 0.8);
                let cx = x0 + w * 0.5;
                pb.move_to(px(cx - half_dx), px(h - 0.8))
                    .line_to(px(cx + half_dx), px(0.8));
            } else {
                pb.move_to(px(x0 + 0.6), px(h - 0.6))
                    .line_to(px(x1 - 0.6), px(0.6));
            }
            p.stroke_path(&pb, px(1.1), fg);
        }
        SepShape::SlashLThin => {
            let mut pb = PathBuilder::new();
            if rounded {
                let half_dx = ((w - t) / h) * (mid_y - 0.8);
                let cx = x0 + w * 0.5;
                pb.move_to(px(cx - half_dx), px(0.8))
                    .line_to(px(cx + half_dx), px(h - 0.8));
            } else {
                pb.move_to(px(x0 + 0.6), px(0.6))
                    .line_to(px(x1 - 0.6), px(h - 0.6));
            }
            p.stroke_path(&pb, px(1.1), fg);
        }
        SepShape::ArrowLThin => {
            let mut pb = PathBuilder::new();
            if rounded {
                let x_edge = x1 - t.min(1.8) - 0.6;
                let tip_x = x0 + 1.4;
                let dx = x_edge - tip_x;
                let dy = mid_y - 0.8;
                let seg_len = (dx * dx + dy * dy).sqrt().max(0.001);
                let d = r_tip.min(seg_len * 0.45);
                let ux = dx / seg_len;
                let uy = dy / seg_len;
                pb.move_to(px(x_edge), px(0.8))
                    .line_to(px(tip_x + ux * d), px(mid_y - uy * d))
                    .quad_to(px(tip_x), px(mid_y), px(tip_x + ux * d), px(mid_y + uy * d))
                    .line_to(px(x_edge), px(h - 0.8));
            } else {
                pb.move_to(px(x1 - 0.6), px(0.6))
                    .line_to(px(x0 + 1.2), px(mid_y))
                    .line_to(px(x1 - 0.6), px(h - 0.6));
            }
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

/// Fills a closed polygon while applying an explicit per-vertex quadratic Bézier fillet radius
/// (`r > 0.0`), allowing obtuse corners touching adjacent bar blocks to join tangentially with
/// C1 continuity while preventing adjacent filleted vertices from crossing over at high
/// `Rounded Power` percentages.
fn fill_poly_filleted(p: &mut Painter<'_>, color: Color, verts: &[((f32, f32), f32)]) {
    let n = verts.len();
    if n < 3 {
        return;
    }

    let mut pb = PathBuilder::new();
    for i in 0..n {
        let (prev, prev_r) = verts[(i + n - 1) % n];
        let (cur, req_r) = verts[i];
        let (next, next_r) = verts[(i + 1) % n];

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
        let in_cap = if prev_r > 0.05 {
            in_len * 0.48
        } else {
            in_len * 0.95
        };
        let out_cap = if next_r > 0.05 {
            out_len * 0.48
        } else {
            out_len * 0.95
        };
        let r = req_r.min(in_cap).min(out_cap);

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
