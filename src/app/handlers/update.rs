//! Message dispatch and state transitions.

use std::sync::Arc;

use waywi::prelude::*;

use crate::app::audio::AudioSnapshotExt;

use crate::app::config::DesktopPoseMode;
use crate::app::state::{AudioControlTarget, Msg, SoundCue, State};

use super::annotate::{
    handle_annotate_clear_all, handle_annotate_clear_workspace, handle_annotate_key,
    handle_annotate_pointer_down, handle_annotate_pointer_move, handle_annotate_pointer_up,
    handle_annotate_redo, handle_annotate_scroll, handle_annotate_set_color,
    handle_annotate_set_tool, handle_annotate_tablet, handle_annotate_toggle_pin,
    handle_annotate_touch, handle_annotate_undo, handle_close_annotate,
};
use super::audio::{
    handle_audio_updated, handle_mixer_balance_scroll, handle_mixer_balance_seek,
    handle_mixer_bar_pointer, handle_mixer_capture_scroll, handle_mixer_capture_seek_click,
    handle_mixer_master_seek_click, handle_mixer_move_stream, handle_mixer_routing_scroll,
    handle_mixer_select_device, handle_mixer_select_port, handle_mixer_select_profile,
    handle_mixer_set_target, handle_mixer_stream_scroll, handle_mixer_stream_seek_click,
    handle_mixer_toggle_profiles, handle_mixer_toggle_routing, handle_mixer_toggle_stream_route,
};
use super::bluetooth::{
    handle_bluetooth_agent_event, handle_bt_agent_decision, handle_bt_bar_pointer,
    handle_bt_device_menu_action, handle_bt_device_pointer, handle_bt_popup_scroll,
    handle_bt_toggle_discoverable, handle_bt_toggle_power, handle_bt_toggle_scan,
    handle_dbus_action_result,
};
use super::disk::{
    handle_disk_bar_pointer, handle_disk_device_menu_action, handle_disk_device_pointer,
    handle_disk_popup_scroll, handle_disk_refresh, handle_disk_unlock_ime, handle_disk_unlock_key,
    handle_disk_unlock_submit, handle_udisks_updated,
};
use super::drun::{
    handle_drun_ime, handle_drun_key, handle_drun_launch_index, handle_drun_scroll,
    handle_toggle_drun,
};
use super::events::{
    handle_audio_scroll, handle_hypr_event, handle_tray_click, handle_tray_event,
    scroll_direction_y,
};
use super::force_kill::{
    handle_force_kill_cancel, handle_force_kill_confirm, handle_force_kill_key,
};
use super::ipc::{close_other_overlays, handle_ipc_control};
use super::mpris::{
    handle_mpris_action, handle_mpris_bar_pointer, handle_mpris_event, handle_mpris_scroll,
    handle_mpris_seek_click,
};
use super::notifications::{
    handle_notif_action_click, handle_notif_action_scroll, handle_notif_bar_pointer,
    handle_notif_card_pointer, handle_notif_center_scroll, handle_notification_event,
};
use super::polkit::{
    handle_polkit_agent_event, handle_polkit_cancel, handle_polkit_cycle_identity,
    handle_polkit_ime, handle_polkit_key, handle_polkit_submit, handle_polkit_toggle_details,
    handle_polkit_toggle_echo,
};
use super::quick_menu::{
    handle_boot_entry_arm, handle_clock_menu_click, handle_logind_event, handle_power_action,
    handle_power_countdown_tick, handle_quick_menu_toggle_power, handle_quick_menu_toggle_qs,
    handle_quick_menu_toggle_toolbox,
};
use super::quick_settings::{
    handle_brightness_sampled, handle_power_profiles_updated, handle_qs_brightness_cycle_target,
    handle_qs_brightness_pointer, handle_qs_brightness_scroll, handle_qs_cycle_power_profile,
    handle_qs_page_step, handle_qs_scroll_x, handle_slider_drag_end, handle_slider_drag_move,
};
use super::settings::{
    handle_config_hot_reload, handle_cycle_metric_placement, handle_list_scroll,
    handle_move_metric, handle_preview_sound, handle_rail_scroll, handle_reset_defaults,
    handle_select_dropdown, handle_select_section, handle_settings_ime, handle_settings_key,
    handle_step_setting, handle_toggle_dropdown, handle_toggle_setting, handle_toggle_settings,
    handle_wallpaper_path_apply, handle_wallpaper_path_clear, handle_wallpaper_path_focus,
};
use super::tools::{
    handle_close_color_picker, handle_close_screenshot, handle_color_picker_capture_now,
    handle_color_picker_captured, handle_color_picker_key, handle_color_picker_pointer_down,
    handle_color_picker_pointer_move, handle_color_picker_scroll, handle_screenshot_capture_now,
    handle_screenshot_captured, handle_screenshot_committed, handle_screenshot_key,
    handle_screenshot_pointer_down, handle_screenshot_pointer_move, handle_screenshot_pointer_up,
    handle_screenshot_preview_copy, handle_screenshot_preview_delete,
    handle_screenshot_preview_dismiss, handle_screenshot_preview_folder,
    handle_screenshot_preview_open, handle_screenshot_preview_timeout, handle_screenshot_set_mode,
    handle_screenshot_windows_loaded,
};
use super::zoom::{
    handle_close_zoom, handle_toolbox_launch, handle_zoom_capture_now, handle_zoom_captured,
    handle_zoom_key, handle_zoom_pointer_down, handle_zoom_pointer_move, handle_zoom_pointer_up,
    handle_zoom_recapture, handle_zoom_reset, handle_zoom_scroll, handle_zoom_step,
    handle_zoom_toggle_filter, handle_zoom_toggle_live,
};

/// Keeps `bar_width` and `screen_height` synchronized with the primary Wayland output across
/// monitor hotplug, OSD HDR/mode changes, and scale switches (O(1), zero allocations).
fn sync_primary_output_size(state: &mut State, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    if let Some(primary) = ctx.outputs().first() {
        let w = primary.logical_size.width.get();
        let h = primary.logical_size.height.get();
        if w >= 320.0 && (state.bar_width - w).abs() > 0.5 {
            state.bar_width = w;
        }
        if h >= 240.0 && (state.screen_height - h).abs() > 0.5 {
            state.screen_height = h;
        }
    }
}

