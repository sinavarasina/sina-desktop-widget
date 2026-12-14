//! Standalone `iwd` Wi-Fi management handlers, network stack auto-detection, and
//! interactive `net.connman.iwd.Agent` passphrase / 802.1X flows.

use waywi::dbus::{
    DbusNameOwnerEvent, IwdAgentEvent, IwdAgentReply, IwdDeviceMode, IwdSnapshot,
};
use waywi::prelude::*;

use crate::app::handlers::events::scroll_direction_y;
use crate::app::handlers::ipc::close_other_overlays;
use crate::app::state::{Msg, SoundCue, State};
use crate::app::wifi::{
    WifiAgentPrompt, WifiApField, WifiMenuAction, WifiPromptField, WifiUiState,
};
use crate::widgets::wifi_popup::WIFI_POPUP_WIDTH;

pub fn handle_network_stack_name_owner(state: &mut State, ev: DbusNameOwnerEvent) {
    let present = ev.is_present();
    match ev.name.as_str() {
        "org.freedesktop.NetworkManager" => {
            state.net_stack.nm_running = present;
            if !present {
                state.nm = None;
            }
        }
        "net.connman.iwd" => {
            state.net_stack.iwd_running = present;
            if !present {
                state.iwd = IwdSnapshot::default();
                state.wifi_ui.pending_ops.clear();
                let _ = state.wifi_ui.clear_agent_prompt();
            }
        }
        "org.freedesktop.network1" => {
            state.net_stack.networkd_running = present;
            if !present {
                state.networkd = None;
            }
        }
        _ => {}
    }
}

pub fn handle_iwd_updated(state: &mut State, snap: IwdSnapshot, ctx: &EffectCtx<'_, Msg>) {
    state.wifi_ui.clear_settled_pending(&snap);

    // Complete 2-step SoftAP transitions automatically once `iwd` finishes switching `Device.Mode`.
    if let Some((ref dev_path, _, _)) = state.wifi_ui.pending_ap_start {
        if let Some(dev) = snap.devices.iter().find(|d| d.path == *dev_path) {
            if !dev.powered {
                state.wifi_ui.pending_ap_start = None;
            } else if dev.mode == IwdDeviceMode::Ap
                && !dev.access_point.as_ref().is_some_and(|a| a.started)
                && let Some((path, ssid, pass)) = state.wifi_ui.pending_ap_start.take()
                && let Ok(dbus) = ctx.dbus()
                && let Err(e) = dbus.iwd().start_ap(&path, &ssid, &pass)
            {
                state.wifi_ui.pending_ops.remove(&path);
                state.wifi_ui.last_error = Some(e.to_string());
                state.play_sound(SoundCue::DialogError, ctx);
            }
        } else {
            state.wifi_ui.pending_ap_start = None;
        }
    }
    if let Some(ref dev_path) = state.wifi_ui.pending_ap_stop_to_station {
        if let Some(dev) = snap.devices.iter().find(|d| d.path == *dev_path) {
            if dev.mode == IwdDeviceMode::Station {
                state.wifi_ui.pending_ap_stop_to_station = None;
            } else if dev.access_point.as_ref().is_none_or(|a| !a.started)
                && let Some(path) = state.wifi_ui.pending_ap_stop_to_station.take()
                && let Ok(dbus) = ctx.dbus()
                && let Err(e) = dbus.iwd().set_device_mode(&path, IwdDeviceMode::Station)
            {
                state.wifi_ui.pending_ops.remove(&path);
                state.wifi_ui.last_error = Some(e.to_string());
                state.play_sound(SoundCue::DialogError, ctx);
            }
        } else {
            state.wifi_ui.pending_ap_stop_to_station = None;
        }
    }

    if state.nm.is_none() {
        state
            .sounds
            .observe_iwd(&snap, state.notifications.mutes_sounds(), ctx);
    }
    state.iwd = snap;
}

