//! Dual-backend (`iwd` + `NetworkManager`) Wi-Fi D-Bus action handlers, interactive secret
//! agent prompts, SoftAP/Hotspot orchestration, VPN toggles, and keyboard/IME input handling.

#[cfg(feature = "wifi-nm")]
use std::collections::HashMap;

use sina_core::config::MetricWidgetId;
use sina_core::secret::zeroize_string;
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, scroll_direction_y};
use sina_core::widget::{HostEnv, Widget, WidgetCtx};
#[cfg(feature = "wifi-iwd")]
use waywi::dbus::IwdAgentReply;
#[cfg(feature = "wifi-nm")]
use waywi::dbus::{HotspotOptions, NmSecretAgentReply, NmWifiSecurity, WifiConnectOptions};
use waywi::dbus::{
    IwdAgentEvent, IwdDeviceMode, IwdSnapshot, NetworkManagerSnapshot, NmSecretAgentEvent,
    PrimaryWifiBackend,
};
use waywi::prelude::*;

use crate::popup::WIFI_POPUP_WIDTH;
#[cfg(feature = "wifi-iwd")]
use crate::state::PendingApStart;
use crate::state::{
    PromptBackend, WifiAgentPrompt, WifiApField, WifiMenuAction, WifiPromptField, WifiUiState,
};
use crate::{WifiMsg, WifiPopupHover, WifiWidget};

