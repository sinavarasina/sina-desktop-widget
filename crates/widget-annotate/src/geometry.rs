//! Smooth pressure-sensitive filled ribbon polygon tessellation for `waywi::Painter`.
//!
//! Renders each freehand stroke as a single closed vector polygon with rounded end-caps,
//! providing smooth calligraphic pressure variation and uniform alpha (zero double-blended
//! joint circles on translucent highlighters) across both software and GPU renderers.

use std::f32::consts::PI;

use waywi::prelude::*;

use crate::state::Stroke;

const CAP_SEGMENTS: usize = 6;

/// Draws a single vector stroke onto `painter` using a closed variable-width ribbon polygon.
pub fn draw_stroke(painter: &mut Painter<'_>, stroke: &Stroke) {
    draw_stroke_offset(painter, stroke, 0.0, 0.0);
}

/// Draws a single vector stroke translated by `(-ox, -oy)` so live strokes can rasterize into a
/// tight bounding-box `Canvas` instead of a fullscreen buffer.
pub fn draw_stroke_offset(painter: &mut Painter<'_>, stroke: &Stroke, ox: f32, oy: f32) {
    let pts = &stroke.points;
    if pts.is_empty() {
        return;
    }

    if pts.len() == 1 {
        let pt = pts[0];
        let r = stroke.radius_at(pt.pressure);
        painter.save();
        if stroke.blend_mode != BlendMode::SourceOver {
            painter.set_blend_mode(stroke.blend_mode);
        }
        painter.fill_circle(px(pt.x - ox), px(pt.y - oy), px(r), stroke.color);
        painter.restore();
        return;
    }

    let n = pts.len();
    let mut left_edge: Vec<(f32, f32)> = Vec::with_capacity(n);
    let mut right_edge: Vec<(f32, f32)> = Vec::with_capacity(n);
    let mut prev_dir = (1.0_f32, 0.0_f32);

    for i in 0..n {
        let cur = pts[i];
        let (dx, dy) = if i == 0 {
            (pts[1].x - cur.x, pts[1].y - cur.y)
        } else if i + 1 == n {
            (cur.x - pts[i - 1].x, cur.y - pts[i - 1].y)
        } else {
            // Central difference gives smooth tangent transitions across corners.
            let ax = cur.x - pts[i - 1].x;
            let ay = cur.y - pts[i - 1].y;
            let al = (ax * ax + ay * ay).sqrt();
            let bx = pts[i + 1].x - cur.x;
            let by = pts[i + 1].y - cur.y;
            let bl = (bx * bx + by * by).sqrt();
            if al > 1e-4 && bl > 1e-4 {
                let ux = ax / al;
                let uy = ay / al;
                let vx = bx / bl;
                let vy = by / bl;
                let sx = ux + vx;
                let sy = uy + vy;
                // Avoid degenerate zero vector on exact 180-degree hairpins.
                if sx * sx + sy * sy < 1e-3 {
                    (vx, vy)
                } else {
                    (sx, sy)
                }
            } else if bl > 1e-4 {
                (bx, by)
            } else {
                (ax, ay)
            }
        };

        let len = (dx * dx + dy * dy).sqrt();
        let (tx, ty) = if len > 1e-4 {
            let d = (dx / len, dy / len);
            prev_dir = d;
            d
        } else {
            prev_dir
        };

        // Left-hand unit normal `(-ty, tx)`.
        let nx = -ty;
        let ny = tx;
        let r = stroke.radius_at(cur.pressure);

        left_edge.push((cur.x - ox + nx * r, cur.y - oy + ny * r));
        right_edge.push((cur.x - ox - nx * r, cur.y - oy - ny * r));
    }

    let mut pb = PathBuilder::new();
    pb.move_to(px(left_edge[0].0), px(left_edge[0].1));

    for &(lx, ly) in left_edge.iter().skip(1) {
        pb.line_to(px(lx), px(ly));
    }

    // Rounded end-cap around the final point from left edge to right edge.
    let end_pt = pts[n - 1];
    let end_r = stroke.radius_at(end_pt.pressure);
    let end_x = end_pt.x - ox;
    let end_y = end_pt.y - oy;
    let end_start_angle = (left_edge[n - 1].1 - end_y).atan2(left_edge[n - 1].0 - end_x);
    for step in 1..CAP_SEGMENTS {
        let frac = (step as f32) / (CAP_SEGMENTS as f32);
        let angle = end_start_angle - PI * frac;
        let cx = end_x + angle.cos() * end_r;
        let cy = end_y + angle.sin() * end_r;
        pb.line_to(px(cx), px(cy));
    }

    for &(rx, ry) in right_edge.iter().rev() {
        pb.line_to(px(rx), px(ry));
    }

    // Rounded start-cap around the initial point from right edge back to left edge.
    let start_pt = pts[0];
    let start_r = stroke.radius_at(start_pt.pressure);
    let start_x = start_pt.x - ox;
    let start_y = start_pt.y - oy;
    let start_angle = (right_edge[0].1 - start_y).atan2(right_edge[0].0 - start_x);
    for step in 1..CAP_SEGMENTS {
        let frac = (step as f32) / (CAP_SEGMENTS as f32);
        let angle = start_angle - PI * frac;
        let cx = start_x + angle.cos() * start_r;
        let cy = start_y + angle.sin() * start_r;
        pb.line_to(px(cx), px(cy));
    }

    pb.close();
    painter.save();
    if stroke.blend_mode != BlendMode::SourceOver {
        painter.set_blend_mode(stroke.blend_mode);
    }
    painter.fill_path(&pb, stroke.color);
    painter.restore();
}
