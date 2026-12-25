//! Bluetooth popup and BlueZ pairing agent event handlers.

use sina_core::sounds::SoundCue;
use sina_core::types::scroll_direction_y;
use sina_core::widget::{AppEvent, HostEnv, SyntheticNotification, Widget, WidgetCtx};
use waywi::prelude::*;

use crate::state::BtDeviceMenuAction;
use crate::{BluetoothMsg, BluetoothWidget, BtPopupHover};

pub(crate) fn handle_agent_event(
    widget: &mut BluetoothWidget,
    ev: BluetoothAgentEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, BluetoothMsg>,
) {
    if let Some(prompt) = widget.ui.apply_agent_event(ev, &env.snapshots.bluetooth) {
        ctx.emit_event(AppEvent::PushSyntheticNotification(Box::new(
            SyntheticNotification {
                tag: format!("bt-pair:{}", prompt.request_id),
                app_name: String::from("Bluetooth"),
                app_icon: String::from("bluetooth"),
                summary: String::from("Bluetooth Pairing"),
                body: prompt.label,
                actions: vec![
                    (
                        format!("bt-accept:{}", prompt.request_id),
                        String::from("Accept"),
                    ),
                    (
                        format!("bt-reject:{}", prompt.request_id),
                        String::from("Reject"),
                    ),
                ],
                urgency: NotificationUrgency::Critical,
            },
        )));
    }
}

pub(crate) fn open_bluetooth_popup(
    widget: &mut BluetoothWidget,
    anchor_x: Option<f32>,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, BluetoothMsg>,
) {
    ctx.close_other_overlays(BluetoothWidget::ID);
    if let Some(x) = anchor_x {
        widget.ui.popup_left_x = (x - 140.0).max(8.0);
    } else if widget.ui.popup_left_x <= 0.0 {
        widget.ui.popup_left_x = (env.viewport.bar_width - 378.0).max(8.0);
    }
    let was_open = widget.ui.is_popup_open();
    widget.ui.open_popup();
    if !was_open {
        ctx.play_sound(SoundCue::MenuPopup);
    }
}

pub(crate) fn handle_bar_pointer(
    widget: &mut BluetoothWidget,
    ev: PointerEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, BluetoothMsg>,
) {
    match ev.button {
        Some(MouseButton::Left) => {
            if widget.ui.is_popup_open() {
                widget.ui.close_popup();
                widget.hover = BtPopupHover::None;
                ctx.play_sound(SoundCue::MenuPopdown);
            } else {
                open_bluetooth_popup(widget, Some(ev.position.x.get()), env, ctx);
            }
        }
        Some(MouseButton::Right) => handle_toggle_power(env, ctx),
        _ => {}
    }
}

pub(crate) fn handle_toggle_power(env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, BluetoothMsg>) {
    let Some(adapter) = env.snapshots.bluetooth.adapters.first() else {
        return;
    };
    let path = adapter.object_path.clone();
    let next = !adapter.powered;
    if let Ok(dbus) = ctx.bridge().dbus() {
        // Async D-Bus errors arrive through `on_dbus_result`.
        let _ = dbus.bluetooth().set_powered(&path, next);
    }
    ctx.play_sound(if next {
        SoundCue::ToggleOn
    } else {
        SoundCue::ToggleOff
    });
}

pub(crate) fn handle_toggle_scan(env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, BluetoothMsg>) {
    let Some(adapter) = env.snapshots.bluetooth.adapters.first() else {
        return;
    };
    let path = adapter.object_path.clone();
    let discovering = adapter.discovering;
    if let Ok(dbus) = ctx.bridge().dbus() {
        let bt = dbus.bluetooth();
        // Async D-Bus errors arrive through `on_dbus_result`.
        if discovering {
            let _ = bt.stop_discovery(&path);
        } else {
            let _ = bt.start_discovery(&path, None);
        }
    }
    let next = !discovering;
    ctx.play_sound(if next {
        SoundCue::ToggleOn
    } else {
        SoundCue::ToggleOff
    });
}

pub(crate) fn handle_toggle_discoverable(env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, BluetoothMsg>) {
    let Some(adapter) = env.snapshots.bluetooth.adapters.first() else {
        return;
    };
    let path = adapter.object_path.clone();
    let next = !adapter.discoverable;
    if let Ok(dbus) = ctx.bridge().dbus() {
        // Async D-Bus errors arrive through `on_dbus_result`.
        let _ = dbus.bluetooth().set_discoverable(&path, next);
    }
    ctx.play_sound(if next {
        SoundCue::ToggleOn
    } else {
        SoundCue::ToggleOff
    });
}

