//! Expandable Routing & Balance card inside the Mixer Popup: output/input device switching,
//! hardware port/route switching, collapsible sound card profile picker, and center-anchored
//! stereo/surround L/R balance slider.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::text::marquee_slice;
use sina_ui::theme::MIXER_POPUP_WIDTH;
use waywi::prelude::*;

use crate::state::{AudioControlTarget, AudioSnapshotExt, MixerPopupHover};
use crate::{AudioMsg, AudioWidget};

pub const BALANCE_TRACK_W: f32 = 196.0;
const CARD_PAD: f32 = 8.0;
const SCROLLBAR_RESERVE: f32 = 6.0;
const CONTENT_W: f32 = MIXER_POPUP_WIDTH - CARD_PAD * 2.0 - SCROLLBAR_RESERVE;
const MAX_ROUTING_VIEW_H: f32 = 216.0;

const SUBSECTION_H: f32 = 16.0;
const ITEM_H: f32 = 26.0;
const PROFILE_OPT_H: f32 = 24.0;
const BALANCE_ROW_H: f32 = 30.0;
const ROW_GAP: f32 = 4.0;
const OPT_GAP: f32 = 3.0;

/// Returns a crisp Nerd Font icon matching an audio port/route name.
#[must_use]
pub fn port_icon(port_name: &str, is_source: bool) -> &'static str {
    let lower = port_name.to_ascii_lowercase();
    if is_source {
        if lower.contains("headset") || lower.contains("headphone") {
            "\u{f025}"
        } else {
            "\u{f130}"
        }
    } else if lower.contains("headphone") || lower.contains("headset") {
        "\u{f025}"
    } else if lower.contains("hdmi") || lower.contains("displayport") || lower.contains("dp") {
        "\u{f26c}"
    } else if lower.contains("bluetooth") || lower.contains("bluez") {
        "\u{f294}"
    } else {
        "\u{f028}"
    }
}

/// Formats L/R balance (`-1.0..=1.0`) as a compact badge (`C`, `L25`, `R40`).
#[must_use]
pub fn format_balance_short(bal: f32) -> String {
    if bal.abs() < 0.01 {
        String::from("C")
    } else {
        let pct = (bal.abs() * 100.0).round() as u8;
        if bal < 0.0 {
            format!("L{pct}")
        } else {
            format!("R{pct}")
        }
    }
}

/// Whether the active output sink or input source supports L/R stereo/surround balance.
#[must_use]
pub fn target_supports_balance(audio: Option<&AudioSnapshot>, target: AudioControlTarget) -> bool {
    let Some(audio) = audio else {
        return false;
    };
    let Some(volume) = audio.target_volume(target == AudioControlTarget::Source) else {
        return false;
    };
    let (channels, map) = (&volume.channels, &volume.channel_map);
    if !map.is_empty() {
        let has_l = map.iter().any(|p| p.is_left());
        let has_r = map.iter().any(|p| p.is_right());
        has_l && has_r
    } else {
        channels.len() != 1
    }
}

fn target_devices(
    audio: Option<&AudioSnapshot>,
    target: AudioControlTarget,
) -> (&[AudioDevice], Option<&AudioDevice>) {
    let Some(audio) = audio else {
        return (&[], None);
    };
    let is_source = target == AudioControlTarget::Source;
    let device = audio.target_device(is_source);
    if is_source {
        (audio.sources.as_slice(), device)
    } else {
        (audio.sinks.as_slice(), device)
    }
}

fn target_ports(
    audio: Option<&AudioSnapshot>,
    target: AudioControlTarget,
) -> (&[AudioPort], Option<&str>) {
    let Some(audio) = audio else {
        return (&[], None);
    };
    match audio.target_device(target == AudioControlTarget::Source) {
        Some(d) => (d.ports.as_slice(), d.active_port.as_deref()),
        None => (&[], None),
    }
}

fn target_card(audio: Option<&AudioSnapshot>, target: AudioControlTarget) -> Option<&AudioCard> {
    let audio = audio?;
    audio.target_card(target == AudioControlTarget::Source)
}

fn available_profile_count(card: &AudioCard) -> usize {
    let active = card.active_profile.as_deref();
    card.profiles
        .iter()
        .filter(|p| p.available || active == Some(p.name.as_str()))
        .count()
}

fn available_profiles(card: &AudioCard) -> Vec<&AudioProfile> {
    let active = card.active_profile.as_deref();
    card.profiles
        .iter()
        .filter(|p| p.available || active == Some(p.name.as_str()))
        .collect()
}

