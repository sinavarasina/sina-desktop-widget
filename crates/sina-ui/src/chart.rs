//! Reusable theme-aware sharp `0px` vector line/area chart primitive built on `waywi::Canvas`.

use std::hash::Hash;

use sina_core::palette::{ThemePalette, current_edge_radii};
use sina_core::types::ThemeFonts;
use waywi::prelude::*;

/// Single plotted line/area series passed to [`build_line_chart`].
#[derive(Debug)]
pub struct ChartSeries<'a> {
    pub label: &'static str,
    pub values: &'a [f32],
    pub color: Color,
    pub fill_alpha: f32,
}

/// Configuration for the reusable [`build_line_chart`] `Canvas` plot.
#[derive(Debug)]
pub struct ChartSpec<'a, K> {
    pub box_key: &'static str,
    pub canvas_key: &'static str,
    pub cache_key: K,
    pub width: f32,
    pub height: f32,
    pub capacity: usize,
    pub y_max: f32,
    pub y_top_label: String,
    pub y_mid_label: String,
    pub y_bot_label: String,
    pub span_label: &'a str,
    pub series: &'a [ChartSeries<'a>],
}

/// Renders a sharp `0px` vector line + vertical-gradient area chart with gridlines,
/// Y-axis labels, bottom-right span label, latest-sample dot, and top-right legend.
pub fn build_line_chart<M: 'static, K: Hash + 'static>(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    spec: ChartSpec<'_, K>,
) -> Element<M> {
    let w = spec.width;
    let h = spec.height;
    let cap = spec.capacity.max(2);
    let y_max = spec.y_max.max(1.0);
    let mantle = palette.mantle;
    let surface0 = palette.surface0;
    let surface1 = palette.surface1;

    let owned_series: Vec<(Vec<f32>, Color, f32)> = spec
        .series
        .iter()
        .map(|s| (s.values.to_vec(), s.color, s.fill_alpha))
        .collect();

    let plot_canvas = canvas(Size::new(px(w), px(h)), move |p| {
        let pad_l = 4.0_f32;
        let pad_r = 4.0_f32;
        let pad_t = 14.0_f32;
        let pad_b = 14.0_f32;
        let plot_w = (w - pad_l - pad_r).max(1.0);
        let plot_h = (h - pad_t - pad_b).max(1.0);

        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(w), px(h)), mantle);

        for step in 0..=4 {
            let gy = pad_t + plot_h * (step as f32 / 4.0);
            let mut grid_pb = PathBuilder::new();
            grid_pb
                .move_to(px(pad_l), px(gy))
                .line_to(px(w - pad_r), px(gy));
            let col = if step == 0 || step == 4 {
                surface1.with_opacity(0.65)
            } else {
                surface0.with_opacity(0.9)
            };
            p.stroke_path(&grid_pb, px(0.8), col);
        }

        for step in 1..4 {
            let gx = pad_l + plot_w * (step as f32 / 4.0);
            let mut grid_pb = PathBuilder::new();
            grid_pb
                .move_to(px(gx), px(pad_t))
                .line_to(px(gx), px(pad_t + plot_h));
            p.stroke_path(&grid_pb, px(0.7), surface0.with_opacity(0.55));
        }

        let denom = (cap.saturating_sub(1)).max(1) as f32;
        let baseline_y = pad_t + plot_h;

        for (vals, color, fill_alpha) in &owned_series {
            if vals.is_empty() {
                continue;
            }
            let n = vals.len().min(cap);
            let slice = &vals[vals.len() - n..];
            let x_of = |i: usize| -> f32 {
                let slot = (cap - n) + i;
                pad_l + (slot as f32 / denom) * plot_w
            };
            let y_of = |v: f32| -> f32 {
                let norm = (v / y_max).clamp(0.0, 1.0);
                baseline_y - norm * plot_h
            };

            if n >= 2 {
                if *fill_alpha > 0.0 {
                    let mut fill_pb = PathBuilder::new();
                    fill_pb.move_to(px(x_of(0)), px(baseline_y));
                    for (i, &v) in slice.iter().enumerate() {
                        fill_pb.line_to(px(x_of(i)), px(y_of(v)));
                    }
                    fill_pb.line_to(px(x_of(n - 1)), px(baseline_y)).close();
                    let grad = LinearGradient::vertical(
                        color.with_opacity((*fill_alpha * 1.4).min(0.45)),
                        color.with_opacity(0.02),
                    );
                    p.fill_path(&fill_pb, grad);
                }

                let mut line_pb = PathBuilder::new();
                line_pb.move_to(px(x_of(0)), px(y_of(slice[0])));
                for (i, &v) in slice.iter().enumerate().skip(1) {
                    line_pb.line_to(px(x_of(i)), px(y_of(v)));
                }
                p.stroke_path(&line_pb, px(1.6), *color);
            }

            let lx = x_of(n - 1);
            let ly = y_of(slice[n - 1]);
            p.fill_rect(
                Bounds::new(px(lx - 2.0), px(ly - 2.0), px(4.0), px(4.0)),
                *color,
            );
        }

        p.stroke_rect(
            Bounds::new(px(0.5), px(0.5), px(w - 1.0), px(h - 1.0)),
            px(1.0),
            surface1,
        );
    })
    .cache_key((spec.canvas_key, palette.id.id_u8(), spec.cache_key))
    .key(spec.canvas_key);

    let legend = row()
        .size(Size::auto())
        .gap(px(8.0))
        .align(Align::Center)
        .position(Position::absolute(px(w - 6.0), px(3.0)))
        .anchor(ElementAnchor::TopRight)
        .children(spec.series.iter().map(|s| {
            row()
                .size(Size::auto())
                .gap(px(3.0))
                .align(Align::Center)
                .child(container().size((px(6.0), px(2.0))).fill(s.color))
                .child(
                    text(s.label)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(8.0))
                        .color(palette.subtext1),
                )
        }));

    let radii = current_edge_radii();
    stack()
        .key(spec.box_key)
        .size((px(w), px(h)))
        .corner_radius(px(radii.panel))
        .clip(radii.is_rounded())
        .child(plot_canvas)
        .child(
            text(spec.y_top_label)
                .font(fonts.ui.clone())
                .font_size(px(8.0))
                .color(palette.overlay0)
                .position(Position::absolute(px(6.0), px(2.0))),
        )
        .child(
            text(spec.y_mid_label)
                .font(fonts.ui.clone())
                .font_size(px(8.0))
                .color(palette.overlay0)
                .position(Position::absolute(px(6.0), px(h * 0.5 - 5.0))),
        )
        .child(
            text(spec.y_bot_label)
                .font(fonts.ui.clone())
                .font_size(px(8.0))
                .color(palette.overlay0)
                .position(Position::absolute(px(6.0), px(h - 12.0))),
        )
        .child(
            text(spec.span_label.to_owned())
                .font(fonts.ui.clone())
                .font_size(px(8.0))
                .color(palette.overlay0)
                .position(Position::absolute(px(w - 6.0), px(h - 12.0)))
                .anchor(ElementAnchor::TopRight),
        )
        .child(legend)
        .into()
}