pub(crate) fn handle_device_pointer(
    widget: &mut BluetoothWidget,
    path: String,
    ev: PointerEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, BluetoothMsg>,
) {
    let Some(dev) = env
        .snapshots
        .bluetooth
        .devices
        .iter()
        .find(|d| d.object_path == path)
        .cloned()
    else {
        return;
    };
    let menu_open_for_this = widget.ui.menu_path.as_deref() == Some(path.as_str());

    match ev.button {
        Some(MouseButton::Left) => {
            widget.ui.menu_path = None;
            widget.ui.last_error = None;
            if let Ok(dbus) = ctx.bridge().dbus() {
                let bt = dbus.bluetooth();
                // Async D-Bus outcomes settle via `on_dbus_result` and `BluetoothUpdated`.
                if dev.connected {
                    widget.ui.set_pending(path.clone(), "disconnecting");
                    let _ = bt.disconnect(&path);
                } else if dev.paired {
                    widget.ui.set_pending(path.clone(), "connecting");
                    let _ = bt.connect(&path);
                } else {
                    widget.ui.set_pending(path.clone(), "pairing");
                    let _ = bt.pair(&path);
                }
            }
        }
        Some(MouseButton::Right) => {
            // Right-click toggles the device context menu (Connect / Trust / Forget).
            widget.ui.menu_path = if menu_open_for_this { None } else { Some(path) };
        }
        _ => {}
    }
}

pub(crate) fn handle_device_menu_action(
    widget: &mut BluetoothWidget,
    path: String,
    action: BtDeviceMenuAction,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, BluetoothMsg>,
) {
    let Some(dev) = env
        .snapshots
        .bluetooth
        .devices
        .iter()
        .find(|d| d.object_path == path)
        .cloned()
    else {
        return;
    };
    widget.ui.menu_path = None;
    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };
    let bt = dbus.bluetooth();
    match action {
        BtDeviceMenuAction::ToggleConnect => {
            widget.ui.last_error = None;
            // Async D-Bus outcomes settle via `on_dbus_result` and `BluetoothUpdated`.
            if dev.connected {
                widget.ui.set_pending(path.clone(), "disconnecting");
                let _ = bt.disconnect(&path);
            } else if dev.paired {
                widget.ui.set_pending(path.clone(), "connecting");
                let _ = bt.connect(&path);
            } else {
                widget.ui.set_pending(path.clone(), "pairing");
                let _ = bt.pair(&path);
            }
        }
        BtDeviceMenuAction::ToggleTrust => {
            let next = !dev.trusted;
            // Async D-Bus errors arrive through `on_dbus_result`.
            let _ = bt.trust(&path, next);
        }
        BtDeviceMenuAction::Forget => {
            widget.ui.last_error = None;
            widget.ui.set_pending(path.clone(), "removing");
            // Async D-Bus errors arrive through `on_dbus_result`.
            let _ = bt.remove(&dev.adapter_path, &path);
        }
    }
}

pub(crate) fn handle_agent_decision(
    widget: &mut BluetoothWidget,
    request_id: u64,
    accept: bool,
    ctx: &mut WidgetCtx<'_, BluetoothMsg>,
) {
    let prompt = widget.ui.pending_prompt.clone();
    if widget
        .ui
        .pending_prompt
        .as_ref()
        .is_some_and(|p| p.request_id == request_id)
    {
        widget.ui.pending_prompt = None;
    }

    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };
    let bt = dbus.bluetooth();
    if !accept {
        // Best-effort BlueZ pairing rejection.
        let _ = bt.reply_agent(request_id, BluetoothAgentReply::Reject);
        return;
    }
    let reply = if let Some(p) = prompt {
        if p.needs_pin {
            BluetoothAgentReply::PinCode(String::from("0000"))
        } else if p.needs_passkey {
            BluetoothAgentReply::Passkey(0)
        } else {
            BluetoothAgentReply::Accept
        }
    } else {
        BluetoothAgentReply::Accept
    };
    // Best-effort BlueZ pairing reply.
    let _ = bt.reply_agent(request_id, reply);
}

pub(crate) fn handle_popup_scroll(
    widget: &mut BluetoothWidget,
    sc: ScrollEvent,
    env: &HostEnv<'_>,
) {
    let step = scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let next = if step > 0 {
        widget.ui.scroll_index.saturating_add(step as usize)
    } else {
        widget
            .ui
            .scroll_index
            .saturating_sub(step.unsigned_abs() as usize)
    };
    let max_idx = env.snapshots.bluetooth.devices.len().saturating_sub(1);
    widget.ui.scroll_index = next.min(max_idx);
}
