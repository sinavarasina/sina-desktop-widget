//! Minimalist per-app volume mixer popup (master, expandable device/port/profile & balance
//! routing card, and per-app playback/capture rows).

pub mod routing;

use waywi::prelude::*;

use crate::app::audio::AudioSnapshotExt;
use crate::app::state::{AudioControlTarget, HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, BLUE, CRUST, MANTLE, MAUVE, MIXER_POPUP_WIDTH, MIXER_TRACK_WIDTH,
    NOTIF_CENTER_TOP_MARGIN, OVERLAY0, SUBTEXT1, SURFACE0, SURFACE1, TEXT, font_ui, font_ui_bold,
    font_ui_semibold,
};
use crate::widgets::text::marquee_slice;

use routing::{build_routing_card, format_balance_short, port_icon, target_supports_balance};

/// The currently selected port/route on a device, resolved for its description.
fn active_port_of(dev: &AudioDevice) -> Option<&AudioPort> {
    let name = dev.active_port.as_deref()?;
    dev.ports.iter().find(|p| p.name == name)
}

const MASTER_CARD_HEIGHT: f32 = 80.0;
const APPS_HEADER_HEIGHT: f32 = 24.0;
const ROW_HEIGHT: f32 = 36.0;
const ROW_GAP: f32 = 4.0;
const ROUTE_OPT_HEIGHT: f32 = 22.0;
const ROUTE_OPT_GAP: f32 = 2.0;
const ROUTE_PICKER_PAD: f32 = 4.0;
const ROUTE_PICKER_TOP_GAP: f32 = 2.0;
const CARD_PAD_H: f32 = 10.0;
const MASTER_NAME_WIDTH: f32 = 104.0;
const ICON_BADGE_PX: f32 = 18.0;
const ICON_PX: f32 = 16.0;

fn device_display_name(dev: &AudioDevice) -> &str {
    if dev.description.is_empty() {
        dev.name.as_str()
    } else {
        dev.description.as_str()
    }
}

fn device_icon(dev: &AudioDevice, is_source: bool) -> &'static str {
    if let Some(port) = active_port_of(dev) {
        port_icon(&port.name, is_source)
    } else {
        port_icon(device_display_name(dev), is_source)
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    for _ in 0..max_chars {
        let Some(c) = chars.next() else {
            return out;
        };
        out.push(c);
    }
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
    out
}

fn route_picker_height(device_count: usize) -> f32 {
    if device_count <= 1 {
        return 0.0;
    }
    ROUTE_PICKER_TOP_GAP
        + ROUTE_PICKER_PAD * 2.0
        + (device_count as f32) * ROUTE_OPT_HEIGHT
        + (device_count.saturating_sub(1) as f32) * ROUTE_OPT_GAP
}

