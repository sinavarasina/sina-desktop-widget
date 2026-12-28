//! Minimalist theme-aware Bluetooth Management Popup overlay on the right side of the screen.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::text::marquee_slice;
use sina_ui::theme::{BAR_HEIGHT, NOTIF_CENTER_TOP_MARGIN};
use waywi::dbus::BluetoothDevice;
use waywi::prelude::*;

use crate::state::BtDeviceMenuAction;
use crate::{BluetoothMsg, BluetoothWidget, BtPopupHover};

pub const BT_POPUP_WIDTH: f32 = 310.0;
const BT_HEADER_HEIGHT: f32 = 34.0;
const BT_ROW_HEIGHT: f32 = 38.0;
const BT_ROW_GAP: f32 = 4.0;

pub(crate) fn build_bluetooth_popup_surface(
    widget: &BluetoothWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<BluetoothMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let ease = widget.ui.popup_progress();

    let fallback_left = (env.viewport.bar_width - BT_POPUP_WIDTH - 68.0).max(8.0);
    let raw_left = if widget.ui.popup_left_x > 0.0 {
        widget.ui.popup_left_x
    } else {
        fallback_left
    };
    let left_x = raw_left.clamp(
        8.0,
        (env.viewport.bar_width - BT_POPUP_WIDTH - 8.0).max(8.0),
    );

    let max_total_height = (env.viewport.screen_height - NOTIF_CENTER_TOP_MARGIN - 16.0).max(200.0);
    let max_body_height = (max_total_height - BT_HEADER_HEIGHT - 44.0).max(120.0);
    let visible_slots = (((max_body_height - 12.0 + BT_ROW_GAP) / (BT_ROW_HEIGHT + BT_ROW_GAP))
        .floor() as usize)
        .max(1);

    let mut sorted_devs: Vec<&BluetoothDevice> = env.snapshots.bluetooth.devices.iter().collect();
    sorted_devs.sort_by_key(|d| (!d.connected, !d.paired, d.alias.as_str()));

    let start = widget.ui.scroll_index.min(sorted_devs.len());
    let shown_devs: Vec<&BluetoothDevice> = sorted_devs
        .into_iter()
        .skip(start)
        .take(visible_slots)
        .collect();

    let body_height = if shown_devs.is_empty() {
        48.0
    } else {
        let count = shown_devs.len();
        let gaps = count.saturating_sub(1) as f32 * BT_ROW_GAP;
        ((count as f32) * BT_ROW_HEIGHT + gaps + 14.0).min(max_body_height)
    };

    let list_col = column()
        .size((Length::Fill, px(body_height)))
        .gap(px(BT_ROW_GAP))
        .padding(px(6.0))
        .clip(true)
        .on_scroll(|sc| Some(BluetoothMsg::PopupScroll(sc)))
        .apply(|col| {
            if shown_devs.is_empty() {
                col.child(
                    row()
                        .size((Length::Fill, px(36.0)))
                        .padding((px(0.0), px(8.0)))
                        .align(Align::Center)
                        .child(
                            text("No devices")
                                .font(fonts.ui.clone())
                                .font_size(px(11.0))
                                .color(palette.overlay0),
                        ),
                )
            } else {
                col.children(shown_devs.iter().enumerate().map(|(idx, dev)| {
                    if widget.ui.menu_path.as_deref() == Some(dev.object_path.as_str()) {
                        build_device_menu(widget, palette, fonts, dev, start + idx)
                    } else {
                        build_device_row(widget, palette, fonts, dev, start + idx)
                    }
                }))
            }
        });

    let prompt_height = if widget.ui.pending_prompt.is_some() {
        34.0
    } else {
        0.0
    };
    let err_height = if widget.ui.last_error.is_some() {
        22.0
    } else {
        0.0
    };
    let full_height = BT_HEADER_HEIGHT + 1.0 + prompt_height + err_height + body_height;
    let animated_h = (full_height * (0.28 + 0.72 * ease)).max(1.0);
    let radii = env.radii();
    let animated_y = (BAR_HEIGHT - 6.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);
    let scale_val = 0.975 + 0.025 * ease;

    let box_col = column()
        .size((px(BT_POPUP_WIDTH), px(full_height)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .child(build_header(widget, env))
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(palette.surface1),
        )
        .when_some(widget.ui.pending_prompt.as_ref(), |col, prompt| {
            col.child(build_prompt_banner(
                palette,
                fonts,
                prompt.request_id,
                &prompt.label,
            ))
        })
        .when_some(widget.ui.last_error.as_ref(), |col, err| {
            col.child(
                row()
                    .key("bt-err-banner")
                    .size((Length::Fill, px(22.0)))
                    .padding((px(0.0), px(10.0)))
                    .align(Align::Center)
                    .clip(true)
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
        .child(list_col);

    let animated_box = stack()
        .key("bluetooth-popup-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(BT_POPUP_WIDTH), px(animated_h)))
        .corner_radius(px(radii.card))
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(ease < 0.99)
        .on_pointer_down(|_| None)
        .child(box_col);

    let backdrop = stack()
        .key("bluetooth-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(BluetoothMsg::ClosePopup))
        .child(animated_box);

    LayerSurface::floating("bar-bluetooth-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(BluetoothMsg::ClosePopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(BluetoothMsg::ClosePopup))
        .child(backdrop)
}

fn build_header(widget: &BluetoothWidget, env: &HostEnv<'_>) -> Element<BluetoothMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let adapter = env.snapshots.bluetooth.adapters.first();
    let powered = adapter.is_some_and(|a| a.powered);
    let discovering = adapter.is_some_and(|a| a.discovering);
    let discoverable = adapter.is_some_and(|a| a.discoverable);

    let power_btn = header_btn(
        palette,
        fonts,
        "bt-btn-power",
        if powered { "On" } else { "Off" },
        BtPopupHover::Power,
        widget.hover == BtPopupHover::Power,
        powered,
        palette.accent,
        BluetoothMsg::TogglePower,
    );
    let scan_btn = header_btn(
        palette,
        fonts,
        "bt-btn-scan",
        if discovering { "Scanning" } else { "Scan" },
        BtPopupHover::Scan,
        widget.hover == BtPopupHover::Scan,
        discovering,
        palette.accent,
        BluetoothMsg::ToggleScan,
    );
    let discoverable_btn = header_btn(
        palette,
        fonts,
        "bt-btn-discoverable",
        if discoverable { "Visible" } else { "Hidden" },
        BtPopupHover::Discoverable,
        widget.hover == BtPopupHover::Discoverable,
        discoverable,
        palette.accent,
        BluetoothMsg::ToggleDiscoverable,
    );

    row()
        .size((Length::Fill, px(BT_HEADER_HEIGHT)))
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(
            text("Bluetooth")
                .font(fonts.ui_bold.clone())
                .font_size(px(12.0))
                .color(palette.accent),
        )
        .child(power_btn)
        .child(scan_btn)
        .child(discoverable_btn)
        .into()
}

/// Compact pill button shared by the header toggles.
#[expect(
    clippy::too_many_arguments,
    reason = "Header toggle button builder takes palette, fonts, hover target, active flag, accent, and click message"
)]
fn header_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: BtPopupHover,
    hovered: bool,
    active: bool,
    accent: Color,
    msg: BluetoothMsg,
) -> Element<BluetoothMsg> {
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let fg = if active { accent } else { palette.subtext1 };
    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), if active { accent } else { palette.surface0 })
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(3.0), px(8.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(BluetoothMsg::PopupHover(target))
        .on_leave(BluetoothMsg::PopupLeave(target))
        .on_click(msg)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.5))
                .color(fg),
        )
        .into()
}