pub fn handle_iwd_agent_event(state: &mut State, ev: IwdAgentEvent, ctx: &EffectCtx<'_, Msg>) {
    match ev {
        IwdAgentEvent::Registered => {}
        IwdAgentEvent::Request(req) => {
            if let Some(prompt) = WifiAgentPrompt::from_request(&req, &state.iwd) {
                state.wifi_ui.open_agent_prompt(prompt);
                if !state.wifi_ui.is_popup_open() {
                    close_other_overlays(state, Some("wifi"));
                    state.wifi_ui.popup_left_x = (state.bar_width - WIFI_POPUP_WIDTH - 120.0).max(8.0);
                    state.wifi_ui.open_popup();
                }
                state.play_sound(SoundCue::MenuPopup, ctx);
            }
        }
        IwdAgentEvent::Cancelled { reason } => {
            let _ = state.wifi_ui.clear_agent_prompt();
            if !reason.trim().is_empty() && reason != "user-canceled" {
                state.wifi_ui.last_error = Some(format!("Auth cancelled: {reason}"));
            }
        }
        IwdAgentEvent::Released => {
            let _ = state.wifi_ui.clear_agent_prompt();
        }
        IwdAgentEvent::Error(err) => {
            let _ = state.wifi_ui.clear_agent_prompt();
            state.wifi_ui.last_error = Some(err);
            state.play_sound(SoundCue::DialogError, ctx);
        }
        _ => {}
    }
}

pub fn open_wifi_popup(state: &mut State, anchor_x: Option<f32>, ctx: &EffectCtx<'_, Msg>) {
    let raw_left = anchor_x
        .map(|x| x - WIFI_POPUP_WIDTH * 0.5)
        .unwrap_or_else(|| state.bar_width - WIFI_POPUP_WIDTH - 120.0);
    let max_left = (state.bar_width - WIFI_POPUP_WIDTH - 8.0).max(8.0);
    state.wifi_ui.popup_left_x = raw_left.clamp(8.0, max_left);
    close_other_overlays(state, Some("wifi"));
    if state.iwd.devices.is_empty()
        && let Ok(dbus) = ctx.dbus()
        && let Some(snap) = dbus.iwd().cached_snapshot()
    {
        state.iwd = snap;
    }
    state.wifi_ui.open_popup();
    state.play_sound(SoundCue::MenuPopup, ctx);
}

pub fn toggle_wifi_popup(state: &mut State, anchor_x: Option<f32>, ctx: &EffectCtx<'_, Msg>) {
    if state.wifi_ui.is_popup_open() {
        close_wifi_popup_with_cancel(state, ctx);
        state.play_sound(SoundCue::MenuPopdown, ctx);
    } else {
        open_wifi_popup(state, anchor_x, ctx);
    }
}

pub fn close_wifi_popup_with_cancel(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    if let Some(prompt) = state.wifi_ui.clear_agent_prompt()
        && let Ok(dbus) = ctx.dbus()
    {
        let _ = dbus
            .iwd()
            .reply_agent(prompt.request_id, IwdAgentReply::Cancelled);
    }
    state.wifi_ui.close_popup();
}

pub fn handle_wifi_bar_pointer(state: &mut State, ev: PointerEvent, ctx: &EffectCtx<'_, Msg>) {
    match ev.button {
        Some(MouseButton::Left) => toggle_wifi_popup(state, Some(ev.position.x.get()), ctx),
        Some(MouseButton::Right) => handle_wifi_toggle_power(state, ctx),
        _ => {}
    }
}

pub fn handle_wifi_toggle_ap_config(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    if let Some(dev) = WifiUiState::primary_device(&state.iwd)
        && (dev.ap_started || dev.mode == IwdDeviceMode::Ap)
    {
        handle_wifi_ap_stop(state, ctx);
        return;
    }
    let default_ssid = state
        .sysinfo
        .hostname
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || String::from("Sina-Hotspot"),
            |host| format!("{host}-Hotspot"),
        );
    state.wifi_ui.toggle_ap_config(&default_ssid);
    state.play_sound(SoundCue::TabChanged, ctx);
}

