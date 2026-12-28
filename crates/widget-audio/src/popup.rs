//! Minimalist per-app volume mixer popup (master, expandable device/port/profile & balance
//! routing card, and per-app playback/capture rows).

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::text::{cols_for_width, marquee_slice};
use sina_ui::theme::{BAR_HEIGHT, MIXER_POPUP_WIDTH, MIXER_TRACK_WIDTH, NOTIF_CENTER_TOP_MARGIN};
use waywi::prelude::*;

use crate::routing::{
    build_routing_card, format_balance_short, port_icon, target_supports_balance,
};
use crate::state::{AudioControlTarget, AudioSnapshotExt, MixerPopupHover, active_port_of};
use crate::{AudioMsg, AudioWidget};

const MASTER_CARD_HEIGHT: f32 = 80.0;
const APPS_HEADER_HEIGHT: f32 = 24.0;
const ROW_HEIGHT: f32 = 36.0;
const ROW_GAP: f32 = 4.0;
const ROUTE_OPT_HEIGHT: f32 = 22.0;
const ROUTE_OPT_GAP: f32 = 2.0;
const ROUTE_PICKER_PAD: f32 = 4.0;
const ROUTE_PICKER_TOP_GAP: f32 = 2.0;
const CARD_PAD_H: f32 = 10.0;
const MASTER_NAME_WIDTH: f32 = 156.0;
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