pub fn build_mixer_popup_surface(state: &State) -> Surface<Msg> {
    let ease = state.audio_ui.popup_progress();

    let fallback_left = (state.bar_width - MIXER_POPUP_WIDTH - 8.0).max(8.0);
    let raw_left = if state.audio_ui.popup_left_x > 0.0 {
        state.audio_ui.popup_left_x
    } else {
        fallback_left
    };
    let left_x = raw_left.clamp(8.0, (state.bar_width - MIXER_POPUP_WIDTH - 8.0).max(8.0));

    let routing_card = if state.audio_ui.routing_open {
        Some(build_routing_card(state))
    } else {
        None
    };
    let routing_extra_h = routing_card.as_ref().map_or(0.0, |(_, h)| *h + 6.0);

    let max_total_height = (state.screen_height - NOTIF_CENTER_TOP_MARGIN - 16.0).max(240.0);
    let max_body_height = (max_total_height
        - MASTER_CARD_HEIGHT
        - routing_extra_h
        - 6.0
        - APPS_HEADER_HEIGHT
        - 14.0)
        .max(ROW_HEIGHT);

    let (rows, body_height) = build_app_rows(state, max_body_height);

    let master_card = build_master_card(state);
    let apps_card = build_apps_card(rows, body_height);

    let full_height =
        MASTER_CARD_HEIGHT + routing_extra_h + 6.0 + APPS_HEADER_HEIGHT + body_height;
    let animated_h = (full_height * ease).max(1.0);
    let animated_y = (BAR_HEIGHT - 8.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);

    let mut popup_col = column()
        .size((MIXER_POPUP_WIDTH.logical_px(), full_height.logical_px()))
        .gap(6.logical_px())
        .child(master_card);

    if let Some((card, _)) = routing_card {
        popup_col = popup_col.child(card);
    }

    popup_col = popup_col.child(apps_card);

    let animated_popup = stack()
        .key("mixer-popup-column")
        .position(Position::absolute(
            left_x.logical_px(),
            animated_y.logical_px(),
        ))
        .size((MIXER_POPUP_WIDTH.logical_px(), animated_h.logical_px()))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(popup_col);

    let mut backdrop = stack()
        .key("mixer-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseMixerPopup))
        .child(animated_popup);
    if state.active_drag.is_some() {
        backdrop = backdrop.child(
            Container::new()
                .key("mixer-slider-drag-capture")
                .size(Size::fill())
                .cursor(CursorShape::Grabbing)
                .on_pointer_move(|ev| Some(Msg::SliderDragMove(ev)))
                .on_pointer_up(|ev| Some(Msg::SliderDragEnd(ev))),
        );
    }

    Surface::floating("bar-mixer-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseMixerPopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(Msg::CloseMixerPopup))
        .child(backdrop)
}

/// Master card: `Master: <device>` with output/input toggles above the volume track.
fn build_master_card(state: &State) -> Element<Msg> {
    let out_active = state.audio_target == AudioControlTarget::Sink;
    let is_source = state.audio_target == AudioControlTarget::Source;
    let device_name = match state.audio.as_ref().and_then(|a| a.target_device(is_source)) {
        Some(d) => {
            if d.description.is_empty() {
                d.name.as_str()
            } else {
                d.description.as_str()
            }
        }
        None if state.audio.is_some() => {
            if is_source {
                "Default Source"
            } else {
                "Default Sink"
            }
        }
        None => "PipeWire",
    };
    let name_text = marquee_slice(
        device_name,
        (MASTER_NAME_WIDTH / 5.2) as usize,
        state.audio_ui.marquee_tick,
    );

    let target_vol = state.audio.as_ref().and_then(|a| a.target_volume(is_source));
    let muted = target_vol.is_some_and(|v| v.muted);
    let master_linear = target_vol.map_or(0.0, |v| v.linear);
    let pct = target_vol.map_or(0.0, AudioVolume::percent).round() as u16;
    let fill_w = MIXER_TRACK_WIDTH * master_linear.clamp(0.0, 1.0);
    let footer_row = build_master_footer(state, !out_active);

    column()
        .key("mixer-master-card")
        .size((MIXER_POPUP_WIDTH.logical_px(), MASTER_CARD_HEIGHT.logical_px()))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .padding((6.logical_px(), CARD_PAD_H.logical_px()))
        .gap(6.logical_px())
        .align(Align::Center)
        .child(
            row()
                .size((Length::Fill, Length::Auto))
                .gap(6.logical_px())
                .align(Align::Center)
                .child(
                    Text::new("Master:")
                        .font(font_ui_bold())
                        .font_size(10.5.logical_px())
                        .color(MAUVE),
                )
                .child(
                    stack()
                        .size((MASTER_NAME_WIDTH.logical_px(), 14.logical_px()))
                        .clip(true)
                        .child(
                            Text::new(name_text)
                                .font(font_ui_semibold())
                                .font_size(10.5.logical_px())
                                .color(TEXT),
                        ),
                )
                .child(target_btn(
                    "mixer-btn-output",
                    "output",
                    AudioControlTarget::Sink,
                    HoverTarget::MixerOutput,
                    state.hovered == HoverTarget::MixerOutput,
                    out_active,
                ))
                .child(target_btn(
                    "mixer-btn-input",
                    "input",
                    AudioControlTarget::Source,
                    HoverTarget::MixerInput,
                    state.hovered == HoverTarget::MixerInput,
                    !out_active,
                )),
        )
        .child(
            row()
                .size((Length::Fill, Length::Auto))
                .gap(8.logical_px())
                .align(Align::Center)
                .child(
                    stack()
                        .key("mixer-master-track")
                        .size((MIXER_TRACK_WIDTH.logical_px(), 6.logical_px()))
                        .fill(SURFACE0)
                        .cursor(CursorShape::EwResize)
                        .on_hover(Msg::Hover(HoverTarget::MixerMaster))
                        .on_leave(Msg::Leave(HoverTarget::MixerMaster))
                        .on_pointer_down(|ev| Some(Msg::MixerMasterSeekClick(ev)))
                        .on_scroll(|sc| Some(Msg::MixerMasterScroll(sc)))
                        .child(
                            Container::new()
                                .size((fill_w.logical_px(), 6.logical_px()))
                                .fill(if muted { OVERLAY0 } else { MAUVE }),
                        ),
                )
                .child(
                    Text::new(if muted {
                        String::from("muted")
                    } else {
                        format!("{pct}%")
                    })
                    .font(font_ui_semibold())
                    .font_size(10.logical_px())
                    .color(SUBTEXT1),
                ),
        )
        .child(footer_row)
        .into()
}

/// Compact master footer showing active port/routing toggle on the left and L/R balance readout
/// on the right (scroll to nudge balance, right-click to snap center).
fn build_master_footer(state: &State, is_source: bool) -> Element<Msg> {
    let active_port = state
        .audio
        .as_ref()
        .and_then(|a| a.target_device(is_source))
        .and_then(active_port_of);
    let (route_icon, route_label) = match active_port {
        Some(p) => {
            let desc = if p.description.is_empty() {
                p.name.as_str()
            } else {
                p.description.as_str()
            };
            (port_icon(&p.name, is_source), desc)
        }
        None => (
            if is_source { "\u{f130}" } else { "\u{f028}" },
            "Devices & Ports",
        ),
    };

    let open = state.audio_ui.routing_open;
    let route_hovered = state.hovered == HoverTarget::MixerRoutingToggle;
    let route_border = if open {
        MAUVE
    } else if route_hovered {
        SURFACE1
    } else {
        SURFACE0
    };
    let route_fg = if open {
        MAUVE
    } else if route_hovered {
        TEXT
    } else {
        SUBTEXT1
    };
    let caret = if open { "\u{f0d8}" } else { "\u{f0d7}" };
    let short_label = marquee_slice(route_label, 22, state.audio_ui.marquee_tick);
    let inner_w = MIXER_POPUP_WIDTH - CARD_PAD_H * 2.0;

    let route_btn = row()
        .key("mixer-routing-toggle")
        .size(Size::auto())
        .fill(if open || route_hovered {
            SURFACE0
        } else {
            MANTLE
        })
        .border(1.logical_px(), route_border)
        .padding((2.logical_px(), 7.logical_px()))
        .gap(5.logical_px())
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::MixerRoutingToggle))
        .on_leave(Msg::Leave(HoverTarget::MixerRoutingToggle))
        .on_click(Msg::MixerToggleRouting)
        .child(
            Text::new(route_icon)
                .font(font_ui())
                .font_size(9.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(route_fg),
        )
        .child(
            Text::new(short_label)
                .font(font_ui_semibold())
                .font_size(9.logical_px())
                .color(route_fg),
        )
        .child(
            Text::new(caret)
                .font(font_ui())
                .font_size(8.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(route_fg),
        );

    let mut bar = row()
        .size((inner_w.logical_px(), 20.logical_px()))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(route_btn);

    if target_supports_balance(state) {
        let bal = state
            .audio
            .as_ref()
            .map_or(0.0, |a| a.target_balance(is_source));
        let panned = bal.abs() >= 0.01;
        let bal_hovered = state.hovered == HoverTarget::MixerBalanceBar;
        let bal_text = format!("Bal {}", format_balance_short(bal));
        let bal_col = if panned {
            BLUE
        } else if bal_hovered {
            TEXT
        } else {
            SUBTEXT1
        };

        let bal_pill = row()
            .key("mixer-balance-pill")
            .size(Size::auto())
            .fill(if bal_hovered { SURFACE0 } else { MANTLE })
            .border(
                1.logical_px(),
                if panned {
                    BLUE
                } else if bal_hovered {
                    SURFACE1
                } else {
                    SURFACE0
                },
            )
            .padding((2.logical_px(), 7.logical_px()))
            .align(Align::Center)
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::MixerBalanceBar))
            .on_leave(Msg::Leave(HoverTarget::MixerBalanceBar))
            .on_pointer_down(|ev| match ev.button {
                Some(MouseButton::Right | MouseButton::Middle) => {
                    Some(Msg::MixerBalanceSeekClick(ev))
                }
                _ => Some(Msg::MixerToggleRouting),
            })
            .on_scroll(|sc| Some(Msg::MixerBalanceScroll(sc)))
            .child(
                Text::new(bal_text)
                    .font(font_ui_semibold())
                    .font_size(9.logical_px())
                    .color(bal_col),
            );
        bar = bar.child(bal_pill);
    }

    bar.into()
}

