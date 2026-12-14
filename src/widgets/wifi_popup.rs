//! Sharp `0px` Catppuccin Mocha Wi-Fi Management Popup (`net.connman.iwd`) matching the exact
//! geometry and styling grammar of `bluetooth_popup.rs` and `disk_popup.rs`.

use waywi::dbus::IwdDeviceMode;
use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::app::wifi::{
    WifiApField, WifiDeviceSummary, WifiMenuAction, WifiNetworkRow, WifiPromptField, WifiUiState,
    signal_icon,
};
use crate::theme::{
    BLUE, CRUST, GREEN, MANTLE, MAUVE, OVERLAY0, PEACH, POPUP_TOP_MARGIN, RED, SUBTEXT1, SURFACE0,
    SURFACE1, TEAL, TEXT, font_ui, font_ui_bold, font_ui_semibold,
};
use crate::widgets::popup_shell::{PopupShellSpec, build_popup_surface};
use crate::widgets::text::marquee_slice;

pub const WIFI_POPUP_WIDTH: f32 = 326.0;
const WIFI_HEADER_H: f32 = 32.0;
const WIFI_PROMPT_H: f32 = 34.0;
const WIFI_ROW_H: f32 = 38.0;
const WIFI_ROW_GAP: f32 = 4.0;
const WIFI_PAD: f32 = 10.0;
const WIFI_VISIBLE_ROWS: usize = 6;

