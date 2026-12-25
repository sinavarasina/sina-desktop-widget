//! Theme-aware live telemetry graph popup (`CPU`, `Memory`, `GPU`, `Network`).
//!
//! Built around a generic [`build_line_chart`] `Canvas` primitive so all four telemetry views share
//! one crisp vector area/line renderer, one tab switcher, and one uniform stat-card grid.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::theme::{BAR_HEIGHT, NOTIF_CENTER_TOP_MARGIN};
use waywi::prelude::*;
use waywi::system::{DataRate, FreqUnit, NetInterfaceKind, RateUnit};

use crate::format::active_interface_wifi;
use crate::graph::{GRAPH_HISTORY_CAP, TelemetryGraphKind};
use crate::{TelemetryMsg, TelemetryPopupHover, TelemetryWidget};

const POPUP_WIDTH: f32 = 346.0;
const HEADER_H: f32 = 34.0;
const TABS_H: f32 = 28.0;
const BODY_PAD: f32 = 10.0;
const CHART_W: f32 = POPUP_WIDTH - BODY_PAD * 2.0;
const CHART_H: f32 = 114.0;
const STAT_CARD_H: f32 = 38.0;
const STAT_GAP: f32 = 6.0;
const CORE_STRIP_H: f32 = 30.0;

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
pub struct ChartSpec<'a> {
    pub cache_key: (u8, u64),
    pub width: f32,
    pub height: f32,
    pub y_max: f32,
    pub y_top_label: String,
    pub y_mid_label: String,
    pub y_bot_label: String,
    pub span_label: &'static str,
    pub series: &'a [ChartSeries<'a>],
}