/// Handles incoming `iwd` snapshot updates, driving the two-step SoftAP state machine and
/// clearing settled pending operations.
pub(crate) fn handle_iwd_updated(
    widget: &mut WifiWidget,
    snap: &IwdSnapshot,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    widget.cached_iwd = Some(snap.clone());
    widget.ui.clear_settled_pending(snap);

    #[cfg(feature = "wifi-iwd")]
    {
        let ready_start = widget.ui.pending_ap_start.as_ref().is_some_and(|pending| {
            snap.devices
                .iter()
                .any(|d| d.path == pending.device_path && d.mode == IwdDeviceMode::Ap)
        });
        if ready_start && let Some(pending) = widget.ui.pending_ap_start.take() {
            if let Ok(dbus) = ctx.bridge().dbus() {
                widget
                    .ui
                    .set_pending(pending.device_path.clone(), "Starting AP");
                if let Err(err) =
                    dbus.iwd()
                        .start_ap(&pending.device_path, &pending.ssid, &pending.passphrase)
                {
                    widget.ui.pending_ops.remove(&pending.device_path);
                    widget.ui.last_error = Some(err.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
            drop(pending);
        }

        let ready_station = widget
            .ui
            .pending_ap_stop_to_station
            .as_ref()
            .is_some_and(|dev_path| {
                snap.devices.iter().any(|d| {
                    d.path == *dev_path
                        && d.mode == IwdDeviceMode::Ap
                        && d.access_point.as_ref().is_none_or(|a| !a.started)
                })
            });
        if ready_station
            && let Some(dev_path) = widget.ui.pending_ap_stop_to_station.take()
            && let Ok(dbus) = ctx.bridge().dbus()
        {
            widget.ui.set_pending(dev_path.clone(), "Stopping AP");
            if let Err(err) = dbus
                .iwd()
                .set_device_mode(&dev_path, IwdDeviceMode::Station)
            {
                widget.ui.pending_ops.remove(&dev_path);
                widget.ui.last_error = Some(err.to_string());
                ctx.play_sound(SoundCue::DialogError);
            }
        }
    }

    if let Some(menu) = widget.ui.menu_path.as_deref()
        && !snap.networks.iter().any(|n| n.path == menu)
    {
        widget.ui.menu_path = None;
    }

    let _ = (env, ctx);
}

/// Handles incoming NetworkManager snapshot updates, clearing settled pending ops and stale menus.
pub(crate) fn handle_nm_updated(widget: &mut WifiWidget, snap: &NetworkManagerSnapshot) {
    widget.ui.clear_settled_nm_pending(snap);
    if let Some(menu) = widget.ui.menu_path.as_deref()
        && !snap.access_points.iter().any(|a| a.object_path == menu)
    {
        widget.ui.menu_path = None;
    }
}

/// Handles interactive `net.connman.iwd.Agent` credential prompts and lifecycle events.
pub(crate) fn handle_iwd_agent_event(
    widget: &mut WifiWidget,
    ev: IwdAgentEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    match ev {
        IwdAgentEvent::Request(req) => {
            let iwd = widget.effective_iwd(env);
            if let Some(prompt) = WifiAgentPrompt::from_request(&req, iwd) {
                if !widget.ui.is_popup_open() {
                    open_wifi_popup(widget, None, env, ctx);
                }
                widget.ui.open_agent_prompt(prompt);
                widget
                    .ui
                    .remeasure_active_input(env.fonts, ctx.bridge_mut());
                ctx.play_sound(SoundCue::MenuPopup);
            }
        }
        IwdAgentEvent::Cancelled { reason } => {
            if widget.ui.clear_agent_prompt().is_some() {
                if !reason.trim().is_empty() && reason != "user-canceled" {
                    widget.ui.last_error = Some(format!("Cancelled: {reason}"));
                }
                ctx.play_sound(SoundCue::DialogCancel);
            }
        }
        IwdAgentEvent::Error(msg) => {
            widget.ui.last_error = Some(msg);
            ctx.play_sound(SoundCue::DialogError);
        }
        IwdAgentEvent::Registered | IwdAgentEvent::Released => {}
        _ => {}
    }
}

/// Handles interactive `org.freedesktop.NetworkManager.SecretAgent` credential prompts.
pub(crate) fn handle_nm_secret_agent_event(
    widget: &mut WifiWidget,
    ev: NmSecretAgentEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    match ev {
        NmSecretAgentEvent::GetSecrets(req) => {
            if !widget.ui.is_popup_open() {
                open_wifi_popup(widget, None, env, ctx);
            }
            widget
                .ui
                .open_agent_prompt(WifiAgentPrompt::from_nm_agent_request(&req));
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
            ctx.play_sound(SoundCue::MenuPopup);
        }
        NmSecretAgentEvent::CancelGetSecrets { .. } => {
            if widget.ui.clear_agent_prompt().is_some() {
                ctx.play_sound(SoundCue::DialogCancel);
            }
        }
        NmSecretAgentEvent::Error(msg) => {
            widget.ui.last_error = Some(msg);
            ctx.play_sound(SoundCue::DialogError);
        }
        NmSecretAgentEvent::Ready => {}
        _ => {}
    }
}

/// Opens the Wi-Fi popup anchored beneath the Wi-Fi bar slot (or an explicit pointer X).
pub(crate) fn open_wifi_popup(
    widget: &mut WifiWidget,
    anchor_x: Option<f32>,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    ctx.close_other_overlays(crate::WifiWidget::ID);
    widget.hover = WifiPopupHover::None;
    let right_margin = BarHoverTarget::Metric(MetricWidgetId::Wifi)
        .right_margin_hint(env.clock_alt, env.tray_count);
    let fallback_center = (env.viewport.bar_width - right_margin - 24.0).max(8.0);
    let center_x = anchor_x.unwrap_or(fallback_center);
    let max_left = (env.viewport.bar_width - WIFI_POPUP_WIDTH - 8.0).max(8.0);
    widget.ui.popup_left_x = (center_x - WIFI_POPUP_WIDTH * 0.5).clamp(8.0, max_left);
    widget.ui.scroll_index = 0;
    widget.ui.menu_path = None;
    widget.ui.open_popup();
    ctx.play_sound(SoundCue::MenuPopup);

    // Opportunistic scan when opening on an active powered station device.
    let iwd = widget.effective_iwd(env);
    if let Some(dev) =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref())
        && dev.powered
        && !dev.scanning
        && dev.mode == IwdDeviceMode::Station
        && let Ok(dbus) = ctx.bridge().dbus()
    {
        match dev.backend {
            PrimaryWifiBackend::Iwd => {
                #[cfg(feature = "wifi-iwd")]
                let _ = dbus.iwd().scan(&dev.device_path);
                #[cfg(not(feature = "wifi-iwd"))]
                let _ = dbus;
            }
            PrimaryWifiBackend::NetworkManager => {
                #[cfg(feature = "wifi-nm")]
                let _ = dbus.nm().scan_wifi(Some(&dev.device_path));
                #[cfg(not(feature = "wifi-nm"))]
                let _ = dbus;
            }
            PrimaryWifiBackend::None => {}
        }
    }
}

/// Closes the Wi-Fi popup and replies `Cancelled` to any pending D-Bus credential prompt.
pub(crate) fn close_wifi_popup_with_cancel(
    widget: &mut WifiWidget,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    if let Some(prompt) = widget.ui.clear_agent_prompt()
        && let Ok(dbus) = ctx.bridge().dbus()
    {
        match prompt.backend {
            PromptBackend::Iwd { request_id, .. } => {
                #[cfg(feature = "wifi-iwd")]
                let _ = dbus.iwd().reply_agent(request_id, IwdAgentReply::Cancelled);
                #[cfg(not(feature = "wifi-iwd"))]
                let _ = (dbus, request_id);
            }
            PromptBackend::NmAgent { request_id, .. } => {
                #[cfg(feature = "wifi-nm")]
                let _ = dbus
                    .nm()
                    .reply_secret_agent(request_id, NmSecretAgentReply::Cancelled);
                #[cfg(not(feature = "wifi-nm"))]
                let _ = (dbus, request_id);
            }
            PromptBackend::NmConnect { .. } => {}
        }
    }
    widget.hover = WifiPopupHover::None;
    widget.ui.close_popup();
}

pub(crate) fn handle_bar_pointer(
    widget: &mut WifiWidget,
    ev: PointerEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    if ev.button == Some(MouseButton::Left) {
        if widget.ui.is_popup_open() {
            close_wifi_popup_with_cancel(widget, ctx);
            ctx.play_sound(SoundCue::MenuPopdown);
        } else {
            open_wifi_popup(widget, Some(ev.position.x.get()), env, ctx);
        }
    } else if ev.button == Some(MouseButton::Right) {
        handle_toggle_power(widget, env, ctx);
    }
}

pub(crate) fn handle_toggle_ap_config(
    widget: &mut WifiWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let default_ssid = widget.default_hotspot_ssid();
    widget.ui.toggle_ap_config(&default_ssid);
    widget
        .ui
        .remeasure_active_input(env.fonts, ctx.bridge_mut());
    ctx.play_sound(SoundCue::TabChanged);
}

pub(crate) fn handle_ap_start(
    widget: &mut WifiWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let ssid = widget.ui.ap_ssid_input.text().trim().to_owned();
    let mut pass = widget.ui.ap_pass_input.text().to_owned();
    if ssid.is_empty() {
        zeroize_string(&mut pass);
        widget.ui.last_error = Some(String::from("Enter a hotspot SSID"));
        ctx.play_sound(SoundCue::DialogError);
        return;
    }
    if pass.len() < 8 || pass.len() > 63 {
        zeroize_string(&mut pass);
        widget.ui.last_error = Some(String::from("Passphrase must be 8-63 characters"));
        ctx.play_sound(SoundCue::DialogError);
        return;
    }
    let iwd = widget.effective_iwd(env);
    let Some(dev) =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref())
    else {
        zeroize_string(&mut pass);
        widget.ui.last_error = Some(String::from("No Wi-Fi device available"));
        ctx.play_sound(SoundCue::DialogError);
        return;
    };

    let Ok(dbus) = ctx.bridge().dbus() else {
        zeroize_string(&mut pass);
        return;
    };

    let want_5g = widget.ui.ap_band_5ghz;
    widget.ui.close_ap_config();
    widget.ui.last_error = None;
    widget.ui.pending_ap_stop_to_station = None;

    match dev.backend {
        PrimaryWifiBackend::Iwd => {
            #[cfg(feature = "wifi-iwd")]
            {
                if !dev.ap_supported {
                    zeroize_string(&mut pass);
                    widget.ui.last_error = Some(String::from("Adapter does not support AP mode"));
                    ctx.play_sound(SoundCue::DialogError);
                    return;
                }
                if dev.mode == IwdDeviceMode::Ap {
                    widget
                        .ui
                        .set_pending(dev.device_path.clone(), "Starting AP");
                    let res = dbus.iwd().start_ap(&dev.device_path, &ssid, &pass);
                    zeroize_string(&mut pass);
                    if let Err(err) = res {
                        widget.ui.pending_ops.remove(&dev.device_path);
                        widget.ui.last_error = Some(err.to_string());
                        ctx.play_sound(SoundCue::DialogError);
                    } else {
                        ctx.play_sound(SoundCue::ToggleOn);
                    }
                } else {
                    widget.ui.clear_pending_ap_start();
                    widget.ui.pending_ap_start = Some(PendingApStart {
                        device_path: dev.device_path.clone(),
                        ssid,
                        passphrase: pass,
                    });
                    widget
                        .ui
                        .set_pending(dev.device_path.clone(), "Starting AP");
                    if let Err(err) = dbus
                        .iwd()
                        .set_device_mode(&dev.device_path, IwdDeviceMode::Ap)
                    {
                        widget.ui.clear_pending_ap_start();
                        widget.ui.pending_ops.remove(&dev.device_path);
                        widget.ui.last_error = Some(err.to_string());
                        ctx.play_sound(SoundCue::DialogError);
                    } else {
                        ctx.play_sound(SoundCue::ToggleOn);
                    }
                }
            }
            #[cfg(not(feature = "wifi-iwd"))]
            {
                let _ = (dbus, want_5g);
                zeroize_string(&mut pass);
            }
        }
        PrimaryWifiBackend::NetworkManager => {
            #[cfg(feature = "wifi-nm")]
            {
                let band = if want_5g { "a" } else { "bg" };
                let opts = HotspotOptions::new(ssid)
                    .password(pass.clone())
                    .band(band)
                    .device_path(dev.device_path.clone());
                zeroize_string(&mut pass);
                widget
                    .ui
                    .set_pending(dev.device_path.clone(), "Starting AP");
                if let Err(err) = dbus.nm().start_hotspot(&opts) {
                    widget.ui.pending_ops.remove(&dev.device_path);
                    widget.ui.last_error = Some(err.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                } else {
                    ctx.play_sound(SoundCue::ToggleOn);
                }
            }
            #[cfg(not(feature = "wifi-nm"))]
            {
                let _ = (dbus, want_5g);
                zeroize_string(&mut pass);
            }
        }
        PrimaryWifiBackend::None => {
            zeroize_string(&mut pass);
        }
    }
}

pub(crate) fn handle_ap_stop(
    widget: &mut WifiWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let iwd = widget.effective_iwd(env);
    let Some(dev) =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref())
    else {
        return;
    };
    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };
    widget.ui.clear_pending_ap_start();
    widget.ui.last_error = None;

    match dev.backend {
        PrimaryWifiBackend::Iwd => {
            #[cfg(feature = "wifi-iwd")]
            {
                if dev.ap_started {
                    widget.ui.pending_ap_stop_to_station = Some(dev.device_path.clone());
                    widget
                        .ui
                        .set_pending(dev.device_path.clone(), "Stopping AP");
                    if let Err(err) = dbus.iwd().stop_ap(&dev.device_path) {
                        widget.ui.pending_ap_stop_to_station = None;
                        widget.ui.pending_ops.remove(&dev.device_path);
                        widget.ui.last_error = Some(err.to_string());
                        ctx.play_sound(SoundCue::DialogError);
                    } else {
                        ctx.play_sound(SoundCue::ToggleOff);
                    }
                } else if dev.mode == IwdDeviceMode::Ap {
                    widget
                        .ui
                        .set_pending(dev.device_path.clone(), "Stopping AP");
                    if let Err(err) = dbus
                        .iwd()
                        .set_device_mode(&dev.device_path, IwdDeviceMode::Station)
                    {
                        widget.ui.pending_ops.remove(&dev.device_path);
                        widget.ui.last_error = Some(err.to_string());
                        ctx.play_sound(SoundCue::DialogError);
                    } else {
                        ctx.play_sound(SoundCue::ToggleOff);
                    }
                }
            }
            #[cfg(not(feature = "wifi-iwd"))]
            let _ = dbus;
        }
        PrimaryWifiBackend::NetworkManager => {
            #[cfg(feature = "wifi-nm")]
            {
                widget
                    .ui
                    .set_pending(dev.device_path.clone(), "Stopping AP");
                let res = if let Some(active_path) = dev.ap_active_conn_path.as_deref() {
                    dbus.nm().deactivate_connection(active_path)
                } else {
                    dbus.nm().disconnect_device(&dev.device_path)
                };
                if let Err(err) = res {
                    widget.ui.pending_ops.remove(&dev.device_path);
                    widget.ui.last_error = Some(err.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                } else {
                    ctx.play_sound(SoundCue::ToggleOff);
                }
            }
            #[cfg(not(feature = "wifi-nm"))]
            let _ = dbus;
        }
        PrimaryWifiBackend::None => {}
    }
}

pub(crate) fn handle_toggle_power(
    widget: &mut WifiWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let iwd = widget.effective_iwd(env);
    let Some(dev) =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref())
    else {
        return;
    };
    let next = !dev.powered;
    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };
    widget.ui.set_pending(dev.device_path.clone(), "Powering");
    let res: waywi::prelude::Result<()> = match dev.backend {
        PrimaryWifiBackend::Iwd => {
            #[cfg(feature = "wifi-iwd")]
            {
                dbus.iwd().set_device_powered(&dev.device_path, next)
            }
            #[cfg(not(feature = "wifi-iwd"))]
            {
                let _ = dbus;
                Ok(())
            }
        }
        PrimaryWifiBackend::NetworkManager => {
            #[cfg(feature = "wifi-nm")]
            {
                dbus.nm().set_wireless(next)
            }
            #[cfg(not(feature = "wifi-nm"))]
            {
                let _ = dbus;
                Ok(())
            }
        }
        PrimaryWifiBackend::None => Ok(()),
    };
    if let Err(err) = res {
        widget.ui.pending_ops.remove(&dev.device_path);
        widget.ui.last_error = Some(err.to_string());
        ctx.play_sound(SoundCue::DialogError);
    } else {
        widget.ui.last_error = None;
        ctx.play_sound(if next {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        });
    }
}