/// Context-menu pill button framed in the caller's accent color.
#[expect(
    clippy::too_many_arguments,
    reason = "Context menu button builder takes palette, fonts, hover target, accent, and click message"
)]
fn menu_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: BtPopupHover,
    hovered: bool,
    accent: Color,
    msg: BluetoothMsg,
) -> Element<BluetoothMsg> {
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), accent)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(2.0), px(6.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(BluetoothMsg::PopupHover(target))
        .on_leave(BluetoothMsg::PopupLeave(target))
        .on_click(msg)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(accent),
        )
        .into()
}

fn build_prompt_banner(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    request_id: u64,
    label: &str,
) -> Element<BluetoothMsg> {
    let prompt_label = marquee_slice(label, 24, 0);
    row()
        .key(("bt-prompt", request_id))
        .size((Length::Fill, px(34.0)))
        .padding((px(4.0), px(10.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text(prompt_label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.5))
                .color(palette.text),
        )
        .child(prompt_btn(
            palette,
            fonts,
            "bt-accept",
            "Accept",
            palette.accent,
            BluetoothMsg::AgentDecision {
                request_id,
                accept: true,
            },
        ))
        .child(prompt_btn(
            palette,
            fonts,
            "bt-reject",
            "Reject",
            palette.red,
            BluetoothMsg::AgentDecision {
                request_id,
                accept: false,
            },
        ))
        .into()
}

fn prompt_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    col: Color,
    msg: BluetoothMsg,
) -> Element<BluetoothMsg> {
    row()
        .key(key)
        .size(Size::auto())
        .fill(palette.mantle)
        .border(px(1.0), col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(2.0), px(6.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_click(msg)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(col),
        )
        .into()
}

fn build_device_row(
    widget: &BluetoothWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    dev: &BluetoothDevice,
    idx: usize,
) -> Element<BluetoothMsg> {
    let hovered = widget.hover == BtPopupHover::Device(idx);
    let pending_op = widget.ui.pending_ops.get(&dev.object_path).copied();
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border_col = if pending_op.is_some() {
        palette.accent
    } else if dev.connected {
        palette.blue
    } else if dev.paired {
        palette.surface1
    } else {
        palette.surface0
    };

    let raw_name = if !dev.alias.trim().is_empty() {
        dev.alias.as_str()
    } else if !dev.name.trim().is_empty() {
        dev.name.as_str()
    } else {
        dev.address.as_str()
    };
    let status_text = if let Some(op) = pending_op {
        let label = match op {
            "connecting" => "Connecting",
            "disconnecting" => "Disconnecting",
            "pairing" => "Pairing",
            "removing" => "Removing",
            other => other,
        };
        format!("{label}{}", widget.ui.pending_dots())
    } else if dev.connected {
        dev.battery_percentage.map_or_else(
            || String::from("Connected"),
            |b| format!("Connected · {b}%"),
        )
    } else if dev.paired {
        String::from("Paired")
    } else {
        String::from("Pair")
    };
    let status_col = if pending_op.is_some() || dev.connected {
        palette.accent
    } else {
        palette.subtext1
    };

    let path = dev.object_path.clone();
    row()
        .key(("bt-dev", idx))
        .size((Length::Fill, px(BT_ROW_HEIGHT)))
        .fill(bg)
        .border(px(1.0), border_col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_hover(BluetoothMsg::PopupHover(BtPopupHover::Device(idx)))
        .on_leave(BluetoothMsg::PopupLeave(BtPopupHover::Device(idx)))
        .on_pointer_down(move |ev| {
            Some(BluetoothMsg::DevicePointerDown {
                path: path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(BluetoothMsg::PopupScroll(sc)))
        .child(
            text(if dev.connected {
                "\u{f00b1}"
            } else {
                "\u{f294}"
            })
            .font(fonts.ui.clone())
            .font_size(px(12.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if dev.connected {
                palette.accent
            } else {
                palette.overlay0
            }),
        )
        .child(
            stack()
                .size((Length::Fill, px(16.0)))
                .flex(1.0)
                .clip(true)
                .child(
                    text(raw_name.to_owned())
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(11.0))
                        .color(palette.text)
                        .ellipsis()
                        .max_lines(1)
                        .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
                        .anchor(ElementAnchor::CenterLeft),
                ),
        )
        .child(
            text(status_text)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(status_col)
                .max_lines(1),
        )
        .child_if(dev.trusted, || {
            text("\u{f00c}")
                .font(fonts.ui.clone())
                .font_size(px(9.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(palette.accent)
        })
        .into()
}

/// Device context menu shown in place of the row (right-click).
fn build_device_menu(
    widget: &BluetoothWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    dev: &BluetoothDevice,
    idx: usize,
) -> Element<BluetoothMsg> {
    let pending_op = widget.ui.pending_ops.get(&dev.object_path).copied();
    let connect_label: &'static str = if let Some(op) = pending_op {
        op
    } else if dev.connected {
        "Disconnect"
    } else if dev.paired {
        "Connect"
    } else {
        "Pair"
    };
    let trust_label: &'static str = if dev.trusted { "Untrust" } else { "Trust" };
    let raw_name = if !dev.alias.trim().is_empty() {
        dev.alias.as_str()
    } else if !dev.name.trim().is_empty() {
        dev.name.as_str()
    } else {
        dev.address.as_str()
    };
    let name_text = marquee_slice(raw_name, 10, 0);

    let path = dev.object_path.clone();
    let trust_path = dev.object_path.clone();
    let forget_path = dev.object_path.clone();
    let toggle_path = dev.object_path.clone();
    let border_col = if dev.connected {
        palette.blue
    } else {
        palette.surface1
    };

    row()
        .key(("bt-dev-menu", idx))
        .size((Length::Fill, px(BT_ROW_HEIGHT)))
        .fill(palette.mantle)
        .border(px(1.0), border_col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(10.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .on_hover(BluetoothMsg::PopupHover(BtPopupHover::Device(idx)))
        .on_leave(BluetoothMsg::PopupLeave(BtPopupHover::Device(idx)))
        .on_pointer_down(move |ev| {
            (ev.button == Some(MouseButton::Right)).then(|| BluetoothMsg::DevicePointerDown {
                path: toggle_path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(BluetoothMsg::PopupScroll(sc)))
        .child(
            text(if dev.connected {
                "\u{f00b1}"
            } else {
                "\u{f294}"
            })
            .font(fonts.ui.clone())
            .font_size(px(12.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if dev.connected {
                palette.accent
            } else {
                palette.overlay0
            }),
        )
        .child(
            stack().size((px(72.0), px(16.0))).clip(true).child(
                text(name_text)
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(11.0))
                    .color(palette.text),
            ),
        )
        .child(menu_btn(
            palette,
            fonts,
            "bt-menu-connect",
            connect_label,
            BtPopupHover::MenuConnect,
            widget.hover == BtPopupHover::MenuConnect,
            palette.green,
            BluetoothMsg::DeviceMenuAction {
                path,
                action: BtDeviceMenuAction::ToggleConnect,
            },
        ))
        .child(menu_btn(
            palette,
            fonts,
            "bt-menu-trust",
            trust_label,
            BtPopupHover::MenuTrust,
            widget.hover == BtPopupHover::MenuTrust,
            palette.accent,
            BluetoothMsg::DeviceMenuAction {
                path: trust_path,
                action: BtDeviceMenuAction::ToggleTrust,
            },
        ))
        .child(menu_btn(
            palette,
            fonts,
            "bt-menu-forget",
            "Forget",
            BtPopupHover::MenuForget,
            widget.hover == BtPopupHover::MenuForget,
            palette.red,
            BluetoothMsg::DeviceMenuAction {
                path: forget_path,
                action: BtDeviceMenuAction::Forget,
            },
        ))
        .into()
}