/// Output/input pill toggle matching the bluetooth popup button style and hover feedback.
fn target_btn(
    key: &'static str,
    label: &'static str,
    target: AudioControlTarget,
    hover_target: HoverTarget,
    hovered: bool,
    active: bool,
) -> Element<Msg> {
    let bg = if hovered { SURFACE0 } else { MANTLE };
    let border = if active {
        MAUVE
    } else if hovered {
        SURFACE1
    } else {
        SURFACE0
    };
    let fg = if active {
        MAUVE
    } else if hovered {
        TEXT
    } else {
        SUBTEXT1
    };
    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(1.logical_px(), border)
        .padding((2.logical_px(), 6.logical_px()))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(hover_target))
        .on_leave(Msg::Leave(hover_target))
        .on_click(Msg::MixerSetTarget(target))
        .child(
            Text::new(label)
                .font(font_ui_semibold())
                .font_size(10.logical_px())
                .color(fg),
        )
        .into()
}

fn build_apps_card(rows: Vec<Element<Msg>>, body_height: f32) -> Element<Msg> {
    column()
        .key("mixer-apps-card")
        .size((Length::Fill, Length::Auto))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .child(
            row()
                .size((Length::Fill, APPS_HEADER_HEIGHT.logical_px()))
                .padding((4.logical_px(), CARD_PAD_H.logical_px()))
                .gap(6.logical_px())
                .align(Align::Center)
                .child(
                    Text::new("Per-apps:")
                        .font(font_ui_bold())
                        .font_size(10.5.logical_px())
                        .color(MAUVE),
                ),
        )
        .child(
            column()
                .size((Length::Fill, body_height.logical_px()))
                .padding((2.logical_px(), 6.logical_px()))
                .gap(ROW_GAP.logical_px())
                .clip(true)
                .on_scroll(|_| None)
                .children(rows),
        )
        .into()
}