pub(crate) fn handle_scan(
    widget: &mut WifiWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let iwd = widget.effective_iwd(env);
    let Some(dev) =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref())
    else {
        return;
    };
    if !dev.powered {
        return;
    }
    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };
    widget.ui.set_pending(dev.device_path.clone(), "Scanning");
    let res: waywi::prelude::Result<()> = match dev.backend {
        PrimaryWifiBackend::Iwd => {
            #[cfg(feature = "wifi-iwd")]
            {
                dbus.iwd().scan(&dev.device_path)
            }
            #[cfg(not(feature = "wifi-iwd"))]
            {
                let _ = dbus;
                Ok(())
            }
        }
        PrimaryWifiBackend::NetworkManager => {
            #[cfg(feature = "wifi-nm")]
            {
                dbus.nm().scan_wifi(Some(&dev.device_path))
            }
            #[cfg(not(feature = "wifi-nm"))]
            {
                let _ = dbus;
                Ok(())
            }
        }
        PrimaryWifiBackend::None => Ok(()),
    };
    if let Err(err) = res {
        widget.ui.pending_ops.remove(&dev.device_path);
        widget.ui.last_error = Some(err.to_string());
        ctx.play_sound(SoundCue::DialogError);
    } else {
        widget.ui.last_error = None;
        ctx.play_sound(SoundCue::TabChanged);
    }
}

