//! Right-bar real-time audio visualizer (`\ [visualizer] \ \ [Privacy] ...`) styled to mirror
//! the transparent left-bar incoming notification ticker.
//!
//! Renders all 7 visualizer modes on a single theme-keyed cached `Canvas` and unmounts completely
//! (0 px, 0 wakeups, 0 capture threads) when disabled or silent.

use sina_core::palette::ThemePalette;
use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::BAR_HEIGHT;
use waywi::prelude::*;

use crate::VisualizerMsg;
use crate::dsp::{SCOPE_POINTS, VIZ_BANDS, VisualizerMode, VisualizerPalette, VisualizerState};

#[derive(Clone, Copy)]
struct VuLevels {
    left: f32,
    right: f32,
    peak_left: f32,
    peak_right: f32,
}

/// Resolves `(low, mid, high, peak)` theme-adaptive tones for a visualizer palette.
#[must_use]
pub const fn palette_colors(
    viz_palette: VisualizerPalette,
    p: &ThemePalette,
) -> (Color, Color, Color, Color) {
    match viz_palette {
        VisualizerPalette::ThemeGradient => (p.blue, p.accent, p.peach, p.text),
        VisualizerPalette::AccentMono => (p.surface1, p.accent, p.accent, p.text),
        VisualizerPalette::Monotone => (p.surface1, p.overlay0, p.subtext1, p.text),
        VisualizerPalette::Spectrum => (p.teal, p.green, p.peach, p.red),
    }
}