/// Reusable vector line + translucent area chart widget with Y-axis labels, gridlines, and legend.
pub fn build_line_chart(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    spec: ChartSpec<'_>,
) -> Element<TelemetryMsg> {
    let w = spec.width;
    let h = spec.height;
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

        let denom = (GRAPH_HISTORY_CAP.saturating_sub(1)).max(1) as f32;
        let baseline_y = pad_t + plot_h;

        for (vals, color, fill_alpha) in &owned_series {
            if vals.is_empty() {
                continue;
            }
            let n = vals.len();
            let x_of = |i: usize| -> f32 {
                let slot = (GRAPH_HISTORY_CAP - n) + i;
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
                    for (i, &v) in vals.iter().enumerate() {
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
                line_pb.move_to(px(x_of(0)), px(y_of(vals[0])));
                for (i, &v) in vals.iter().enumerate().skip(1) {
                    line_pb.line_to(px(x_of(i)), px(y_of(v)));
                }
                p.stroke_path(&line_pb, px(1.6), *color);
            }

            let lx = x_of(n - 1);
            let ly = y_of(vals[n - 1]);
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
    .cache_key(("telemetry-chart", palette.id.id_u8(), spec.cache_key))
    .key("telemetry-chart-canvas");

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

    stack()
        .key("telemetry-chart-box")
        .size((px(w), px(h)))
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
            text(spec.span_label)
                .font(fonts.ui.clone())
                .font_size(px(8.0))
                .color(palette.overlay0)
                .position(Position::absolute(px(w - 6.0), px(h - 12.0)))
                .anchor(ElementAnchor::TopRight),
        )
        .child(legend)
        .into()
}

pub(crate) fn build_telemetry_popup_surface(
    widget: &TelemetryWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<TelemetryMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let ease = widget.graph.popup_progress();
    let kind = widget.graph.active;
    let accent = kind_accent(palette, kind);

    let show_core_strip = kind == TelemetryGraphKind::Cpu
        && env
            .snapshots
            .cpu
            .as_ref()
            .is_some_and(|c| !c.per_core_percent.is_empty());

    let core_extra_h = if show_core_strip {
        CORE_STRIP_H + STAT_GAP
    } else {
        0.0
    };

    let body_h = BODY_PAD * 2.0 + CHART_H + STAT_GAP + STAT_CARD_H * 2.0 + STAT_GAP + core_extra_h;
    let full_h = HEADER_H + 1.0 + TABS_H + 1.0 + body_h;
    let animated_h = (full_h * ease).max(1.0);
    let animated_y = (BAR_HEIGHT - 8.0) + (NOTIF_CENTER_TOP_MARGIN - (BAR_HEIGHT - 8.0)) * ease;

    let fallback_left = (env.viewport.bar_width - POPUP_WIDTH - 140.0).max(8.0);
    let left_x = if widget.graph.popup_left_x > 0.0 {
        widget.graph.popup_left_x
    } else {
        fallback_left
    }
    .clamp(8.0, (env.viewport.bar_width - POPUP_WIDTH - 8.0).max(8.0));

    let (hero_parts, chart_el, stats) = build_kind_content(widget, env, kind, accent);

    let body_col = column()
        .size((Length::Fill, Length::Auto))
        .padding(px(BODY_PAD))
        .gap(px(STAT_GAP))
        .child(chart_el)
        .child(build_stat_row(palette, fonts, &stats[0], &stats[1]))
        .child(build_stat_row(palette, fonts, &stats[2], &stats[3]))
        .when_some(
            show_core_strip
                .then_some(env.snapshots.cpu.as_ref())
                .flatten(),
            |col, cpu| {
                col.child(build_cpu_core_strip(
                    palette,
                    &cpu.per_core_percent,
                    widget.graph.sample_seq,
                ))
            },
        );

    let card_inner = column()
        .size((px(POPUP_WIDTH), px(full_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .child(build_header(palette, fonts, kind, accent, &hero_parts))
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(palette.surface1),
        )
        .child(build_tab_strip(widget, palette, fonts, kind))
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(palette.surface1),
        )
        .child(body_col);

    let animated_box = stack()
        .key("telemetry-popup-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(POPUP_WIDTH), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(card_inner);

    let backdrop = stack()
        .key("telemetry-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(TelemetryMsg::ClosePopup))
        .child(animated_box);

    LayerSurface::floating("bar-telemetry-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(TelemetryMsg::ClosePopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(TelemetryMsg::ClosePopup))
        .child(backdrop)
}

const fn kind_accent(palette: &ThemePalette, kind: TelemetryGraphKind) -> Color {
    match kind {
        TelemetryGraphKind::Cpu => palette.accent,
        TelemetryGraphKind::Memory => palette.blue,
        TelemetryGraphKind::Gpu => palette.peach,
        TelemetryGraphKind::Network => palette.green,
    }
}

fn build_header(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    kind: TelemetryGraphKind,
    accent: Color,
    hero_parts: &[(String, Color)],
) -> Element<TelemetryMsg> {
    let right_row = row()
        .size(Size::auto())
        .gap(px(8.0))
        .align(Align::Center)
        .children(hero_parts.iter().map(|(val, col)| {
            text(val.clone())
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .color(*col)
        }));

    row()
        .size((Length::Fill, px(HEADER_H)))
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            row()
                .size(Size::auto())
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text(kind.icon())
                        .font(fonts.ui.clone())
                        .font_size(px(11.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(accent),
                )
                .child(
                    text(kind.title())
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(11.0))
                        .color(palette.text),
                ),
        )
        .child(right_row)
        .into()
}

fn build_tab_strip(
    widget: &TelemetryWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    active: TelemetryGraphKind,
) -> Element<TelemetryMsg> {
    let tab_w = (POPUP_WIDTH - 2.0) / 4.0;
    row()
        .size((Length::Fill, px(TABS_H)))
        .padding((px(0.0), px(1.0)))
        .align(Align::Center)
        .children(TelemetryGraphKind::ALL.into_iter().map(|kind| {
            let is_active = kind == active;
            let hover_target = TelemetryPopupHover::Tab(kind);
            let hovered = widget.hovered == hover_target;
            let accent = kind_accent(palette, kind);
            let bg = if is_active {
                palette.mantle
            } else if hovered {
                palette.surface0
            } else {
                palette.crust
            };

            row()
                .key(("telemetry-tab", kind.id_u8()))
                .size((px(tab_w), px(TABS_H)))
                .gap(px(5.0))
                .align(Align::Center)
                .justify(Justify::Center)
                .fill(bg)
                .cursor(CursorShape::Pointer)
                .on_hover(TelemetryMsg::PopupHover(hover_target))
                .on_leave(TelemetryMsg::PopupLeave(hover_target))
                .on_click(TelemetryMsg::SelectKind(kind))
                .child(
                    text(kind.icon())
                        .font(fonts.ui.clone())
                        .font_size(px(10.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if is_active || hovered {
                            accent
                        } else {
                            palette.subtext0
                        }),
                )
                .child(
                    text(kind.tab_label())
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.5))
                        .color(if is_active {
                            palette.text
                        } else if hovered {
                            palette.subtext1
                        } else {
                            palette.subtext0
                        }),
                )
                .when(is_active, |tab| {
                    tab.border_sides(BorderSides::per_side(
                        Border::NONE,
                        Border::NONE,
                        Border::new(px(2.0), accent),
                        Border::NONE,
                    ))
                })
        }))
        .into()
}

struct StatItem {
    label: &'static str,
    value: String,
    accent: Color,
}

fn build_stat_row(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    left: &StatItem,
    right: &StatItem,
) -> Element<TelemetryMsg> {
    row()
        .size((px(CHART_W), px(STAT_CARD_H)))
        .gap(px(STAT_GAP))
        .child(build_stat_card(palette, fonts, left))
        .child(build_stat_card(palette, fonts, right))
        .into()
}

fn build_stat_card(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    item: &StatItem,
) -> Element<TelemetryMsg> {
    column()
        .size((Length::Fill, px(STAT_CARD_H)))
        .flex(1.0)
        .fill(palette.mantle)
        .border(px(1.0), palette.surface1)
        .padding((px(5.0), px(8.0)))
        .gap(px(2.0))
        .child(
            text(item.label)
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(palette.subtext0)
                .ellipsis()
                .max_lines(1),
        )
        .child(
            text(item.value.clone())
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(item.accent)
                .ellipsis()
                .max_lines(1),
        )
        .into()
}

/// Compact per-core load mini-bar strip shown beneath CPU stats.
fn build_cpu_core_strip(palette: &ThemePalette, cores: &[f32], seq: u64) -> Element<TelemetryMsg> {
    let owned: Vec<f32> = cores.to_vec();
    let w = CHART_W;
    let h = CORE_STRIP_H;
    let mantle = palette.mantle;
    let surface0 = palette.surface0;
    let surface1 = palette.surface1;
    let red = palette.red;
    let peach = palette.peach;
    let accent = palette.accent;

    canvas(Size::new(px(w), px(h)), move |p| {
        p.fill_rect(Bounds::new(px(0.0), px(0.0), px(w), px(h)), mantle);
        let pad_x = 6.0_f32;
        let pad_y = 4.0_f32;
        let avail_w = (w - pad_x * 2.0).max(1.0);
        let avail_h = (h - pad_y * 2.0).max(1.0);
        let n = owned.len().max(1);
        let gap = if n > 16 { 1.5_f32 } else { 3.0_f32 };
        let bar_w = ((avail_w - gap * (n.saturating_sub(1) as f32)) / n as f32).max(2.0);

        for (i, &load_pct) in owned.iter().enumerate() {
            let x = pad_x + i as f32 * (bar_w + gap);
            let norm = (load_pct / 100.0).clamp(0.0, 1.0);
            p.fill_rect(
                Bounds::new(px(x), px(pad_y), px(bar_w), px(avail_h)),
                surface0,
            );
            let fill_h = (norm * avail_h).max(1.0);
            let col = if load_pct >= 85.0 {
                red
            } else if load_pct >= 60.0 {
                peach
            } else {
                accent
            };
            p.fill_rect(
                Bounds::new(px(x), px(pad_y + avail_h - fill_h), px(bar_w), px(fill_h)),
                col,
            );
        }

        p.stroke_rect(
            Bounds::new(px(0.5), px(0.5), px(w - 1.0), px(h - 1.0)),
            px(1.0),
            surface1,
        );
    })
    .cache_key(("cpu-cores", palette.id.id_u8(), seq, cores.len()))
    .key("telemetry-cpu-cores")
    .into()
}

fn build_kind_content(
    widget: &TelemetryWidget,
    env: &HostEnv<'_>,
    kind: TelemetryGraphKind,
    accent: Color,
) -> (Vec<(String, Color)>, Element<TelemetryMsg>, [StatItem; 4]) {
    let palette = env.palette;
    let fonts = env.fonts;
    let snaps = env.snapshots;
    let g = &widget.graph;
    let seq = g.sample_seq;
    let mut buf_a = [0.0_f32; GRAPH_HISTORY_CAP];
    let mut buf_b = [0.0_f32; GRAPH_HISTORY_CAP];

    match kind {
        TelemetryGraphKind::Cpu => {
            let n = g.cpu_usage.copy_chronological(&mut buf_a);
            let usage = snaps.cpu.as_ref().map_or(0.0, |c| c.total_percent);
            let avg_ghz = snaps
                .cpu
                .as_ref()
                .and_then(|c| c.avg_freq(FreqUnit::Ghz))
                .unwrap_or(0.0);
            let max_ghz = snaps
                .cpu
                .as_ref()
                .and_then(|c| c.max_freq(FreqUnit::Ghz))
                .unwrap_or(0.0);
            let load1 = snaps.cpu.as_ref().map_or(0.0, |c| c.load_avg.one);
            let load5 = snaps.cpu.as_ref().map_or(0.0, |c| c.load_avg.five);
            let temp_str = snaps
                .cpu_temp_celsius
                .map_or_else(|| String::from("--"), |t| format!("{t:.0}°C"));
            let power_str = widget
                .effective_cpu_power(env)
                .map_or_else(|| String::from("--"), |w| format!("{w:.1} W"));

            let chart = build_line_chart(
                palette,
                fonts,
                ChartSpec {
                    cache_key: (kind.id_u8(), seq),
                    width: CHART_W,
                    height: CHART_H,
                    y_max: 100.0,
                    y_top_label: String::from("100%"),
                    y_mid_label: String::from("50%"),
                    y_bot_label: String::from("0%"),
                    span_label: "60s",
                    series: &[ChartSeries {
                        label: "CPU",
                        values: &buf_a[..n],
                        color: accent,
                        fill_alpha: 0.20,
                    }],
                },
            );
            let stats = [
                StatItem {
                    label: "Frequency (Avg / Max)",
                    value: format!("{avg_ghz:.2} / {max_ghz:.2} GHz"),
                    accent: palette.text,
                },
                StatItem {
                    label: "Load Average (1m / 5m)",
                    value: format!("{load1:.2} / {load5:.2}"),
                    accent: palette.text,
                },
                StatItem {
                    label: "Package Temp",
                    value: temp_str,
                    accent: palette.peach,
                },
                StatItem {
                    label: "Package Power",
                    value: power_str,
                    accent: palette.blue,
                },
            ];
            (vec![(format!("{usage:.0}%"), accent)], chart, stats)
        }
        TelemetryGraphKind::Memory => {
            let n_ram = g.mem_usage.copy_chronological(&mut buf_a);
            let n_swap = g.swap_usage.copy_chronological(&mut buf_b);
            let (pct, used_g, total_g, avail_g, swap_u, swap_t) = match &snaps.memory {
                Some(m) => {
                    let tb = m.total.as_bytes() as f64;
                    let p = if tb > 0.0 {
                        (m.used.as_bytes() as f64 / tb) * 100.0
                    } else {
                        0.0
                    };
                    (
                        p,
                        m.used.as_gib(),
                        m.total.as_gib(),
                        m.available.as_gib(),
                        m.swap_used.as_gib(),
                        m.swap_total.as_gib(),
                    )
                }
                None => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            };
            let peak_pct = g.mem_usage.peak();

            let chart = build_line_chart(
                palette,
                fonts,
                ChartSpec {
                    cache_key: (kind.id_u8(), seq),
                    width: CHART_W,
                    height: CHART_H,
                    y_max: 100.0,
                    y_top_label: String::from("100%"),
                    y_mid_label: String::from("50%"),
                    y_bot_label: String::from("0%"),
                    span_label: "60s",
                    series: &[
                        ChartSeries {
                            label: "RAM",
                            values: &buf_a[..n_ram],
                            color: palette.blue,
                            fill_alpha: 0.20,
                        },
                        ChartSeries {
                            label: "Swap",
                            values: &buf_b[..n_swap],
                            color: palette.peach,
                            fill_alpha: 0.08,
                        },
                    ],
                },
            );
            let stats = [
                StatItem {
                    label: "RAM Used / Total",
                    value: format!("{used_g:.1} / {total_g:.1} GiB"),
                    accent: palette.blue,
                },
                StatItem {
                    label: "Available",
                    value: format!("{avail_g:.1} GiB"),
                    accent: palette.green,
                },
                StatItem {
                    label: "Swap Used / Total",
                    value: format!("{swap_u:.1} / {swap_t:.1} GiB"),
                    accent: palette.peach,
                },
                StatItem {
                    label: "60s Peak Usage",
                    value: format!("{peak_pct:.0}%"),
                    accent: palette.text,
                },
            ];
            (
                vec![(format!("{pct:.0}% · {used_g:.1}G"), accent)],
                chart,
                stats,
            )
        }
        TelemetryGraphKind::Gpu => {
            let n_util = g.gpu_usage.copy_chronological(&mut buf_a);
            let n_vram = g.gpu_vram.copy_chronological(&mut buf_b);
            let dev = snaps.gpu.as_ref().and_then(|s| s.gpus.first());
            let util = dev.and_then(|d| d.utilization_percent);
            let sclk = dev.and_then(|d| d.core_clock_mhz).unwrap_or(0);
            let mclk = dev.and_then(|d| d.memory_clock_mhz);
            let temp_str = match (
                dev.and_then(|d| d.temperature_celsius),
                dev.and_then(|d| d.hotspot_celsius),
            ) {
                (Some(t), Some(h)) => format!("{t:.0}°C · {h:.0}°C hot"),
                (Some(t), None) => format!("{t:.0}°C"),
                _ => String::from("--"),
            };
            let power_str = dev
                .and_then(|d| d.power_watts)
                .map_or_else(|| String::from("--"), |w| format!("{w:.1} W"));
            let vram_str = match (
                dev.and_then(|d| d.vram_used),
                dev.and_then(|d| d.vram_total),
            ) {
                (Some(u), Some(t)) => format!("{:.1} / {:.1} GiB", u.as_gib(), t.as_gib()),
                _ => String::from("--"),
            };
            let clock_str = match mclk {
                Some(m) => format!("{sclk} / {m} MHz"),
                None => format!("{sclk} MHz"),
            };

            let has_vram = dev.is_some_and(|d| d.vram_total.is_some());
            let mut series_vec = vec![ChartSeries {
                label: "Core",
                values: &buf_a[..n_util],
                color: palette.peach,
                fill_alpha: 0.22,
            }];
            if has_vram {
                series_vec.push(ChartSeries {
                    label: "VRAM",
                    values: &buf_b[..n_vram],
                    color: palette.accent,
                    fill_alpha: 0.10,
                });
            }

            let chart = build_line_chart(
                palette,
                fonts,
                ChartSpec {
                    cache_key: (kind.id_u8(), seq),
                    width: CHART_W,
                    height: CHART_H,
                    y_max: 100.0,
                    y_top_label: String::from("100%"),
                    y_mid_label: String::from("50%"),
                    y_bot_label: String::from("0%"),
                    span_label: "2m",
                    series: &series_vec,
                },
            );
            let hero = match util {
                Some(u) => format!("{u:.0}% · {sclk}MHz"),
                None => format!("{sclk}MHz"),
            };
            let stats = [
                StatItem {
                    label: "Core / Mem Clock",
                    value: clock_str,
                    accent: palette.text,
                },
                StatItem {
                    label: "VRAM Used / Total",
                    value: vram_str,
                    accent: palette.accent,
                },
                StatItem {
                    label: "Temperature",
                    value: temp_str,
                    accent: palette.peach,
                },
                StatItem {
                    label: "Power Draw",
                    value: power_str,
                    accent: palette.blue,
                },
            ];
            (vec![(hero, accent)], chart, stats)
        }
        TelemetryGraphKind::Network => {
            let n_rx = g.net_rx_bps.copy_chronological(&mut buf_a);
            let n_tx = g.net_tx_bps.copy_chronological(&mut buf_b);
            let peak_bps = g.net_rx_bps.peak().max(g.net_tx_bps.peak()).max(1024.0);
            let y_max = nice_rate_ceiling(peak_bps);

            let iface = snaps.network.as_ref().and_then(|n| n.active_interface());
            let rx_now = iface.map_or(0.0, |i| i.rx_bytes_per_sec);
            let tx_now = iface.map_or(0.0, |i| i.tx_bytes_per_sec);
            let rx_str = DataRate::from_bytes_per_sec(rx_now).format(RateUnit::AutoBytes);
            let tx_str = DataRate::from_bytes_per_sec(tx_now).format(RateUnit::AutoBytes);

            let (iface_str, detail_label, detail_val) = if let Some(i) = iface {
                let nm_dev = snaps
                    .nm
                    .as_ref()
                    .and_then(|nm| nm.devices.iter().find(|d| d.interface == i.name));
                let ip = nm_dev
                    .and_then(|d| d.ip4_address.as_deref())
                    .or(i.ipv4.as_deref())
                    .unwrap_or("0.0.0.0");
                let info = format!("{} · {ip}", i.name);
                match i.kind {
                    NetInterfaceKind::Wifi => {
                        let iwd_wifi = active_interface_wifi(&snaps.iwd, &i.name);
                        let ssid = nm_dev
                            .and_then(|d| d.active_ssid.as_deref())
                            .or_else(|| iwd_wifi.as_ref().map(|(s, _, _)| s.as_str()))
                            .unwrap_or("Wi-Fi");
                        let sig = nm_dev
                            .and_then(|d| d.strength)
                            .or_else(|| iwd_wifi.as_ref().map(|(_, p, _)| *p))
                            .unwrap_or(0);
                        (info, "Wi-Fi Signal", format!("{ssid} ({sig}%)"))
                    }
                    _ => {
                        let gw = i.gateway.as_deref().unwrap_or("--");
                        (info, "Gateway", gw.to_owned())
                    }
                }
            } else {
                (String::from("Disconnected"), "Gateway", String::from("--"))
            };

            let chart = build_line_chart(
                palette,
                fonts,
                ChartSpec {
                    cache_key: (kind.id_u8(), seq),
                    width: CHART_W,
                    height: CHART_H,
                    y_max,
                    y_top_label: DataRate::from_bytes_per_sec(f64::from(y_max))
                        .format(RateUnit::AutoBytes),
                    y_mid_label: DataRate::from_bytes_per_sec(f64::from(y_max * 0.5))
                        .format(RateUnit::AutoBytes),
                    y_bot_label: String::from("0B/s"),
                    span_label: "60s",
                    series: &[
                        ChartSeries {
                            label: "RX ↓",
                            values: &buf_a[..n_rx],
                            color: palette.green,
                            fill_alpha: 0.20,
                        },
                        ChartSeries {
                            label: "TX ↑",
                            values: &buf_b[..n_tx],
                            color: palette.blue,
                            fill_alpha: 0.12,
                        },
                    ],
                },
            );
            let stats = [
                StatItem {
                    label: "Download (RX)",
                    value: rx_str.clone(),
                    accent: palette.green,
                },
                StatItem {
                    label: "Upload (TX)",
                    value: tx_str.clone(),
                    accent: palette.blue,
                },
                StatItem {
                    label: "Interface · IP",
                    value: iface_str,
                    accent: palette.text,
                },
                StatItem {
                    label: detail_label,
                    value: detail_val,
                    accent: palette.subtext1,
                },
            ];
            (
                vec![
                    (format!("↓ {rx_str}"), palette.green),
                    (format!("↑ {tx_str}"), palette.blue),
                ],
                chart,
                stats,
            )
        }
    }
}

/// Rounds peak bytes/sec up to a clean binary step (`1 KiB/s`, `4 KiB/s`, ...).
#[must_use]
pub fn nice_rate_ceiling(peak_bps: f32) -> f32 {
    const STEPS: [f32; 14] = [
        1024.0,
        4.0 * 1024.0,
        16.0 * 1024.0,
        64.0 * 1024.0,
        256.0 * 1024.0,
        1024.0 * 1024.0,
        4.0 * 1024.0 * 1024.0,
        16.0 * 1024.0 * 1024.0,
        64.0 * 1024.0 * 1024.0,
        128.0 * 1024.0 * 1024.0,
        256.0 * 1024.0 * 1024.0,
        512.0 * 1024.0 * 1024.0,
        1024.0 * 1024.0 * 1024.0,
        4.0 * 1024.0 * 1024.0 * 1024.0,
    ];
    for step in STEPS {
        if peak_bps <= step {
            return step;
        }
    }
    peak_bps * 1.2
}