pub(crate) fn handle_network_pointer(
    widget: &mut WifiWidget,
    path: String,
    ev: PointerEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let iwd = widget.effective_iwd(env);
    let dev =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref());
    let rows =
        WifiUiState::unified_network_rows(env.snapshots, iwd, dev.as_ref(), widget.ui.band_filter);
    let Some(row) = rows.into_iter().find(|r| r.network_path == path) else {
        return;
    };

    if ev.button == Some(MouseButton::Right) {
        if widget.ui.menu_path.as_deref() == Some(path.as_str()) {
            widget.ui.menu_path = None;
        } else {
            widget.ui.menu_path = Some(path);
        }
        ctx.play_sound(SoundCue::TabChanged);
        return;
    }
    if ev.button != Some(MouseButton::Left) {
        return;
    }

    widget.ui.menu_path = None;
    let action = if row.connected {
        WifiMenuAction::Disconnect
    } else {
        WifiMenuAction::Connect
    };
    execute_network_action(widget, &row, action, env, ctx);
}

pub(crate) fn handle_network_menu_action(
    widget: &mut WifiWidget,
    path: String,
    action: WifiMenuAction,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let iwd = widget.effective_iwd(env);
    let dev =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref());
    let rows =
        WifiUiState::unified_network_rows(env.snapshots, iwd, dev.as_ref(), widget.ui.band_filter);
    let Some(row) = rows.into_iter().find(|r| r.network_path == path) else {
        return;
    };
    widget.ui.menu_path = None;
    execute_network_action(widget, &row, action, env, ctx);
}