struct AppRow {
    id: u32,
    name: String,
    linear: f32,
    percent: u16,
    muted: bool,
    icon: Option<ImageAsset>,
    capture: bool,
    device_id: Option<u32>,
}

/// Rows follow the active master target: only playback streams are listed while the sink is
/// controlled and only capture streams while the source is.
fn build_app_rows(state: &State, max_body_height: f32) -> (Vec<Element<Msg>>, f32) {
    let is_source = state.audio_target == AudioControlTarget::Source;
    let devices: &[AudioDevice] = state.audio.as_ref().map_or(&[], |a| {
        if is_source {
            a.sources.as_slice()
        } else {
            a.sinks.as_slice()
        }
    });
    let default_dev_id = state.audio.as_ref().and_then(|a| {
        if is_source {
            a.default_source_id.or_else(|| a.default_source().map(|d| d.id))
        } else {
            a.default_sink_id.or_else(|| a.default_sink().map(|d| d.id))
        }
    });

    let mut app_rows: Vec<AppRow> = Vec::new();
    if let Some(audio) = state.audio.as_ref() {
        if is_source {
            for c in audio.capture_streams() {
                let name = c.binary_name.clone().unwrap_or_else(|| c.name.clone());
                app_rows.push(AppRow {
                    id: c.id,
                    name,
                    linear: c.volume.linear,
                    percent: c.volume.percent().round() as u16,
                    muted: c.volume.muted,
                    icon: state.audio_ui.capture_icons.get(&c.id).copied().flatten(),
                    capture: true,
                    device_id: c.device_id,
                });
            }
        } else {
            for s in audio.playback_streams() {
                let name = s.binary_name.clone().unwrap_or_else(|| s.name.clone());
                app_rows.push(AppRow {
                    id: s.id,
                    name,
                    linear: s.volume.linear,
                    percent: s.volume.percent().round() as u16,
                    muted: s.volume.muted,
                    icon: state.audio_ui.stream_icons.get(&s.id).copied().flatten(),
                    capture: false,
                    device_id: s.device_id,
                });
            }
        }
    }

    if app_rows.is_empty() {
        let height = ROW_HEIGHT;
        let rows = vec![
            row()
                .size((Length::Fill, ROW_HEIGHT.logical_px()))
                .padding((0.logical_px(), 8.logical_px()))
                .align(Align::Center)
                .child(
                    Text::new("No active apps")
                        .font(font_ui())
                        .font_size(11.logical_px())
                        .color(OVERLAY0),
                )
                .into(),
        ];
        return (rows, height);
    }

    let can_route = devices.len() > 1;
    let picker_extra = if can_route {
        route_picker_height(devices.len())
    } else {
        0.0
    };
    let start = state
        .audio_ui
        .scroll_index
        .min(app_rows.len().saturating_sub(1));

    let mut shown: Vec<&AppRow> = Vec::new();
    let mut used_h = 14.0_f32;
    for r in app_rows.iter().skip(start) {
        let dir = if r.capture {
            AudioDirection::Input
        } else {
            AudioDirection::Output
        };
        let expanded = can_route && state.audio_ui.expanded_stream_route == Some((dir, r.id));
        let item_h = ROW_HEIGHT + if expanded { picker_extra } else { 0.0 };
        let gap = if shown.is_empty() { 0.0 } else { ROW_GAP };
        if !shown.is_empty() && used_h + gap + item_h > max_body_height {
            break;
        }
        used_h += gap + item_h;
        shown.push(r);
    }

    let body_height = used_h.min(max_body_height);
    let rows = shown
        .iter()
        .map(|r| build_app_row(state, r, devices, default_dev_id))
        .collect();
    (rows, body_height)
}

