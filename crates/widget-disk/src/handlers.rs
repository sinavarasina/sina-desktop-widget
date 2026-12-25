//! UDisks2 disk management popup handlers, Polkit mount/unmount/eject/poweroff, and LUKS unlock.

use sina_core::secret::zeroize_string;
use sina_core::sounds::SoundCue;
use sina_core::types::scroll_direction_y;
use sina_core::widget::{HostAction, HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

use crate::popup::DISK_POPUP_WIDTH;
use crate::state::{DiskMenuAction, DiskUiState};
use crate::{DiskMsg, DiskPopupHover, DiskWidget};

pub(crate) fn handle_udisks_updated(
    widget: &mut DiskWidget,
    snap: &UDisksSnapshot,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    widget.cached_udisks = None;
    widget.ui.clear_settled_pending(snap);
    let muted = ctx.sounds_muted();
    let (bridge, _, _, sounds) = ctx.all_services_mut();
    sounds.observe_udisks(snap, muted, bridge);
    maybe_run_auto_mount(widget, snap, ctx);
}

/// Dispatches non-interactive UDisks2 mounts for any newly present block devices matching
/// `config.auto_mount_removable` or `config.auto_mount_uuids` (boot + hotplug).
pub(crate) fn maybe_run_auto_mount(
    widget: &mut DiskWidget,
    snap: &UDisksSnapshot,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    let targets = widget.ui.collect_auto_mount_targets(snap, &widget.config);
    if targets.is_empty() {
        return;
    }
    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };
    let opts = UDisksMountOptions::new().interactive(false);
    for path in targets {
        widget.ui.set_pending(path.clone(), "mounting");
        if dbus.udisks().mount(&path, &opts).is_err() {
            widget.ui.pending_ops.remove(&path);
        }
    }
}

pub(crate) fn handle_toggle_auto_mount(
    widget: &mut DiskWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    widget.config.auto_mount_removable = !widget.config.auto_mount_removable;
    let enabled = widget.config.auto_mount_removable;
    ctx.save_config();
    if enabled {
        widget.ui.auto_mount_attempted.clear();
        let snap = widget.effective_udisks(env).clone();
        maybe_run_auto_mount(widget, &snap, ctx);
    }
    ctx.play_sound(if enabled {
        SoundCue::ToggleOn
    } else {
        SoundCue::ToggleOff
    });
}

pub(crate) fn handle_bar_pointer(
    widget: &mut DiskWidget,
    ev: PointerEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    match ev.button {
        Some(MouseButton::Left) => {
            let click_global_x = ev.position.x.get();
            let raw_left = click_global_x - DISK_POPUP_WIDTH * 0.5;
            let max_left = (env.viewport.bar_width - DISK_POPUP_WIDTH - 8.0).max(8.0);
            widget.ui.popup_left_x = raw_left.clamp(8.0, max_left);
            if !widget.ui.is_popup_open() {
                ctx.close_other_overlays(DiskWidget::ID);
                if env.snapshots.udisks.block_devices.is_empty()
                    && let Ok(dbus) = ctx.bridge().dbus()
                    && let Some(snap) = dbus.udisks().cached_snapshot()
                {
                    widget.cached_udisks = Some(snap);
                }
            }
            widget.ui.toggle_popup();
            if !widget.ui.is_popup_open() {
                widget.hover = DiskPopupHover::None;
            }
            let cue = if widget.ui.is_popup_open() {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            };
            ctx.play_sound(cue);
        }
        Some(MouseButton::Middle) if env.snapshots.disk_mounts.len() > 1 => {
            widget.ui.selected_mount_idx =
                (widget.ui.selected_mount_idx + 1) % env.snapshots.disk_mounts.len();
        }
        _ => {}
    }
}

pub(crate) fn handle_refresh(
    widget: &mut DiskWidget,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    widget.ui.last_error = None;
    if let Ok(dbus) = ctx.bridge().dbus()
        && let Some(snap) = dbus.udisks().cached_snapshot()
    {
        widget.ui.clear_settled_pending(&snap);
        if env.snapshots.udisks.block_devices.is_empty() {
            widget.cached_udisks = Some(snap);
        }
    }
    ctx.emit_action(HostAction::RequestDiskMountsRefresh);
}