fn execute_network_action(
    widget: &mut WifiWidget,
    row: &crate::state::WifiNetworkRow,
    action: WifiMenuAction,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    match row.backend {
        PrimaryWifiBackend::Iwd => execute_iwd_network_action(widget, row, action, ctx),
        PrimaryWifiBackend::NetworkManager => {
            execute_nm_network_action(widget, row, action, env, ctx);
        }
        PrimaryWifiBackend::None => {}
    }
}

fn execute_iwd_network_action(
    widget: &mut WifiWidget,
    row: &crate::state::WifiNetworkRow,
    action: WifiMenuAction,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    #[cfg(feature = "wifi-iwd")]
    {
        let Ok(dbus) = ctx.bridge().dbus() else {
            return;
        };
        let (pending_key, label, res) = match action {
            WifiMenuAction::Connect => (
                row.network_path.clone(),
                "Connecting",
                dbus.iwd().connect_network(&row.network_path),
            ),
            WifiMenuAction::Disconnect => (
                row.network_path.clone(),
                "Disconnecting",
                dbus.iwd().disconnect(&row.device_path),
            ),
            WifiMenuAction::ToggleAutoConnect => {
                let Some(ref kp) = row.known_path else {
                    return;
                };
                (
                    kp.clone(),
                    "Updating",
                    dbus.iwd().set_known_auto_connect(kp, !row.auto_connect),
                )
            }
            WifiMenuAction::Forget => {
                let Some(ref kp) = row.known_path else {
                    return;
                };
                (
                    kp.clone(),
                    "Forgetting",
                    dbus.iwd().forget_known_network(kp),
                )
            }
        };
        if let Err(err) = res {
            widget.ui.last_error = Some(err.to_string());
            ctx.play_sound(SoundCue::DialogError);
        } else {
            widget.ui.set_pending(pending_key, label);
            widget.ui.last_error = None;
            ctx.play_sound(SoundCue::TabChanged);
        }
    }
    #[cfg(not(feature = "wifi-iwd"))]
    let _ = (widget, row, action, ctx);
}

