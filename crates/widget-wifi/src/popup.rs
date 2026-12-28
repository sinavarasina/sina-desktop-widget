//! Sharp `0px` theme-aware dual-backend (`iwd` + `NetworkManager`) Wi-Fi Management Popup
//! matching the exact geometry and styling grammar of `widget-bluetooth` and `widget-disk`.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::popup_shell::{PopupShellSpec, build_popup_surface};
use sina_ui::text::{cols_for_width, marquee_slice};
use sina_ui::text_input::{PannedTextFieldSpec, build_panned_text_field};
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::dbus::{IwdDeviceMode, PrimaryWifiBackend};
use waywi::prelude::*;

use crate::state::{
    WifiApField, WifiBand, WifiBandFilter, WifiDeviceSummary, WifiMenuAction, WifiNetworkRow,
    WifiPromptField, WifiUiState, WifiVpnRow, format_band_channel, signal_icon,
};
use crate::{WifiMsg, WifiPopupHover, WifiWidget};

pub const WIFI_POPUP_WIDTH: f32 = 344.0;
const WIFI_HEADER_H: f32 = 32.0;
const WIFI_IFACE_BAR_H: f32 = 24.0;
const WIFI_CONN_BAR_H: f32 = 24.0;
const WIFI_BAND_BAR_H: f32 = 24.0;
const WIFI_VPN_ROW_H: f32 = 26.0;
const WIFI_PROMPT_H: f32 = 34.0;
const WIFI_ROW_H: f32 = 38.0;
const WIFI_ROW_GAP: f32 = 4.0;
const WIFI_PAD: f32 = 10.0;
const WIFI_VISIBLE_ROWS: usize = 6;