/// Builds the transparent right-bar visualizer directly to the left of Privacy, or `None` when
/// disabled, hidden by responsive layout, or fully decayed in silence.
pub(crate) fn build_visualizer(
    enabled: bool,
    viz: &VisualizerState,
    env: &HostEnv<'_>,
) -> Option<Element<VisualizerMsg>> {
    let layout = env.viewport.layout;
    if !enabled || !layout.show_visualizer || !viz.is_visible() {
        return None;
    }

    let theme = env.palette;
    let hovered = env.is_hovered(BarHoverTarget::VisualizerBar);
    let width = layout.visualizer_width;
    let height = BAR_HEIGHT;
    let mode = viz.mode;
    let viz_palette = viz.palette;
    let gradient = viz.gradient;
    let presence = viz.presence.clamp(0.0, 1.0);
    let seq = viz.frame_seq;

    let bands = viz.bands;
    let band_peaks = viz.band_peaks;
    let scope = viz.scope;
    let vu = VuLevels {
        left: viz.vu_left,
        right: viz.vu_right,
        peak_left: viz.vu_peak_left,
        peak_right: viz.vu_peak_right,
    };

    let viz_canvas = canvas(Size::new(px(width), px(height)), move |p| match mode {
        VisualizerMode::Bars => {
            draw_spectrum_bars(
                p,
                width,
                height,
                &bands,
                &band_peaks,
                viz_palette,
                gradient,
                theme,
            );
        }
        VisualizerMode::Mirror => {
            draw_mirror_bars(p, width, height, &bands, viz_palette, gradient, theme);
        }
        VisualizerMode::Oscilloscope => {
            draw_oscilloscope(p, width, height, &scope, viz_palette, gradient, theme);
        }
        VisualizerMode::StereoVu => draw_stereo_vu(p, width, height, vu, theme),
        VisualizerMode::Wave => {
            draw_wave_spectrum(p, width, height, &bands, viz_palette, gradient, theme);
        }
        VisualizerMode::LedLadder => {
            draw_led_ladder(
                p,
                width,
                height,
                &bands,
                &band_peaks,
                viz_palette,
                gradient,
                theme,
            );
        }
        VisualizerMode::MinimalDots => {
            draw_minimal_dots(
                p,
                width,
                height,
                &bands,
                &band_peaks,
                viz_palette,
                gradient,
                theme,
            );
        }
    })
    .cache_key((
        "bar-viz",
        mode.id_u8(),
        viz_palette.id_u8(),
        u8::from(gradient),
        theme.cache_key_u8(),
        seq,
        width.to_bits(),
    ))
    .key("bar-visualizer-canvas");

    let body = stack()
        .key("bar-visualizer-body")
        .size((px(width), px(height)))
        .opacity(presence)
        .cursor(CursorShape::Pointer)
        .on_hover(VisualizerMsg::BarHover)
        .on_leave(VisualizerMsg::BarLeave)
        .on_pointer_down(|ev| Some(VisualizerMsg::PointerDown(ev)))
        .child(viz_canvas)
        .when(mode == VisualizerMode::StereoVu, |b| {
            b.child(
                text("L")
                    .font(env.fonts.ui_semibold.clone())
                    .font_size(px(7.0))
                    .color(theme.overlay0)
                    .position(Position::absolute(px(2.0), px(3.0))),
            )
            .child(
                text("R")
                    .font(env.fonts.ui_semibold.clone())
                    .font_size(px(7.0))
                    .color(theme.overlay0)
                    .position(Position::absolute(px(2.0), px(13.0))),
            )
        });

    let left_slash = separator(
        "sep-viz-l",
        SepShape::SlashLThin,
        if hovered {
            theme.accent
        } else {
            theme.surface0
        },
        Color::TRANSPARENT,
    );

    Some(
        row()
            .key("mod-visualizer")
            .size((Length::Auto, px(height)))
            .align(Align::Center)
            .child(left_slash)
            .child(body)
            .into(),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "canvas painter helper takes geometry, sample slices, and style toggles directly"
)]
fn draw_spectrum_bars(
    p: &mut Painter<'_>,
    w: f32,
    h: f32,
    bands: &[f32; VIZ_BANDS],
    peaks: &[f32; VIZ_BANDS],
    viz_palette: VisualizerPalette,
    gradient: bool,
    theme: &ThemePalette,
) {
    let (low, mid, high, peak_col) = palette_colors(viz_palette, theme);
    let pad_x = 4.0_f32;
    let pad_t = 3.0_f32;
    let pad_b = 3.0_f32;
    let plot_w = (w - pad_x * 2.0).max(8.0);
    let plot_h = (h - pad_t - pad_b).max(4.0);
    let base_y = pad_t + plot_h;

    // Subtle baseline hairline.
    p.fill_rect(
        Bounds::new(px(pad_x), px(base_y - 0.5), px(plot_w), px(1.0)),
        theme.surface0.with_opacity(0.75),
    );

    let gap = 2.0_f32;
    let bar_w = ((plot_w - gap * (VIZ_BANDS - 1) as f32) / VIZ_BANDS as f32).max(2.0);
    let grad = LinearGradient::new(
        NormalizedPoint::new(0.0, 0.0),
        NormalizedPoint::new(0.0, 1.0),
        [
            GradientStop::new(0.0, high),
            GradientStop::new(0.45, mid),
            GradientStop::new(1.0, low),
        ],
    );

    for i in 0..VIZ_BANDS {
        let x = pad_x + i as f32 * (bar_w + gap);
        let bh = (bands[i].clamp(0.0, 1.0) * plot_h).max(1.2);
        let rect = Bounds::new(px(x), px(base_y - bh), px(bar_w), px(bh));
        if gradient {
            p.fill_rect(rect, grad.clone());
        } else {
            p.fill_rect(rect, mid);
        }

        let pk = peaks[i].clamp(0.0, 1.0);
        if pk > 0.06 {
            let py = (base_y - pk * plot_h - 1.5).clamp(pad_t, base_y - 1.5);
            p.fill_rect(
                Bounds::new(px(x), px(py), px(bar_w), px(1.3)),
                peak_col.with_opacity(0.85),
            );
        }
    }
}

fn draw_mirror_bars(
    p: &mut Painter<'_>,
    w: f32,
    h: f32,
    bands: &[f32; VIZ_BANDS],
    viz_palette: VisualizerPalette,
    gradient: bool,
    theme: &ThemePalette,
) {
    let (low, mid, high, _) = palette_colors(viz_palette, theme);
    let pad_x = 4.0_f32;
    let pad_y = 2.5_f32;
    let plot_w = (w - pad_x * 2.0).max(8.0);
    let half_h = (h * 0.5 - pad_y).max(2.0);
    let mid_y = h * 0.5;

    // Subtle center spine.
    p.fill_rect(
        Bounds::new(px(pad_x), px(mid_y - 0.5), px(plot_w), px(1.0)),
        theme.surface1.with_opacity(0.6),
    );

    let gap = 2.0_f32;
    let bar_w = ((plot_w - gap * (VIZ_BANDS - 1) as f32) / VIZ_BANDS as f32).max(2.0);
    let grad = LinearGradient::new(
        NormalizedPoint::new(0.0, 0.0),
        NormalizedPoint::new(0.0, 1.0),
        [
            GradientStop::new(0.0, high),
            GradientStop::new(0.5, mid),
            GradientStop::new(1.0, low),
        ],
    );

    for (i, &val) in bands.iter().enumerate() {
        let x = pad_x + i as f32 * (bar_w + gap);
        let ext = (val.clamp(0.0, 1.0) * half_h).max(1.0);
        let rect = Bounds::new(px(x), px(mid_y - ext), px(bar_w), px(ext * 2.0));
        if gradient {
            p.fill_rect(rect, grad.clone());
        } else {
            p.fill_rect(rect, mid);
        }
    }
}