fn execute_nm_network_action(
    widget: &mut WifiWidget,
    row: &crate::state::WifiNetworkRow,
    action: WifiMenuAction,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    #[cfg(feature = "wifi-nm")]
    {
        // For an unknown secured NM network, prompt passphrase inline before calling `connect_wifi`.
        if action == WifiMenuAction::Connect
            && row.known_path.is_none()
            && row.security.is_secured()
        {
            let sec = row.nm_security.unwrap_or(NmWifiSecurity::WpaPsk);
            let prompt = WifiAgentPrompt::for_nm_connect(
                row.ssid.clone(),
                row.device_path.clone(),
                row.network_path.clone(),
                sec,
                row.bssid.is_some(),
                false,
            );
            widget.ui.open_agent_prompt(prompt);
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
            ctx.play_sound(SoundCue::MenuPopup);
            return;
        }

        let Ok(dbus) = ctx.bridge().dbus() else {
            return;
        };
        let (pending_key, label, res) = match action {
            WifiMenuAction::Connect => {
                let mut opts = WifiConnectOptions::new()
                    .security(row.nm_security.unwrap_or(NmWifiSecurity::Open));
                if !row.device_path.is_empty() {
                    opts = opts.device_path(row.device_path.clone());
                }
                if row.bssid.is_some() {
                    opts = opts.lock_bssid(true);
                }
                (
                    row.network_path.clone(),
                    "Connecting",
                    dbus.nm().connect_wifi(&row.ssid, &opts),
                )
            }
            WifiMenuAction::Disconnect => (
                row.network_path.clone(),
                "Disconnecting",
                dbus.nm().disconnect_device(&row.device_path),
            ),
            WifiMenuAction::ToggleAutoConnect => return,
            WifiMenuAction::Forget => {
                let res = if let Some(ref cp) = row.known_path {
                    dbus.nm().forget_connection(cp)
                } else {
                    dbus.nm().forget_wifi_ssid(&row.ssid)
                };
                (row.network_path.clone(), "Forgetting", res)
            }
        };
        if let Err(err) = res {
            widget.ui.last_error = Some(err.to_string());
            ctx.play_sound(SoundCue::DialogError);
        } else {
            widget.ui.set_pending(pending_key, label);
            widget.ui.last_error = None;
            ctx.play_sound(SoundCue::TabChanged);
        }
    }
    #[cfg(not(feature = "wifi-nm"))]
    let _ = (widget, row, action, env, ctx);
}

pub(crate) fn handle_vpn_toggle(
    widget: &mut WifiWidget,
    connection_path: String,
    active_path: Option<String>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    #[cfg(feature = "wifi-nm")]
    {
        let Ok(dbus) = ctx.bridge().dbus() else {
            return;
        };
        let res = if let Some(active) = active_path.as_deref() {
            dbus.nm().deactivate_vpn(active)
        } else {
            dbus.nm().activate_vpn(&connection_path)
        };
        if let Err(err) = res {
            widget.ui.last_error = Some(err.to_string());
            ctx.play_sound(SoundCue::DialogError);
        } else {
            widget.ui.last_error = None;
            ctx.play_sound(if active_path.is_some() {
                SoundCue::ToggleOff
            } else {
                SoundCue::ToggleOn
            });
        }
    }
    #[cfg(not(feature = "wifi-nm"))]
    let _ = (widget, connection_path, active_path, ctx);
}

pub(crate) fn handle_input_key(
    widget: &mut WifiWidget,
    ev: &KeyEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    if !widget.ui.is_popup_open() {
        return;
    }
    if widget.ui.pending_prompt.is_some() {
        if ev.key == Key::Escape {
            handle_prompt_cancel(widget, ctx);
            return;
        }
        if ev.key == Key::Tab
            && widget
                .ui
                .pending_prompt
                .as_ref()
                .is_some_and(|p| p.needs_username)
        {
            widget.ui.active_field = match widget.ui.active_field {
                WifiPromptField::Username => WifiPromptField::Passphrase,
                WifiPromptField::Passphrase => WifiPromptField::Username,
            };
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
            return;
        }
        let outcome = match widget.ui.active_field {
            WifiPromptField::Username => widget.ui.username_input.handle_key(ev),
            WifiPromptField::Passphrase => widget.ui.passphrase_input.handle_key(ev),
        };
        match outcome {
            TextInputOutcome::Submitted => handle_prompt_submit(widget, ctx),
            TextInputOutcome::Cancelled => handle_prompt_cancel(widget, ctx),
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                widget
                    .ui
                    .remeasure_active_input(env.fonts, ctx.bridge_mut());
            }
            TextInputOutcome::Unchanged => {}
        }
        return;
    }

    if widget.ui.hidden_ssid_mode {
        if ev.key == Key::Escape {
            widget.ui.close_hidden_ssid();
            ctx.play_sound(SoundCue::DialogCancel);
            return;
        }
        match widget.ui.hidden_ssid_input.handle_key(ev) {
            TextInputOutcome::Submitted => handle_hidden_submit(widget, env, ctx),
            TextInputOutcome::Cancelled => {
                widget.ui.close_hidden_ssid();
                ctx.play_sound(SoundCue::DialogCancel);
            }
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                widget
                    .ui
                    .remeasure_active_input(env.fonts, ctx.bridge_mut());
            }
            TextInputOutcome::Unchanged => {}
        }
        return;
    }

    if widget.ui.ap_config_mode {
        if ev.key == Key::Escape {
            widget.ui.close_ap_config();
            ctx.play_sound(SoundCue::DialogCancel);
            return;
        }
        if ev.key == Key::Tab {
            widget.ui.ap_active_field = match widget.ui.ap_active_field {
                WifiApField::Ssid => WifiApField::Passphrase,
                WifiApField::Passphrase => WifiApField::Ssid,
            };
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
            return;
        }
        let outcome = match widget.ui.ap_active_field {
            WifiApField::Ssid => widget.ui.ap_ssid_input.handle_key(ev),
            WifiApField::Passphrase => widget.ui.ap_pass_input.handle_key(ev),
        };
        match outcome {
            TextInputOutcome::Submitted => {
                if widget.ui.ap_active_field == WifiApField::Ssid {
                    widget.ui.ap_active_field = WifiApField::Passphrase;
                    widget
                        .ui
                        .remeasure_active_input(env.fonts, ctx.bridge_mut());
                } else {
                    handle_ap_start(widget, env, ctx);
                }
            }
            TextInputOutcome::Cancelled => {
                widget.ui.close_ap_config();
                ctx.play_sound(SoundCue::DialogCancel);
            }
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                widget
                    .ui
                    .remeasure_active_input(env.fonts, ctx.bridge_mut());
            }
            TextInputOutcome::Unchanged => {}
        }
        return;
    }

    if ev.key == Key::Escape {
        close_wifi_popup_with_cancel(widget, ctx);
        ctx.play_sound(SoundCue::MenuPopdown);
    }
}