pub(crate) fn build_wifi_popup_surface(
    widget: &WifiWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<WifiMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let iwd = widget.effective_iwd(env);
    let backend = WifiUiState::resolved_backend(env.snapshots, iwd);
    let all_devs = WifiUiState::all_devices(env.snapshots, iwd);
    let dev =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref());
    let has_band_meta = WifiUiState::has_band_metadata(env.snapshots, iwd, dev.as_ref());
    let effective_filter = if has_band_meta {
        widget.ui.band_filter
    } else {
        WifiBandFilter::All
    };
    let rows =
        WifiUiState::unified_network_rows(env.snapshots, iwd, dev.as_ref(), effective_filter);
    let vpns = if backend == PrimaryWifiBackend::NetworkManager {
        WifiUiState::vpn_rows(env.snapshots)
    } else {
        Vec::new()
    };

    let start = widget.ui.scroll_index.min(rows.len().saturating_sub(1));
    let shown: Vec<&WifiNetworkRow> = rows.iter().skip(start).take(WIFI_VISIBLE_ROWS).collect();

    let list_h = if shown.is_empty() {
        44.0
    } else {
        let n = shown.len();
        (n as f32) * WIFI_ROW_H + (n.saturating_sub(1) as f32) * WIFI_ROW_GAP
    };

    let has_iface_bar = all_devs.len() > 1;
    let has_conn_strip = dev.as_ref().is_some_and(|d| {
        d.connected_ssid.is_some()
            && !d.ap_started
            && (d.freq_mhz.is_some() || d.bitrate_mbps.is_some() || d.ipv4.is_some())
    });
    let has_prompt = widget.ui.pending_prompt.is_some();
    let has_hidden = widget.ui.hidden_ssid_mode && !has_prompt;
    let has_ap_form = widget.ui.ap_config_mode && !has_prompt && !has_hidden;
    let has_ap_active = dev
        .as_ref()
        .is_some_and(|d| d.ap_started || d.mode == IwdDeviceMode::Ap);
    let prompt_rows = if has_prompt {
        let needs_user = widget
            .ui
            .pending_prompt
            .as_ref()
            .is_some_and(|p| p.needs_username);
        if needs_user { 2 } else { 1 }
    } else if has_hidden {
        1
    } else if has_ap_form {
        2
    } else {
        0
    };
    let prompt_h = if prompt_rows > 0 {
        (prompt_rows as f32) * WIFI_PROMPT_H + ((prompt_rows - 1) as f32) * 4.0 + 18.0
    } else {
        0.0
    };
    let ap_banner_h = if has_ap_active { 42.0 } else { 0.0 };
    let err_h = if widget.ui.last_error.is_some() {
        24.0
    } else {
        0.0
    };
    let shown_vpns: Vec<&WifiVpnRow> = vpns.iter().take(3).collect();
    let vpn_h = if shown_vpns.is_empty() {
        0.0
    } else {
        16.0 + (shown_vpns.len() as f32) * WIFI_VPN_ROW_H
            + (shown_vpns.len().saturating_sub(1) as f32) * 3.0
    };

    let mut sections_gap = 6.0;
    let mut extra_h = 0.0;
    if has_iface_bar {
        extra_h += WIFI_IFACE_BAR_H;
        sections_gap += 6.0;
    }
    if has_conn_strip {
        extra_h += WIFI_CONN_BAR_H;
        sections_gap += 6.0;
    }
    if has_band_meta {
        extra_h += WIFI_BAND_BAR_H;
        sections_gap += 6.0;
    }
    if ap_banner_h > 0.0 {
        sections_gap += 6.0;
    }
    if prompt_h > 0.0 {
        sections_gap += 6.0;
    }
    if err_h > 0.0 {
        sections_gap += 6.0;
    }
    if vpn_h > 0.0 {
        extra_h += vpn_h;
        sections_gap += 6.0;
    }
    let full_h = WIFI_PAD * 2.0
        + 2.0
        + WIFI_HEADER_H
        + extra_h
        + ap_banner_h
        + prompt_h
        + err_h
        + list_h
        + sections_gap;

    let list_col = column()
        .size((Length::Fill, px(list_h)))
        .gap(px(WIFI_ROW_GAP))
        .on_scroll(|sc| Some(WifiMsg::PopupScroll(sc)))
        .apply(|col| {
            if shown.is_empty() {
                let empty_msg = if dev.is_none() {
                    if backend == PrimaryWifiBackend::None {
                        "No Wi-Fi backend active (iwd / NetworkManager)"
                    } else {
                        "No Wi-Fi device"
                    }
                } else if dev.as_ref().is_some_and(|d| !d.powered) {
                    "Wi-Fi off"
                } else if dev.as_ref().is_some_and(|d| d.mode == IwdDeviceMode::Ap) {
                    "AP mode active"
                } else if effective_filter != WifiBandFilter::All {
                    "No networks on this band"
                } else {
                    "No networks"
                };
                col.child(
                    row()
                        .size((Length::Fill, px(44.0)))
                        .padding((px(0.0), px(8.0)))
                        .align(Align::Center)
                        .clip(true)
                        .child(
                            text(empty_msg)
                                .font(fonts.ui.clone())
                                .font_size(px(10.5))
                                .color(palette.overlay0)
                                .ellipsis()
                                .max_lines(1),
                        ),
                )
            } else {
                col.children(shown.iter().enumerate().map(|(i, net)| {
                    let idx = start + i;
                    if widget.ui.menu_path.as_deref() == Some(net.network_path.as_str()) {
                        build_network_menu(widget, palette, fonts, net, idx)
                    } else {
                        build_network_row(widget, palette, fonts, net, idx)
                    }
                }))
            }
        });

    let radii = env.radii();
    let card_el = column()
        .key("wifi-popup-card")
        .size((px(WIFI_POPUP_WIDTH), px(full_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .padding(px(WIFI_PAD))
        .gap(px(6.0))
        .child(build_header(widget, palette, fonts, dev.as_ref(), backend))
        .child_if(has_iface_bar, || {
            build_interface_selector(widget, palette, fonts, &all_devs, dev.as_ref())
        })
        .when_some(dev.as_ref().filter(|_| has_conn_strip), |c, d| {
            c.child(build_connected_info_strip(palette, fonts, d))
        })
        .child_if(has_band_meta, || {
            build_band_filter_bar(widget, palette, fonts, effective_filter)
        })
        .when_some(
            dev.as_ref()
                .filter(|d| d.ap_started || d.mode == IwdDeviceMode::Ap),
            |c, d| c.child(build_ap_active_card(widget, palette, fonts, d)),
        )
        .apply(|c| {
            if let Some(prompt) = widget.ui.pending_prompt.as_ref() {
                c.child(build_agent_prompt_block(
                    widget,
                    palette,
                    fonts,
                    &prompt.label,
                    prompt.needs_username,
                ))
            } else if has_hidden {
                c.child(build_hidden_ssid_bar(widget, palette, fonts))
            } else if has_ap_form {
                c.child(build_ap_config_block(widget, palette, fonts, backend))
            } else {
                c
            }
        })
        .when_some(widget.ui.last_error.as_ref(), |c, err| {
            c.child(
                row()
                    .key("wifi-err-banner")
                    .size((Length::Fill, px(24.0)))
                    .fill(palette.mantle)
                    .border(px(1.0), palette.red)
                    .corner_radius(px(radii.control))
                    .padding((px(0.0), px(8.0)))
                    .align(Align::Center)
                    .child(
                        text(err.clone())
                            .font(fonts.ui.clone())
                            .font_size(px(10.0))
                            .color(palette.red)
                            .ellipsis()
                            .max_lines(1),
                    ),
            )
        })
        .child(list_col)
        .child_if(!shown_vpns.is_empty(), || {
            build_vpn_strip(widget, palette, fonts, &shown_vpns)
        })
        .into();

    build_popup_surface(
        env.viewport,
        PopupShellSpec::new(
            "bar-wifi-popup",
            "wifi-popup-box",
            "wifi-popup-backdrop",
            WifiMsg::ClosePopup,
        )
        .left_x(widget.ui.popup_left_x)
        .top_margin(POPUP_TOP_MARGIN)
        .size(WIFI_POPUP_WIDTH, full_h)
        .progress(widget.ui.popup_progress())
        .keyboard(if widget.ui.needs_exclusive_keyboard() {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        }),
        card_el,
    )
    .on_close(WifiMsg::ClosePopup)
    .on_key(|kev| Some(WifiMsg::InputKey(kev)))
    .when(widget.ui.needs_exclusive_keyboard(), |s| {
        let active_input = if widget.ui.pending_prompt.is_some() {
            match widget.ui.active_field {
                WifiPromptField::Username => &widget.ui.username_input,
                WifiPromptField::Passphrase => &widget.ui.passphrase_input,
            }
        } else if widget.ui.hidden_ssid_mode {
            &widget.ui.hidden_ssid_input
        } else {
            match widget.ui.ap_active_field {
                WifiApField::Ssid => &widget.ui.ap_ssid_input,
                WifiApField::Passphrase => &widget.ui.ap_pass_input,
            }
        };
        let ime_cfg = ImeConfig::enabled().from_text_input(active_input);
        s.ime(ime_cfg).on_ime(|ev| Some(WifiMsg::InputIme(ev)))
    })
}

fn build_header(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    dev: Option<&WifiDeviceSummary>,
    backend: PrimaryWifiBackend,
) -> Element<WifiMsg> {
    let powered = dev.is_some_and(|d| d.powered);
    let scanning = dev.is_some_and(|d| d.scanning)
        || dev.is_some_and(|d| {
            widget
                .ui
                .pending_ops
                .get(&d.device_path)
                .is_some_and(|op| *op == "Scanning")
        });
    let show_ap = dev.is_some_and(|d| d.ap_supported || d.mode == IwdDeviceMode::Ap);
    let ap_active = dev.is_some_and(|d| d.ap_started || d.mode == IwdDeviceMode::Ap);

    let title = if let Some(d) = dev {
        format!("\u{f1eb} {}", d.name)
    } else {
        String::from("\u{f1eb} Wi-Fi")
    };
    let backend_badge = match backend {
        PrimaryWifiBackend::Iwd => Some(("iwd", palette.teal)),
        PrimaryWifiBackend::NetworkManager => Some(("NM", palette.blue)),
        PrimaryWifiBackend::None => None,
    };

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(header_btn(
            palette,
            fonts,
            "wifi-power-btn",
            if powered { "On" } else { "Off" },
            WifiPopupHover::Power,
            widget.hover == WifiPopupHover::Power,
            powered,
            palette.green,
            WifiMsg::TogglePower,
        ))
        .child(header_btn(
            palette,
            fonts,
            "wifi-scan-btn",
            if scanning { "Scan…" } else { "Scan" },
            WifiPopupHover::Scan,
            widget.hover == WifiPopupHover::Scan,
            scanning,
            palette.blue,
            WifiMsg::Scan,
        ))
        .child_if(show_ap, || {
            header_btn(
                palette,
                fonts,
                "wifi-ap-btn",
                if ap_active { "AP*" } else { "AP" },
                WifiPopupHover::ApToggle,
                widget.hover == WifiPopupHover::ApToggle,
                ap_active || widget.ui.ap_config_mode,
                if ap_active {
                    palette.peach
                } else {
                    palette.accent
                },
                WifiMsg::ToggleApConfig,
            )
        })
        .child(header_btn(
            palette,
            fonts,
            "wifi-hidden-btn",
            "Hid",
            WifiPopupHover::HiddenToggle,
            widget.hover == WifiPopupHover::HiddenToggle,
            widget.ui.hidden_ssid_mode,
            palette.teal,
            WifiMsg::ToggleHidden,
        ));

    row()
        .size((Length::Fill, px(WIFI_HEADER_H)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            row()
                .size(Size::auto())
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text(title)
                        .font(fonts.ui_bold.clone())
                        .font_size(px(12.0))
                        .color(palette.accent),
                )
                .when_some(backend_badge, |r, (lbl, col)| {
                    r.child(
                        row()
                            .size(Size::auto())
                            .padding((px(1.0), px(5.0)))
                            .fill(palette.mantle)
                            .border(px(1.0), col.with_opacity(0.65))
                            .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                            .child(
                                text(lbl)
                                    .font(fonts.mono.clone())
                                    .font_size(px(8.5))
                                    .color(col),
                            ),
                    )
                }),
        )
        .child(controls)
        .into()
}

fn build_interface_selector(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    devices: &[WifiDeviceSummary],
    active: Option<&WifiDeviceSummary>,
) -> Element<WifiMsg> {
    let active_name = active.map(|d| d.name.as_str());
    row()
        .key("wifi-iface-selector")
        .size((Length::Fill, px(WIFI_IFACE_BAR_H)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(
            text("NIC")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(palette.subtext0),
        )
        .children(devices.iter().enumerate().map(|(idx, d)| {
            let selected = active_name == Some(d.name.as_str());
            let target = WifiPopupHover::Interface(idx);
            let hovered = widget.hover == target;
            let name = d.name.clone();
            let radii = sina_core::palette::current_edge_radii();
            row()
                .key(("wifi-iface-pill", idx))
                .size((Length::Auto, px(20.0)))
                .padding((px(0.0), px(7.0)))
                .align(Align::Center)
                .corner_radius(px(radii.chip))
                .fill(if selected {
                    palette.accent.with_opacity(0.18)
                } else if hovered {
                    palette.surface0
                } else {
                    palette.mantle
                })
                .border(
                    px(1.0),
                    if selected {
                        palette.accent
                    } else if hovered {
                        palette.overlay0
                    } else {
                        palette.surface1
                    },
                )
                .cursor(CursorShape::Pointer)
                .on_hover(WifiMsg::PopupHover(target))
                .on_leave(WifiMsg::PopupLeave(target))
                .on_click(WifiMsg::SelectInterface(name))
                .child(
                    text(d.name.clone())
                        .font(fonts.mono.clone())
                        .font_size(px(9.0))
                        .color(if selected {
                            palette.accent
                        } else {
                            palette.subtext1
                        }),
                )
        }))
        .into()
}

fn build_connected_info_strip(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    dev: &WifiDeviceSummary,
) -> Element<WifiMsg> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(mhz) = dev.freq_mhz {
        parts.push(format_band_channel(mhz));
    }
    if let Some(mbps) = dev.bitrate_mbps {
        parts.push(format!("{mbps}M"));
    }
    if let Some(ip) = dev.ipv4.as_deref() {
        parts.push(ip.to_owned());
    }
    let summary = parts.join(" · ");
    let band_col = dev
        .freq_mhz
        .map(WifiBand::from_freq_mhz)
        .map_or(palette.subtext1, |b| band_accent(palette, b));

    row()
        .key("wifi-conn-info")
        .size((Length::Fill, px(WIFI_CONN_BAR_H)))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface0)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(8.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text("\u{f05a}")
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(band_col),
        )
        .child(
            text(summary)
                .font(fonts.mono.clone())
                .font_size(px(9.0))
                .color(palette.subtext1)
                .ellipsis()
                .max_lines(1),
        )
        .child(container().flex(1.0))
        .child_if(dev.metered, || {
            text("Metered")
                .font(fonts.ui_semibold.clone())
                .font_size(px(8.5))
                .color(palette.peach)
        })
        .into()
}

fn build_band_filter_bar(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    active: WifiBandFilter,
) -> Element<WifiMsg> {
    row()
        .key("wifi-band-filter")
        .size((Length::Fill, px(WIFI_BAND_BAR_H)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(
            text("Band")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(palette.subtext0),
        )
        .children(WifiBandFilter::ALL.into_iter().map(|filter| {
            let selected = filter == active;
            let target = WifiPopupHover::BandFilter(filter);
            let hovered = widget.hover == target;
            let accent = match filter {
                WifiBandFilter::All => palette.accent,
                WifiBandFilter::Band24 => palette.teal,
                WifiBandFilter::Band5 => palette.blue,
                WifiBandFilter::Band6 => palette.accent,
            };
            row()
                .key(("wifi-band-chip", filter as usize))
                .size((Length::Auto, px(20.0)))
                .padding((px(0.0), px(7.0)))
                .align(Align::Center)
                .fill(if selected {
                    accent.with_opacity(0.18)
                } else if hovered {
                    palette.surface0
                } else {
                    palette.mantle
                })
                .border(
                    px(1.0),
                    if selected {
                        accent
                    } else if hovered {
                        palette.overlay0
                    } else {
                        palette.surface1
                    },
                )
                .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                .cursor(CursorShape::Pointer)
                .on_hover(WifiMsg::PopupHover(target))
                .on_leave(WifiMsg::PopupLeave(target))
                .on_click(WifiMsg::SetBandFilter(filter))
                .child(
                    text(filter.label())
                        .font(fonts.mono.clone())
                        .font_size(px(9.0))
                        .color(if selected { accent } else { palette.subtext1 }),
                )
        }))
        .into()
}

fn build_vpn_strip(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    vpns: &[&WifiVpnRow],
) -> Element<WifiMsg> {
    column()
        .key("wifi-vpn-strip")
        .size((Length::Fill, Length::Auto))
        .gap(px(3.0))
        .child(
            text("VPN / WireGuard")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(palette.subtext0),
        )
        .children(vpns.iter().enumerate().map(|(idx, vpn)| {
            let target = WifiPopupHover::Vpn(idx);
            let hovered = widget.hover == target;
            let conn_path = vpn.connection_path.clone();
            let active_path = vpn.active_path.clone();
            let kind_lbl = if vpn.is_wireguard { "WG" } else { "VPN" };
            row()
                .key(("wifi-vpn-row", idx))
                .size((Length::Fill, px(WIFI_VPN_ROW_H)))
                .padding((px(0.0), px(8.0)))
                .gap(px(6.0))
                .align(Align::Center)
                .fill(if hovered {
                    palette.surface0
                } else {
                    palette.mantle
                })
                .border(
                    px(1.0),
                    if vpn.active {
                        palette.green
                    } else {
                        palette.surface1
                    },
                )
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .cursor(CursorShape::Pointer)
                .on_hover(WifiMsg::PopupHover(target))
                .on_leave(WifiMsg::PopupLeave(target))
                .on_click(WifiMsg::ToggleVpn {
                    connection_path: conn_path,
                    active_path,
                })
                .child(
                    text("\u{f023}")
                        .font(fonts.ui.clone())
                        .font_size(px(9.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if vpn.active {
                            palette.green
                        } else {
                            palette.subtext0
                        }),
                )
                .child(
                    text(vpn.name.clone())
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(10.0))
                        .color(palette.text)
                        .ellipsis()
                        .max_lines(1),
                )
                .child(container().flex(1.0))
                .child(
                    text(format!(
                        "{kind_lbl} · {}",
                        if vpn.active { "On" } else { "Off" }
                    ))
                    .font(fonts.mono.clone())
                    .font_size(px(9.0))
                    .color(if vpn.active {
                        palette.green
                    } else {
                        palette.subtext0
                    }),
                )
        }))
        .into()
}

const fn band_accent(palette: &ThemePalette, band: WifiBand) -> Color {
    match band {
        WifiBand::Band5Ghz => palette.blue,
        WifiBand::Band24Ghz => palette.teal,
        WifiBand::Band6Ghz => palette.accent,
        WifiBand::Unknown => palette.subtext0,
    }
}

fn build_ap_active_card(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    dev: &WifiDeviceSummary,
) -> Element<WifiMsg> {
    let raw_ssid = dev.ap_ssid.as_deref().unwrap_or("Hotspot");
    let ssid_text = marquee_slice(raw_ssid, 18, widget.ui.marquee_tick);
    let sub_str = if !dev.ap_started {
        String::from("AP · Starting…")
    } else {
        let band = dev
            .ap_freq_mhz
            .map(|mhz| format!("{:.1} GHz", f64::from(mhz) / 1000.0))
            .unwrap_or_else(|| String::from("AP"));
        if dev.ap_has_clients {
            format!("{band} · Connected")
        } else {
            format!("{band} · Ready")
        }
    };

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key("wifi-ap-active-card")
        .size((Length::Fill, px(42.0)))
        .fill(palette.mantle)
        .border_sides(BorderSides::per_side(
            Border::new(px(1.0), palette.surface1),
            Border::new(px(1.0), palette.surface1),
            Border::new(px(1.0), palette.surface1),
            Border::new(px(2.0), palette.peach),
        ))
        .corner_radius(px(radii.control))
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .clip(true)
        .child(
            text("\u{f1eb}")
                .font(fonts.ui.clone())
                .font_size(px(11.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(palette.peach),
        )
        .child(
            column()
                .size((Length::Fill, px(28.0)))
                .gap(px(1.0))
                .justify(Justify::Center)
                .clip(true)
                .flex(1.0)
                .child(
                    text(ssid_text)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(10.5))
                        .color(palette.text)
                        .ellipsis()
                        .max_lines(1),
                )
                .child(
                    text(sub_str)
                        .font(fonts.ui.clone())
                        .font_size(px(9.0))
                        .color(palette.peach)
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .child(action_btn(
            palette,
            fonts,
            "wifi-ap-stop-btn",
            "Stop",
            WifiPopupHover::ApStop,
            widget.hover == WifiPopupHover::ApStop,
            palette.red,
            WifiMsg::ApStop,
        ))
        .into()
}

fn build_ap_config_block(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    backend: PrimaryWifiBackend,
) -> Element<WifiMsg> {
    let ssid_active = widget.ui.ap_active_field == WifiApField::Ssid;
    let pass_active = widget.ui.ap_active_field == WifiApField::Passphrase;
    let ssid_text = widget.ui.ap_ssid_input.display_text();
    let ssid_empty = ssid_text.is_empty();
    let pass_display = widget.ui.display_ap_passphrase();
    let pass_empty = pass_display.is_empty();

    let echo_hov = widget.hover == WifiPopupHover::ApEcho;
    let radii = sina_core::palette::current_edge_radii();
    let echo_btn = stack()
        .key("wifi-ap-echo")
        .size((px(22.0), px(22.0)))
        .fill(if echo_hov {
            palette.surface0
        } else {
            palette.crust
        })
        .border(
            px(1.0),
            if echo_hov {
                palette.peach
            } else {
                palette.surface1
            },
        )
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(WifiMsg::PopupHover(WifiPopupHover::ApEcho))
        .on_leave(WifiMsg::PopupLeave(WifiPopupHover::ApEcho))
        .on_click(WifiMsg::ApToggleEcho)
        .child(
            text(if widget.ui.ap_show_pass {
                "\u{f070}"
            } else {
                "\u{f06e}"
            })
            .font(fonts.ui.clone())
            .font_size(px(10.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if widget.ui.ap_show_pass {
                palette.peach
            } else {
                palette.subtext1
            })
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center),
        );

    column()
        .key("wifi-ap-config-block")
        .size((Length::Fill, Length::Auto))
        .gap(px(4.0))
        .child(
            text("Hotspot (WPA2)")
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(palette.peach),
        )
        .child(
            row()
                .key("wifi-ap-ssid-bar")
                .size((Length::Fill, px(WIFI_PROMPT_H)))
                .fill(palette.mantle)
                .border(
                    px(1.0),
                    if ssid_active {
                        palette.peach
                    } else {
                        palette.surface1
                    },
                )
                .corner_radius(px(radii.control))
                .padding((px(0.0), px(8.0)))
                .align(Align::Center)
                .clip(true)
                .cursor(CursorShape::Text)
                .on_click(WifiMsg::ApFocusField(WifiApField::Ssid))
                .child(build_panned_text_field(PannedTextFieldSpec {
                    display_text: if ssid_empty { "" } else { &ssid_text },
                    placeholder: "SSID...",
                    font: fonts.ui.clone(),
                    font_size: 10.5,
                    text_color: palette.text,
                    placeholder_color: palette.overlay0,
                    caret_color: palette.peach,
                    inner_width: WIFI_POPUP_WIDTH - WIFI_PAD * 2.0 - 20.0,
                    height: 18.0,
                    cursor_x: widget.ui.ap_cursor_x,
                    focused: ssid_active,
                })),
        )
        .child(
            row()
                .key("wifi-ap-pass-bar")
                .size((Length::Fill, px(WIFI_PROMPT_H)))
                .fill(palette.mantle)
                .border(
                    px(1.0),
                    if pass_active {
                        palette.peach
                    } else {
                        palette.surface1
                    },
                )
                .corner_radius(px(radii.control))
                .padding((px(0.0), px(8.0)))
                .gap(px(4.0))
                .align(Align::Center)
                .clip(true)
                .cursor(CursorShape::Text)
                .on_click(WifiMsg::ApFocusField(WifiApField::Passphrase))
                .child(build_panned_text_field(PannedTextFieldSpec {
                    display_text: if pass_empty { "" } else { &pass_display },
                    placeholder: "Passphrase (8+)...",
                    font: fonts.ui.clone(),
                    font_size: 10.5,
                    text_color: palette.text,
                    placeholder_color: palette.overlay0,
                    caret_color: palette.peach,
                    inner_width: if backend == PrimaryWifiBackend::NetworkManager {
                        WIFI_POPUP_WIDTH - WIFI_PAD * 2.0 - 156.0
                    } else {
                        WIFI_POPUP_WIDTH - WIFI_PAD * 2.0 - 122.0
                    },
                    height: 18.0,
                    cursor_x: widget.ui.ap_cursor_x,
                    focused: pass_active,
                }))
                .child(echo_btn)
                .child_if(backend == PrimaryWifiBackend::NetworkManager, || {
                    action_btn(
                        palette,
                        fonts,
                        "wifi-ap-band-btn",
                        if widget.ui.ap_band_5ghz { "5G" } else { "2.4G" },
                        WifiPopupHover::ApBand,
                        widget.hover == WifiPopupHover::ApBand,
                        if widget.ui.ap_band_5ghz {
                            palette.blue
                        } else {
                            palette.teal
                        },
                        WifiMsg::ApToggleBand,
                    )
                })
                .child(action_btn(
                    palette,
                    fonts,
                    "wifi-ap-start-btn",
                    "Start",
                    WifiPopupHover::ApSubmit,
                    widget.hover == WifiPopupHover::ApSubmit,
                    palette.green,
                    WifiMsg::ApStart,
                ))
                .child(action_btn(
                    palette,
                    fonts,
                    "wifi-ap-cancel-btn",
                    "×",
                    WifiPopupHover::ApCancel,
                    widget.hover == WifiPopupHover::ApCancel,
                    palette.red,
                    WifiMsg::ToggleApConfig,
                )),
        )
        .into()
}

fn build_agent_prompt_block(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    label: &str,
    needs_username: bool,
) -> Element<WifiMsg> {
    let p_active = !needs_username || widget.ui.active_field == WifiPromptField::Passphrase;
    let pass_display = widget.ui.display_passphrase();
    let p_empty = pass_display.is_empty();

    let echo_hov = widget.hover == WifiPopupHover::PromptEcho;
    let echo_btn = stack()
        .key("wifi-prompt-echo")
        .size((px(22.0), px(22.0)))
        .fill(if echo_hov {
            palette.surface0
        } else {
            palette.crust
        })
        .border(
            px(1.0),
            if echo_hov {
                palette.accent
            } else {
                palette.surface1
            },
        )
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .cursor(CursorShape::Pointer)
        .on_hover(WifiMsg::PopupHover(WifiPopupHover::PromptEcho))
        .on_leave(WifiMsg::PopupLeave(WifiPopupHover::PromptEcho))
        .on_click(WifiMsg::PromptToggleEcho)
        .child(
            text(if widget.ui.show_passphrase {
                "\u{f070}"
            } else {
                "\u{f06e}"
            })
            .font(fonts.ui.clone())
            .font_size(px(10.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if widget.ui.show_passphrase {
                palette.accent
            } else {
                palette.subtext1
            })
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center),
        );

    column()
        .key("wifi-agent-prompt")
        .size((Length::Fill, Length::Auto))
        .gap(px(4.0))
        .child(
            text(label.to_owned())
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(palette.accent)
                .ellipsis()
                .max_lines(1),
        )
        .child_if(needs_username, || {
            let u_active = widget.ui.active_field == WifiPromptField::Username;
            let u_text = widget.ui.username_input.display_text();
            let u_empty = u_text.is_empty();
            row()
                .key("wifi-user-bar")
                .size((Length::Fill, px(WIFI_PROMPT_H)))
                .fill(palette.mantle)
                .border(
                    px(1.0),
                    if u_active {
                        palette.accent
                    } else {
                        palette.surface1
                    },
                )
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .shadow(sina_ui::popup_shell::input_inset_shadow())
                .outline(if u_active {
                    Outline::new(px(1.0), palette.accent.with_opacity(0.45)).offset(px(1.0))
                } else {
                    Outline::NONE
                })
                .transition_outline(sina_ui::popup_shell::focus_outline_transition())
                .padding((px(0.0), px(8.0)))
                .align(Align::Center)
                .child(build_panned_text_field(PannedTextFieldSpec {
                    display_text: if u_empty { "" } else { &u_text },
                    placeholder: "Username (Tab to switch)...",
                    font: fonts.ui.clone(),
                    font_size: 10.5,
                    text_color: palette.text,
                    placeholder_color: palette.overlay0,
                    caret_color: palette.accent,
                    inner_width: WIFI_POPUP_WIDTH - WIFI_PAD * 2.0 - 20.0,
                    height: 18.0,
                    cursor_x: widget.ui.prompt_cursor_x,
                    focused: u_active,
                }))
        })
        .child(
            row()
                .key("wifi-pass-bar")
                .size((Length::Fill, px(WIFI_PROMPT_H)))
                .fill(palette.mantle)
                .border(
                    px(1.0),
                    if p_active {
                        palette.accent
                    } else {
                        palette.surface1
                    },
                )
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .shadow(sina_ui::popup_shell::input_inset_shadow())
                .outline(if p_active {
                    Outline::new(px(1.0), palette.accent.with_opacity(0.45)).offset(px(1.0))
                } else {
                    Outline::NONE
                })
                .transition_outline(sina_ui::popup_shell::focus_outline_transition())
                .padding((px(0.0), px(8.0)))
                .gap(px(4.0))
                .align(Align::Center)
                .child(build_panned_text_field(PannedTextFieldSpec {
                    display_text: if p_empty { "" } else { &pass_display },
                    placeholder: "Passphrase...",
                    font: fonts.ui.clone(),
                    font_size: 10.5,
                    text_color: palette.text,
                    placeholder_color: palette.overlay0,
                    caret_color: palette.accent,
                    inner_width: WIFI_POPUP_WIDTH - WIFI_PAD * 2.0 - 118.0,
                    height: 18.0,
                    cursor_x: widget.ui.prompt_cursor_x,
                    focused: p_active,
                }))
                .child(echo_btn)
                .child(action_btn(
                    palette,
                    fonts,
                    "wifi-prompt-ok",
                    "OK",
                    WifiPopupHover::PromptSubmit,
                    widget.hover == WifiPopupHover::PromptSubmit,
                    palette.green,
                    WifiMsg::PromptSubmit,
                ))
                .child(action_btn(
                    palette,
                    fonts,
                    "wifi-prompt-cancel",
                    "×",
                    WifiPopupHover::PromptCancel,
                    widget.hover == WifiPopupHover::PromptCancel,
                    palette.red,
                    WifiMsg::PromptCancel,
                )),
        )
        .into()
}

fn build_hidden_ssid_bar(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<WifiMsg> {
    let ssid_text = widget.ui.hidden_ssid_input.display_text();
    let is_empty = ssid_text.is_empty();
    column()
        .key("wifi-hidden-block")
        .size((Length::Fill, Length::Auto))
        .gap(px(4.0))
        .child(
            text("Connect to Hidden Network")
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(palette.teal),
        )
        .child(
            row()
                .key("wifi-hidden-bar")
                .size((Length::Fill, px(WIFI_PROMPT_H)))
                .fill(palette.mantle)
                .border(px(1.0), palette.teal)
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .shadow(sina_ui::popup_shell::input_inset_shadow())
                .outline(Outline::new(px(1.0), palette.teal.with_opacity(0.45)).offset(px(1.0)))
                .transition_outline(sina_ui::popup_shell::focus_outline_transition())
                .padding((px(0.0), px(8.0)))
                .gap(px(4.0))
                .align(Align::Center)
                .child(build_panned_text_field(PannedTextFieldSpec {
                    display_text: if is_empty { "" } else { &ssid_text },
                    placeholder: "Hidden SSID...",
                    font: fonts.ui.clone(),
                    font_size: 10.5,
                    text_color: palette.text,
                    placeholder_color: palette.overlay0,
                    caret_color: palette.teal,
                    inner_width: WIFI_POPUP_WIDTH - WIFI_PAD * 2.0 - 100.0,
                    height: 18.0,
                    cursor_x: widget.ui.hidden_cursor_x,
                    focused: true,
                }))
                .child(action_btn(
                    palette,
                    fonts,
                    "wifi-hidden-submit",
                    "Join",
                    WifiPopupHover::HiddenSubmit,
                    widget.hover == WifiPopupHover::HiddenSubmit,
                    palette.green,
                    WifiMsg::HiddenSubmit,
                ))
                .child(action_btn(
                    palette,
                    fonts,
                    "wifi-hidden-cancel",
                    "×",
                    WifiPopupHover::HiddenCancel,
                    widget.hover == WifiPopupHover::HiddenCancel,
                    palette.red,
                    WifiMsg::ToggleHidden,
                )),
        )
        .into()
}

fn build_network_row(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    net: &WifiNetworkRow,
    idx: usize,
) -> Element<WifiMsg> {
    let hovered = widget.hover == WifiPopupHover::Network(idx);
    let pending = widget
        .ui
        .pending_ops
        .get(&net.network_path)
        .copied()
        .or_else(|| {
            if net.connected {
                widget.ui.pending_ops.get(&net.device_path).copied()
            } else {
                None
            }
        });

    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border_col = if pending.is_some() {
        palette.accent
    } else if net.connected {
        palette.green
    } else if net.known_path.is_some() {
        palette.surface1
    } else {
        palette.surface0
    };

    let ssid_text = marquee_slice(
        &net.ssid,
        cols_for_width(184.0, 11.0),
        widget.ui.marquee_tick,
    );
    let (status_text, status_col) = if let Some(op) = pending {
        (format!("{op}{}", widget.ui.pending_dots()), palette.accent)
    } else if net.connected {
        (format!("{}%", net.signal_pct), palette.green)
    } else if net.known_path.is_some() {
        (format!("Saved · {}%", net.signal_pct), palette.blue)
    } else {
        (
            format!("{} · {}%", net.security.short_label(), net.signal_pct),
            palette.subtext1,
        )
    };

    let path = net.network_path.clone();
    row()
        .key(("wifi-net", idx))
        .size((Length::Fill, px(WIFI_ROW_H)))
        .fill(bg)
        .border(px(1.0), border_col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(WifiMsg::PopupHover(WifiPopupHover::Network(idx)))
        .on_leave(WifiMsg::PopupLeave(WifiPopupHover::Network(idx)))
        .on_pointer_down(move |ev| {
            Some(WifiMsg::NetworkPointerDown {
                path: path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(WifiMsg::PopupScroll(sc)))
        .child(
            text(signal_icon(net.signal_pct))
                .font(fonts.ui.clone())
                .font_size(px(12.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if net.connected {
                    palette.green
                } else if net.known_path.is_some() {
                    palette.accent
                } else {
                    palette.subtext1
                }),
        )
        .child_if(net.security.is_secured(), || {
            text("\u{f023}")
                .font(fonts.ui.clone())
                .font_size(px(9.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(palette.overlay0)
        })
        .child(
            stack()
                .size((Length::Fill, px(16.0)))
                .clip(true)
                .flex(1.0)
                .child(
                    text(ssid_text)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(11.0))
                        .color(palette.text),
                ),
        )
        .when_some(net.band().short_label(), |r, band_lbl| {
            let bcol = band_accent(palette, net.band());
            r.child(
                row()
                    .size(Size::auto())
                    .padding((px(1.0), px(4.0)))
                    .fill(bcol.with_opacity(0.14))
                    .border(px(1.0), bcol.with_opacity(0.6))
                    .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                    .child(
                        text(band_lbl)
                            .font(fonts.mono.clone())
                            .font_size(px(8.0))
                            .color(bcol),
                    ),
            )
        })
        .child(
            text(status_text)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(status_col),
        )
        .into()
}

fn build_network_menu(
    widget: &WifiWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    net: &WifiNetworkRow,
    idx: usize,
) -> Element<WifiMsg> {
    let name_text = marquee_slice(&net.ssid, 10, widget.ui.marquee_tick);
    let toggle_path = net.network_path.clone();
    let border_col = if net.connected {
        palette.green
    } else {
        palette.surface1
    };
    let (conn_label, conn_accent, conn_action) = if net.connected {
        ("Disconnect", palette.red, WifiMenuAction::Disconnect)
    } else {
        ("Connect", palette.green, WifiMenuAction::Connect)
    };

    row()
        .key(("wifi-net-menu", idx))
        .size((Length::Fill, px(WIFI_ROW_H)))
        .fill(palette.mantle)
        .border(px(1.0), border_col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .on_hover(WifiMsg::PopupHover(WifiPopupHover::Network(idx)))
        .on_leave(WifiMsg::PopupLeave(WifiPopupHover::Network(idx)))
        .on_pointer_down(move |ev| {
            (ev.button == Some(MouseButton::Right)).then(|| WifiMsg::NetworkPointerDown {
                path: toggle_path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(WifiMsg::PopupScroll(sc)))
        .child(
            stack()
                .size((Length::Fill, px(16.0)))
                .clip(true)
                .flex(1.0)
                .child(
                    text(name_text)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(10.5))
                        .color(palette.text),
                ),
        )
        .child(action_btn(
            palette,
            fonts,
            "wifi-menu-connect",
            conn_label,
            WifiPopupHover::MenuConnect,
            widget.hover == WifiPopupHover::MenuConnect,
            conn_accent,
            WifiMsg::NetworkMenuAction {
                path: net.network_path.clone(),
                action: conn_action,
            },
        ))
        .when(net.known_path.is_some(), |r| {
            r.child_if(net.backend == PrimaryWifiBackend::Iwd, || {
                action_btn(
                    palette,
                    fonts,
                    "wifi-menu-auto",
                    if net.auto_connect { "Auto*" } else { "Auto" },
                    WifiPopupHover::MenuAutoConnect,
                    widget.hover == WifiPopupHover::MenuAutoConnect,
                    if net.auto_connect {
                        palette.teal
                    } else {
                        palette.subtext1
                    },
                    WifiMsg::NetworkMenuAction {
                        path: net.network_path.clone(),
                        action: WifiMenuAction::ToggleAutoConnect,
                    },
                )
            })
            .child(action_btn(
                palette,
                fonts,
                "wifi-menu-forget",
                "Forget",
                WifiPopupHover::MenuForget,
                widget.hover == WifiPopupHover::MenuForget,
                palette.red,
                WifiMsg::NetworkMenuAction {
                    path: net.network_path.clone(),
                    action: WifiMenuAction::Forget,
                },
            ))
        })
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "Header toggle button builder passes palette, fonts, hover state, active state, accent, and click msg"
)]
fn header_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: WifiPopupHover,
    hovered: bool,
    active: bool,
    accent: Color,
    msg: WifiMsg,
) -> Element<WifiMsg> {
    let fill = if hovered || active {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if active || hovered {
        accent
    } else {
        palette.surface1
    };
    let fg = if active || hovered {
        accent
    } else {
        palette.subtext1
    };
    stack()
        .key(key)
        .size((Length::Auto, px(22.0)))
        .fill(fill)
        .border(px(1.0), border)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(7.0)))
        .cursor(CursorShape::Pointer)
        .on_hover(WifiMsg::PopupHover(target))
        .on_leave(WifiMsg::PopupLeave(target))
        .on_click(msg)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(fg)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "Compact action button builder passes palette, fonts, hover state, accent, and click msg"
)]
fn action_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: WifiPopupHover,
    hovered: bool,
    accent: Color,
    msg: WifiMsg,
) -> Element<WifiMsg> {
    stack()
        .key(key)
        .size((Length::Auto, px(22.0)))
        .fill(if hovered {
            palette.surface0
        } else {
            palette.crust
        })
        .border(px(1.0), if hovered { accent } else { palette.surface1 })
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(6.0)))
        .cursor(CursorShape::Pointer)
        .on_hover(WifiMsg::PopupHover(target))
        .on_leave(WifiMsg::PopupLeave(target))
        .on_click(msg)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(if hovered { accent } else { palette.text })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}
