//! Theme-aware Battery & Power Profile popup (`bar-battery-popup`).
//!
//! Renders a live vector Watt usage graph over time via `sina_ui::chart::build_line_chart`,
//! battery hardware telemetry cards, and a conditional `power-profiles-daemon` selector.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::chart::{ChartSeries, ChartSpec, build_line_chart};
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
const CHART_H: f32 = 114.0;
const STAT_CARD_H: f32 = 38.0;
const STAT_GAP: f32 = 6.0;
const PROFILE_SECTION_H: f32 = 57.0;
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

    let accent_tier = battery_accent_tier(summary.capacity_percent, summary.status, &widget.config);
    let status_accent = battery_accent(palette, accent_tier);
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

    let radii = env.radii();
    let total_h = HEADER_H + 1.0 + body_h;
    let anim_p = widget.ui.popup_anim.progress();
    let animated_h = (total_h * (0.28 + 0.72 * anim_p)).max(1.0);
    let animated_y = (BAR_HEIGHT - 6.0).lerp(&NOTIF_CENTER_TOP_MARGIN, anim_p);
    let scale_val = 0.975 + 0.025 * anim_p;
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

    let watts_str = format_watts(current_w, summary.status);
    let header = build_header(
        palette,
        fonts,
        HeaderSpec {
            icon: battery_icon(summary.capacity_percent, summary.status),
            accent: status_accent,
            summary: format!("{pct_str} · {watts_str}"),
            eta: &eta_str,
        },
    );

    let mut watt_buf = [0.0_f32; BATTERY_HISTORY_CAP];
    let sample_count = widget.ui.history.copy_chronological_watts(&mut watt_buf);
    let y_max = peak_w.max(current_w).max(10.0);
    let nice_max = nice_watt_ceiling(y_max);
    let span_secs = BATTERY_HISTORY_CAP * usize::from(widget.config.poll_interval_secs);
    let span_label = if span_secs >= 120 {
        format!("~{}m", span_secs / 60)
    } else {
        format!("{span_secs}s")
    };

    let chart = build_line_chart(
        palette,
        fonts,
        ChartSpec {
            box_key: "battery-chart-box",
            canvas_key: "battery-chart-canvas",
            cache_key: (
                accent_tier,
                widget.ui.history.revision,
                nice_max.to_bits(),
                sample_count,
            ),
            width: CHART_W,
            height: CHART_H,
            capacity: BATTERY_HISTORY_CAP,
            y_max: nice_max,
            y_top_label: format!("{nice_max:.0}W"),
            y_mid_label: format!("{:.0}W", nice_max * 0.5),
            y_bot_label: String::from("0W"),
            span_label: &span_label,
            series: &[ChartSeries {
                label: "Power",
                values: &watt_buf[..sample_count],
                color: status_accent,
                fill_alpha: 0.20,
            }],
        },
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

    let has_cycles = batteries.first().and_then(|b| b.cycle_count).is_some();
    let volt_label = if has_cycles {
        "Voltage / Cycles"
    } else {
        "Voltage"
    };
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
            volt_label,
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
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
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
        .corner_radius(px(radii.card))
        .opacity(anim_p)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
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

struct HeaderSpec<'a> {
    icon: &'static str,
    accent: Color,
    summary: String,
    eta: &'a str,
}

fn build_header(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    spec: HeaderSpec<'_>,
) -> Element<BatteryMsg> {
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
                    text(spec.icon)
                        .font(fonts.ui.clone())
                        .font_size(px(11.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(spec.accent),
                )
                .child(
                    text("Battery")
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(11.0))
                        .color(palette.text),
                ),
        )
        .child(
            row()
                .size(Size::auto())
                .gap(px(8.0))
                .align(Align::Center)
                .child(
                    text(spec.eta.to_owned())
                        .font(fonts.ui.clone())
                        .font_size(px(9.5))
                        .color(palette.subtext0),
                )
                .child(
                    text(spec.summary)
                        .font(fonts.ui_semibold_tabular.clone())
                        .font_size(px(11.0))
                        .color(spec.accent),
                ),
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
        .padding((px(5.0), px(8.0)))
        .gap(px(2.0))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(sina_core::palette::current_edge_radii().panel))
        .child(
            text(label.to_owned())
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(palette.subtext0)
                .ellipsis()
                .max_lines(1),
        )
        .child(
            text(value.to_owned())
                .font(fonts.ui_semibold_tabular.clone())
                .font_size(px(10.0))
                .color(value_color)
                .ellipsis()
                .max_lines(1),
        )
        .into()
}

fn build_multi_battery_strip(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    batteries: &[BatteryInfo],
) -> Element<BatteryMsg> {
    let radii = sina_core::palette::current_edge_radii();
    let mut col = column()
        .size((px(CHART_W), Length::Auto))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.panel));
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
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.0))
                        .color(palette.subtext1),
                )
                .child(container().flex(1.0))
                .child(
                    text(format!("{pct} · {w} · {}", status_label(bat.status)))
                        .font(fonts.ui_semibold_tabular.clone())
                        .font_size(px(9.0))
                        .color(palette.text),
                ),
        );
    }
    col.into()
}

fn profile_meta<'a>(
    kind: &'a PowerProfileKind,
    palette: &ThemePalette,
) -> (&'static str, &'a str, Color) {
    match kind {
        PowerProfileKind::PowerSaver => ("\u{f06c}", "Saver", palette.green),
        PowerProfileKind::Balanced => ("\u{f24e}", "Balanced", palette.blue),
        PowerProfileKind::Performance => ("\u{f0e7}", "Perf", palette.peach),
        PowerProfileKind::Custom(s) => ("\u{f0e4}", s.as_str(), palette.accent),
    }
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
    let (_, _, active_accent) = profile_meta(&snap.active_profile, palette);

    let buttons = snap.profiles.iter().enumerate().map(|(idx, kind)| {
        let active = *kind == snap.active_profile;
        let target = BatteryPopupHover::ProfileBtn(idx);
        let hovered = widget.ui.hovered == target;
        let (icon, short_label, accent) = profile_meta(kind, palette);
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
        let radii = sina_core::palette::current_edge_radii();
        let kind_clone = kind.clone();
        row()
            .key(("battery-profile-btn", idx))
            .size((px(btn_w), px(26.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .gap(px(5.0))
            .fill(bg)
            .border(px(1.0), border)
            .corner_radius(px(radii.control))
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
        .border(px(1.0), palette.surface1)
        .corner_radius(px(sina_core::palette::current_edge_radii().panel))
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
                        .color(active_accent),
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

const fn battery_accent_tier(
    pct: Option<u8>,
    status: PowerStatus,
    cfg: &crate::config::BatteryConfig,
) -> u8 {
    match status {
        PowerStatus::Charging | PowerStatus::Full => 1,
        PowerStatus::Discharging => match pct {
            Some(p) if p <= cfg.critical_threshold_pct => 2,
            Some(p) if p <= cfg.low_threshold_pct => 3,
            _ => 0,
        },
        PowerStatus::NotCharging | PowerStatus::Unknown => 4,
    }
}

const fn battery_accent(palette: &ThemePalette, tier: u8) -> Color {
    match tier {
        1 => palette.green,
        2 => palette.red,
        3 => palette.peach,
        4 => palette.blue,
        _ => palette.accent,
    }
}

fn nice_watt_ceiling(raw: f32) -> f32 {
    for &step in &[10.0_f32, 16.0, 20.0, 30.0, 40.0, 60.0, 100.0, 140.0, 200.0] {
        if raw <= step {
            return step;
        }
    }
    ((raw / 50.0).ceil() * 50.0).max(250.0)
}