pub(crate) fn handle_device_pointer(
    widget: &mut DiskWidget,
    path: String,
    ev: PointerEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    let Some(block) = widget
        .effective_udisks(env)
        .block_devices
        .iter()
        .find(|b| b.object_path == path)
        .cloned()
    else {
        return;
    };
    let menu_open_for_this = widget.ui.menu_path.as_deref() == Some(path.as_str());

    match ev.button {
        Some(MouseButton::Left) => {
            if block.is_encrypted && !block.is_unlocked() {
                widget.ui.menu_path = None;
                let label = block.display_label().to_owned();
                widget.ui.open_unlock_prompt(path, label);
            } else if block.has_filesystem && !block.is_mounted() {
                widget.ui.menu_path = None;
                widget.ui.last_error = None;
                if let Ok(dbus) = ctx.bridge().dbus() {
                    widget.ui.set_pending(path.clone(), "mounting");
                    if let Err(e) = dbus.udisks().mount(&path, &UDisksMountOptions::new()) {
                        widget.ui.pending_ops.remove(&path);
                        widget.ui.last_error = Some(e.to_string());
                        ctx.play_sound(SoundCue::DialogError);
                    }
                }
            } else {
                widget.ui.menu_path = if menu_open_for_this { None } else { Some(path) };
            }
        }
        Some(MouseButton::Right) => {
            widget.ui.menu_path = if menu_open_for_this { None } else { Some(path) };
        }
        _ => {}
    }
}