fn draw_oscilloscope(
    p: &mut Painter<'_>,
    w: f32,
    h: f32,
    scope: &[f32; SCOPE_POINTS],
    viz_palette: VisualizerPalette,
    gradient: bool,
    theme: &ThemePalette,
) {
    let (low, mid, high, _) = palette_colors(viz_palette, theme);
    let pad_x = 4.0_f32;
    let pad_y = 3.0_f32;
    let plot_w = (w - pad_x * 2.0).max(8.0);
    let mid_y = h * 0.5;
    let amp_h = (h * 0.5 - pad_y).max(2.0);

    // Subtle zero-crossing axis.
    let mut axis = PathBuilder::new();
    axis.move_to(px(pad_x), px(mid_y))
        .line_to(px(w - pad_x), px(mid_y));
    p.stroke_path(&axis, px(0.8), theme.surface0.with_opacity(0.85));

    let denom = (SCOPE_POINTS - 1) as f32;
    let x_of = |i: usize| pad_x + (i as f32 / denom) * plot_w;
    let y_of = |v: f32| mid_y - v.clamp(-1.0, 1.0) * amp_h;

    // Translucent ribbon fill back to center line.
    let mut fill_pb = PathBuilder::new();
    fill_pb.move_to(px(x_of(0)), px(mid_y));
    for (i, &v) in scope.iter().enumerate() {
        fill_pb.line_to(px(x_of(i)), px(y_of(v)));
    }
    fill_pb
        .line_to(px(x_of(SCOPE_POINTS - 1)), px(mid_y))
        .close();
    if gradient {
        let ribbon_grad = LinearGradient::new(
            (0.0, 0.5),
            (1.0, 0.5),
            [
                GradientStop::new(0.0, low.with_opacity(0.16)),
                GradientStop::new(0.5, mid.with_opacity(0.22)),
                GradientStop::new(1.0, high.with_opacity(0.16)),
            ],
        );
        p.fill_path(&fill_pb, ribbon_grad);
    } else {
        p.fill_path(&fill_pb, mid.with_opacity(0.18));
    }

    let mut line_pb = PathBuilder::new();
    line_pb.move_to(px(x_of(0)), px(y_of(scope[0])));
    for (i, &v) in scope.iter().enumerate().skip(1) {
        line_pb.line_to(px(x_of(i)), px(y_of(v)));
    }

    // Mirrored soft reflection wave via Painter 2D transform stack.
    p.save();
    p.translate(px(0.0), px(mid_y * 2.0));
    p.scale(1.0, -1.0);
    if gradient {
        let reflect_grad = LinearGradient::new(
            (0.0, 0.5),
            (1.0, 0.5),
            [
                GradientStop::new(0.0, low.with_opacity(0.24)),
                GradientStop::new(0.5, mid.with_opacity(0.30)),
                GradientStop::new(1.0, high.with_opacity(0.24)),
            ],
        );
        p.stroke_path(&line_pb, px(0.9), reflect_grad);
    } else {
        p.stroke_path(&line_pb, px(0.9), mid.with_opacity(0.25));
    }
    p.restore();

    // Primary stroke (gradient across theme palette or uniform solid tone).
    if gradient {
        let stroke_grad = LinearGradient::new(
            (0.0, 0.5),
            (1.0, 0.5),
            [
                GradientStop::new(0.0, low),
                GradientStop::new(0.5, mid),
                GradientStop::new(1.0, high),
            ],
        );
        p.stroke_path(&line_pb, px(1.5), stroke_grad);
    } else {
        p.stroke_path(&line_pb, px(1.5), mid);
    }
}