fn build_app_row(
    state: &State,
    r: &AppRow,
    devices: &[AudioDevice],
    default_dev_id: Option<u32>,
) -> Element<Msg> {
    let pct = r.percent;
    let ratio = r.linear.clamp(0.0, 1.0);
    let fill_w = MIXER_TRACK_WIDTH * ratio;
    let direction = if r.capture {
        AudioDirection::Input
    } else {
        AudioDirection::Output
    };
    let can_route = devices.len() > 1;
    let expanded = can_route && state.audio_ui.expanded_stream_route == Some((direction, r.id));
    let current_dev_id = r.device_id.or(default_dev_id);

    let icon: Element<Msg> = match r.icon {
        Some(img) => Image::new(img)
            .size((ICON_PX.logical_px(), ICON_PX.logical_px()))
            .fit(ImageFit::Contain)
            .position(Position::relative_to_parent(50.percent(), 50.percent()))
            .anchor(ElementAnchor::Center)
            .into(),
        None => Text::new("\u{f001}")
            .font(font_ui())
            .font_size(10.logical_px())
            .bounds_mode(TextBoundsMode::Optical)
            .color(OVERLAY0)
            .position(Position::relative_to_parent(50.percent(), 50.percent()))
            .anchor(ElementAnchor::Center)
            .into(),
    };

    let capture = r.capture;
    let scroll = {
        let id = r.id;
        move |sc: ScrollEvent| {
            Some(if capture {
                Msg::MixerCaptureScroll { id, sc }
            } else {
                Msg::MixerStreamScroll { id, sc }
            })
        }
    };
    let pointer = {
        let id = r.id;
        move |ev: PointerEvent| {
            Some(if capture {
                Msg::MixerCaptureSeekClick { id, ev }
            } else {
                Msg::MixerStreamSeekClick { id, ev }
            })
        }
    };

    let mut header_row = row()
        .size((Length::Fill, Length::Auto))
        .gap(5.logical_px())
        .align(Align::Center)
        .child(
            Text::new(r.name.clone())
                .font(font_ui_semibold())
                .font_size(10.logical_px())
                .color(TEXT)
                .ellipsis()
                .max_lines(1)
                .flex(1.0),
        );

    if can_route {
        let current_dev = current_dev_id.and_then(|id| devices.iter().find(|d| d.id == id));
        let dev_icon = current_dev.map_or(
            if r.capture { "\u{f130}" } else { "\u{f028}" },
            |d| device_icon(d, r.capture),
        );
        let dev_short = current_dev
            .map(|d| truncate_chars(device_display_name(d), 10))
            .unwrap_or_else(|| String::from("Route"));
        let custom_routed = r.device_id.is_some()
            && default_dev_id.is_some()
            && r.device_id != default_dev_id;
        let toggle_target = HoverTarget::MixerStreamRouteToggle(r.id);
        let toggle_hovered = state.hovered == toggle_target;
        let route_border = if expanded {
            MAUVE
        } else if custom_routed {
            BLUE
        } else if toggle_hovered {
            SURFACE1
        } else {
            SURFACE0
        };
        let route_fg = if expanded {
            MAUVE
        } else if custom_routed {
            BLUE
        } else if toggle_hovered {
            TEXT
        } else {
            SUBTEXT1
        };
        let caret = if expanded { "\u{f0d8}" } else { "\u{f0d7}" };

        header_row = header_row.child(
            row()
                .key(("mixer-stream-route-toggle", r.id))
                .size(Size::auto())
                .fill(if expanded || toggle_hovered {
                    SURFACE0
                } else {
                    CRUST
                })
                .border(1.logical_px(), route_border)
                .padding((1.logical_px(), 5.logical_px()))
                .gap(4.logical_px())
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(toggle_target))
                .on_leave(Msg::Leave(toggle_target))
                .on_click(Msg::MixerToggleStreamRoute {
                    direction,
                    stream_id: r.id,
                })
                .child(
                    Text::new(dev_icon)
                        .font(font_ui())
                        .font_size(8.5.logical_px())
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(route_fg),
                )
                .child(
                    Text::new(dev_short)
                        .font(font_ui_semibold())
                        .font_size(8.5.logical_px())
                        .color(route_fg),
                )
                .child(
                    Text::new(caret)
                        .font(font_ui())
                        .font_size(7.5.logical_px())
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(route_fg),
                ),
        );
    }

    header_row = header_row.child(
        Text::new(if r.muted {
            String::from("muted")
        } else {
            format!("{pct}%")
        })
        .font(font_ui_semibold())
        .font_size(9.5.logical_px())
        .color(if r.muted { OVERLAY0 } else { SUBTEXT1 }),
    );

    let key = if r.capture {
        ("mixer-capture-row", r.id)
    } else {
        ("mixer-stream-row", r.id)
    };

    let main_row = row()
        .key(key)
        .size((Length::Fill, ROW_HEIGHT.logical_px()))
        .fill(MANTLE)
        .border(1.logical_px(), if expanded { MAUVE } else { SURFACE0 })
        .padding((0.logical_px(), 12.logical_px()))
        .gap(12.logical_px())
        .align(Align::Center)
        .on_scroll(scroll)
        .child(
            stack()
                .size((ICON_BADGE_PX.logical_px(), ICON_BADGE_PX.logical_px()))
                .child(icon),
        )
        .child(
            column()
                .size((MIXER_TRACK_WIDTH.logical_px(), Length::Auto))
                .gap(3.logical_px())
                .child(header_row)
                .child(
                    stack()
                        .size((MIXER_TRACK_WIDTH.logical_px(), 5.logical_px()))
                        .fill(SURFACE0)
                        .cursor(CursorShape::EwResize)
                        .on_pointer_down(pointer)
                        .on_scroll(scroll)
                        .child(
                            Container::new()
                                .size((fill_w.logical_px(), 5.logical_px()))
                                .fill(if r.muted { OVERLAY0 } else { MAUVE }),
                        ),
                ),
        );

    if !expanded {
        return main_row.into();
    }

    let picker =
        build_stream_route_picker(state, r, direction, devices, current_dev_id, default_dev_id);
    column()
        .key(("mixer-stream-wrap", r.id))
        .size((Length::Fill, Length::Auto))
        .gap(ROUTE_PICKER_TOP_GAP.logical_px())
        .child(main_row)
        .child(picker)
        .into()
}