pub fn build_wifi_popup_surface(state: &State) -> Surface<Msg> {
    let dev = WifiUiState::primary_device(&state.iwd);
    let rows = WifiUiState::network_rows(&state.iwd);

    let start = state
        .wifi_ui
        .scroll_index
        .min(rows.len().saturating_sub(1));
    let shown: Vec<&WifiNetworkRow> = rows.iter().skip(start).take(WIFI_VISIBLE_ROWS).collect();

    let list_h = if shown.is_empty() {
        44.0
    } else {
        let n = shown.len();
        (n as f32) * WIFI_ROW_H + (n.saturating_sub(1) as f32) * WIFI_ROW_GAP
    };

    let has_prompt = state.wifi_ui.pending_prompt.is_some();
    let has_hidden = state.wifi_ui.hidden_ssid_mode && !has_prompt;
    let has_ap_form = state.wifi_ui.ap_config_mode && !has_prompt && !has_hidden;
    let has_ap_active = dev
        .as_ref()
        .is_some_and(|d| d.ap_started || d.mode == IwdDeviceMode::Ap);
    let prompt_rows = if has_prompt {
        let needs_user = state
            .wifi_ui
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
    let err_h = if state.wifi_ui.last_error.is_some() {
        24.0
    } else {
        0.0
    };

    let mut sections_gap = 6.0;
    if ap_banner_h > 0.0 {
        sections_gap += 6.0;
    }
    if prompt_h > 0.0 {
        sections_gap += 6.0;
    }
    if err_h > 0.0 {
        sections_gap += 6.0;
    }
    let full_h =
        WIFI_PAD * 2.0 + 2.0 + WIFI_HEADER_H + ap_banner_h + prompt_h + err_h + list_h + sections_gap;

    let mut card = column()
        .key("wifi-popup-card")
        .size((WIFI_POPUP_WIDTH.logical_px(), full_h.logical_px()))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .padding(WIFI_PAD.logical_px())
        .gap(6.logical_px())
        .child(build_header(state, dev.as_ref(), rows.len()));

    if let Some(d) = dev
        .as_ref()
        .filter(|d| d.ap_started || d.mode == IwdDeviceMode::Ap)
    {
        card = card.child(build_ap_active_card(state, d));
    }

    if let Some(prompt) = state.wifi_ui.pending_prompt.as_ref() {
        card = card.child(build_agent_prompt_block(state, &prompt.label, prompt.needs_username));
    } else if has_hidden {
        card = card.child(build_hidden_ssid_bar(state));
    } else if has_ap_form {
        card = card.child(build_ap_config_block(state));
    }

    if let Some(ref err) = state.wifi_ui.last_error {
        card = card.child(
            row()
                .key("wifi-err-banner")
                .size((Length::Fill, 24.logical_px()))
                .fill(MANTLE)
                .border(1.logical_px(), RED)
                .padding((0.logical_px(), 8.logical_px()))
                .align(Align::Center)
                .child(
                    Text::new(err.clone())
                        .font(font_ui())
                        .font_size(10.logical_px())
                        .color(RED)
                        .ellipsis()
                        .max_lines(1),
                ),
        );
    }

    let mut list_col = column()
        .size((Length::Fill, list_h.logical_px()))
        .gap(WIFI_ROW_GAP.logical_px())
        .on_scroll(|sc| Some(Msg::WifiPopupScroll(sc)));

    if shown.is_empty() {
        let empty_msg = if dev.is_none() {
            if state.net_stack.iwd_running {
                "No Wi-Fi device"
            } else {
                "iwd inactive"
            }
        } else if dev.as_ref().is_some_and(|d| !d.powered) {
            "Wi-Fi off"
        } else if dev.as_ref().is_some_and(|d| d.mode == IwdDeviceMode::Ap) {
            "AP mode active"
        } else {
            "No networks"
        };
        list_col = list_col.child(
            row()
                .size((Length::Fill, 44.logical_px()))
                .padding((0.logical_px(), 8.logical_px()))
                .align(Align::Center)
                .clip(true)
                .child(
                    Text::new(empty_msg)
                        .font(font_ui())
                        .font_size(10.5.logical_px())
                        .color(OVERLAY0)
                        .ellipsis()
                        .max_lines(1),
                ),
        );
    } else {
        for (i, net) in shown.iter().enumerate() {
            let idx = start + i;
            let row_el = if state.wifi_ui.menu_path.as_deref() == Some(net.network_path.as_str()) {
                build_network_menu(state, net, idx)
            } else {
                build_network_row(state, net, idx)
            };
            list_col = list_col.child(row_el);
        }
    }

    let card_el = card.child(list_col).into();
    let mut surface = build_popup_surface(
        state,
        PopupShellSpec::new(
            "bar-wifi-popup",
            "wifi-popup-box",
            "wifi-popup-backdrop",
            Msg::CloseWifiPopup,
        )
        .left_x(state.wifi_ui.popup_left_x)
        .top_margin(POPUP_TOP_MARGIN)
        .size(WIFI_POPUP_WIDTH, full_h)
        .progress(state.wifi_ui.popup_progress())
        .keyboard(if state.wifi_ui.needs_exclusive_keyboard() {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        }),
        card_el,
    )
    .on_key(|kev| Some(Msg::WifiInputKey(kev)));

    if state.wifi_ui.needs_exclusive_keyboard() {
        let active_input = if state.wifi_ui.pending_prompt.is_some() {
            match state.wifi_ui.active_field {
                WifiPromptField::Username => &state.wifi_ui.username_input,
                WifiPromptField::Passphrase => &state.wifi_ui.passphrase_input,
            }
        } else if state.wifi_ui.hidden_ssid_mode {
            &state.wifi_ui.hidden_ssid_input
        } else {
            match state.wifi_ui.ap_active_field {
                WifiApField::Ssid => &state.wifi_ui.ap_ssid_input,
                WifiApField::Passphrase => &state.wifi_ui.ap_pass_input,
            }
        };
        let ime_cfg = ImeConfig::enabled().from_text_input(active_input);
        surface = surface.ime(ime_cfg).on_ime(|ev| Some(Msg::WifiInputIme(ev)));
    }
    surface
}

fn build_header(
    state: &State,
    dev: Option<&WifiDeviceSummary>,
    net_count: usize,
) -> Element<Msg> {
    let powered = dev.is_some_and(|d| d.powered);
    let scanning = dev.is_some_and(|d| d.scanning)
        || dev.is_some_and(|d| {
            state
                .wifi_ui
                .pending_ops
                .get(&d.device_path)
                .is_some_and(|op| *op == "scanning")
        });
    let show_ap = dev.is_some_and(|d| d.ap_supported || d.mode == IwdDeviceMode::Ap);
    let ap_active = dev.is_some_and(|d| d.ap_started || d.mode == IwdDeviceMode::Ap);

    let title = if let Some(d) = dev {
        format!("\u{f1eb} {} ({net_count})", d.name)
    } else {
        String::from("\u{f1eb} Wi-Fi")
    };

    let mut controls = row()
        .size(Size::auto())
        .gap(4.logical_px())
        .align(Align::Center)
        .child(header_btn(
            "wifi-power-btn",
            if powered { "On" } else { "Off" },
            HoverTarget::WifiPower,
            state.hovered == HoverTarget::WifiPower,
            powered,
            GREEN,
            Msg::WifiTogglePower,
        ))
        .child(header_btn(
            "wifi-scan-btn",
            if scanning { "Scan…" } else { "Scan" },
            HoverTarget::WifiScan,
            state.hovered == HoverTarget::WifiScan,
            scanning,
            BLUE,
            Msg::WifiScan,
        ));

    if show_ap {
        controls = controls.child(header_btn(
            "wifi-ap-btn",
            if ap_active { "AP*" } else { "AP" },
            HoverTarget::WifiApToggle,
            state.hovered == HoverTarget::WifiApToggle,
            ap_active || state.wifi_ui.ap_config_mode,
            if ap_active { PEACH } else { MAUVE },
            Msg::WifiToggleApConfig,
        ));
    }

    controls = controls.child(header_btn(
        "wifi-hidden-btn",
        "Hid",
        HoverTarget::WifiHiddenToggle,
        state.hovered == HoverTarget::WifiHiddenToggle,
        state.wifi_ui.hidden_ssid_mode,
        TEAL,
        Msg::WifiToggleHidden,
    ));

    row()
        .size((Length::Fill, WIFI_HEADER_H.logical_px()))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            Text::new(title)
                .font(font_ui_bold())
                .font_size(12.logical_px())
                .color(MAUVE),
        )
        .child(controls)
        .into()
}