pub(crate) fn handle_device_menu_action(
    widget: &mut DiskWidget,
    path: String,
    action: DiskMenuAction,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    let udisks = widget.effective_udisks(env).clone();
    let Some(block) = udisks
        .block_devices
        .iter()
        .find(|b| b.object_path == path)
        .cloned()
    else {
        return;
    };
    widget.ui.menu_path = None;
    widget.ui.last_error = None;

    if action == DiskMenuAction::UnlockPrompt {
        let label = block.display_label().to_owned();
        widget.ui.open_unlock_prompt(path, label);
        return;
    }

    if action == DiskMenuAction::ToggleAutoMount {
        if let Some(stable_id) = DiskUiState::block_auto_mount_id(&udisks, &block) {
            let enabled = widget.config.toggle_auto_mount_id(stable_id.clone());
            ctx.save_config();
            if enabled {
                widget.ui.manually_unmounted_ids.remove(&stable_id);
                widget.ui.auto_mount_attempted.remove(&path);
                maybe_run_auto_mount(widget, &udisks, ctx);
            }
            ctx.play_sound(if enabled {
                SoundCue::ToggleOn
            } else {
                SoundCue::ToggleOff
            });
        }
        return;
    }

    let Ok(dbus) = ctx.bridge().dbus() else {
        return;
    };

    match action {
        DiskMenuAction::Mount => {
            if let Some(stable_id) = DiskUiState::block_auto_mount_id(&udisks, &block) {
                widget.ui.manually_unmounted_ids.remove(&stable_id);
            }
            widget.ui.set_pending(path.clone(), "mounting");
            if let Err(e) = dbus.udisks().mount(&path, &UDisksMountOptions::default()) {
                widget.ui.pending_ops.remove(&path);
                widget.ui.last_error = Some(e.to_string());
                ctx.play_sound(SoundCue::DialogError);
            }
        }
        DiskMenuAction::Unmount { force } => {
            widget.ui.record_manual_unmount(&udisks, &block);
            widget.ui.set_pending(path.clone(), "unmounting");
            if let Err(e) = dbus.udisks().unmount(&path, force, true) {
                widget.ui.pending_ops.remove(&path);
                widget.ui.last_error = Some(e.to_string());
                ctx.play_sound(SoundCue::DialogError);
            }
        }
        DiskMenuAction::ToggleAutoMount | DiskMenuAction::UnlockPrompt => {}
        DiskMenuAction::Lock => {
            widget.ui.record_manual_unmount(&udisks, &block);
            let lock_path = if block.is_encrypted {
                Some(block.object_path.clone())
            } else {
                block.crypto_backing_device.clone()
            };
            if let Some(target_path) = lock_path {
                widget.ui.set_pending(target_path.clone(), "locking");
                if let Err(e) = dbus.udisks().lock(&target_path, true) {
                    widget.ui.pending_ops.remove(&target_path);
                    widget.ui.last_error = Some(e.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
        }
        DiskMenuAction::Eject => {
            widget.ui.record_manual_unmount(&udisks, &block);
            if let Some(drive) = udisks.drive_for_block(&block) {
                let drive_path = drive.object_path.clone();
                widget.ui.set_pending(drive_path.clone(), "ejecting");
                if let Err(e) = dbus.udisks().eject(&drive_path, true) {
                    widget.ui.pending_ops.remove(&drive_path);
                    widget.ui.last_error = Some(e.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
        }
        DiskMenuAction::PowerOff => {
            widget.ui.record_manual_unmount(&udisks, &block);
            if let Some(drive) = udisks.drive_for_block(&block) {
                let drive_path = drive.object_path.clone();
                widget.ui.set_pending(drive_path.clone(), "powering off");
                if let Err(e) = dbus.udisks().power_off(&drive_path, true) {
                    widget.ui.pending_ops.remove(&drive_path);
                    widget.ui.last_error = Some(e.to_string());
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
        }
    }
}

pub(crate) fn handle_unlock_key(
    widget: &mut DiskWidget,
    ev: &KeyEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    if widget.ui.unlock_target.is_none() {
        if ev.key == Key::Escape {
            widget.ui.close_popup();
            widget.hover = DiskPopupHover::None;
            ctx.play_sound(SoundCue::MenuPopdown);
        }
        return;
    }

    let outcome = widget.ui.unlock_input.handle_key(ev);
    match outcome {
        TextInputOutcome::Cancelled => {
            widget.ui.close_unlock_prompt();
            ctx.play_sound(SoundCue::DialogCancel);
        }
        TextInputOutcome::Submitted => handle_unlock_submit(widget, ctx),
        TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
            widget
                .ui
                .remeasure_unlock_input(env.fonts, ctx.bridge_mut());
        }
        TextInputOutcome::Unchanged => {}
    }
}

pub(crate) fn handle_unlock_ime(
    widget: &mut DiskWidget,
    ev: &ImeEvent,
    env: &HostEnv<'_>,
    ctx: &mut WidgetCtx<'_, DiskMsg>,
) {
    if widget.ui.unlock_target.is_none() {
        return;
    }
    let outcome = widget.ui.unlock_input.handle_ime(ev);
    if outcome.needs_redraw() {
        widget
            .ui
            .remeasure_unlock_input(env.fonts, ctx.bridge_mut());
    }
}

pub(crate) fn handle_unlock_submit(widget: &mut DiskWidget, ctx: &mut WidgetCtx<'_, DiskMsg>) {
    let Some(target_path) = widget.ui.unlock_target.take() else {
        return;
    };
    let mut passphrase = widget.ui.unlock_input.text().to_owned();
    widget.ui.close_unlock_prompt();

    if let Ok(dbus) = ctx.bridge().dbus() {
        widget.ui.last_error = None;
        widget.ui.set_pending(target_path.clone(), "unlocking");
        if let Err(e) = dbus.udisks().unlock(&target_path, &passphrase, true) {
            widget.ui.pending_ops.remove(&target_path);
            widget.ui.last_error = Some(e.to_string());
            ctx.play_sound(SoundCue::DialogError);
        }
    }
    zeroize_string(&mut passphrase);
}

pub(crate) fn handle_popup_scroll(widget: &mut DiskWidget, sc: ScrollEvent, env: &HostEnv<'_>) {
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
    let total = DiskUiState::user_blocks(widget.effective_udisks(env)).len();
    let max_idx = total.saturating_sub(1);
    widget.ui.scroll_index = next.min(max_idx);
}