/// Computes exact logical height of all controls inside the Routing & Balance card.
#[must_use]
pub fn routing_content_height(
    audio: Option<&AudioSnapshot>,
    target: AudioControlTarget,
    profiles_open: bool,
) -> f32 {
    let mut sum = 0.0_f32;
    let mut count = 0usize;
    let mut push = |h: f32, n: usize| {
        sum += h * (n as f32);
        count += n;
    };

    let (devices, _) = target_devices(audio, target);
    if devices.len() > 1 {
        push(SUBSECTION_H, 1);
        push(ITEM_H, devices.len());
    }

    let (ports, _) = target_ports(audio, target);
    if !ports.is_empty() {
        push(SUBSECTION_H, 1);
        push(ITEM_H, ports.len());
    }

    if let Some(card) = target_card(audio, target) {
        let prof_count = available_profile_count(card);
        if prof_count > 1 {
            push(SUBSECTION_H, 1);
            push(ITEM_H, 1);
            if profiles_open {
                let block_h = (prof_count as f32) * PROFILE_OPT_H
                    + (prof_count.saturating_sub(1) as f32) * OPT_GAP;
                push(block_h, 1);
            }
        }
    }

    if target_supports_balance(audio, target) {
        push(SUBSECTION_H, 1);
        push(BALANCE_ROW_H, 1);
    }

    if count == 0 {
        return ITEM_H;
    }

    sum + (count.saturating_sub(1) as f32) * ROW_GAP
}

#[must_use]
pub fn routing_view_height(
    audio: Option<&AudioSnapshot>,
    target: AudioControlTarget,
    profiles_open: bool,
) -> f32 {
    routing_content_height(audio, target, profiles_open).min(MAX_ROUTING_VIEW_H)
}

struct SelectRowSpec<'a> {
    key: (&'static str, u32),
    target: MixerPopupHover,
    icon: &'static str,
    label: &'a str,
    badge: Option<&'static str>,
    active: bool,
    on_click: AudioMsg,
}