/// Builds the Mixer popup layer surface.
pub(crate) fn build_mixer_popup_surface(
    widget: &AudioWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<AudioMsg> {
    let audio = widget.audio_snap(env);
    let ease = widget.ui.popup_progress();

    let fallback_left = (env.viewport.bar_width - MIXER_POPUP_WIDTH - 8.0).max(8.0);
    let raw_left = if widget.ui.popup_left_x > 0.0 {
        widget.ui.popup_left_x
    } else {
        fallback_left
    };
    let left_x = raw_left.clamp(
        8.0,
        (env.viewport.bar_width - MIXER_POPUP_WIDTH - 8.0).max(8.0),
    );

    let routing_card = widget
        .ui
        .routing_open
        .then(|| build_routing_card(widget, audio, env));
    let routing_extra_h = routing_card.as_ref().map_or(0.0, |(_, h)| *h + 6.0);

    let max_total_height = (env.viewport.screen_height - NOTIF_CENTER_TOP_MARGIN - 16.0).max(240.0);
    let max_body_height =
        (max_total_height - MASTER_CARD_HEIGHT - routing_extra_h - 6.0 - APPS_HEADER_HEIGHT - 14.0)
            .max(ROW_HEIGHT);

    let (rows, body_height) = build_app_rows(widget, audio, env, max_body_height);

    let master_card = build_master_card(widget, audio, env);
    let apps_card = build_apps_card(env.palette, env.fonts, rows, body_height);

    let radii = env.radii();
    let full_height = MASTER_CARD_HEIGHT + routing_extra_h + 6.0 + APPS_HEADER_HEIGHT + body_height;
    let animated_h = (full_height * (0.28 + 0.72 * ease)).max(1.0);
    let animated_y = (BAR_HEIGHT - 6.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);
    let scale_val = 0.975 + 0.025 * ease;

    let popup_col = column()
        .size((px(MIXER_POPUP_WIDTH), px(full_height)))
        .gap(px(6.0))
        .child(master_card)
        .maybe_child(routing_card.map(|(card, _)| card))
        .child(apps_card);

    let animated_popup = stack()
        .key("mixer-popup-column")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(MIXER_POPUP_WIDTH), px(animated_h)))
        .corner_radius(px(radii.card))
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(popup_col);

    let backdrop = stack()
        .key("mixer-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(AudioMsg::ClosePopup))
        .child(animated_popup)
        .child_if(widget.active_drag.is_some(), || {
            container()
                .key("mixer-slider-drag-capture")
                .size(Size::fill())
                .cursor(CursorShape::Grabbing)
                .on_pointer_move(|ev| Some(AudioMsg::SliderDragMove(ev)))
                .on_pointer_up(|ev| Some(AudioMsg::SliderDragEnd(ev)))
        });

    LayerSurface::floating("bar-mixer-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(AudioMsg::ClosePopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(AudioMsg::ClosePopup))
        .child(backdrop)
}

fn build_master_card(
    widget: &AudioWidget,
    audio: Option<&AudioSnapshot>,
    env: &HostEnv<'_>,
) -> Element<AudioMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let out_active = widget.audio_target == AudioControlTarget::Sink;
    let is_source = !out_active;
    let device_name = match audio.and_then(|a| a.target_device(is_source)) {
        Some(d) => {
            if d.description.is_empty() {
                d.name.as_str()
            } else {
                d.description.as_str()
            }
        }
        None if audio.is_some() => {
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
        cols_for_width(MASTER_NAME_WIDTH, 10.5),
        widget.ui.marquee_tick,
    );

    let target_vol = audio.and_then(|a| a.target_volume(is_source));
    let muted = target_vol.is_some_and(|v| v.muted);
    let master_linear = target_vol.map_or(0.0, |v| v.linear);
    let pct = target_vol.map_or(0.0, AudioVolume::percent).round() as u16;
    let fill_w = MIXER_TRACK_WIDTH * master_linear.clamp(0.0, 1.0);
    let footer_row = build_master_footer(widget, audio, palette, fonts, is_source);

    let radii = sina_core::palette::current_edge_radii();
    column()
        .key("mixer-master-card")
        .size((px(MIXER_POPUP_WIDTH), px(MASTER_CARD_HEIGHT)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .padding((px(6.0), px(CARD_PAD_H)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            row()
                .size((Length::Fill, Length::Auto))
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text("Master:")
                        .font(fonts.ui_bold.clone())
                        .font_size(px(10.5))
                        .color(palette.accent),
                )
                .child(
                    stack()
                        .size((Length::Fill, px(14.0)))
                        .flex(1.0)
                        .clip(true)
                        .child(
                            text(name_text)
                                .font(fonts.ui_semibold.clone())
                                .font_size(px(10.5))
                                .color(palette.text),
                        ),
                )
                .child(
                    row()
                        .size(Size::auto())
                        .gap(px(4.0))
                        .align(Align::Center)
                        .child(target_btn(
                            palette,
                            fonts,
                            "mixer-btn-output",
                            "out",
                            AudioControlTarget::Sink,
                            MixerPopupHover::Output,
                            widget.hovered == MixerPopupHover::Output,
                            out_active,
                        ))
                        .child(target_btn(
                            palette,
                            fonts,
                            "mixer-btn-input",
                            "in",
                            AudioControlTarget::Source,
                            MixerPopupHover::Input,
                            widget.hovered == MixerPopupHover::Input,
                            !out_active,
                        )),
                ),
        )
        .child(
            row()
                .size((Length::Fill, Length::Auto))
                .gap(px(8.0))
                .align(Align::Center)
                .child(
                    stack()
                        .key("mixer-master-track")
                        .size((px(MIXER_TRACK_WIDTH), px(6.0)))
                        .fill(palette.surface0)
                        .corner_radius(px(radii.chip))
                        .shadow(sina_ui::popup_shell::track_inset_shadow())
                        .clip(radii.is_rounded())
                        .cursor(CursorShape::EwResize)
                        .on_hover(AudioMsg::PopupHover(MixerPopupHover::Master))
                        .on_leave(AudioMsg::PopupLeave(MixerPopupHover::Master))
                        .on_pointer_down(|ev| Some(AudioMsg::MasterSeekClick(ev)))
                        .on_scroll(|sc| Some(AudioMsg::MasterScroll(sc)))
                        .child(container().size((px(fill_w), px(6.0))).fill(if muted {
                            palette.overlay0
                        } else {
                            palette.accent
                        })),
                )
                .child(
                    text(if muted {
                        String::from("Muted")
                    } else {
                        format!("{pct}%")
                    })
                    .font(fonts.ui_semibold_tabular.clone())
                    .font_size(px(10.0))
                    .color(palette.subtext1),
                ),
        )
        .child(footer_row)
        .into()
}

fn build_master_footer(
    widget: &AudioWidget,
    audio: Option<&AudioSnapshot>,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    is_source: bool,
) -> Element<AudioMsg> {
    let active_port = audio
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

    let open = widget.ui.routing_open;
    let route_hovered = widget.hovered == MixerPopupHover::RoutingToggle;
    let route_border = if open {
        palette.accent
    } else if route_hovered {
        palette.surface1
    } else {
        palette.surface0
    };
    let route_fg = if open {
        palette.accent
    } else if route_hovered {
        palette.text
    } else {
        palette.subtext1
    };
    let caret = if open { "\u{f0d8}" } else { "\u{f0d7}" };
    let short_label = marquee_slice(route_label, 22, widget.ui.marquee_tick);
    let inner_w = MIXER_POPUP_WIDTH - CARD_PAD_H * 2.0;

    let route_btn = row()
        .key("mixer-routing-toggle")
        .size(Size::auto())
        .fill(if open || route_hovered {
            palette.surface0
        } else {
            palette.mantle
        })
        .border(px(1.0), route_border)
        .corner_radius(px(sina_core::palette::current_edge_radii().chip))
        .padding((px(2.0), px(7.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(AudioMsg::PopupHover(MixerPopupHover::RoutingToggle))
        .on_leave(AudioMsg::PopupLeave(MixerPopupHover::RoutingToggle))
        .on_click(AudioMsg::ToggleRouting)
        .child(
            text(route_icon)
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(route_fg),
        )
        .child(
            text(short_label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(route_fg),
        )
        .child(
            text(caret)
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(route_fg),
        );

    row()
        .size((px(inner_w), px(20.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(route_btn)
        .child_if(target_supports_balance(audio, widget.audio_target), || {
            let bal = audio.map_or(0.0, |a| a.target_balance(is_source));
            let panned = bal.abs() >= 0.01;
            let bal_hovered = widget.hovered == MixerPopupHover::BalanceBar;
            let bal_text = format!("Bal {}", format_balance_short(bal));
            let bal_col = if panned {
                palette.blue
            } else if bal_hovered {
                palette.text
            } else {
                palette.subtext1
            };

            row()
                .key("mixer-balance-pill")
                .size(Size::auto())
                .fill(if bal_hovered {
                    palette.surface0
                } else {
                    palette.mantle
                })
                .border(
                    px(1.0),
                    if panned {
                        palette.blue
                    } else if bal_hovered {
                        palette.surface1
                    } else {
                        palette.surface0
                    },
                )
                .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                .padding((px(2.0), px(7.0)))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(AudioMsg::PopupHover(MixerPopupHover::BalanceBar))
                .on_leave(AudioMsg::PopupLeave(MixerPopupHover::BalanceBar))
                .on_pointer_down(|ev| match ev.button {
                    Some(MouseButton::Right | MouseButton::Middle) => {
                        Some(AudioMsg::BalanceSeekClick(ev))
                    }
                    _ => Some(AudioMsg::ToggleRouting),
                })
                .on_scroll(|sc| Some(AudioMsg::BalanceScroll(sc)))
                .child(
                    text(bal_text)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.0))
                        .color(bal_col),
                )
        })
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "small local toggle button builder with explicit theme and state inputs"
)]
fn target_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: AudioControlTarget,
    hover_target: MixerPopupHover,
    hovered: bool,
    active: bool,
) -> Element<AudioMsg> {
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if active {
        palette.accent
    } else if hovered {
        palette.surface1
    } else {
        palette.surface0
    };
    let fg = if active {
        palette.accent
    } else if hovered {
        palette.text
    } else {
        palette.subtext1
    };
    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(2.0), px(6.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(AudioMsg::PopupHover(hover_target))
        .on_leave(AudioMsg::PopupLeave(hover_target))
        .on_click(AudioMsg::SetTarget(target))
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(fg),
        )
        .into()
}

fn build_apps_card(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    rows: Vec<Element<AudioMsg>>,
    body_height: f32,
) -> Element<AudioMsg> {
    let radii = sina_core::palette::current_edge_radii();
    column()
        .key("mixer-apps-card")
        .size((Length::Fill, Length::Auto))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .child(
            row()
                .size((Length::Fill, px(APPS_HEADER_HEIGHT)))
                .padding((px(4.0), px(CARD_PAD_H)))
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text("Per-apps:")
                        .font(fonts.ui_bold.clone())
                        .font_size(px(10.5))
                        .color(palette.accent),
                ),
        )
        .child(
            column()
                .size((Length::Fill, px(body_height)))
                .padding((px(2.0), px(6.0)))
                .gap(px(ROW_GAP))
                .clip(true)
                .on_scroll(|sc| Some(AudioMsg::AppsScroll(sc)))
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

fn build_app_rows(
    widget: &AudioWidget,
    audio: Option<&AudioSnapshot>,
    env: &HostEnv<'_>,
    max_body_height: f32,
) -> (Vec<Element<AudioMsg>>, f32) {
    let is_source = widget.audio_target == AudioControlTarget::Source;
    let devices: &[AudioDevice] = audio.map_or(&[], |a| {
        if is_source {
            a.sources.as_slice()
        } else {
            a.sinks.as_slice()
        }
    });
    let default_dev_id = audio.and_then(|a| {
        if is_source {
            a.default_source_id
                .or_else(|| a.default_source().map(|d| d.id))
        } else {
            a.default_sink_id.or_else(|| a.default_sink().map(|d| d.id))
        }
    });

    let mut app_rows: Vec<AppRow> = Vec::new();
    if let Some(audio) = audio {
        if is_source {
            for c in audio.capture_streams() {
                let name = widget
                    .ui
                    .stream_resolved_names
                    .get(&c.id)
                    .cloned()
                    .or_else(|| c.binary_name.clone())
                    .unwrap_or_else(|| c.name.clone());
                app_rows.push(AppRow {
                    id: c.id,
                    name,
                    linear: c.volume.linear,
                    percent: c.volume.percent().round() as u16,
                    muted: c.volume.muted,
                    icon: widget.ui.capture_icons.get(&c.id).copied().flatten(),
                    capture: true,
                    device_id: c.device_id,
                });
            }
        } else {
            for s in audio.playback_streams() {
                let name = widget
                    .ui
                    .stream_resolved_names
                    .get(&s.id)
                    .cloned()
                    .or_else(|| s.binary_name.clone())
                    .unwrap_or_else(|| s.name.clone());
                app_rows.push(AppRow {
                    id: s.id,
                    name,
                    linear: s.volume.linear,
                    percent: s.volume.percent().round() as u16,
                    muted: s.volume.muted,
                    icon: widget.ui.stream_icons.get(&s.id).copied().flatten(),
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
                .size((Length::Fill, px(ROW_HEIGHT)))
                .padding((px(0.0), px(8.0)))
                .align(Align::Center)
                .child(
                    text("No active apps")
                        .font(env.fonts.ui.clone())
                        .font_size(px(11.0))
                        .color(env.palette.overlay0),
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
    let last_idx = app_rows.len().saturating_sub(1);
    let list = VirtualListState::from_extents(
        app_rows.iter().enumerate().map(|(idx, r)| {
            let dir = if r.capture {
                AudioDirection::Input
            } else {
                AudioDirection::Output
            };
            let expanded = can_route && widget.ui.expanded_stream_route == Some((dir, r.id));
            let item_h = ROW_HEIGHT + if expanded { picker_extra } else { 0.0 };
            let gap = if idx < last_idx { ROW_GAP } else { 0.0 };
            px(item_h + gap)
        }),
        px(ROW_HEIGHT + ROW_GAP),
    );
    let start = widget.ui.scroll_index.min(last_idx);
    let avail = (max_body_height - 14.0).max(ROW_HEIGHT);
    let start_off = list.item_offset(start).unwrap_or(LogicalPx::ZERO);
    let mut scroll = ScrollState::new(px(avail), list.total_extent());
    scroll.set_offset(start_off);
    let range = list.visible_range(&scroll, 0);
    let mut end = range.end.max(start + 1).min(app_rows.len());
    while end > start + 1 {
        let end_off = list.item_offset(end).map(LogicalPx::get).unwrap_or(0.0);
        let trailing_gap = if end < app_rows.len() { ROW_GAP } else { 0.0 };
        if end_off - start_off.get() - trailing_gap <= avail + 0.01 {
            break;
        }
        end -= 1;
    }
    let end_off = list.item_offset(end).map(LogicalPx::get).unwrap_or(0.0);
    let trailing_gap = if end < app_rows.len() { ROW_GAP } else { 0.0 };
    let used_h = 14.0 + (end_off - start_off.get() - trailing_gap).max(0.0);
    let body_height = used_h.min(max_body_height);
    let rows = app_rows[start..end]
        .iter()
        .map(|r| build_app_row(widget, env.palette, env.fonts, r, devices, default_dev_id))
        .collect();
    (rows, body_height)
}

fn build_app_row(
    widget: &AudioWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    r: &AppRow,
    devices: &[AudioDevice],
    default_dev_id: Option<u32>,
) -> Element<AudioMsg> {
    let vol_pct = r.percent;
    let ratio = r.linear.clamp(0.0, 1.0);
    let fill_w = MIXER_TRACK_WIDTH * ratio;
    let direction = if r.capture {
        AudioDirection::Input
    } else {
        AudioDirection::Output
    };
    let can_route = devices.len() > 1;
    let expanded = can_route && widget.ui.expanded_stream_route == Some((direction, r.id));
    let current_dev_id = r.device_id.or(default_dev_id);

    let icon: Element<AudioMsg> = match r.icon {
        Some(img) => image(img)
            .size((px(ICON_PX), px(ICON_PX)))
            .fit(ImageFit::Contain)
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center)
            .into(),
        None => text("\u{f001}")
            .font(fonts.ui.clone())
            .font_size(px(10.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(palette.overlay0)
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center)
            .into(),
    };

    let capture = r.capture;
    let scroll = {
        let id = r.id;
        move |sc: ScrollEvent| {
            Some(if capture {
                AudioMsg::CaptureScroll { id, sc }
            } else {
                AudioMsg::StreamScroll { id, sc }
            })
        }
    };
    let pointer = {
        let id = r.id;
        move |ev: PointerEvent| {
            Some(if capture {
                AudioMsg::CaptureSeekClick { id, ev }
            } else {
                AudioMsg::StreamSeekClick { id, ev }
            })
        }
    };

    let header_row = row()
        .size((Length::Fill, Length::Auto))
        .gap(px(5.0))
        .align(Align::Center)
        .child(
            text(r.name.clone())
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(palette.text)
                .ellipsis()
                .max_lines(1)
                .flex(1.0),
        )
        .child_if(can_route, || {
            let current_dev = current_dev_id.and_then(|id| devices.iter().find(|d| d.id == id));
            let dev_icon = current_dev
                .map_or(if r.capture { "\u{f130}" } else { "\u{f028}" }, |d| {
                    device_icon(d, r.capture)
                });
            let dev_short = current_dev
                .map(|d| truncate_chars(device_display_name(d), 10))
                .unwrap_or_else(|| String::from("Route"));
            let custom_routed =
                r.device_id.is_some() && default_dev_id.is_some() && r.device_id != default_dev_id;
            let toggle_target = MixerPopupHover::StreamRouteToggle(r.id);
            let toggle_hovered = widget.hovered == toggle_target;
            let route_border = if expanded {
                palette.accent
            } else if custom_routed {
                palette.blue
            } else if toggle_hovered {
                palette.surface1
            } else {
                palette.surface0
            };
            let route_fg = if expanded {
                palette.accent
            } else if custom_routed {
                palette.blue
            } else if toggle_hovered {
                palette.text
            } else {
                palette.subtext1
            };
            let caret = if expanded { "\u{f0d8}" } else { "\u{f0d7}" };

            row()
                .key(("mixer-stream-route-toggle", r.id))
                .size(Size::auto())
                .fill(if expanded || toggle_hovered {
                    palette.surface0
                } else {
                    palette.crust
                })
                .border(px(1.0), route_border)
                .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                .padding((px(1.0), px(5.0)))
                .gap(px(4.0))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(AudioMsg::PopupHover(toggle_target))
                .on_leave(AudioMsg::PopupLeave(toggle_target))
                .on_click(AudioMsg::ToggleStreamRoute {
                    direction,
                    stream_id: r.id,
                })
                .child(
                    text(dev_icon)
                        .font(fonts.ui.clone())
                        .font_size(px(8.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(route_fg),
                )
                .child(
                    text(dev_short)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(8.5))
                        .color(route_fg),
                )
                .child(
                    text(caret)
                        .font(fonts.ui.clone())
                        .font_size(px(7.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(route_fg),
                )
        })
        .child(
            text(if r.muted {
                String::from("Muted")
            } else {
                format!("{vol_pct}%")
            })
            .font(fonts.ui_semibold_tabular.clone())
            .font_size(px(9.5))
            .color(if r.muted {
                palette.overlay0
            } else {
                palette.subtext1
            }),
        );

    let key = if r.capture {
        ("mixer-capture-row", r.id)
    } else {
        ("mixer-stream-row", r.id)
    };

    let main_row = row()
        .key(key)
        .size((Length::Fill, px(ROW_HEIGHT)))
        .fill(palette.mantle)
        .border(
            px(1.0),
            if expanded {
                palette.accent
            } else {
                palette.surface0
            },
        )
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(12.0)))
        .gap(px(12.0))
        .align(Align::Center)
        .on_scroll(scroll)
        .child(
            stack()
                .size((px(ICON_BADGE_PX), px(ICON_BADGE_PX)))
                .child(icon),
        )
        .child(
            column()
                .size((px(MIXER_TRACK_WIDTH), Length::Auto))
                .gap(px(3.0))
                .child(header_row)
                .child(
                    stack()
                        .size((px(MIXER_TRACK_WIDTH), px(5.0)))
                        .fill(palette.surface0)
                        .corner_radius(px(sina_core::palette::current_edge_radii().chip.min(2.5)))
                        .shadow(sina_ui::popup_shell::track_inset_shadow())
                        .clip(sina_core::palette::current_edge_radii().is_rounded())
                        .cursor(CursorShape::EwResize)
                        .on_pointer_down(pointer)
                        .on_scroll(scroll)
                        .child(container().size((px(fill_w), px(5.0))).fill(if r.muted {
                            palette.overlay0
                        } else {
                            palette.accent
                        })),
                ),
        );

    if !expanded {
        return main_row.into();
    }

    let picker = build_stream_route_picker(
        widget,
        palette,
        fonts,
        r,
        direction,
        devices,
        current_dev_id,
        default_dev_id,
    );
    column()
        .key(("mixer-stream-wrap", r.id))
        .size((Length::Fill, Length::Auto))
        .gap(px(ROUTE_PICKER_TOP_GAP))
        .child(main_row)
        .child(picker)
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "local per-stream device picker builder mirroring mixer row state"
)]
fn build_stream_route_picker(
    widget: &AudioWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    r: &AppRow,
    direction: AudioDirection,
    devices: &[AudioDevice],
    current_dev_id: Option<u32>,
    default_dev_id: Option<u32>,
) -> Element<AudioMsg> {
    let radii = sina_core::palette::current_edge_radii();
    column()
        .key(("mixer-stream-route-picker", r.id))
        .size((Length::Fill, Length::Auto))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.panel))
        .clip(radii.is_rounded())
        .padding(px(ROUTE_PICKER_PAD))
        .gap(px(ROUTE_OPT_GAP))
        .children(devices.iter().map(|dev| {
            let active = current_dev_id == Some(dev.id);
            let is_default = default_dev_id == Some(dev.id);
            let target = MixerPopupHover::StreamRouteDevice(r.id, dev.id);
            let hovered = widget.hovered == target;
            let bg = if hovered {
                palette.surface0
            } else {
                palette.mantle
            };
            let border = if active {
                palette.accent
            } else if hovered {
                palette.surface1
            } else {
                palette.surface0
            };
            let fg = if active {
                palette.accent
            } else if hovered {
                palette.text
            } else {
                palette.subtext1
            };

            row()
                .key(("mixer-stream-route-opt", r.id, dev.id))
                .size((Length::Fill, px(ROUTE_OPT_HEIGHT)))
                .fill(bg)
                .border_sides(if active {
                    BorderSides::per_side(
                        Border::new(px(1.0), palette.accent),
                        Border::new(px(1.0), palette.accent),
                        Border::new(px(1.0), palette.accent),
                        Border::new(px(2.0), palette.accent),
                    )
                } else {
                    BorderSides::all(Border::new(px(1.0), border))
                })
                .corner_radius(px(radii.control))
                .padding((px(0.0), px(7.0)))
                .gap(px(6.0))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(AudioMsg::PopupHover(target))
                .on_leave(AudioMsg::PopupLeave(target))
                .on_click(AudioMsg::MoveStream {
                    direction,
                    stream_id: r.id,
                    device_id: dev.id,
                })
                .on_scroll(|_| None)
                .child(
                    text(device_icon(dev, r.capture))
                        .font(fonts.ui.clone())
                        .font_size(px(9.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if active { palette.accent } else { fg }),
                )
                .child(
                    text(device_display_name(dev).to_owned())
                        .font(if active {
                            fonts.ui_semibold.clone()
                        } else {
                            fonts.ui.clone()
                        })
                        .font_size(px(9.0))
                        .color(fg)
                        .ellipsis()
                        .max_lines(1)
                        .flex(1.0),
                )
                .child_if(is_default, || {
                    text("def")
                        .font(fonts.ui.clone())
                        .font_size(px(8.0))
                        .color(palette.overlay0)
                })
        }))
        .into()
}