pub fn handle_wifi_ap_start(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    let ssid = state.wifi_ui.ap_ssid_input.text().trim().to_owned();
    let pass = state.wifi_ui.ap_pass_input.text().to_owned();
    if ssid.is_empty() || ssid.len() > 32 {
        state.wifi_ui.last_error = Some(String::from("Hotspot SSID must be 1–32 characters"));
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }
    if !(8..=63).contains(&pass.len()) {
        state.wifi_ui.last_error = Some(String::from("Hotspot passphrase must be 8–63 characters"));
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }
    let Some(dev) = WifiUiState::primary_device(&state.iwd) else {
        state.wifi_ui.last_error = Some(String::from("No wireless device available"));
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    };
    if !dev.powered {
        state.wifi_ui.last_error = Some(String::from("Power on Wi-Fi radio first"));
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }
    state.wifi_ui.close_ap_config();
    state.wifi_ui.last_error = None;
    state
        .wifi_ui
        .set_pending(dev.device_path.clone(), "starting ap");

    let Ok(dbus) = ctx.dbus() else {
        if dev.mode != IwdDeviceMode::Ap {
            state.wifi_ui.pending_ap_start = Some((dev.device_path, ssid, pass));
        }
        return;
    };
    if dev.mode == IwdDeviceMode::Ap {
        if let Err(e) = dbus.iwd().start_ap(&dev.device_path, &ssid, &pass) {
            state.wifi_ui.pending_ops.remove(&dev.device_path);
            state.wifi_ui.last_error = Some(e.to_string());
            state.play_sound(SoundCue::DialogError, ctx);
            return;
        }
    } else {
        state.wifi_ui.pending_ap_start = Some((dev.device_path.clone(), ssid, pass));
        if let Err(e) = dbus
            .iwd()
            .set_device_mode(&dev.device_path, IwdDeviceMode::Ap)
        {
            state.wifi_ui.pending_ap_start = None;
            state.wifi_ui.pending_ops.remove(&dev.device_path);
            state.wifi_ui.last_error = Some(e.to_string());
            state.play_sound(SoundCue::DialogError, ctx);
            return;
        }
    }
    state.play_sound(SoundCue::ToggleOn, ctx);
}

pub fn handle_wifi_ap_stop(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    let Some(dev) = WifiUiState::primary_device(&state.iwd) else {
        return;
    };
    state.wifi_ui.pending_ap_start = None;
    state.wifi_ui.close_ap_config();
    state.wifi_ui.last_error = None;
    state
        .wifi_ui
        .set_pending(dev.device_path.clone(), "stopping ap");

    let Ok(dbus) = ctx.dbus() else {
        if dev.ap_started {
            state.wifi_ui.pending_ap_stop_to_station = Some(dev.device_path);
        }
        return;
    };
    if dev.ap_started {
        state.wifi_ui.pending_ap_stop_to_station = Some(dev.device_path.clone());
        if let Err(e) = dbus.iwd().stop_ap(&dev.device_path) {
            state.wifi_ui.pending_ap_stop_to_station = None;
            state.wifi_ui.pending_ops.remove(&dev.device_path);
            state.wifi_ui.last_error = Some(e.to_string());
            state.play_sound(SoundCue::DialogError, ctx);
            return;
        }
    } else if dev.mode == IwdDeviceMode::Ap
        && let Err(e) = dbus
            .iwd()
            .set_device_mode(&dev.device_path, IwdDeviceMode::Station)
    {
        state.wifi_ui.pending_ops.remove(&dev.device_path);
        state.wifi_ui.last_error = Some(e.to_string());
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }
    state.play_sound(SoundCue::ToggleOff, ctx);
}