/// Builds the expandable Routing & Balance card and returns `(card_element, full_card_height)`.
pub(crate) fn build_routing_card(
    widget: &AudioWidget,
    audio: Option<&AudioSnapshot>,
    env: &HostEnv<'_>,
) -> (Element<AudioMsg>, f32) {
    let palette = env.palette;
    let fonts = env.fonts;
    let target = widget.audio_target;
    let is_source = target == AudioControlTarget::Source;
    let content_h = routing_content_height(audio, target, widget.ui.profiles_open);
    let view_h = content_h.min(MAX_ROUTING_VIEW_H);
    let max_scroll = (content_h - view_h).max(0.0);
    let scroll_y = widget.ui.routing_scroll_y.clamp(0.0, max_scroll);
    let inner_w = MIXER_POPUP_WIDTH - CARD_PAD * 2.0;

    let mut rows: Vec<Element<AudioMsg>> = Vec::new();

    // 1. Output / Input Devices
    let (devices, active_dev) = target_devices(audio, target);
    let active_dev_id = active_dev.map(|d| d.id);
    if devices.len() > 1 {
        rows.push(subsection_header(
            palette,
            fonts,
            "mixer-sub-dev",
            if is_source {
                "INPUT DEVICES"
            } else {
                "OUTPUT DEVICES"
            },
        ));
        for dev in devices {
            let active = active_dev_id == Some(dev.id);
            let label = if dev.description.is_empty() {
                dev.name.as_str()
            } else {
                dev.description.as_str()
            };
            let icon = dev
                .active_port
                .as_deref()
                .map_or(if is_source { "\u{f130}" } else { "\u{f028}" }, |p| {
                    port_icon(p, is_source)
                });
            rows.push(build_select_row(
                widget,
                palette,
                fonts,
                SelectRowSpec {
                    key: ("mixer-dev", dev.id),
                    target: MixerPopupHover::Device(dev.id),
                    icon,
                    label,
                    badge: None,
                    active,
                    on_click: AudioMsg::SelectDevice(dev.id),
                },
            ));
        }
    }

    // 2. Hardware Ports / Routes on Active Device
    let (ports, active_port_name) = target_ports(audio, target);
    if !ports.is_empty() {
        rows.push(subsection_header(palette, fonts, "mixer-sub-port", "PORTS"));
        for (idx, port) in ports.iter().enumerate() {
            let active = active_port_name == Some(port.name.as_str());
            let label = if port.description.is_empty() {
                port.name.as_str()
            } else {
                port.description.as_str()
            };
            let badge = (!port.availability.is_available()).then_some("unplugged");
            rows.push(build_select_row(
                widget,
                palette,
                fonts,
                SelectRowSpec {
                    key: ("mixer-port", idx as u32),
                    target: MixerPopupHover::Port(idx),
                    icon: port_icon(&port.name, is_source),
                    label,
                    badge,
                    active,
                    on_click: AudioMsg::SelectPort(port.name.clone()),
                },
            ));
        }
    }

    // 3. Card Profile Dropdown
    if let Some(card) = target_card(audio, target) {
        let profs = available_profiles(card);
        if profs.len() > 1 {
            rows.push(subsection_header(
                palette,
                fonts,
                "mixer-sub-prof",
                "CARD PROFILE",
            ));
            let active_name = card.active_profile.as_deref().unwrap_or("");
            let active_desc = profs
                .iter()
                .find(|p| p.name == active_name)
                .map(|p| {
                    if p.description.is_empty() {
                        p.name.as_str()
                    } else {
                        p.description.as_str()
                    }
                })
                .unwrap_or("Default");
            rows.push(build_profile_trigger(widget, palette, fonts, active_desc));
            if widget.ui.profiles_open {
                rows.push(build_profile_options(
                    widget,
                    palette,
                    fonts,
                    card.id,
                    &profs,
                    active_name,
                ));
            }
        }
    }

    // 4. Stereo / Surround L/R Balance Slider
    if target_supports_balance(audio, target) {
        rows.push(subsection_header(
            palette,
            fonts,
            "mixer-sub-bal",
            "BALANCE",
        ));
        rows.push(build_balance_row(widget, audio, palette, fonts));
    }

    if rows.is_empty() {
        rows.push(
            row()
                .size((px(CONTENT_W), px(ITEM_H)))
                .padding((px(0.0), px(6.0)))
                .align(Align::Center)
                .child(
                    text("No routing options")
                        .font(fonts.ui.clone())
                        .font_size(px(10.0))
                        .color(palette.overlay0),
                )
                .into(),
        );
    }

    let list_col = column()
        .size((px(CONTENT_W), px(content_h)))
        .gap(px(ROW_GAP))
        .position(Position::absolute(px(0.0), px(-scroll_y)))
        .children(rows);

    let viewport = stack()
        .position(Position::absolute(px(CARD_PAD), px(CARD_PAD)))
        .size((px(inner_w), px(view_h)))
        .child(
            stack()
                .size((px(CONTENT_W), px(view_h)))
                .clip(true)
                .on_scroll(|sc| Some(AudioMsg::RoutingScroll(sc)))
                .child(list_col),
        )
        .child_if(max_scroll > 0.5, || {
            build_scrollbar_thumb(palette, inner_w - 2.0, view_h, content_h, scroll_y)
        });

    let radii = sina_core::palette::current_edge_radii();
    let card_h = view_h + CARD_PAD * 2.0;
    let card = stack()
        .key("mixer-routing-card")
        .size((px(MIXER_POPUP_WIDTH), px(card_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .child(viewport)
        .into();

    (card, card_h)
}

fn subsection_header(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    title: &'static str,
) -> Element<AudioMsg> {
    row()
        .key(key)
        .size((px(CONTENT_W), px(SUBSECTION_H)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(container().size((px(2.0), px(9.0))).fill(palette.accent))
        .child(
            text(title)
                .font(fonts.ui_semibold.clone())
                .font_size(px(8.5))
                .color(palette.accent),
        )
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(palette.surface0),
        )
        .into()
}

fn build_select_row(
    widget: &AudioWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    spec: SelectRowSpec<'_>,
) -> Element<AudioMsg> {
    let hovered = widget.hovered == spec.target;
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if spec.active {
        palette.accent
    } else if hovered {
        palette.surface1
    } else {
        palette.surface0
    };
    let fg = if spec.active {
        palette.accent
    } else if spec.badge.is_some() {
        palette.overlay0
    } else if hovered {
        palette.text
    } else {
        palette.subtext1
    };

    let max_chars = if spec.badge.is_some() { 26 } else { 36 };
    let label_text = marquee_slice(spec.label, max_chars, widget.ui.marquee_tick);

    let radii = sina_core::palette::current_edge_radii();
    stack()
        .key(spec.key)
        .size((px(CONTENT_W), px(ITEM_H)))
        .fill(bg)
        .apply(|el| {
            if radii.is_rounded() {
                el.border(px(1.0), border).corner_radius(px(radii.control))
            } else if spec.active {
                el.border_sides(BorderSides::per_side(
                    Border::new(px(1.0), palette.accent),
                    Border::new(px(1.0), palette.accent),
                    Border::new(px(1.0), palette.accent),
                    Border::new(px(2.0), palette.accent),
                ))
            } else {
                el.border_sides(BorderSides::all(Border::new(px(1.0), border)))
            }
        })
        .cursor(CursorShape::Pointer)
        .on_hover(AudioMsg::PopupHover(spec.target))
        .on_leave(AudioMsg::PopupLeave(spec.target))
        .on_click(spec.on_click)
        .child(
            text(spec.icon)
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if spec.active { palette.accent } else { fg })
                .position(Position::absolute(px(9.0), px(ITEM_H * 0.5)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child(
            text(label_text)
                .font(if spec.active {
                    fonts.ui_semibold.clone()
                } else {
                    fonts.ui.clone()
                })
                .font_size(px(9.5))
                .color(fg)
                .position(Position::absolute(px(26.0), px(ITEM_H * 0.5)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .apply(|item| {
            if let Some(tag) = spec.badge {
                item.child(
                    text(tag)
                        .font(fonts.ui.clone())
                        .font_size(px(8.5))
                        .color(palette.overlay0)
                        .position(Position::absolute(px(CONTENT_W - 8.0), px(ITEM_H * 0.5)))
                        .anchor(ElementAnchor::CenterRight),
                )
            } else if spec.active {
                item.child(
                    text("\u{f00c}")
                        .font(fonts.ui.clone())
                        .font_size(px(9.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(palette.accent)
                        .position(Position::absolute(px(CONTENT_W - 8.0), px(ITEM_H * 0.5)))
                        .anchor(ElementAnchor::CenterRight),
                )
            } else {
                item
            }
        })
        .into()
}

fn build_profile_trigger(
    widget: &AudioWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    active_desc: &str,
) -> Element<AudioMsg> {
    let hovered = widget.hovered == MixerPopupHover::ProfileToggle;
    let open = widget.ui.profiles_open;
    let caret = if open { "\u{f0d8}" } else { "\u{f0d7}" };
    let border = if open {
        palette.accent
    } else if hovered {
        palette.surface1
    } else {
        palette.surface0
    };
    let desc_text = marquee_slice(active_desc, 34, widget.ui.marquee_tick);

    row()
        .key("mixer-profile-toggle")
        .size((px(CONTENT_W), px(ITEM_H)))
        .fill(if open || hovered {
            palette.surface0
        } else {
            palette.mantle
        })
        .border(px(1.0), border)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(8.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .cursor(CursorShape::Pointer)
        .on_hover(AudioMsg::PopupHover(MixerPopupHover::ProfileToggle))
        .on_leave(AudioMsg::PopupLeave(MixerPopupHover::ProfileToggle))
        .on_click(AudioMsg::ToggleProfiles)
        .child(
            text(desc_text)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(if open { palette.accent } else { palette.text }),
        )
        .child(
            text(caret)
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if open {
                    palette.accent
                } else {
                    palette.subtext1
                }),
        )
        .into()
}

fn build_profile_options(
    widget: &AudioWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    card_id: u32,
    profiles: &[&AudioProfile],
    active_name: &str,
) -> Element<AudioMsg> {
    let block_h = (profiles.len() as f32) * PROFILE_OPT_H
        + (profiles.len().saturating_sub(1) as f32) * OPT_GAP;

    column()
        .key("mixer-profile-options")
        .size((px(CONTENT_W), px(block_h)))
        .gap(px(OPT_GAP))
        .children(profiles.iter().enumerate().map(|(idx, prof)| {
            let target = MixerPopupHover::Profile(idx);
            let hovered = widget.hovered == target;
            let selected = prof.name == active_name;
            let label = if prof.description.is_empty() {
                prof.name.as_str()
            } else {
                prof.description.as_str()
            };
            let display = marquee_slice(label, 36, widget.ui.marquee_tick);
            let bg = if selected || hovered {
                palette.surface0
            } else {
                palette.crust
            };
            let border = if selected {
                palette.accent
            } else if hovered {
                palette.surface1
            } else {
                palette.surface0
            };

            row()
                .key(("mixer-prof-opt", idx))
                .size((px(CONTENT_W), px(PROFILE_OPT_H)))
                .fill(bg)
                .border(px(1.0), border)
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .padding((px(0.0), px(10.0)))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(AudioMsg::PopupHover(target))
                .on_leave(AudioMsg::PopupLeave(target))
                .on_click(AudioMsg::SelectProfile {
                    card_id,
                    profile_name: prof.name.clone(),
                })
                .child(
                    text(display)
                        .font(if selected {
                            fonts.ui_semibold.clone()
                        } else {
                            fonts.ui.clone()
                        })
                        .font_size(px(9.0))
                        .color(if selected {
                            palette.accent
                        } else if hovered {
                            palette.text
                        } else {
                            palette.subtext1
                        }),
                )
        }))
        .into()
}

fn build_balance_row(
    widget: &AudioWidget,
    audio: Option<&AudioSnapshot>,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<AudioMsg> {
    let bal = audio
        .map_or(0.0, |a| {
            a.target_balance(widget.audio_target == AudioControlTarget::Source)
        })
        .clamp(-1.0, 1.0);
    let hovered = widget.hovered == MixerPopupHover::BalanceBar;
    let half_w = BALANCE_TRACK_W * 0.5;
    let fill_w = (bal.abs() * half_w).round();
    let fill_x = if bal < 0.0 { half_w - fill_w } else { half_w };
    let readout = format_balance_short(bal);
    let panned = bal.abs() >= 0.01;

    let radii = sina_core::palette::current_edge_radii();
    let bar = stack()
        .position(Position::absolute(px(0.0), px(6.0)))
        .size((px(BALANCE_TRACK_W), px(6.0)))
        .fill(palette.surface0)
        .corner_radius(px(radii.chip))
        .clip(radii.is_rounded())
        .child_if(fill_w >= 1.0, || {
            container()
                .position(Position::absolute(px(fill_x), px(0.0)))
                .size((px(fill_w), px(6.0)))
                .fill(palette.blue)
        })
        .child(
            container()
                .position(Position::absolute(px(half_w - 0.5), px(0.0)))
                .size((px(1.0), px(6.0)))
                .fill(if panned { palette.text } else { palette.accent }),
        );

    let track = stack()
        .key("mixer-balance-track")
        .position(Position::absolute(
            px(22.0),
            px((BALANCE_ROW_H - 18.0) * 0.5),
        ))
        .size((px(BALANCE_TRACK_W), px(18.0)))
        .cursor(CursorShape::EwResize)
        .on_hover(AudioMsg::PopupHover(MixerPopupHover::BalanceBar))
        .on_leave(AudioMsg::PopupLeave(MixerPopupHover::BalanceBar))
        .on_pointer_down(|ev| Some(AudioMsg::BalanceSeekClick(ev)))
        .child(bar);

    stack()
        .key("mixer-balance-row")
        .size((px(CONTENT_W), px(BALANCE_ROW_H)))
        .fill(palette.mantle)
        .border(
            px(1.0),
            if hovered {
                palette.surface1
            } else {
                palette.surface0
            },
        )
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .on_scroll(|sc| Some(AudioMsg::BalanceScroll(sc)))
        .child(
            text("L")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(if bal < -0.01 {
                    palette.blue
                } else {
                    palette.subtext1
                })
                .position(Position::absolute(px(8.0), px(BALANCE_ROW_H * 0.5)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child(track)
        .child(
            text("R")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(if bal > 0.01 {
                    palette.blue
                } else {
                    palette.subtext1
                })
                .position(Position::absolute(
                    px(22.0 + BALANCE_TRACK_W + 6.0),
                    px(BALANCE_ROW_H * 0.5),
                ))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child(
            text(readout)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(if panned {
                    palette.blue
                } else {
                    palette.subtext1
                })
                .position(Position::absolute(
                    px(CONTENT_W - 8.0),
                    px(BALANCE_ROW_H * 0.5),
                ))
                .anchor(ElementAnchor::CenterRight),
        )
        .into()
}

fn build_scrollbar_thumb(
    palette: &ThemePalette,
    x: f32,
    view_h: f32,
    content_h: f32,
    scroll_y: f32,
) -> Element<AudioMsg> {
    let ratio = (view_h / content_h).clamp(0.18, 1.0);
    let thumb_h = (view_h * ratio).max(18.0);
    let max_scroll = (content_h - view_h).max(1.0);
    let track_span = (view_h - thumb_h).max(0.0);
    let thumb_y = (scroll_y / max_scroll) * track_span;

    stack()
        .position(Position::absolute(px(x), px(0.0)))
        .size((px(2.0), px(view_h)))
        .fill(palette.surface0)
        .child(
            container()
                .position(Position::absolute(px(0.0), px(thumb_y)))
                .size((px(2.0), px(thumb_h)))
                .fill(palette.accent),
        )
        .into()
}