fn build_ap_active_card(state: &State, dev: &WifiDeviceSummary) -> Element<Msg> {
    let raw_ssid = dev.ap_ssid.as_deref().unwrap_or("Hotspot");
    let ssid_text = marquee_slice(raw_ssid, 18, state.wifi_ui.marquee_tick);
    let sub_str = if !dev.ap_started {
        String::from("AP · Starting…")
    } else {
        let band = dev
            .ap_freq_mhz
            .map(|mhz| format!("{:.1} GHz", mhz as f32 / 1000.0))
            .unwrap_or_else(|| String::from("AP"));
        if dev.ap_has_clients {
            format!("{band} · Connected")
        } else {
            format!("{band} · Ready")
        }
    };

    row()
        .key("wifi-ap-active-card")
        .size((Length::Fill, 42.logical_px()))
        .fill(MANTLE)
        .border_sides(BorderSides::per_side(
            Border::new(1.logical_px(), SURFACE1),
            Border::new(1.logical_px(), SURFACE1),
            Border::new(1.logical_px(), SURFACE1),
            Border::new(2.logical_px(), PEACH),
        ))
        .padding((0.logical_px(), 10.logical_px()))
        .gap(8.logical_px())
        .align(Align::Center)
        .clip(true)
        .child(
            Text::new("\u{f1eb}")
                .font(font_ui())
                .font_size(11.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(PEACH),
        )
        .child(
            column()
                .size((Length::Fill, 28.logical_px()))
                .gap(1.logical_px())
                .justify(Justify::Center)
                .clip(true)
                .flex(1.0)
                .child(
                    Text::new(ssid_text)
                        .font(font_ui_semibold())
                        .font_size(10.5.logical_px())
                        .color(TEXT)
                        .ellipsis()
                        .max_lines(1),
                )
                .child(
                    Text::new(sub_str)
                        .font(font_ui())
                        .font_size(9.logical_px())
                        .color(PEACH)
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .child(action_btn(
            "wifi-ap-stop-btn",
            "Stop",
            HoverTarget::WifiApStop,
            state.hovered == HoverTarget::WifiApStop,
            RED,
            Msg::WifiApStop,
        ))
        .into()
}

fn build_ap_config_block(state: &State) -> Element<Msg> {
    let ssid_active = state.wifi_ui.ap_active_field == WifiApField::Ssid;
    let pass_active = state.wifi_ui.ap_active_field == WifiApField::Passphrase;
    let ssid_text = state.wifi_ui.ap_ssid_input.display_text().to_owned();
    let ssid_empty = ssid_text.is_empty();
    let pass_display = state.wifi_ui.display_ap_passphrase();
    let pass_empty = pass_display.is_empty();

    let echo_hov = state.hovered == HoverTarget::WifiApEcho;
    let echo_btn = stack()
        .key("wifi-ap-echo")
        .size((22.logical_px(), 22.logical_px()))
        .fill(if echo_hov { SURFACE0 } else { CRUST })
        .border(1.logical_px(), if echo_hov { PEACH } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::WifiApEcho))
        .on_leave(Msg::Leave(HoverTarget::WifiApEcho))
        .on_click(Msg::WifiApToggleEcho)
        .child(
            Text::new(if state.wifi_ui.ap_show_pass {
                "\u{f070}"
            } else {
                "\u{f06e}"
            })
            .font(font_ui())
            .font_size(10.logical_px())
            .bounds_mode(TextBoundsMode::Optical)
            .color(if state.wifi_ui.ap_show_pass {
                PEACH
            } else {
                SUBTEXT1
            })
            .position(Position::relative_to_parent(50.percent(), 50.percent()))
            .anchor(ElementAnchor::Center),
        );

    column()
        .key("wifi-ap-config-block")
        .size((Length::Fill, Length::Auto))
        .gap(4.logical_px())
        .child(
            Text::new("Hotspot (WPA2)")
                .font(font_ui_semibold())
                .font_size(10.logical_px())
                .color(PEACH),
        )
        .child(
            row()
                .key("wifi-ap-ssid-bar")
                .size((Length::Fill, WIFI_PROMPT_H.logical_px()))
                .fill(MANTLE)
                .border(1.logical_px(), if ssid_active { PEACH } else { SURFACE1 })
                .padding((0.logical_px(), 8.logical_px()))
                .align(Align::Center)
                .clip(true)
                .cursor(CursorShape::Text)
                .on_click(Msg::WifiApFocusField(WifiApField::Ssid))
                .child(
                    Text::new(if ssid_empty {
                        String::from("SSID...")
                    } else {
                        ssid_text
                    })
                    .font(font_ui())
                    .font_size(10.5.logical_px())
                    .color(if ssid_empty { OVERLAY0 } else { TEXT })
                    .ellipsis()
                    .max_lines(1),
                ),
        )
        .child(
            row()
                .key("wifi-ap-pass-bar")
                .size((Length::Fill, WIFI_PROMPT_H.logical_px()))
                .fill(MANTLE)
                .border(1.logical_px(), if pass_active { PEACH } else { SURFACE1 })
                .padding((0.logical_px(), 8.logical_px()))
                .gap(4.logical_px())
                .align(Align::Center)
                .clip(true)
                .cursor(CursorShape::Text)
                .on_click(Msg::WifiApFocusField(WifiApField::Passphrase))
                .child(
                    stack()
                        .size((Length::Fill, 18.logical_px()))
                        .clip(true)
                        .flex(1.0)
                        .child(
                            Text::new(if pass_empty {
                                String::from("Passphrase (8+)...")
                            } else {
                                pass_display
                            })
                            .font(font_ui())
                            .font_size(10.5.logical_px())
                            .color(if pass_empty { OVERLAY0 } else { TEXT })
                            .ellipsis()
                            .max_lines(1),
                        ),
                )
                .child(echo_btn)
                .child(action_btn(
                    "wifi-ap-start-btn",
                    "Start",
                    HoverTarget::WifiApSubmit,
                    state.hovered == HoverTarget::WifiApSubmit,
                    GREEN,
                    Msg::WifiApStart,
                ))
                .child(action_btn(
                    "wifi-ap-cancel-btn",
                    "×",
                    HoverTarget::WifiPromptCancel,
                    state.hovered == HoverTarget::WifiPromptCancel,
                    RED,
                    Msg::WifiToggleApConfig,
                )),
        )
        .into()
}

fn build_agent_prompt_block(state: &State, label: &str, needs_username: bool) -> Element<Msg> {
    let mut col = column()
        .key("wifi-agent-prompt")
        .size((Length::Fill, Length::Auto))
        .gap(4.logical_px())
        .child(
            Text::new(label.to_owned())
                .font(font_ui_semibold())
                .font_size(10.logical_px())
                .color(MAUVE)
                .ellipsis()
                .max_lines(1),
        );

    if needs_username {
        let u_active = state.wifi_ui.active_field == WifiPromptField::Username;
        let u_text = state.wifi_ui.username_input.display_text().to_owned();
        let u_empty = u_text.is_empty();
        col = col.child(
            row()
                .key("wifi-user-bar")
                .size((Length::Fill, WIFI_PROMPT_H.logical_px()))
                .fill(MANTLE)
                .border(1.logical_px(), if u_active { MAUVE } else { SURFACE1 })
                .padding((0.logical_px(), 8.logical_px()))
                .align(Align::Center)
                .child(
                    Text::new(if u_empty {
                        String::from("Username (Tab to switch)...")
                    } else {
                        u_text
                    })
                    .font(font_ui())
                    .font_size(10.5.logical_px())
                    .color(if u_empty { OVERLAY0 } else { TEXT }),
                ),
        );
    }

    let p_active = !needs_username || state.wifi_ui.active_field == WifiPromptField::Passphrase;
    let pass_display = state.wifi_ui.display_passphrase();
    let p_empty = pass_display.is_empty();

    let echo_hov = state.hovered == HoverTarget::WifiPromptEcho;
    let echo_btn = stack()
        .key("wifi-prompt-echo")
        .size((22.logical_px(), 22.logical_px()))
        .fill(if echo_hov { SURFACE0 } else { CRUST })
        .border(1.logical_px(), if echo_hov { MAUVE } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::WifiPromptEcho))
        .on_leave(Msg::Leave(HoverTarget::WifiPromptEcho))
        .on_click(Msg::WifiPromptToggleEcho)
        .child(
            Text::new(if state.wifi_ui.show_passphrase {
                "\u{f070}"
            } else {
                "\u{f06e}"
            })
            .font(font_ui())
            .font_size(10.logical_px())
            .bounds_mode(TextBoundsMode::Optical)
            .color(if state.wifi_ui.show_passphrase {
                MAUVE
            } else {
                SUBTEXT1
            })
            .position(Position::relative_to_parent(50.percent(), 50.percent()))
            .anchor(ElementAnchor::Center),
        );

    col.child(
        row()
            .key("wifi-pass-bar")
            .size((Length::Fill, WIFI_PROMPT_H.logical_px()))
            .fill(MANTLE)
            .border(1.logical_px(), if p_active { MAUVE } else { SURFACE1 })
            .padding((0.logical_px(), 8.logical_px()))
            .gap(4.logical_px())
            .align(Align::Center)
            .child(
                stack()
                    .size((Length::Fill, 18.logical_px()))
                    .clip(true)
                    .flex(1.0)
                    .child(
                        Text::new(if p_empty {
                            String::from("Passphrase...")
                        } else {
                            pass_display
                        })
                        .font(font_ui())
                        .font_size(10.5.logical_px())
                        .color(if p_empty { OVERLAY0 } else { TEXT }),
                    ),
            )
            .child(echo_btn)
            .child(action_btn(
                "wifi-prompt-ok",
                "OK",
                HoverTarget::WifiPromptSubmit,
                state.hovered == HoverTarget::WifiPromptSubmit,
                GREEN,
                Msg::WifiPromptSubmit,
            ))
            .child(action_btn(
                "wifi-prompt-cancel",
                "×",
                HoverTarget::WifiPromptCancel,
                state.hovered == HoverTarget::WifiPromptCancel,
                RED,
                Msg::WifiPromptCancel,
            )),
    )
    .into()
}

fn build_hidden_ssid_bar(state: &State) -> Element<Msg> {
    let text = state.wifi_ui.hidden_ssid_input.display_text().to_owned();
    let is_empty = text.is_empty();
    column()
        .key("wifi-hidden-block")
        .size((Length::Fill, Length::Auto))
        .gap(4.logical_px())
        .child(
            Text::new("Connect to Hidden Network")
                .font(font_ui_semibold())
                .font_size(10.logical_px())
                .color(TEAL),
        )
        .child(
            row()
                .key("wifi-hidden-bar")
                .size((Length::Fill, WIFI_PROMPT_H.logical_px()))
                .fill(MANTLE)
                .border(1.logical_px(), TEAL)
                .padding((0.logical_px(), 8.logical_px()))
                .gap(4.logical_px())
                .align(Align::Center)
                .child(
                    stack()
                        .size((Length::Fill, 18.logical_px()))
                        .clip(true)
                        .flex(1.0)
                        .child(
                            Text::new(if is_empty {
                                String::from("Hidden SSID...")
                            } else {
                                text
                            })
                            .font(font_ui())
                            .font_size(10.5.logical_px())
                            .color(if is_empty { OVERLAY0 } else { TEXT }),
                        ),
                )
                .child(action_btn(
                    "wifi-hidden-submit",
                    "Join",
                    HoverTarget::WifiPromptSubmit,
                    state.hovered == HoverTarget::WifiPromptSubmit,
                    GREEN,
                    Msg::WifiHiddenSubmit,
                ))
                .child(action_btn(
                    "wifi-hidden-cancel",
                    "×",
                    HoverTarget::WifiPromptCancel,
                    state.hovered == HoverTarget::WifiPromptCancel,
                    RED,
                    Msg::WifiToggleHidden,
                )),
        )
        .into()
}

fn build_network_row(state: &State, net: &WifiNetworkRow, idx: usize) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::WifiNetwork(idx);
    let pending = state
        .wifi_ui
        .pending_ops
        .get(&net.network_path)
        .copied()
        .or_else(|| {
            if net.connected {
                state.wifi_ui.pending_ops.get(&net.device_path).copied()
            } else {
                None
            }
        });

    let bg = if hovered { SURFACE0 } else { MANTLE };
    let border_col = if pending.is_some() {
        MAUVE
    } else if net.connected {
        GREEN
    } else if net.known_path.is_some() {
        SURFACE1
    } else {
        SURFACE0
    };

    let ssid_text = marquee_slice(&net.ssid, 20, state.wifi_ui.marquee_tick);
    let (status_text, status_col) = if let Some(op) = pending {
        (format!("{op}{}", state.wifi_ui.pending_dots()), MAUVE)
    } else if net.connected {
        (format!("{}%", net.signal_pct), GREEN)
    } else if net.known_path.is_some() {
        (format!("Saved · {}%", net.signal_pct), BLUE)
    } else {
        (
            format!("{} · {}%", net.security.short_label(), net.signal_pct),
            SUBTEXT1,
        )
    };

    let path = net.network_path.clone();
    let mut r = row()
        .key(("wifi-net", idx))
        .size((Length::Fill, WIFI_ROW_H.logical_px()))
        .fill(bg)
        .border(1.logical_px(), border_col)
        .padding((0.logical_px(), 10.logical_px()))
        .gap(8.logical_px())
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::WifiNetwork(idx)))
        .on_leave(Msg::Leave(HoverTarget::WifiNetwork(idx)))
        .on_pointer_down(move |ev| {
            Some(Msg::WifiNetworkPointerDown {
                path: path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(Msg::WifiPopupScroll(sc)))
        .child(
            Text::new(signal_icon(net.signal_pct))
                .font(font_ui())
                .font_size(12.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(if net.connected {
                    GREEN
                } else if net.known_path.is_some() {
                    MAUVE
                } else {
                    SUBTEXT1
                }),
        );

    if net.security.is_secured() {
        r = r.child(
            Text::new("\u{f023}")
                .font(font_ui())
                .font_size(9.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(OVERLAY0),
        );
    }

    r.child(
        stack()
            .size((Length::Fill, 16.logical_px()))
            .clip(true)
            .flex(1.0)
            .child(
                Text::new(ssid_text)
                    .font(font_ui_semibold())
                    .font_size(11.logical_px())
                    .color(TEXT),
            ),
    )
    .child(
        Text::new(status_text)
            .font(font_ui_semibold())
            .font_size(9.5.logical_px())
            .color(status_col),
    )
    .into()
}

fn build_network_menu(state: &State, net: &WifiNetworkRow, idx: usize) -> Element<Msg> {
    let name_text = marquee_slice(&net.ssid, 10, state.wifi_ui.marquee_tick);
    let toggle_path = net.network_path.clone();
    let border_col = if net.connected { GREEN } else { SURFACE1 };

    let mut menu_row = row()
        .key(("wifi-net-menu", idx))
        .size((Length::Fill, WIFI_ROW_H.logical_px()))
        .fill(MANTLE)
        .border(1.logical_px(), border_col)
        .padding((0.logical_px(), 8.logical_px()))
        .gap(4.logical_px())
        .align(Align::Center)
        .on_hover(Msg::Hover(HoverTarget::WifiNetwork(idx)))
        .on_leave(Msg::Leave(HoverTarget::WifiNetwork(idx)))
        .on_pointer_down(move |ev| {
            (ev.button == Some(MouseButton::Right)).then(|| Msg::WifiNetworkPointerDown {
                path: toggle_path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(Msg::WifiPopupScroll(sc)))
        .child(
            stack()
                .size((Length::Fill, 16.logical_px()))
                .clip(true)
                .flex(1.0)
                .child(
                    Text::new(name_text)
                        .font(font_ui_semibold())
                        .font_size(10.5.logical_px())
                        .color(TEXT),
                ),
        );

    let (conn_label, conn_accent, conn_action) = if net.connected {
        ("Disconnect", RED, WifiMenuAction::Disconnect)
    } else {
        ("Connect", GREEN, WifiMenuAction::Connect)
    };
    menu_row = menu_row.child(action_btn(
        "wifi-menu-connect",
        conn_label,
        HoverTarget::WifiMenuConnect,
        state.hovered == HoverTarget::WifiMenuConnect,
        conn_accent,
        Msg::WifiNetworkMenuAction {
            path: net.network_path.clone(),
            action: conn_action,
        },
    ));

    if net.known_path.is_some() {
        menu_row = menu_row
            .child(action_btn(
                "wifi-menu-auto",
                if net.auto_connect { "Auto*" } else { "Auto" },
                HoverTarget::WifiMenuAutoConnect,
                state.hovered == HoverTarget::WifiMenuAutoConnect,
                if net.auto_connect { TEAL } else { SUBTEXT1 },
                Msg::WifiNetworkMenuAction {
                    path: net.network_path.clone(),
                    action: WifiMenuAction::ToggleAutoConnect,
                },
            ))
            .child(action_btn(
                "wifi-menu-forget",
                "Forget",
                HoverTarget::WifiMenuForget,
                state.hovered == HoverTarget::WifiMenuForget,
                RED,
                Msg::WifiNetworkMenuAction {
                    path: net.network_path.clone(),
                    action: WifiMenuAction::Forget,
                },
            ));
    }

    menu_row.into()
}

fn header_btn(
    key: &'static str,
    label: &'static str,
    target: HoverTarget,
    hovered: bool,
    active: bool,
    accent: Color,
    msg: Msg,
) -> Element<Msg> {
    let fill = if hovered || active { SURFACE0 } else { MANTLE };
    let border = if active || hovered { accent } else { SURFACE1 };
    let fg = if active || hovered { accent } else { SUBTEXT1 };
    stack()
        .key(key)
        .size((Length::Auto, 22.logical_px()))
        .fill(fill)
        .border(1.logical_px(), border)
        .padding((0.logical_px(), 7.logical_px()))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(msg)
        .child(
            Text::new(label)
                .font(font_ui_semibold())
                .font_size(9.5.logical_px())
                .color(fg)
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn action_btn(
    key: &'static str,
    label: &'static str,
    target: HoverTarget,
    hovered: bool,
    accent: Color,
    msg: Msg,
) -> Element<Msg> {
    stack()
        .key(key)
        .size((Length::Auto, 22.logical_px()))
        .fill(if hovered { SURFACE0 } else { CRUST })
        .border(1.logical_px(), if hovered { accent } else { SURFACE1 })
        .padding((0.logical_px(), 6.logical_px()))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(msg)
        .child(
            Text::new(label)
                .font(font_ui_semibold())
                .font_size(9.5.logical_px())
                .color(if hovered { accent } else { TEXT })
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center),
        )
        .into()
}