pub fn handle_wifi_toggle_power(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    let Some(dev) = WifiUiState::primary_device(&state.iwd) else {
        return;
    };
    let next = !dev.powered;
    state.wifi_ui.last_error = None;
    let Ok(dbus) = ctx.dbus() else {
        return;
    };
    if let Err(e) = dbus.iwd().set_device_powered(&dev.device_path, next) {
        state.wifi_ui.last_error = Some(e.to_string());
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }
    state.play_sound(
        if next {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        },
        ctx,
    );
}

pub fn handle_wifi_scan(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    let Some(dev) = WifiUiState::primary_device(&state.iwd) else {
        return;
    };
    state.wifi_ui.last_error = None;
    let Ok(dbus) = ctx.dbus() else {
        return;
    };
    state.wifi_ui.set_pending(dev.device_path.clone(), "scanning");
    if let Err(e) = dbus.iwd().scan(&dev.device_path) {
        state.wifi_ui.pending_ops.remove(&dev.device_path);
        state.wifi_ui.last_error = Some(e.to_string());
        state.play_sound(SoundCue::DialogError, ctx);
    } else {
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_wifi_network_pointer(
    state: &mut State,
    path: String,
    ev: PointerEvent,
    ctx: &EffectCtx<'_, Msg>,
) {
    let Some(net) = state.iwd.networks.iter().find(|n| n.path == path).cloned() else {
        return;
    };
    let menu_open_for_this = state.wifi_ui.menu_path.as_deref() == Some(path.as_str());
    match ev.button {
        Some(MouseButton::Left) => {
            if net.connected || net.known_network_path.is_some() {
                state.wifi_ui.menu_path = if menu_open_for_this { None } else { Some(path) };
            } else {
                state.wifi_ui.menu_path = None;
                connect_iwd_network(state, &path, ctx);
            }
        }
        Some(MouseButton::Right) => {
            state.wifi_ui.menu_path = if menu_open_for_this { None } else { Some(path) };
        }
        _ => {}
    }
}

fn connect_iwd_network(state: &mut State, network_path: &str, ctx: &EffectCtx<'_, Msg>) {
    state.wifi_ui.last_error = None;
    let Ok(dbus) = ctx.dbus() else {
        return;
    };
    state
        .wifi_ui
        .set_pending(network_path.to_owned(), "connecting");
    if let Err(e) = dbus.iwd().connect_network(network_path) {
        state.wifi_ui.pending_ops.remove(network_path);
        state.wifi_ui.last_error = Some(e.to_string());
        state.play_sound(SoundCue::DialogError, ctx);
    } else {
        state.play_sound(SoundCue::ToggleOn, ctx);
    }
}

pub fn handle_wifi_network_menu_action(
    state: &mut State,
    path: String,
    action: WifiMenuAction,
    ctx: &EffectCtx<'_, Msg>,
) {
    let Some(net) = state.iwd.networks.iter().find(|n| n.path == path).cloned() else {
        return;
    };
    state.wifi_ui.menu_path = None;
    state.wifi_ui.last_error = None;

    let Ok(dbus) = ctx.dbus() else {
        return;
    };
    match action {
        WifiMenuAction::Connect => connect_iwd_network(state, &path, ctx),
        WifiMenuAction::Disconnect => {
            state
                .wifi_ui
                .set_pending(net.device_path.clone(), "disconnecting");
            if let Err(e) = dbus.iwd().disconnect(&net.device_path) {
                state.wifi_ui.pending_ops.remove(&net.device_path);
                state.wifi_ui.last_error = Some(e.to_string());
                state.play_sound(SoundCue::DialogError, ctx);
            } else {
                state.play_sound(SoundCue::ToggleOff, ctx);
            }
        }
        WifiMenuAction::ToggleAutoConnect => {
            if let Some(known_path) = net.known_network_path.as_deref() {
                let current = state
                    .iwd
                    .known_networks
                    .iter()
                    .find(|k| k.path == known_path)
                    .is_some_and(|k| k.auto_connect);
                let next = !current;
                if let Err(e) = dbus.iwd().set_known_auto_connect(known_path, next) {
                    state.wifi_ui.last_error = Some(e.to_string());
                    state.play_sound(SoundCue::DialogError, ctx);
                } else {
                    state.play_sound(
                        if next {
                            SoundCue::ToggleOn
                        } else {
                            SoundCue::ToggleOff
                        },
                        ctx,
                    );
                }
            }
        }
        WifiMenuAction::Forget => {
            if let Some(known_path) = net.known_network_path.as_deref() {
                if let Err(e) = dbus.iwd().forget_known_network(known_path) {
                    state.wifi_ui.last_error = Some(e.to_string());
                    state.play_sound(SoundCue::DialogError, ctx);
                } else {
                    state.play_sound(SoundCue::ToggleOff, ctx);
                }
            }
        }
    }
}

pub fn handle_wifi_input_key(state: &mut State, ev: KeyEvent, ctx: &mut EffectCtx<'_, Msg>) {
    if state.wifi_ui.pending_prompt.is_some() {
        if ev.key == Key::Tab
            && state
                .wifi_ui
                .pending_prompt
                .as_ref()
                .is_some_and(|p| p.needs_username)
        {
            state.wifi_ui.active_field = match state.wifi_ui.active_field {
                WifiPromptField::Username => WifiPromptField::Passphrase,
                WifiPromptField::Passphrase => WifiPromptField::Username,
            };
            state.wifi_ui.remeasure_active_input(ctx);
            return;
        }
        let outcome = match state.wifi_ui.active_field {
            WifiPromptField::Username => state.wifi_ui.username_input.handle_key(&ev),
            WifiPromptField::Passphrase => state.wifi_ui.passphrase_input.handle_key(&ev),
        };
        match outcome {
            TextInputOutcome::Cancelled => handle_wifi_prompt_cancel(state, ctx),
            TextInputOutcome::Submitted => handle_wifi_prompt_submit(state, ctx),
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                state.wifi_ui.remeasure_active_input(ctx);
            }
            TextInputOutcome::Unchanged => {}
        }
        return;
    }

    if state.wifi_ui.hidden_ssid_mode {
        let outcome = state.wifi_ui.hidden_ssid_input.handle_key(&ev);
        match outcome {
            TextInputOutcome::Cancelled => {
                state.wifi_ui.close_hidden_ssid();
                state.play_sound(SoundCue::DialogCancel, ctx);
            }
            TextInputOutcome::Submitted => handle_wifi_hidden_submit(state, ctx),
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                state.wifi_ui.remeasure_active_input(ctx);
            }
            TextInputOutcome::Unchanged => {}
        }
        return;
    }

    if state.wifi_ui.ap_config_mode {
        if ev.key == Key::Tab {
            state.wifi_ui.ap_active_field = match state.wifi_ui.ap_active_field {
                WifiApField::Ssid => WifiApField::Passphrase,
                WifiApField::Passphrase => WifiApField::Ssid,
            };
            state.wifi_ui.remeasure_active_input(ctx);
            return;
        }
        let outcome = match state.wifi_ui.ap_active_field {
            WifiApField::Ssid => state.wifi_ui.ap_ssid_input.handle_key(&ev),
            WifiApField::Passphrase => state.wifi_ui.ap_pass_input.handle_key(&ev),
        };
        match outcome {
            TextInputOutcome::Cancelled => {
                state.wifi_ui.close_ap_config();
                state.play_sound(SoundCue::DialogCancel, ctx);
            }
            TextInputOutcome::Submitted => handle_wifi_ap_start(state, ctx),
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                state.wifi_ui.last_error = None;
                state.wifi_ui.remeasure_active_input(ctx);
            }
            TextInputOutcome::Unchanged => {}
        }
        return;
    }

    if ev.key == Key::Escape {
        close_wifi_popup_with_cancel(state, ctx);
        state.play_sound(SoundCue::MenuPopdown, ctx);
    }
}

