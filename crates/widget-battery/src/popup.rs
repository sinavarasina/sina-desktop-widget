//! Theme-aware Battery & Power Profile popup (`bar-battery-popup`).
//!
//! Renders a live vector Watt usage graph over time (matching `widget-telemetry`), battery
//! hardware telemetry cards, and a conditional `power-profiles-daemon` selector when supported.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::theme::{BAR_HEIGHT, NOTIF_CENTER_TOP_MARGIN};
use waywi::dbus::{PowerProfileKind, PowerProfileSnapshot};
use waywi::prelude::*;
use waywi::system::hardware::{BatteryInfo, PowerStatus, summarize_batteries};

use crate::format::{battery_icon, format_duration_hm, format_watts, profile_label, status_label};
use crate::state::{BATTERY_HISTORY_CAP, BatteryPopupHover};
use crate::{BatteryMsg, BatteryWidget};

const POPUP_WIDTH: f32 = 346.0;
const HEADER_H: f32 = 34.0;
const BODY_PAD: f32 = 10.0;
const CHART_W: f32 = POPUP_WIDTH - BODY_PAD * 2.0;
const CHART_H: f32 = 110.0;
const STAT_CARD_H: f32 = 38.0;
const STAT_GAP: f32 = 6.0;
const PROFILE_SECTION_H: f32 = 54.0;
const DEGRADED_H: f32 = 18.0;
const MULTI_BAT_ROW_H: f32 = 22.0;