fn draw_stereo_vu(p: &mut Painter<'_>, w: f32, h: f32, vu: VuLevels, theme: &ThemePalette) {
    let left_x = 11.0_f32;
    let right_pad = 4.0_f32;
    let track_w = (w - left_x - right_pad).max(16.0);
    let seg_count = 16usize;
    let gap = 1.5_f32;
    let seg_w = ((track_w - gap * (seg_count - 1) as f32) / seg_count as f32).max(2.0);
    let bar_h = 5.0_f32;
    let y_l = (h * 0.5 - bar_h - 1.5).max(2.0);
    let y_r = (h * 0.5 + 1.5).min(h - bar_h - 2.0);

    let draw_channel = |p: &mut Painter<'_>, y: f32, level: f32, peak: f32| {
        let lit = (level.clamp(0.0, 1.0) * seg_count as f32).round() as usize;
        let peak_idx = if peak > 0.04 {
            Some(
                ((peak.clamp(0.0, 1.0) * seg_count as f32).ceil() as usize)
                    .saturating_sub(1)
                    .min(seg_count - 1),
            )
        } else {
            None
        };
        for i in 0..seg_count {
            let x = left_x + i as f32 * (seg_w + gap);
            let frac = (i + 1) as f32 / seg_count as f32;
            let active_col = if frac > 0.85 {
                theme.red
            } else if frac > 0.62 {
                theme.peach
            } else {
                theme.green
            };
            let col = if i < lit {
                active_col
            } else if peak_idx == Some(i) {
                active_col.with_opacity(0.95)
            } else {
                theme.surface0.with_opacity(0.7)
            };
            p.fill_rect(Bounds::new(px(x), px(y), px(seg_w), px(bar_h)), col);
        }
    };

    draw_channel(p, y_l, vu.left, vu.peak_left);
    draw_channel(p, y_r, vu.right, vu.peak_right);
}

fn draw_wave_spectrum(
    p: &mut Painter<'_>,
    w: f32,
    h: f32,
    bands: &[f32; VIZ_BANDS],
    viz_palette: VisualizerPalette,
    gradient: bool,
    theme: &ThemePalette,
) {
    let (low, mid, high, _) = palette_colors(viz_palette, theme);
    let pad_x = 4.0_f32;
    let pad_t = 3.0_f32;
    let pad_b = 5.0_f32;
    let plot_w = (w - pad_x * 2.0).max(8.0);
    let plot_h = (h - pad_t - pad_b).max(4.0);
    let base_y = pad_t + plot_h;
    let denom = (VIZ_BANDS - 1) as f32;

    let x_of = |i: usize| pad_x + (i as f32 / denom) * plot_w;
    let y_of = |v: f32| base_y - v.clamp(0.0, 1.0) * plot_h;

    let mut fill_pb = PathBuilder::new();
    fill_pb.move_to(px(x_of(0)), px(base_y));
    for (i, &v) in bands.iter().enumerate() {
        fill_pb.line_to(px(x_of(i)), px(y_of(v)));
    }
    fill_pb.line_to(px(x_of(VIZ_BANDS - 1)), px(base_y)).close();
    if gradient {
        let grad = LinearGradient::vertical(mid.with_opacity(0.45), low.with_opacity(0.06));
        p.fill_path(&fill_pb, grad);
    } else {
        p.fill_path(&fill_pb, mid.with_opacity(0.24));
    }

    // Subtle mirrored reflection below baseline via Painter 2D transform stack.
    p.save();
    p.clip_rect(Bounds::new(px(0.0), px(base_y), px(w), px(h - base_y)));
    p.translate(px(0.0), px(base_y * 2.0));
    p.scale(1.0, -0.35);
    if gradient {
        let reflect_grad = LinearGradient::vertical(mid.with_opacity(0.28), low.with_opacity(0.02));
        p.fill_path(&fill_pb, reflect_grad);
    } else {
        p.fill_path(&fill_pb, mid.with_opacity(0.14));
    }
    p.restore();

    let mut line_pb = PathBuilder::new();
    line_pb.move_to(px(x_of(0)), px(y_of(bands[0])));
    for (i, &v) in bands.iter().enumerate().skip(1) {
        line_pb.line_to(px(x_of(i)), px(y_of(v)));
    }
    if gradient {
        let stroke_grad = LinearGradient::new(
            (0.0, 0.5),
            (1.0, 0.5),
            [
                GradientStop::new(0.0, low),
                GradientStop::new(0.5, mid),
                GradientStop::new(1.0, high),
            ],
        );
        p.stroke_path(&line_pb, px(1.5), stroke_grad);
    } else {
        p.stroke_path(&line_pb, px(1.5), mid);
    }
}