pub fn handle_wifi_input_ime(state: &mut State, ev: ImeEvent, ctx: &mut EffectCtx<'_, Msg>) {
    let outcome = if state.wifi_ui.pending_prompt.is_some() {
        match state.wifi_ui.active_field {
            WifiPromptField::Username => state.wifi_ui.username_input.handle_ime(&ev),
            WifiPromptField::Passphrase => state.wifi_ui.passphrase_input.handle_ime(&ev),
        }
    } else if state.wifi_ui.hidden_ssid_mode {
        state.wifi_ui.hidden_ssid_input.handle_ime(&ev)
    } else if state.wifi_ui.ap_config_mode {
        match state.wifi_ui.ap_active_field {
            WifiApField::Ssid => state.wifi_ui.ap_ssid_input.handle_ime(&ev),
            WifiApField::Passphrase => state.wifi_ui.ap_pass_input.handle_ime(&ev),
        }
    } else {
        return;
    };
    if outcome.needs_redraw() {
        state.wifi_ui.remeasure_active_input(ctx);
    }
}

pub fn handle_wifi_prompt_submit(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    let Some(prompt) = state.wifi_ui.pending_prompt.clone() else {
        return;
    };
    let reply = if prompt.needs_username {
        IwdAgentReply::UserNameAndPassword {
            username: state.wifi_ui.username_input.text().to_owned(),
            password: state.wifi_ui.passphrase_input.text().to_owned(),
        }
    } else {
        IwdAgentReply::Passphrase(state.wifi_ui.passphrase_input.text().to_owned())
    };
    let _ = state.wifi_ui.clear_agent_prompt();
    if let Ok(dbus) = ctx.dbus()
        && let Err(e) = dbus.iwd().reply_agent(prompt.request_id, reply)
    {
        state.wifi_ui.last_error = Some(e.to_string());
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }
    state.play_sound(SoundCue::ToggleOn, ctx);
}