fn build_stream_route_picker(
    state: &State,
    r: &AppRow,
    direction: AudioDirection,
    devices: &[AudioDevice],
    current_dev_id: Option<u32>,
    default_dev_id: Option<u32>,
) -> Element<Msg> {
    let mut picker = column()
        .key(("mixer-stream-route-picker", r.id))
        .size((Length::Fill, Length::Auto))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .padding(ROUTE_PICKER_PAD.logical_px())
        .gap(ROUTE_OPT_GAP.logical_px());

    for dev in devices {
        let active = current_dev_id == Some(dev.id);
        let is_default = default_dev_id == Some(dev.id);
        let target = HoverTarget::MixerStreamRouteDevice(r.id, dev.id);
        let hovered = state.hovered == target;
        let bg = if hovered { SURFACE0 } else { MANTLE };
        let border = if active {
            MAUVE
        } else if hovered {
            SURFACE1
        } else {
            SURFACE0
        };
        let fg = if active {
            MAUVE
        } else if hovered {
            TEXT
        } else {
            SUBTEXT1
        };

        let mut opt = row()
            .key(("mixer-stream-route-opt", r.id, dev.id))
            .size((Length::Fill, ROUTE_OPT_HEIGHT.logical_px()))
            .fill(bg)
            .border_sides(if active {
                BorderSides::per_side(
                    Border::new(1.logical_px(), MAUVE),
                    Border::new(1.logical_px(), MAUVE),
                    Border::new(1.logical_px(), MAUVE),
                    Border::new(2.logical_px(), MAUVE),
                )
            } else {
                BorderSides::all(Border::new(1.logical_px(), border))
            })
            .padding((0.logical_px(), 7.logical_px()))
            .gap(6.logical_px())
            .align(Align::Center)
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(target))
            .on_leave(Msg::Leave(target))
            .on_click(Msg::MixerMoveStream {
                direction,
                stream_id: r.id,
                device_id: dev.id,
            })
            .on_scroll(|_| None)
            .child(
                Text::new(device_icon(dev, r.capture))
                    .font(font_ui())
                    .font_size(9.5.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if active { MAUVE } else { fg }),
            )
            .child(
                Text::new(device_display_name(dev).to_owned())
                    .font(if active {
                        font_ui_semibold()
                    } else {
                        font_ui()
                    })
                    .font_size(9.logical_px())
                    .color(fg)
                    .ellipsis()
                    .max_lines(1)
                    .flex(1.0),
            );

        if is_default {
            opt = opt.child(
                Text::new("def")
                    .font(font_ui())
                    .font_size(8.logical_px())
                    .color(OVERLAY0),
            );
        }

        picker = picker.child(opt);
    }

    picker.into()
}