/// Hardware/DAW-style segmented 2px sharp LED ladder.
#[expect(
    clippy::too_many_arguments,
    reason = "canvas painter helper takes geometry, sample slices, and style toggles directly"
)]
fn draw_led_ladder(
    p: &mut Painter<'_>,
    w: f32,
    h: f32,
    bands: &[f32; VIZ_BANDS],
    peaks: &[f32; VIZ_BANDS],
    viz_palette: VisualizerPalette,
    gradient: bool,
    theme: &ThemePalette,
) {
    let (low, mid, high, peak_col) = palette_colors(viz_palette, theme);
    let pad_x = 4.0_f32;
    let pad_y = 3.0_f32;
    let plot_w = (w - pad_x * 2.0).max(8.0);
    let plot_h = (h - pad_y * 2.0).max(6.0);
    let base_y = pad_y + plot_h;

    let col_gap = 2.0_f32;
    let bar_w = ((plot_w - col_gap * (VIZ_BANDS - 1) as f32) / VIZ_BANDS as f32).max(2.0);
    let cell_h = 2.0_f32;
    let cell_gap = 1.0_f32;
    let step_y = cell_h + cell_gap;
    let max_cells = ((plot_h + cell_gap) / step_y).floor().max(1.0) as usize;

    for i in 0..VIZ_BANDS {
        let x = pad_x + i as f32 * (bar_w + col_gap);
        let lit = (bands[i].clamp(0.0, 1.0) * max_cells as f32).round() as usize;
        let peak_cell = if peaks[i] > 0.06 {
            Some(
                ((peaks[i].clamp(0.0, 1.0) * max_cells as f32).ceil() as usize)
                    .saturating_sub(1)
                    .min(max_cells - 1),
            )
        } else {
            None
        };

        for cell in 0..max_cells {
            let y = base_y - (cell as f32 + 1.0) * cell_h - (cell as f32) * cell_gap;
            let frac = (cell + 1) as f32 / max_cells as f32;
            let col = if peak_cell == Some(cell) && cell >= lit {
                peak_col.with_opacity(0.92)
            } else if cell < lit {
                if !gradient {
                    mid
                } else if frac > 0.72 {
                    high
                } else if frac > 0.35 {
                    mid
                } else {
                    low
                }
            } else {
                theme.surface0.with_opacity(0.35)
            };
            p.fill_rect(Bounds::new(px(x), px(y), px(bar_w), px(cell_h)), col);
        }
    }
}

/// Ultra-subtle studio peak caps floating above delicate vertical guide hairlines.
#[expect(
    clippy::too_many_arguments,
    reason = "canvas painter helper takes geometry, sample slices, and style toggles directly"
)]
fn draw_minimal_dots(
    p: &mut Painter<'_>,
    w: f32,
    h: f32,
    bands: &[f32; VIZ_BANDS],
    peaks: &[f32; VIZ_BANDS],
    viz_palette: VisualizerPalette,
    gradient: bool,
    theme: &ThemePalette,
) {
    let (low, mid, high, peak_col) = palette_colors(viz_palette, theme);
    let pad_x = 4.0_f32;
    let pad_y = 3.0_f32;
    let plot_w = (w - pad_x * 2.0).max(8.0);
    let plot_h = (h - pad_y * 2.0).max(4.0);
    let base_y = pad_y + plot_h;
    let gap = 2.0_f32;
    let bar_w = ((plot_w - gap * (VIZ_BANDS - 1) as f32) / VIZ_BANDS as f32).max(2.0);

    for i in 0..VIZ_BANDS {
        let x = pad_x + i as f32 * (bar_w + gap);
        let center_x = x + (bar_w - 1.0) * 0.5;
        let val = bands[i].clamp(0.0, 1.0);
        let pk = peaks[i].clamp(0.0, 1.0).max(val);

        // Subtle vertical guide stem.
        p.fill_rect(
            Bounds::new(px(center_x), px(pad_y), px(1.0), px(plot_h)),
            theme.surface0.with_opacity(0.55),
        );

        // Live level stem accent.
        if val > 0.04 {
            let lh = (val * plot_h).max(1.5);
            let stem_col = if !gradient {
                mid
            } else if val > 0.72 {
                high
            } else if val > 0.35 {
                mid
            } else {
                low
            };
            p.fill_rect(
                Bounds::new(px(center_x), px(base_y - lh), px(1.0), px(lh)),
                stem_col.with_opacity(0.7),
            );
        }

        // Sharp 2px floating peak cap.
        let py = (base_y - pk * plot_h - 2.0).clamp(pad_y, base_y - 2.0);
        let cap_col = if !gradient {
            if pk > 0.15 {
                mid
            } else {
                peak_col.with_opacity(0.45)
            }
        } else if pk > 0.72 {
            high
        } else if pk > 0.15 {
            mid
        } else {
            peak_col.with_opacity(0.45)
        };
        p.fill_rect(Bounds::new(px(x), px(py), px(bar_w), px(2.0)), cap_col);
    }
}