pub fn handle_wifi_prompt_cancel(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    if let Some(prompt) = state.wifi_ui.clear_agent_prompt()
        && let Ok(dbus) = ctx.dbus()
    {
        let _ = dbus
            .iwd()
            .reply_agent(prompt.request_id, IwdAgentReply::Cancelled);
    }
    state.play_sound(SoundCue::DialogCancel, ctx);
}

pub fn handle_wifi_hidden_submit(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    let ssid = state.wifi_ui.hidden_ssid_input.text().trim().to_owned();
    state.wifi_ui.close_hidden_ssid();
    if ssid.is_empty() {
        return;
    }
    let Some(dev) = WifiUiState::primary_device(&state.iwd) else {
        state.wifi_ui.last_error = Some(String::from("No wireless device available"));
        return;
    };
    let Ok(dbus) = ctx.dbus() else {
        return;
    };
    state
        .wifi_ui
        .set_pending(format!("{}#{ssid}", dev.device_path), "connecting");
    if let Err(e) = dbus.iwd().connect_hidden_network(&dev.device_path, &ssid) {
        state.wifi_ui.last_error = Some(e.to_string());
        state.play_sound(SoundCue::DialogError, ctx);
    } else {
        state.play_sound(SoundCue::ToggleOn, ctx);
    }
}

pub fn handle_wifi_popup_scroll(state: &mut State, sc: ScrollEvent) {
    let step = scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let total = WifiUiState::network_rows(&state.iwd).len();
    let max_idx = total.saturating_sub(1);
    let next = if step > 0 {
        state.wifi_ui.scroll_index.saturating_add(step as usize)
    } else {
        state
            .wifi_ui
            .scroll_index
            .saturating_sub(step.unsigned_abs() as usize)
    };
    state.wifi_ui.scroll_index = next.min(max_idx);
}