pub(crate) fn handle_input_ime(
    widget: &mut WifiWidget,
    ev: &ImeEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    if widget.ui.pending_prompt.is_some() {
        let outcome = match widget.ui.active_field {
            WifiPromptField::Username => widget.ui.username_input.handle_ime(ev),
            WifiPromptField::Passphrase => widget.ui.passphrase_input.handle_ime(ev),
        };
        if matches!(
            outcome,
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved
        ) {
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
        }
    } else if widget.ui.hidden_ssid_mode {
        let outcome = widget.ui.hidden_ssid_input.handle_ime(ev);
        if matches!(
            outcome,
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved
        ) {
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
        }
    } else if widget.ui.ap_config_mode {
        let outcome = match widget.ui.ap_active_field {
            WifiApField::Ssid => widget.ui.ap_ssid_input.handle_ime(ev),
            WifiApField::Passphrase => widget.ui.ap_pass_input.handle_ime(ev),
        };
        if matches!(
            outcome,
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved
        ) {
            widget
                .ui
                .remeasure_active_input(env.fonts, ctx.bridge_mut());
        }
    }
}

pub(crate) fn handle_prompt_submit(widget: &mut WifiWidget, ctx: &mut WidgetCtx<'_, WifiMsg>) {
    let Some(prompt) = widget.ui.pending_prompt.clone() else {
        return;
    };
    let mut pass = widget.ui.passphrase_input.text().to_owned();
    let mut user = widget.ui.username_input.text().to_owned();
    let allow_empty_pass = matches!(
        prompt.backend,
        PromptBackend::NmConnect { hidden: true, .. }
    );
    if !allow_empty_pass && pass.is_empty() {
        zeroize_string(&mut pass);
        zeroize_string(&mut user);
        return;
    }

    widget.ui.clear_agent_prompt();
    let Ok(dbus) = ctx.bridge().dbus() else {
        zeroize_string(&mut pass);
        zeroize_string(&mut user);
        return;
    };

    match prompt.backend {
        PromptBackend::Iwd { request_id, .. } => {
            #[cfg(feature = "wifi-iwd")]
            {
                let reply = if prompt.needs_username {
                    IwdAgentReply::UserNameAndPassword {
                        username: std::mem::take(&mut user),
                        password: std::mem::take(&mut pass),
                    }
                } else {
                    IwdAgentReply::Passphrase(std::mem::take(&mut pass))
                };
                let _ = dbus.iwd().reply_agent(request_id, reply);
                widget.ui.set_pending(prompt.network_path, "Connecting");
                ctx.play_sound(SoundCue::TabChanged);
            }
            #[cfg(not(feature = "wifi-iwd"))]
            let _ = (dbus, request_id);
        }
        PromptBackend::NmAgent {
            request_id,
            setting_name,
        } => {
            #[cfg(feature = "wifi-nm")]
            {
                let mut map = HashMap::new();
                if setting_name == "802-1x" {
                    if !user.is_empty() {
                        map.insert(String::from("identity"), std::mem::take(&mut user));
                    }
                    map.insert(String::from("password"), std::mem::take(&mut pass));
                } else {
                    map.insert(String::from("psk"), std::mem::take(&mut pass));
                }
                let _ = dbus
                    .nm()
                    .reply_secret_agent(request_id, NmSecretAgentReply::Secrets(map));
                widget.ui.set_pending(prompt.network_path, "Connecting");
                ctx.play_sound(SoundCue::TabChanged);
            }
            #[cfg(not(feature = "wifi-nm"))]
            let _ = (dbus, request_id, setting_name);
        }
        PromptBackend::NmConnect {
            ssid,
            device_path,
            security,
            lock_bssid,
            hidden,
        } => {
            #[cfg(feature = "wifi-nm")]
            {
                let effective_sec = if hidden && pass.is_empty() {
                    NmWifiSecurity::Open
                } else {
                    security
                };
                let mut opts = WifiConnectOptions::new()
                    .security(effective_sec)
                    .hidden(hidden)
                    .lock_bssid(lock_bssid);
                if !device_path.is_empty() {
                    opts = opts.device_path(device_path);
                }
                if !pass.is_empty() {
                    opts = opts.password(std::mem::take(&mut pass));
                }
                if let Err(err) = dbus.nm().connect_wifi(&ssid, &opts) {
                    widget.ui.last_error = Some(err.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                } else {
                    widget.ui.set_pending(prompt.network_path, "Connecting");
                    widget.ui.last_error = None;
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            #[cfg(not(feature = "wifi-nm"))]
            let _ = (dbus, ssid, device_path, security, lock_bssid, hidden);
        }
    }
    zeroize_string(&mut pass);
    zeroize_string(&mut user);
}

pub(crate) fn handle_prompt_cancel(widget: &mut WifiWidget, ctx: &mut WidgetCtx<'_, WifiMsg>) {
    if let Some(prompt) = widget.ui.clear_agent_prompt()
        && let Ok(dbus) = ctx.bridge().dbus()
    {
        match prompt.backend {
            PromptBackend::Iwd { request_id, .. } => {
                #[cfg(feature = "wifi-iwd")]
                let _ = dbus.iwd().reply_agent(request_id, IwdAgentReply::Cancelled);
                #[cfg(not(feature = "wifi-iwd"))]
                let _ = (dbus, request_id);
            }
            PromptBackend::NmAgent { request_id, .. } => {
                #[cfg(feature = "wifi-nm")]
                let _ = dbus
                    .nm()
                    .reply_secret_agent(request_id, NmSecretAgentReply::Cancelled);
                #[cfg(not(feature = "wifi-nm"))]
                let _ = (dbus, request_id);
            }
            PromptBackend::NmConnect { .. } => {}
        }
    }
    ctx.play_sound(SoundCue::DialogCancel);
}

pub(crate) fn handle_hidden_submit(
    widget: &mut WifiWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, WifiMsg>,
) {
    let ssid = widget.ui.hidden_ssid_input.text().trim().to_owned();
    if ssid.is_empty() {
        return;
    }
    let iwd = widget.effective_iwd(env);
    let Some(dev) =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref())
    else {
        return;
    };
    widget.ui.close_hidden_ssid();
    #[cfg(not(any(feature = "wifi-iwd", feature = "wifi-nm")))]
    let _ = ctx;

    match dev.backend {
        PrimaryWifiBackend::Iwd =>
        {
            #[cfg(feature = "wifi-iwd")]
            if let Ok(dbus) = ctx.bridge().dbus() {
                if let Err(err) = dbus.iwd().connect_hidden_network(&dev.device_path, &ssid) {
                    widget.ui.last_error = Some(err.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                } else {
                    widget.ui.set_pending(dev.device_path, "Connecting");
                    widget.ui.last_error = None;
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
        }
        PrimaryWifiBackend::NetworkManager => {
            #[cfg(feature = "wifi-nm")]
            {
                let prompt = WifiAgentPrompt::for_nm_connect(
                    ssid,
                    dev.device_path.clone(),
                    dev.device_path,
                    NmWifiSecurity::WpaPsk,
                    false,
                    true,
                );
                widget.ui.open_agent_prompt(prompt);
                widget
                    .ui
                    .remeasure_active_input(env.fonts, ctx.bridge_mut());
                ctx.play_sound(SoundCue::MenuPopup);
            }
        }
        PrimaryWifiBackend::None => {}
    }
}

pub(crate) fn handle_popup_scroll(widget: &mut WifiWidget, sc: ScrollEvent, env: &HostEnv<'_>) {
    let step = scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let iwd = widget.effective_iwd(env);
    let dev =
        WifiUiState::active_device(env.snapshots, iwd, widget.ui.selected_interface.as_deref());
    let total =
        WifiUiState::unified_network_rows(env.snapshots, iwd, dev.as_ref(), widget.ui.band_filter)
            .len();
    let max_idx = total.saturating_sub(1);
    let next = if step > 0 {
        widget.ui.scroll_index.saturating_add(step as usize)
    } else {
        widget
            .ui
            .scroll_index
            .saturating_sub(step.unsigned_abs() as usize)
    };
    widget.ui.scroll_index = next.min(max_idx);
}