pub(crate) fn build_battery_popup_surface(
    widget: &BatteryWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<BatteryMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let batteries = &env.snapshots.batteries;
    let summary = summarize_batteries(batteries);
    let pp = env.snapshots.power_profiles.as_ref();

    let status_accent = battery_accent(
        palette,
        summary.capacity_percent,
        summary.status,
        &widget.config,
    );
    let (now_w, avg_w, peak_w) = widget.ui.history.stats();
    let current_w = summary
        .total_power_now_uw
        .map_or(now_w, |uw| (uw as f64 / 1_000_000.0) as f32);

    let has_profiles = pp.is_some_and(|s| !s.profiles.is_empty());
    let has_degraded = pp
        .and_then(|s| s.performance_degraded.as_deref())
        .is_some_and(|s| !s.is_empty());
    let multi_bat = batteries.len() > 1;

    let mut body_h = BODY_PAD * 2.0 + CHART_H + STAT_GAP + STAT_CARD_H * 2.0 + STAT_GAP;
    if multi_bat {
        body_h += STAT_GAP + (batteries.len() as f32) * MULTI_BAT_ROW_H;
    }
    if has_profiles {
        body_h += STAT_GAP + PROFILE_SECTION_H;
        if has_degraded {
            body_h += DEGRADED_H;
        }
    }

    let total_h = HEADER_H + 1.0 + body_h + 2.0;
    let anim_p = widget.ui.popup_anim.progress();
    let animated_h = (total_h * anim_p).max(1.0);
    let slide_offset = (1.0 - anim_p) * 14.0;
    let top_y = BAR_HEIGHT + NOTIF_CENTER_TOP_MARGIN;
    let animated_y = top_y - slide_offset;
    let left_x = (widget.ui.anchor_x - POPUP_WIDTH * 0.5)
        .clamp(8.0, (env.viewport.bar_width - POPUP_WIDTH - 8.0).max(8.0));

    let pct_str = summary
        .capacity_percent
        .map_or_else(|| String::from("--"), |p| format!("{p}%"));
    let eta_str = if let Some(s) = summary.estimated_time_to_empty_secs {
        format!("{} left", format_duration_hm(s))
    } else if let Some(s) = summary.estimated_time_to_full_secs {
        format!("{} to full", format_duration_hm(s))
    } else {
        String::from(status_label(summary.status))
    };

    let header = build_header(
        widget,
        palette,
        fonts,
        battery_icon(summary.capacity_percent, summary.status),
        status_accent,
        &pct_str,
        &format_watts(current_w, summary.status),
        &eta_str,
    );

    let values = widget.ui.history.chronological_watts();
    let y_max = peak_w.max(current_w).max(10.0);
    let nice_max = nice_watt_ceiling(y_max);
    let span_secs = BATTERY_HISTORY_CAP * usize::from(widget.config.poll_interval_secs);
    let span_label = if span_secs >= 120 {
        format!("~{}m", span_secs / 60)
    } else {
        format!("{span_secs}s")
    };

    let chart = build_power_chart(
        palette,
        fonts,
        &values,
        nice_max,
        status_accent,
        &span_label,
        (widget.ui.history.revision, palette.id.id_u8()),
    );

    let energy_val = match (summary.total_energy_now_uwh, summary.total_energy_full_uwh) {
        (Some(now), Some(full)) => {
            format!(
                "{:.1} / {:.1} Wh",
                now as f64 / 1_000_000.0,
                full as f64 / 1_000_000.0
            )
        }
        _ => String::from("--"),
    };
    let health_val = batteries
        .first()
        .and_then(BatteryInfo::health_percent)
        .map_or_else(|| String::from("--"), |h| format!("{h:.0}%"));
    let volt_cycles = format_voltage_cycles(batteries.first());

    let card_w = (CHART_W - STAT_GAP) * 0.5;
    let stat_row_1 = row()
        .size((px(CHART_W), px(STAT_CARD_H)))
        .gap(px(STAT_GAP))
        .child(stat_card(
            palette,
            fonts,
            card_w,
            "Now / Avg / Peak",
            &format!("{current_w:.1}W · {avg_w:.1}W · {peak_w:.1}W"),
            status_accent,
        ))
        .child(stat_card(
            palette,
            fonts,
            card_w,
            "Energy",
            &energy_val,
            palette.text,
        ));

    let stat_row_2 = row()
        .size((px(CHART_W), px(STAT_CARD_H)))
        .gap(px(STAT_GAP))
        .child(stat_card(
            palette,
            fonts,
            card_w,
            "Battery Health",
            &health_val,
            palette.green,
        ))
        .child(stat_card(
            palette,
            fonts,
            card_w,
            "Voltage / Cycles",
            &volt_cycles,
            palette.subtext1,
        ));

    let body = column()
        .size((px(POPUP_WIDTH), px(body_h)))
        .padding(px(BODY_PAD))
        .gap(px(STAT_GAP))
        .child(chart)
        .child(stat_row_1)
        .child(stat_row_2)
        .apply(|col| {
            if multi_bat {
                col.child(build_multi_battery_strip(palette, fonts, batteries))
            } else {
                col
            }
        })
        .apply(|col| {
            if let Some(snap) = pp
                && !snap.profiles.is_empty()
            {
                col.child(build_power_profile_section(widget, palette, fonts, snap))
            } else {
                col
            }
        });

    let card_inner = column()
        .size((px(POPUP_WIDTH), px(total_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .child(header)
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(palette.surface1),
        )
        .child(body);

    let animated_box = stack()
        .key("battery-popup-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(POPUP_WIDTH), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(card_inner);

    let backdrop = stack()
        .key("battery-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(BatteryMsg::ClosePopup))
        .child(animated_box);

    LayerSurface::floating("bar-battery-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(BatteryMsg::ClosePopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(BatteryMsg::ClosePopup))
        .child(backdrop)
}

#[allow(
    clippy::too_many_arguments,
    reason = "Header builder receives precomputed theme, icon, accent, and formatted telemetry strings"
)]
fn build_header(
    widget: &BatteryWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    icon: &'static str,
    accent: Color,
    pct_str: &str,
    watts_str: &str,
    eta_str: &str,
) -> Element<BatteryMsg> {
    let close_hov = widget.ui.hovered == BatteryPopupHover::CloseBtn;
    row()
        .size((Length::Fill, px(HEADER_H)))
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .gap(px(8.0))
        .fill(palette.mantle)
        .child(
            text(icon)
                .font(fonts.ui.clone())
                .font_size(px(12.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(accent),
        )
        .child(
            text("Battery")
                .font(fonts.ui_bold.clone())
                .font_size(px(11.5))
                .color(palette.text),
        )
        .child(
            text(format!("{pct_str} · {watts_str}"))
                .font(fonts.mono.clone())
                .font_size(px(10.5))
                .color(accent),
        )
        .child(container().flex(1.0))
        .child(
            text(eta_str.to_owned())
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .color(palette.subtext0),
        )
        .child(
            row()
                .key("battery-close-btn")
                .size((px(20.0), px(20.0)))
                .align(Align::Center)
                .justify(Justify::Center)
                .fill(if close_hov {
                    palette.surface0
                } else {
                    Color::TRANSPARENT
                })
                .cursor(CursorShape::Pointer)
                .on_hover(BatteryMsg::PopupHover(BatteryPopupHover::CloseBtn))
                .on_leave(BatteryMsg::PopupLeave(BatteryPopupHover::CloseBtn))
                .on_click(BatteryMsg::ClosePopup)
                .child(
                    text("\u{f00d}")
                        .font(fonts.ui.clone())
                        .font_size(px(10.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if close_hov {
                            palette.red
                        } else {
                            palette.subtext0
                        }),
                ),
        )
        .into()
}

fn build_power_chart(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    values: &[f32],
    y_max: f32,
    accent: Color,
    span_label: &str,
    cache_key: (u64, u8),
) -> Element<BatteryMsg> {
    let mantle = palette.mantle;
    let surface0 = palette.surface0;
    let surface1 = palette.surface1;
    let owned_vals = values.to_vec();
    let max_val = y_max.max(1.0);

    let plot = canvas(Size::new(px(CHART_W), px(CHART_H)), move |p| {
        let pad_l = 4.0_f32;
        let pad_r = 4.0_f32;
        let pad_t = 14.0_f32;
        let pad_b = 14.0_f32;
        let plot_w = (CHART_W - pad_l - pad_r).max(1.0);
        let plot_h = (CHART_H - pad_t - pad_b).max(1.0);

        p.fill_rect(
            Bounds::new(px(0.0), px(0.0), px(CHART_W), px(CHART_H)),
            mantle,
        );

        for step in 0..=4 {
            let gy = pad_t + plot_h * (step as f32 / 4.0);
            let mut pb = PathBuilder::new();
            pb.move_to(px(pad_l), px(gy))
                .line_to(px(CHART_W - pad_r), px(gy));
            let col = if step == 0 || step == 4 {
                surface1.with_opacity(0.65)
            } else {
                surface0.with_opacity(0.9)
            };
            p.stroke_path(&pb, px(0.8), col);
        }

        if owned_vals.len() >= 2 {
            let n = owned_vals.len();
            let step_x = plot_w / (BATTERY_HISTORY_CAP.saturating_sub(1).max(1) as f32);
            let start_x = pad_l + plot_w - ((n - 1) as f32) * step_x;

            let mut line_pb = PathBuilder::new();
            let mut area_pb = PathBuilder::new();
            let base_y = pad_t + plot_h;

            for (i, &val) in owned_vals.iter().enumerate() {
                let x = start_x + (i as f32) * step_x;
                let norm = (val / max_val).clamp(0.0, 1.0);
                let y = base_y - norm * plot_h;
                if i == 0 {
                    line_pb.move_to(px(x), px(y));
                    area_pb.move_to(px(x), px(base_y));
                    area_pb.line_to(px(x), px(y));
                } else {
                    line_pb.line_to(px(x), px(y));
                    area_pb.line_to(px(x), px(y));
                }
            }
            let end_x = start_x + ((n - 1) as f32) * step_x;
            area_pb.line_to(px(end_x), px(base_y));
            area_pb.close();

            p.fill_path(&area_pb, accent.with_opacity(0.22));
            p.stroke_path(&line_pb, px(1.6), accent);
        } else if let Some(&single) = owned_vals.first() {
            let norm = (single / max_val).clamp(0.0, 1.0);
            let y = pad_t + plot_h - norm * plot_h;
            let mut pb = PathBuilder::new();
            pb.move_to(px(pad_l), px(y))
                .line_to(px(CHART_W - pad_r), px(y));
            p.stroke_path(&pb, px(1.4), accent);
        }
    })
    .cache_key(cache_key);

    stack()
        .size((px(CHART_W), px(CHART_H)))
        .border(px(1.0), palette.surface1)
        .child(plot)
        .child(
            text(format!("{max_val:.0}W"))
                .font(fonts.mono.clone())
                .font_size(px(8.5))
                .color(palette.subtext0)
                .position(Position::absolute(px(6.0), px(2.0))),
        )
        .child(
            text(format!("{:.0}W", max_val * 0.5))
                .font(fonts.mono.clone())
                .font_size(px(8.5))
                .color(palette.overlay0)
                .position(Position::absolute(px(6.0), px(CHART_H * 0.5 - 6.0))),
        )
        .child(
            text("0W")
                .font(fonts.mono.clone())
                .font_size(px(8.5))
                .color(palette.overlay0)
                .position(Position::absolute(px(6.0), px(CHART_H - 13.0))),
        )
        .child(
            text(format!("Power (W) · {span_label}"))
                .font(fonts.ui_semibold.clone())
                .font_size(px(8.5))
                .color(palette.subtext1)
                .position(Position::absolute(px(CHART_W - 6.0), px(2.0)))
                .anchor(ElementAnchor::TopRight),
        )
        .into()
}

fn stat_card(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    width: f32,
    label: &str,
    value: &str,
    value_color: Color,
) -> Element<BatteryMsg> {
    column()
        .size((px(width), px(STAT_CARD_H)))
        .padding((px(4.0), px(8.0)))
        .gap(px(2.0))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface0)
        .justify(Justify::Center)
        .child(
            text(label.to_owned())
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(palette.subtext0),
        )
        .child(
            text(value.to_owned())
                .font(fonts.mono.clone())
                .font_size(px(10.0))
                .color(value_color),
        )
        .into()
}

fn build_multi_battery_strip(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    batteries: &[BatteryInfo],
) -> Element<BatteryMsg> {
    let mut col = column()
        .size((px(CHART_W), Length::Auto))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface0);
    for bat in batteries {
        let pct = bat
            .capacity_percent
            .map_or_else(|| String::from("--"), |p| format!("{p}%"));
        let w = bat.effective_power_now_uw().map_or_else(
            || String::from("--W"),
            |uw| format_watts((uw as f64 / 1_000_000.0) as f32, bat.status),
        );
        col = col.child(
            row()
                .size((Length::Fill, px(MULTI_BAT_ROW_H)))
                .padding((px(0.0), px(8.0)))
                .align(Align::Center)
                .gap(px(6.0))
                .child(
                    text(bat.name.clone())
                        .font(fonts.mono.clone())
                        .font_size(px(9.0))
                        .color(palette.subtext1),
                )
                .child(container().flex(1.0))
                .child(
                    text(format!("{pct} · {w} · {}", status_label(bat.status)))
                        .font(fonts.mono.clone())
                        .font_size(px(9.0))
                        .color(palette.text),
                ),
        );
    }
    col.into()
}

fn build_power_profile_section(
    widget: &BatteryWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    snap: &PowerProfileSnapshot,
) -> Element<BatteryMsg> {
    let n = snap.profiles.len().max(1);
    let btn_gap = 6.0_f32;
    let inner_w = CHART_W - 12.0;
    let btn_w = (inner_w - btn_gap * (n.saturating_sub(1) as f32)) / (n as f32);

    let buttons = snap.profiles.iter().enumerate().map(|(idx, kind)| {
        let active = *kind == snap.active_profile;
        let target = BatteryPopupHover::ProfileBtn(idx);
        let hovered = widget.ui.hovered == target;
        let (icon, short_label, accent) = match kind {
            PowerProfileKind::PowerSaver => ("\u{f06c}", "Saver", palette.green),
            PowerProfileKind::Balanced => ("\u{f24e}", "Balanced", palette.blue),
            PowerProfileKind::Performance => ("\u{f0e7}", "Perf", palette.peach),
            PowerProfileKind::Custom(s) => ("\u{f0e4}", s.as_str(), palette.accent),
        };
        let bg = if active {
            accent.with_opacity(0.18)
        } else if hovered {
            palette.surface0
        } else {
            palette.crust
        };
        let border = if active {
            accent
        } else if hovered {
            palette.overlay0
        } else {
            palette.surface1
        };
        let fg = if active {
            accent
        } else if hovered {
            palette.text
        } else {
            palette.subtext1
        };
        let kind_clone = kind.clone();
        row()
            .key(("battery-profile-btn", idx))
            .size((px(btn_w), px(26.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .gap(px(5.0))
            .fill(bg)
            .border(px(1.0), border)
            .cursor(CursorShape::Pointer)
            .on_hover(BatteryMsg::PopupHover(target))
            .on_leave(BatteryMsg::PopupLeave(target))
            .on_click(BatteryMsg::SelectPowerProfile(kind_clone))
            .child(
                text(icon)
                    .font(fonts.ui.clone())
                    .font_size(px(10.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .child(
                text(short_label.to_owned())
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(9.5))
                    .color(fg),
            )
    });

    let degraded = snap
        .performance_degraded
        .as_deref()
        .filter(|s| !s.is_empty());

    column()
        .size((px(CHART_W), Length::Auto))
        .padding(px(6.0))
        .gap(px(5.0))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface0)
        .child(
            row()
                .size((Length::Fill, px(14.0)))
                .align(Align::Center)
                .child(
                    text("Power Profile")
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.0))
                        .color(palette.subtext0),
                )
                .child(container().flex(1.0))
                .child(
                    text(profile_label(&snap.active_profile).to_owned())
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.0))
                        .color(palette.accent),
                ),
        )
        .child(
            row()
                .size((px(inner_w), px(26.0)))
                .gap(px(btn_gap))
                .children(buttons),
        )
        .child_if(degraded.is_some(), || {
            text(format!("Note: {}", degraded.unwrap_or_default()))
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(palette.peach)
        })
        .into()
}

fn format_voltage_cycles(bat: Option<&BatteryInfo>) -> String {
    let Some(b) = bat else {
        return String::from("--");
    };
    let v = b
        .voltage_now_uv
        .map(|uv| format!("{:.2}V", uv as f64 / 1_000_000.0));
    let c = b.cycle_count.map(|cnt| format!("{cnt} cyc"));
    match (v, c) {
        (Some(vs), Some(cs)) => format!("{vs} · {cs}"),
        (Some(vs), None) => vs,
        (None, Some(cs)) => cs,
        (None, None) => String::from("--"),
    }
}

fn battery_accent(
    palette: &ThemePalette,
    pct: Option<u8>,
    status: PowerStatus,
    cfg: &crate::config::BatteryConfig,
) -> Color {
    match status {
        PowerStatus::Charging | PowerStatus::Full => palette.green,
        PowerStatus::Discharging => match pct {
            Some(p) if p <= cfg.critical_threshold_pct => palette.red,
            Some(p) if p <= cfg.low_threshold_pct => palette.peach,
            _ => palette.accent,
        },
        PowerStatus::NotCharging | PowerStatus::Unknown => palette.blue,
    }
}

fn nice_watt_ceiling(raw: f32) -> f32 {
    for &step in &[10.0_f32, 15.0, 20.0, 30.0, 45.0, 65.0, 100.0, 140.0, 200.0] {
        if raw <= step {
            return step;
        }
    }
    ((raw / 50.0).ceil() * 50.0).max(250.0)
}