pub fn update_state(state: &mut State, msg: Msg, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) -> Result<()> {
    sync_primary_output_size(state, ctx);
    let skip_bar_bump = matches!(
        msg,
        Msg::AnnotatePointerMove(_)
            | Msg::ScreenshotPointerMove(_)
            | Msg::ColorPickerPointerMove(_)
            | Msg::ZoomPointerMove(_)
    );
    match msg {
        Msg::AnimationFrame(now) => state.advance_ui_animations(now, ctx),
        Msg::SwitchWorkspace(id) => {
            let prev_key = state.active_workspace_key();
            state.annotate.finish_active_interaction(&prev_key);
            let prev_ws = state.active_ws_id;
            if let Ok(hc) = ctx.hyprland() {
                let _ = hc.switch_workspace(id);
                if let Ok(list) = hc.workspaces() {
                    state.workspaces = list;
                }
                state.active_ws_id = id.get();
            } else {
                for w in &mut state.workspaces {
                    w.focused = !w.is_special() && !w.is_named() && w.id == id;
                }
                state.active_ws_id = id.get();
            }
            if prev_ws != state.active_ws_id {
                state.prev_ws_id = prev_ws;
                if state.config.sprite.rotate_on_workspace
                    && state.config.sprite.desktop_pose == DesktopPoseMode::Auto
                {
                    state.desktop_sprite.rotate_instant(ctx);
                }
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::SwitchWorkspaceNamed(target) => {
            let prev_key = state.active_workspace_key();
            state.annotate.finish_active_interaction(&prev_key);
            let prev_ws = state.active_ws_id;
            if let Ok(hc) = ctx.hyprland() {
                let _ = hc.switch_workspace(waywi::compositor::WorkspaceTarget::Name(&target));
                if let Ok(list) = hc.workspaces() {
                    state.workspaces = list;
                }
            } else {
                for w in &mut state.workspaces {
                    w.focused = w.is_named() && w.target_spec() == target;
                }
            }
            if prev_ws > 0 {
                state.prev_ws_id = prev_ws;
            }
            if state.config.sprite.rotate_on_workspace
                && state.config.sprite.desktop_pose == DesktopPoseMode::Auto
            {
                state.desktop_sprite.rotate_instant(ctx);
            }
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Msg::SwitchWorkspacePrevious => {
            let prev_key = state.active_workspace_key();
            state.annotate.finish_active_interaction(&prev_key);
            let prev_ws = state.active_ws_id;
            if let Ok(hc) = ctx.hyprland() {
                let _ = hc.switch_workspace(waywi::compositor::WorkspaceTarget::Previous);
                if let Ok(list) = hc.workspaces() {
                    if let Some(focused) = list
                        .iter()
                        .find(|w| w.focused && !w.is_special() && w.id.get() > 0)
                    {
                        state.active_ws_id = focused.id.get();
                    }
                    state.workspaces = list;
                }
            } else if state.prev_ws_id > 0 && state.prev_ws_id != state.active_ws_id {
                let target_id = state.prev_ws_id;
                for w in &mut state.workspaces {
                    w.focused = !w.is_special() && !w.is_named() && w.id.get() == target_id;
                }
                state.active_ws_id = target_id;
            }
            if prev_ws != state.active_ws_id {
                state.prev_ws_id = prev_ws;
                if state.config.sprite.rotate_on_workspace
                    && state.config.sprite.desktop_pose == DesktopPoseMode::Auto
                {
                    state.desktop_sprite.rotate_instant(ctx);
                }
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::WorkspaceScroll(sc) => {
            let dir = super::events::scroll_direction_y(sc);
            if dir != 0 {
                let step = if dir > 0 { 1 } else { -1 };
                let prev_ws = state.active_ws_id;
                if let Ok(hc) = ctx.hyprland() {
                    let _ = hc.switch_workspace(waywi::compositor::WorkspaceTarget::Relative { delta: step, existing_only: true });
                    if let Ok(list) = hc.workspaces() {
                        if let Some(focused) = list
                            .iter()
                            .find(|w| w.focused && !w.is_special() && w.id.get() > 0)
                        {
                            state.active_ws_id = focused.id.get();
                        }
                        state.workspaces = list;
                    }
                } else {
                    let mut ids: Vec<i32> = state
                        .workspaces
                        .iter()
                        .filter(|w| !w.is_special() && !w.is_named() && w.id.get() > 0)
                        .map(|w| w.id.get())
                        .collect();
                    ids.sort_unstable();
                    ids.dedup();
                    if ids.len() > 1
                        && let Some(pos) = ids.iter().position(|&id| id == state.active_ws_id)
                    {
                        let next_pos = if step > 0 {
                            (pos + 1) % ids.len()
                        } else {
                            (pos + ids.len() - 1) % ids.len()
                        };
                        let next_id = ids[next_pos];
                        for w in &mut state.workspaces {
                            w.focused = !w.is_special() && !w.is_named() && w.id.get() == next_id;
                        }
                        state.active_ws_id = next_id;
                    }
                }
                if prev_ws != state.active_ws_id {
                    state.prev_ws_id = prev_ws;
                    if state.config.sprite.rotate_on_workspace
                        && state.config.sprite.desktop_pose == DesktopPoseMode::Auto
                    {
                        state.desktop_sprite.rotate_instant(ctx);
                    }
                    state.play_sound(SoundCue::TabChanged, ctx);
                }
            }
        }
        Msg::ToggleSpecialWorkspace(name) => {
            let prev_key = state.active_workspace_key();
            state.annotate.finish_active_interaction(&prev_key);
            let short = name.strip_prefix("special:").unwrap_or(&name);
            let target = (!short.is_empty()).then_some(short);
            if let Ok(hc) = ctx.hyprland() {
                let _ = hc.toggle_special_workspace(target);
                if let Ok(list) = hc.workspaces() {
                    state.workspaces = list;
                }
            } else if state.active_special.as_deref() == Some(name.as_str()) {
                state.active_special = None;
            } else {
                state.active_special = Some(name);
            }
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Msg::HyprEvent(ev) => handle_hypr_event(state, ev, ctx),
        Msg::ScrollTick => state.scroller.advance(),
        Msg::ToggleDrun => handle_toggle_drun(state, ctx),
        Msg::CloseDrun => {
            if state.drun.is_open() {
                state.drun.close();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::CloseAnnotate => handle_close_annotate(state, ctx),
        Msg::AnnotatePointerDown(ev) => handle_annotate_pointer_down(state, ev),
        Msg::AnnotatePointerMove(ev) => handle_annotate_pointer_move(state, ev),
        Msg::AnnotatePointerUp(ev) => handle_annotate_pointer_up(state, ev),
        Msg::AnnotateScroll(sc) => handle_annotate_scroll(state, sc),
        Msg::AnnotateTablet(ev) => handle_annotate_tablet(state, ev, ctx),
        Msg::AnnotateTouch(ev) => handle_annotate_touch(state, ev),
        Msg::AnnotateKey(ev) => handle_annotate_key(state, ev, ctx),
        Msg::AnnotateSetTool(tool) => handle_annotate_set_tool(state, tool, ctx),
        Msg::AnnotateSetColor(idx) => handle_annotate_set_color(state, idx, ctx),
        Msg::AnnotateSetSize(size) => {
            state.annotate.set_brush_size(size);
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Msg::AnnotateUndo => handle_annotate_undo(state, ctx),
        Msg::AnnotateRedo => handle_annotate_redo(state, ctx),
        Msg::AnnotateClearWorkspace => handle_annotate_clear_workspace(state, ctx),
        Msg::AnnotateClearAll => handle_annotate_clear_all(state, ctx),
        Msg::AnnotateTogglePin => handle_annotate_toggle_pin(state, ctx),
        Msg::ToolboxLaunch(tool) => handle_toolbox_launch(state, tool, ctx),
        Msg::CloseZoom => handle_close_zoom(state, ctx),
        Msg::ZoomCaptureNow { seq } => handle_zoom_capture_now(state, seq, ctx),
        Msg::ZoomCaptured { seq, frame } => handle_zoom_captured(state, seq, &frame, ctx),
        Msg::ZoomPointerDown(ev) => handle_zoom_pointer_down(state, ev, ctx),
        Msg::ZoomPointerMove(ev) => handle_zoom_pointer_move(state, ev),
        Msg::ZoomPointerUp => handle_zoom_pointer_up(state),
        Msg::ZoomScroll(sc) => handle_zoom_scroll(state, sc),
        Msg::ZoomKey(ev) => handle_zoom_key(state, ev, ctx),
        Msg::ZoomStep(delta) => handle_zoom_step(state, delta, ctx),
        Msg::ZoomReset => handle_zoom_reset(state, ctx),
        Msg::ZoomToggleFilter => handle_zoom_toggle_filter(state, ctx),
        Msg::ZoomToggleLive => handle_zoom_toggle_live(state, ctx),
        Msg::ZoomRecapture => handle_zoom_recapture(state, ctx),
        Msg::ZoomHudHover(over) => {
            state.zoom.pointer_over_hud = over;
        }
        Msg::ColorPickerCaptureNow { seq } => handle_color_picker_capture_now(state, seq, ctx),
        Msg::ColorPickerCaptured { seq, frame } => {
            handle_color_picker_captured(state, seq, &frame, ctx);
        }
        Msg::ColorPickerPointerMove(ev) => handle_color_picker_pointer_move(state, ev),
        Msg::ColorPickerPointerDown(ev) => handle_color_picker_pointer_down(state, ev, ctx),
        Msg::ColorPickerScroll(sc) => handle_color_picker_scroll(state, sc, ctx),
        Msg::ColorPickerKey(ev) => handle_color_picker_key(state, ev, ctx),
        Msg::CloseColorPicker => handle_close_color_picker(state, ctx),
        Msg::ScreenshotCaptureNow { seq } => handle_screenshot_capture_now(state, seq, ctx),
        Msg::ScreenshotCaptured { seq, frame } => {
            handle_screenshot_captured(state, seq, &frame, ctx);
        }
        Msg::ScreenshotWindowsLoaded { seq, windows } => {
            handle_screenshot_windows_loaded(state, seq, &windows);
        }
        Msg::ScreenshotCommitted { seq, copy, outcome } => {
            handle_screenshot_committed(state, seq, copy, &outcome, ctx);
        }
        Msg::ScreenshotSetMode(mode) => handle_screenshot_set_mode(state, mode, ctx),
        Msg::ScreenshotToggleCopy => {
            state.screenshot.copy_to_clipboard = !state.screenshot.copy_to_clipboard;
            if !state.screenshot.copy_to_clipboard && !state.screenshot.save_to_file {
                state.screenshot.save_to_file = true;
            }
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Msg::ScreenshotToggleSave => {
            state.screenshot.save_to_file = !state.screenshot.save_to_file;
            if !state.screenshot.copy_to_clipboard && !state.screenshot.save_to_file {
                state.screenshot.copy_to_clipboard = true;
            }
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Msg::ScreenshotPointerDown(ev) => handle_screenshot_pointer_down(state, ev, ctx),
        Msg::ScreenshotPointerMove(ev) => handle_screenshot_pointer_move(state, ev),
        Msg::ScreenshotPointerUp(ev) => handle_screenshot_pointer_up(state, ev, ctx),
        Msg::ScreenshotKey(ev) => handle_screenshot_key(state, ev, ctx),
        Msg::CloseScreenshot => handle_close_screenshot(state, ctx),
        Msg::ScreenshotPreviewHover(over) => {
            if let Some(p) = state.screenshot.preview.as_mut() {
                p.hovered = over;
            }
        }
        Msg::ScreenshotPreviewOpen => handle_screenshot_preview_open(state, ctx),
        Msg::ScreenshotPreviewFolder => handle_screenshot_preview_folder(state, ctx),
        Msg::ScreenshotPreviewCopy => handle_screenshot_preview_copy(state, ctx),
        Msg::ScreenshotPreviewDelete => handle_screenshot_preview_delete(state, ctx),
        Msg::ScreenshotPreviewDismiss => handle_screenshot_preview_dismiss(state, ctx),
        Msg::ScreenshotPreviewTimeout(seq) => handle_screenshot_preview_timeout(state, seq),
        Msg::DrunKey(ev) => handle_drun_key(state, ev, ctx),
        Msg::DrunIme(ev) => handle_drun_ime(state, ev, ctx),
        Msg::DrunLaunchIndex(idx) => handle_drun_launch_index(state, idx),
        Msg::DrunScroll(sc) => handle_drun_scroll(state, sc, ctx),
        Msg::DrunMarqueeTick => {
            state.drun.marquee_tick = state.drun.marquee_tick.wrapping_add(1);
        }
        Msg::IpcControl { action, target } => handle_ipc_control(state, action, target, ctx),
        Msg::DbusActionOutcome(res) => handle_dbus_action_result(state, res, ctx),
        Msg::NotificationEvent(ev) => handle_notification_event(state, *ev, ctx),
        Msg::NotifBarPointerDown(ev) => handle_notif_bar_pointer(state, ev, ctx),
        Msg::NotifTickerTick => state.notifications.step_ticker(),
        Msg::NotifCenterMarqueeTick => state.notifications.advance_marquee(),
        Msg::CloseNotificationCenter => {
            if state.notifications.is_center_open() {
                state.notifications.close_center();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::NotifCenterScroll(sc) => handle_notif_center_scroll(state, sc, ctx),
        Msg::NotifCenterCardPointerDown { id, ev } => {
            handle_notif_card_pointer(state, id, ev, ctx);
        }
        Msg::NotifCenterActionClick { id, action_key } => {
            handle_notif_action_click(state, id, &action_key, ctx);
        }
        Msg::NotifActionScroll { id, sc } => {
            handle_notif_action_scroll(state, id, sc);
        }
        Msg::NotifCenterClearAll => {
            let had_items = state.notifications.total_count > 0;
            state.notifications.clear_all();
            if had_items {
                state.play_sound(SoundCue::TrashEmpty, ctx);
            }
        }
        #[cfg(test)]
        Msg::NotifCenterToggleDnd => {
            state.notifications.toggle_dnd(ctx);
            if !state.notifications.mutes_sounds() {
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
        }
        Msg::NotifCycleMode => {
            let next = state.notifications.cycle_mode(ctx);
            if !next.mutes_sounds() {
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
        }
        Msg::ClipboardEvent(ev) => {
            if let ClipboardEvent::Changed(snap) = *ev {
                let keep = state.screenshot.preview_asset_id();
                state.clipboard.push_snapshot(snap, ctx, keep);
            }
        }
        Msg::PrivacySampled(snap) => {
            state.privacy = snap;
        }
        Msg::ClipboardBarPointerDown(ev) => match ev.button {
            Some(MouseButton::Left) => {
                let was_open = state.clipboard.is_popup_open();
                if was_open {
                    state.clipboard.close_popup();
                    state.play_sound(SoundCue::MenuPopdown, ctx);
                } else {
                    close_other_overlays(state, Some("clipboard"));
                    state.clipboard.popup_left_x =
                        (ev.position.x.get() - 160.0).clamp(8.0, (state.bar_width - 336.0).max(8.0));
                    state.clipboard.ensure_thumbs_loaded(ctx);
                    state.clipboard.open_popup();
                    state.play_sound(SoundCue::MenuPopup, ctx);
                }
            }
            Some(MouseButton::Right) => {
                state.caffeine_active = !state.caffeine_active;
                state.play_sound(
                    if state.caffeine_active {
                        SoundCue::ToggleOn
                    } else {
                        SoundCue::ToggleOff
                    },
                    ctx,
                );
            }
            _ => {}
        },
        Msg::CloseClipboardPopup => {
            if state.clipboard.is_popup_open() {
                state.clipboard.close_popup();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::ClipboardPopupScroll(sc) => {
            let step = scroll_direction_y(sc);
            if step != 0 && !state.clipboard.entries.is_empty() {
                let max_idx = state.clipboard.entries.len().saturating_sub(1);
                let next = if step > 0 {
                    state.clipboard.scroll_index.saturating_add(step as usize)
                } else {
                    state
                        .clipboard
                        .scroll_index
                        .saturating_sub(step.unsigned_abs() as usize)
                };
                state.clipboard.scroll_index = next.min(max_idx);
            }
        }
        Msg::ClipboardCopyEntry(id) => {
            if state.clipboard.copy_entry(id, ctx) {
                state.clipboard.close_popup();
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
        }
        Msg::ClipboardOpenEntry(id) => {
            if state.clipboard.open_entry(id) {
                state.clipboard.close_popup();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::ClipboardRequestReveal(id) => {
            if !state.clipboard.entry_is_sensitive(id) {
                // Non-sensitive entries do not need reveal.
            } else if !state.clipboard.entry_is_masked(id) {
                state.clipboard.set_entry_revealed(id, false);
                state.play_sound(SoundCue::ToggleOff, ctx);
            } else if state.clipboard.pending_reveal_id.is_none() {
                state.clipboard.pending_reveal_id = Some(id);
                #[cfg(not(test))]
                {
                    let pid = std::process::id().to_string();
                    ctx.spawn_blocking(
                        move || {
                            std::process::Command::new("pkcheck")
                                .args([
                                    "--action-id",
                                    "org.freedesktop.policykit.exec",
                                    "--process",
                                    &pid,
                                    "--allow-user-interaction",
                                    "--details",
                                    "polkit.message",
                                    "Authenticate to reveal sensitive clipboard entry",
                                ])
                                .status()
                                .is_ok_and(|s| s.success())
                        },
                        move |authorized| Msg::ClipboardRevealAuthResult { id, authorized },
                    );
                }
            }
        }
        Msg::ClipboardRevealAuthResult { id, authorized } => {
            if state.clipboard.pending_reveal_id == Some(id) {
                state.clipboard.pending_reveal_id = None;
            }
            if authorized && state.clipboard.set_entry_revealed(id, true) {
                state.play_sound(SoundCue::ToggleOn, ctx);
            } else if !authorized {
                state.play_sound(SoundCue::DialogCancel, ctx);
            }
        }
        Msg::ClipboardToggleIncognito => {
            state.clipboard.incognito = !state.clipboard.incognito;
            state.play_sound(
                if state.clipboard.incognito {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                },
                ctx,
            );
        }
        Msg::ClipboardPinEntry(id) => {
            if state.clipboard.toggle_pin(id) {
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::ClipboardDeleteEntry(id) => {
            let keep = state.screenshot.preview_asset_id();
            if state.clipboard.delete_entry(id, ctx, keep) {
                state.play_sound(SoundCue::ToggleOff, ctx);
            }
        }
        Msg::ClipboardClearUnpinned => {
            let keep = state.screenshot.preview_asset_id();
            if state.clipboard.clear_unpinned(ctx, keep) {
                state.play_sound(SoundCue::ToggleOff, ctx);
            }
        }
        Msg::PolkitAgentEvent(ev) => handle_polkit_agent_event(state, *ev, ctx),
        Msg::PolkitKey(ev) => handle_polkit_key(state, ev, ctx),
        Msg::PolkitIme(ev) => handle_polkit_ime(state, ev, ctx),
        Msg::PolkitSubmit => handle_polkit_submit(state, ctx),
        Msg::PolkitCancel => handle_polkit_cancel(state, ctx),
        Msg::PolkitCycleIdentity => handle_polkit_cycle_identity(state, ctx),
        Msg::PolkitToggleEcho => handle_polkit_toggle_echo(state, ctx),
        Msg::PolkitToggleDetails => handle_polkit_toggle_details(state, ctx),
        Msg::PolkitMarqueeTick => {
            state.polkit.marquee_tick = state.polkit.marquee_tick.wrapping_add(1);
        }
        Msg::ForceKillKey(ev) => handle_force_kill_key(state, ev, ctx),
        Msg::ForceKillConfirm => handle_force_kill_confirm(state, ctx),
        Msg::ForceKillCancel => handle_force_kill_cancel(state, ctx),
        Msg::ToggleCaffeine => {
            state.caffeine_active = !state.caffeine_active;
            state.play_sound(
                if state.caffeine_active {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                },
                ctx,
            );
        }
        Msg::ActiveToolBadgeClick => {
            if state.zoom.is_live() {
                handle_close_zoom(state, ctx);
            } else {
                let ws = state.active_workspace_key();
                if state.annotate.pinned_visible && state.annotate.has_strokes(&ws) {
                    super::ipc::close_other_screen_tools(state, Some("annotate"), ctx);
                    state.annotate.open();
                    state.play_sound(SoundCue::MenuPopup, ctx);
                }
            }
        }
        Msg::MprisEvent(ev) => {
            handle_mpris_event(state, *ev, ctx);
            if !state.should_capture_visualizer() {
                state.visualizer.mark_silent();
            }
        }
        Msg::MprisBarPointerDown(ev) => handle_mpris_bar_pointer(state, ev, ctx),
        Msg::MprisBarScroll(sc) => handle_mpris_scroll(state, sc, ctx),
        Msg::MprisAction(action) => handle_mpris_action(state, action, ctx),
        Msg::MprisSeekClick(ev) => handle_mpris_seek_click(state, ev, ctx),
        Msg::MprisTick => state.mpris.advance_tick(),
        Msg::CloseMprisPopup => {
            state.active_drag = None;
            if state.mpris.is_popup_open() {
                state.mpris.close_popup();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::BluetoothAgentEvent(ev) => handle_bluetooth_agent_event(state, *ev, ctx),
        Msg::BtBarPointerDown(ev) => handle_bt_bar_pointer(state, ev, ctx),
        Msg::BtTogglePower => handle_bt_toggle_power(state, ctx),
        Msg::BtToggleScan => handle_bt_toggle_scan(state, ctx),
        Msg::BtToggleDiscoverable => handle_bt_toggle_discoverable(state, ctx),
        Msg::BtDevicePointerDown { path, ev } => handle_bt_device_pointer(state, path, ev, ctx),
        Msg::BtDeviceMenuAction { path, action } => {
            handle_bt_device_menu_action(state, path, action, ctx);
        }
        Msg::BtAgentDecision { request_id, accept } => {
            handle_bt_agent_decision(state, request_id, accept, ctx);
        }
        Msg::BtPopupScroll(sc) => handle_bt_popup_scroll(state, sc),
        Msg::BtPendingTick => state.bt_ui.advance_pending_tick(),
        Msg::CloseBtPopup => {
            if state.bt_ui.is_popup_open() {
                state.bt_ui.close_popup();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::UDisksUpdated(snap) => handle_udisks_updated(state, snap, ctx),
        Msg::DiskBarPointerDown(ev) => handle_disk_bar_pointer(state, ev, ctx),
        Msg::DiskRefresh => handle_disk_refresh(state, ctx),
        Msg::DiskToggleSystem => {
            state.disk_ui.toggle_show_system();
            let cue = if state.disk_ui.show_system {
                SoundCue::ToggleOn
            } else {
                SoundCue::ToggleOff
            };
            state.play_sound(cue, ctx);
        }
        Msg::DiskDevicePointerDown { path, ev } => {
            handle_disk_device_pointer(state, path, ev, ctx);
        }
        Msg::DiskDeviceMenuAction { path, action } => {
            handle_disk_device_menu_action(state, path, action, ctx);
        }
        Msg::DiskUnlockKey(ev) => handle_disk_unlock_key(state, ev, ctx),
        Msg::DiskUnlockIme(ev) => handle_disk_unlock_ime(state, ev, ctx),
        Msg::DiskUnlockSubmit => handle_disk_unlock_submit(state, ctx),
        Msg::DiskUnlockCancel => {
            state.disk_ui.close_unlock_prompt();
            state.play_sound(SoundCue::DialogCancel, ctx);
        }
        Msg::DiskPopupScroll(sc) => handle_disk_popup_scroll(state, sc),
        Msg::DiskPendingTick => state.disk_ui.advance_pending_tick(),
        Msg::DiskMarqueeTick => state.disk_ui.advance_marquee(),
        Msg::CloseDiskPopup => {
            if state.disk_ui.is_popup_open() {
                state.disk_ui.close_popup();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::UserIdle(IdleEvent::Idled(_)) => ctx.trim_memory(),
        Msg::UserIdle(IdleEvent::Resumed(_)) => {}
        Msg::Noop => {}
        Msg::TrayEvent(ev) => handle_tray_event(state, *ev, ctx),
        Msg::TrayClick { index, ev } => handle_tray_click(state, index, ev, ctx),
        Msg::TrayMenuClick { item_id } => {
            if let Some(menu) = state.tray_menu.take()
                && let Ok(dbus) = ctx.dbus()
            {
                let _ = dbus.tray().trigger_menu_item(&menu.bus_name, &menu.menu_path, item_id);
            }
        }
        Msg::CloseTrayMenu => {
            if state.tray_menu.take().is_some() {
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::TrayBlinkTick => {
            state.blink_phase = !state.blink_phase;
        }
        Msg::AudioUpdated(snap) => {
            handle_audio_updated(state, snap, ctx);
            if !state.should_capture_visualizer() {
                state.visualizer.mark_silent();
            }
        }
        Msg::AudioCaptureFrame(frame) => {
            if state.config.widgets.show_visualizer && state.layout().show_visualizer {
                state.visualizer.ingest_frame(&frame);
            } else {
                state.visualizer.reset_immediate();
            }
        }
        Msg::VisualizerPointerDown(ev) => match ev.button {
            Some(MouseButton::Left) => {
                state.visualizer.mode = state.visualizer.mode.next();
                state.config.widgets.visualizer_mode = state.visualizer.mode;
                state.visualizer.frame_seq = state.visualizer.frame_seq.wrapping_add(1);
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            Some(MouseButton::Right) => {
                state.visualizer.mode = state.visualizer.mode.prev();
                state.config.widgets.visualizer_mode = state.visualizer.mode;
                state.visualizer.frame_seq = state.visualizer.frame_seq.wrapping_add(1);
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            Some(MouseButton::Middle) => {
                state.config.widgets.show_visualizer = false;
                state.visualizer.reset_immediate();
                state.save_config();
                state.play_sound(SoundCue::ToggleOff, ctx);
            }
            _ => {}
        },
        Msg::AudioPointerDown(ev) => match ev.button {
            Some(MouseButton::Middle) => {
                state.audio_target = match state.audio_target {
                    AudioControlTarget::Sink => AudioControlTarget::Source,
                    AudioControlTarget::Source => AudioControlTarget::Sink,
                };
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            Some(MouseButton::Left) => {
                if let Ok(ac) = ctx.audio() {
                    match state.audio_target {
                        AudioControlTarget::Sink => {
                            let _ = ac.toggle_mute(AudioTarget::DefaultSink);
                        }
                        AudioControlTarget::Source => {
                            let _ = ac.toggle_mute(AudioTarget::DefaultSource);
                        }
                    }
                }
                let was_muted = state
                    .audio
                    .as_ref()
                    .and_then(|a| {
                        a.target_volume(state.audio_target == AudioControlTarget::Source)
                    })
                    .is_some_and(|v| v.muted);
                let cue = if was_muted {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                };
                state.play_sound(cue, ctx);
            }
            _ => {}
        },
        Msg::AudioScroll(sc) => handle_audio_scroll(state, sc, ctx),
        Msg::MixerBarPointerDown(ev) => handle_mixer_bar_pointer(state, ev, ctx),
        Msg::MixerMarqueeTick => state.audio_ui.advance_marquee(),
        Msg::CloseMixerPopup => {
            state.active_drag = None;
            if state.audio_ui.is_popup_open() {
                state.audio_ui.close_popup();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::MixerSetTarget(target) => handle_mixer_set_target(state, target, ctx),
        Msg::MixerToggleRouting => handle_mixer_toggle_routing(state, ctx),
        Msg::MixerToggleProfiles => handle_mixer_toggle_profiles(state, ctx),
        Msg::MixerRoutingScroll(sc) => handle_mixer_routing_scroll(state, sc),
        Msg::MixerSelectDevice(id) => handle_mixer_select_device(state, id, ctx),
        Msg::MixerSelectPort(port) => handle_mixer_select_port(state, port, ctx),
        Msg::MixerSelectProfile {
            card_id,
            profile_name,
        } => handle_mixer_select_profile(state, card_id, profile_name, ctx),
        Msg::MixerBalanceSeekClick(ev) => handle_mixer_balance_seek(state, ev, ctx),
        Msg::MixerBalanceScroll(sc) => handle_mixer_balance_scroll(state, sc, ctx),
        Msg::MixerMasterScroll(sc) => handle_audio_scroll(state, sc, ctx),
        Msg::MixerMasterSeekClick(ev) => handle_mixer_master_seek_click(state, ev, ctx),
        Msg::MixerStreamScroll { id, sc } => handle_mixer_stream_scroll(state, id, sc, ctx),
        Msg::MixerStreamSeekClick { id, ev } => {
            handle_mixer_stream_seek_click(state, id, ev, ctx);
        }
        Msg::MixerCaptureScroll { id, sc } => handle_mixer_capture_scroll(state, id, sc, ctx),
        Msg::MixerCaptureSeekClick { id, ev } => {
            handle_mixer_capture_seek_click(state, id, ev, ctx);
        }
        Msg::MixerToggleStreamRoute {
            direction,
            stream_id,
        } => handle_mixer_toggle_stream_route(state, direction, stream_id, ctx),
        Msg::MixerMoveStream {
            direction,
            stream_id,
            device_id,
        } => handle_mixer_move_stream(state, direction, stream_id, device_id, ctx),
        Msg::CpuSampled(snap) => {
            let now = snap.timestamp;
            state.telemetry_graph.record_cpu(&snap);
            state.cpu = Some(snap);
            if let Some(domains) = state.cpu_power_tracker.begin_async_sample() {
                ctx.spawn_blocking(
                    move || crate::app::telemetry::read_rapl_reading(domains),
                    move |reading| Msg::CpuPowerSampled {
                        now,
                        reading: Arc::new(reading),
                    },
                );
            }
        }
        Msg::CpuPowerSampled { now, reading } => {
            if let Some(watts) = state.cpu_power_tracker.ingest_reading(now, &reading) {
                state.cpu_power_watts = Some(watts);
            }
        }
        Msg::GpuSampled(snap) => {
            state.telemetry_graph.record_gpu(&snap);
            state.gpu = Some(snap);
        }
        Msg::TelemetryBarPointerDown { kind, ev } => {
            if ev.button == Some(MouseButton::Left) {
                if state.telemetry_graph.is_popup_open() && state.telemetry_graph.active == kind {
                    state.telemetry_graph.close();
                    state.play_sound(SoundCue::MenuPopdown, ctx);
                } else {
                    let was_open = state.telemetry_graph.is_popup_open();
                    close_other_overlays(state, Some("telemetry"));
                    let left_x = (ev.position.x.get() - 173.0)
                        .clamp(8.0, (state.bar_width - 354.0).max(8.0));
                    state.telemetry_graph.open(kind, left_x);
                    state.play_sound(
                        if was_open {
                            SoundCue::TabChanged
                        } else {
                            SoundCue::MenuPopup
                        },
                        ctx,
                    );
                }
            }
        }
        Msg::TelemetrySelectKind(kind) => {
            if state.telemetry_graph.active != kind {
                state.telemetry_graph.select(kind);
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::CloseTelemetryPopup => {
            if state.telemetry_graph.is_popup_open() {
                state.telemetry_graph.close();
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::SensorsSampled(sensors) => {
            state.cpu_temp_celsius = crate::app::telemetry::pick_cpu_temperature(&sensors);
        }
        Msg::UptimeSampled(snap) => {
            state.sysinfo.uptime = Some(snap);
        }
        Msg::StartupHydrate => {
            if !state.startup_hydrated {
                state.startup_hydrated = true;
                #[cfg(not(test))]
                if state.config.sprite.desktop_enabled {
                    state.desktop_sprite.ensure_loaded(ctx);
                }
                state.notifications.ensure_visible_icons(
                    0,
                    crate::theme::NOTIF_MAX_BAR_ICONS,
                    &mut state.icon_lookup,
                    &mut state.path_asset_cache,
                    ctx,
                );
                if state
                    .window_info
                    .client
                    .as_ref()
                    .is_some_and(|c| c.content_type.is_none())
                {
                    state.drun.ensure_scanned();
                    state.window_info.refresh_category(&state.drun.entries);
                }
                if state.config.general.foreground_booster {
                    state.booster.on_focus_change(
                        state.window_info.cgroup.as_ref(),
                        state.memory.as_ref(),
                        ctx,
                    );
                }
                state.play_sound(SoundCue::SystemReady, ctx);
            }
        }
        Msg::MemorySampled(snap) => {
            state.telemetry_graph.record_memory(&snap);
            state.memory = Some(snap);
        }
        Msg::DiskSampled(snap) => {
            state.apply_disk_snapshot(&snap);
        }
        Msg::NetworkSampled(snap) => {
            state.telemetry_graph.record_network(&snap);
            state.network = Some(snap);
        }
        Msg::NetworkManagerUpdated(snap) => {
            state
                .sounds
                .observe_network(&snap, state.notifications.mutes_sounds(), ctx);
            state.nm = Some(snap);
        }
        Msg::BluetoothUpdated(snap) => {
            state.bt_ui.clear_settled_pending(&snap);
            state
                .sounds
                .observe_bluetooth(&snap, state.notifications.mutes_sounds(), ctx);
            state.bluetooth = snap;
        }
        Msg::TimeTick(snap) => {
            state.update_clock_from_system(snap.wall_clock);
            state
                .sysinfo
                .tick_second(state.cpu.as_ref(), state.memory.as_ref());
            state.window_info.tick_second(state.booster.short_badge());
            let auto_rotate = state.config.sprite.desktop_pose == DesktopPoseMode::Auto;
            state
                .desktop_sprite
                .tick_second_with(state.config.sprite.rotate_interval_secs, auto_rotate);
        }
        Msg::ClockPointerDown(ev) => match ev.button {
            Some(MouseButton::Left) => state.clock_alt = !state.clock_alt,
            Some(MouseButton::Middle) => {
                if state.calendar_open {
                    state.calendar_open = false;
                    state.play_sound(SoundCue::MenuPopdown, ctx);
                } else {
                    close_other_overlays(state, Some("calendar"));
                    state.calendar_open = true;
                    state.play_sound(SoundCue::MenuPopup, ctx);
                }
            }
            Some(MouseButton::Right) => state.cal_year_mode = !state.cal_year_mode,
            _ => {}
        },
        Msg::ClockScroll(sc) => {
            let step = scroll_direction_y(sc);
            if step != 0 {
                state.cal_month_offset = (state.cal_month_offset - step).clamp(-120, 120);
            }
        }
        Msg::CloseCalendar => {
            if state.calendar_open {
                state.calendar_open = false;
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::ClockMenuClick => handle_clock_menu_click(state, ctx),
        Msg::ClockMenuTimeoutCheck => state.expire_clock_menu_leave(),
        Msg::LogindEvent(ev) => handle_logind_event(state, ev),
        Msg::CloseQuickMenu => {
            state.active_drag = None;
            let was_open = state.quick_menu.is_popup_open();
            state.quick_menu.close_popup();
            state.settings_ui.unfocus_inputs();
            state.settings_ui.open_dropdown = None;
            if !state.hovered.is_clock_group() && !state.is_clock_slide_pinned() {
                state.clock_menu_anim.set_open(false);
            }
            if was_open {
                state.play_sound(SoundCue::MenuPopdown, ctx);
            }
        }
        Msg::QuickMenuToggleQs => handle_quick_menu_toggle_qs(state, ctx),
        Msg::QuickMenuTogglePower => handle_quick_menu_toggle_power(state, ctx),
        Msg::QuickMenuToggleSettings => handle_toggle_settings(state, ctx),
        Msg::QuickMenuToggleToolbox => handle_quick_menu_toggle_toolbox(state, ctx),
        Msg::QuickMenuActionScroll(sc) => {
            let dir = scroll_direction_y(sc);
            if state.quick_menu.scroll_actions(dir) {
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::QuickMenuActionCycle => {
            if state.quick_menu.cycle_action_scroll() {
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::QuickMenuPowerAction(action) => handle_power_action(state, action, ctx),
        Msg::QuickMenuPowerTick => handle_power_countdown_tick(state, ctx),
        Msg::QuickMenuCancelPower => {
            if state.quick_menu.pending_power.is_some() {
                state.quick_menu.cancel_power_countdown();
                state.play_sound(SoundCue::DialogCancel, ctx);
            }
        }
        Msg::QuickMenuBootEntryCycle(delta) => {
            state.quick_menu.cycle_boot_entry(delta);
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Msg::QuickMenuBootEntryArm => handle_boot_entry_arm(state, false, ctx),
        Msg::QuickMenuBootEntryClear => handle_boot_entry_arm(state, true, ctx),
        Msg::QuickMenuMarqueeTick => state.quick_menu.advance_boot_marquee(),
        Msg::QsScrollX(sc) => handle_qs_scroll_x(state, sc),
        Msg::QsPageStep(delta) => handle_qs_page_step(state, delta, ctx),
        Msg::QsCyclePowerProfile => handle_qs_cycle_power_profile(state, ctx),
        Msg::QsBrightnessPointerDown(ev) => handle_qs_brightness_pointer(state, ev, ctx),
        Msg::QsBrightnessScroll(sc) => handle_qs_brightness_scroll(state, sc, ctx),
        Msg::QsBrightnessCycleTarget => handle_qs_brightness_cycle_target(state, ctx),
        Msg::BrightnessSampled(snap) => handle_brightness_sampled(state, snap),
        Msg::PowerProfilesUpdated(snap) => handle_power_profiles_updated(state, snap),
        Msg::SliderDragMove(ev) => handle_slider_drag_move(state, ev, ctx),
        Msg::SliderDragEnd(ev) => handle_slider_drag_end(state, ev, ctx),
        Msg::QuickMenuSpriteClick => state.quick_menu.interact_sprite(),
        Msg::QuickMenuSpriteScroll(sc) => {
            let delta = super::events::scroll_direction_y(sc);
            let prev = state.quick_menu.sprite_pose_idx;
            state.quick_menu.scroll_sprite_pose(delta, ctx);
            if state.quick_menu.sprite_pose_idx != prev {
                state.config.sprite.quick_menu_pose = state.quick_menu.sprite_pose_idx;
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
        }
        Msg::QuickMenuSpriteReactEnd => {
            state.quick_menu.mouth_reacting = false;
        }
        Msg::SettingsSelectSection(section) => handle_select_section(state, section, ctx),
        Msg::SettingsRailScroll(sc) => handle_rail_scroll(state, sc),
        Msg::SettingsListScroll(sc) => handle_list_scroll(state, sc),
        Msg::SettingsToggle(id) => handle_toggle_setting(state, id, ctx),
        Msg::SettingsStep { id, delta } => handle_step_setting(state, id, delta, ctx),
        Msg::SettingsToggleDropdown(dd) => handle_toggle_dropdown(state, dd, ctx),
        Msg::SettingsSelectDropdown { dropdown, index } => {
            handle_select_dropdown(state, dropdown, index, ctx);
        }
        Msg::SettingsWallpaperPathFocus => handle_wallpaper_path_focus(state, ctx),
        Msg::SettingsWallpaperPathApply => handle_wallpaper_path_apply(state, ctx),
        Msg::SettingsWallpaperPathClear => handle_wallpaper_path_clear(state, ctx),
        Msg::SettingsKey(ev) => handle_settings_key(state, ev, ctx),
        Msg::SettingsIme(ev) => handle_settings_ime(state, ev, ctx),
        Msg::SettingsPreviewSound => handle_preview_sound(state, ctx),
        Msg::SettingsResetDefaults => handle_reset_defaults(state, ctx),
        Msg::SettingsCycleMetricPlacement(id) => handle_cycle_metric_placement(state, id, ctx),
        Msg::SettingsMoveMetric { id, delta } => handle_move_metric(state, id, delta, ctx),
        Msg::ConfigFileChanged(ev) => handle_config_hot_reload(state, ev, ctx),
        Msg::DesktopSpriteBlinkTick => state.desktop_sprite.step_blink(),
        Msg::DesktopSpriteMouthTick => state.desktop_sprite.step_mouth(),
        Msg::Hover(target) => state.update_hover(target, true),
        Msg::HoverAnchorX(x) => {
            if state
                .hover_anchor_x
                .is_none_or(|prev| (prev - x).abs() > 0.5)
            {
                state.hover_anchor_x = Some(x);
            }
        }
        Msg::Leave(target) => state.update_hover(target, false),
        Msg::DrawerTimeoutCheck => state.expire_drawer_leave(),
        #[cfg(test)]
        Msg::TestSetWorkspaces(ws, active_id) => {
            state.workspaces = ws;
            state.active_ws_id = active_id;
        }
        #[cfg(test)]
        Msg::TestSetTrayMenu(menu) => {
            state.tray_menu = Some(menu);
        }
        #[cfg(test)]
        Msg::TestSetDrunEntries(entries) => {
            state.drun.entries = entries;
            state.drun.scanned = true;
            state.drun.refresh_matches();
        }
        #[cfg(test)]
        Msg::TestLoadWallpaper => {
            if state.wallpaper_asset.is_none() {
                state.wallpaper_asset = super::init::load_embedded_wallpaper(ctx);
            }
        }
        #[cfg(test)]
        Msg::TestLoadDesktopSprite => {
            state.desktop_sprite.ensure_loaded(ctx);
        }
        #[cfg(test)]
        Msg::TestSetActiveClient(client) => {
            state.window_info.set_client(Some(client), &[]);
        }
    }
    if !state.has_opaque_fullscreen_overlay() && !skip_bar_bump {
        state.bar_view_epoch = state.bar_view_epoch.wrapping_add(1);
    }
    Ok(())
}
