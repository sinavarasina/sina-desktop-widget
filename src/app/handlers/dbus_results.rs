//! Centralized asynchronous D-Bus lane outcome router (TrayMenu, PolkitAuth, Portal/FileManager1
//! fallbacks, Bluetooth, UDisks2, Logind, and IWD).

use std::path::Path;

use waywi::desktop::spawn_detached;
use waywi::prelude::*;

use crate::app::state::{Msg, SoundCue, State};

use super::clipboard::{CLIPBOARD_POLKIT_ACTION_ID, finish_clipboard_auth};

pub fn handle_dbus_action_result(
    state: &mut State,
    res: DbusActionResult,
    ctx: &mut EffectCtx<'_, Msg>,
) {
    let had_error = res.error.is_some();

    if let DbusActionReply::TrayMenu(layout) = res.reply {
        if layout.parent_id != 0 {
            if let Some(menu) = state.tray_menu.as_mut()
                && menu.bus_name == layout.service
                && menu.menu_path == layout.menu_path
            {
                if menu.pending_submenu_parent == Some(layout.parent_id) {
                    menu.pending_submenu_parent = None;
                }
                if let Some(slot) = menu
                    .submenu_stack
                    .iter_mut()
                    .rev()
                    .find(|(pid, _, _)| *pid == layout.parent_id)
                {
                    if !layout.items.is_empty() {
                        slot.2 = layout.items;
                    }
                } else if !layout.items.is_empty() {
                    let title = menu
                        .active_items()
                        .iter()
                        .find(|i| i.id == layout.parent_id)
                        .map(|i| i.label.replace('_', ""))
                        .unwrap_or_else(|| String::from("Submenu"));
                    menu.submenu_stack.push((layout.parent_id, title, layout.items));
                }
            }
            return;
        }
        if let Some(pending) = state.pending_tray_menu.take() {
            if pending.bus_name == layout.service && pending.menu_path == layout.menu_path {
                if !layout.items.is_empty() {
                    state.tray_menu = Some(crate::app::types::TrayMenuPopup {
                        service: pending.service,
                        bus_name: pending.bus_name,
                        menu_path: pending.menu_path,
                        anchor_x: pending.anchor_x,
                        items: layout.items,
                        submenu_stack: Vec::new(),
                        pending_submenu_parent: None,
                    });
                } else if let Ok(dbus) = ctx.dbus() {
                    let _ = dbus
                        .tray()
                        .context_menu(&pending.bus_name, &pending.object_path, 0, 0);
                }
            } else {
                state.pending_tray_menu = Some(pending);
            }
        }
        return;
    }

    if let DbusActionReply::PolkitAuth(auth) = res.reply {
        if res.target == CLIPBOARD_POLKIT_ACTION_ID
            && let Some(pending) = state.clipboard.take_pending_auth()
        {
            finish_clipboard_auth(state, pending.id, pending.action, auth.is_authorized, ctx);
        }
        return;
    }

    if res.lane == DbusActionLane::System
        && had_error
        && res.target == CLIPBOARD_POLKIT_ACTION_ID
        && state.clipboard.take_pending_auth().is_some()
    {
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    }

    if res.lane == DbusActionLane::Desktop && had_error {
        if let Some(pending) = state.pending_tray_menu.take()
            && pending.bus_name == res.target
        {
            if let Ok(dbus) = ctx.dbus() {
                let _ = dbus
                    .tray()
                    .context_menu(&pending.bus_name, &pending.object_path, 0, 0);
            }
            return;
        }
        if res.operation.starts_with("FileManager1.") {
            fallback_open_file_manager_target(&res.target, ctx);
            return;
        }
    }

    if res.lane == DbusActionLane::Portal && had_error && res.operation.starts_with("portal.OpenURI.") {
        let target = if res.operation == "portal.OpenURI.OpenDirectory" {
            Path::new(&res.target)
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| res.target.clone())
        } else {
            res.target.clone()
        };
        let _ = spawn_detached("xdg-open", [target]);
        return;
    }

    if matches!(
        res.lane,
        DbusActionLane::BluetoothDevice | DbusActionLane::BluetoothAdapter
    ) {
        state.bt_ui.pending_ops.remove(&res.target);
        state.bt_ui.last_error = res.error.map(|e| clean_dbus_error(&e));
    } else if res.lane == DbusActionLane::Iwd {
        state.wifi_ui.pending_ops.remove(&res.target);
        if had_error {
            state.wifi_ui.pending_ap_start = None;
            state.wifi_ui.pending_ap_stop_to_station = None;
        }
        state.wifi_ui.last_error = res.error.map(|e| clean_dbus_error(&e));
    } else if res.target.starts_with("/org/freedesktop/UDisks2/") {
        state.disk_ui.pending_ops.remove(&res.target);
        state.disk_ui.last_error = res.error.map(|e| clean_dbus_error(&e));
        if state.disk_ui.last_error.is_none()
            && let Ok(mounts) = waywi::system::disk::read_disk_mounts()
        {
            state.apply_disk_mounts(mounts);
        }
    } else if res.target.starts_with("/org/freedesktop/login1") {
        state.quick_menu.power_error = res.error.map(|e| clean_dbus_error(&e));
    }

    if had_error {
        state.play_sound(SoundCue::DialogError, ctx);
    }
}

fn fallback_open_file_manager_target(uri_or_path: &str, ctx: &EffectCtx<'_, Msg>) {
    let path = waywi::desktop::file_uri_to_path(uri_or_path)
        .unwrap_or_else(|| Path::new(uri_or_path).to_path_buf());
    if let Ok(dbus) = ctx.dbus()
        && dbus
            .portal()
            .open_directory(&path, &PortalOpenUriOptions::default())
            .is_ok()
    {
        return;
    }
    let dir = path.parent().unwrap_or(path.as_path());
    let _ = spawn_detached("xdg-open", [dir.as_os_str()]);
}

#[must_use]
pub fn clean_dbus_error(raw: &str) -> String {
    let trimmed = raw
        .trim_start_matches("D-Bus error: ")
        .trim_start_matches("Filesystem.Mount failed: ")
        .trim_start_matches("Filesystem.Unmount failed: ")
        .trim_start_matches("Drive.Eject failed: ")
        .trim_start_matches("Drive.PowerOff failed: ")
        .trim_start_matches("Encrypted.Unlock failed: ")
        .trim_start_matches("Encrypted.Lock failed: ");
    if let Some((_, msg)) = trimmed.split_once(": ") {
        msg.trim().to_owned()
    } else {
        trimmed.trim().to_owned()
    }
}
