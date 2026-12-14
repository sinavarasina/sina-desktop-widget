//! Clipboard popup, history actions, and native non-blocking Polkit authorization handlers.

#[cfg(not(test))]
use std::collections::HashMap;

use waywi::prelude::*;

use crate::app::clipboard::{ClipboardAuthAction, ClipboardPrivacyMode};
use crate::app::state::{Msg, SoundCue, State};

use super::events::scroll_direction_y;
use super::ipc::close_other_overlays;

pub const CLIPBOARD_POLKIT_ACTION_ID: &str = "org.freedesktop.policykit.exec";

pub fn handle_clipboard_event(
    state: &mut State,
    ev: ClipboardEvent,
    ctx: &mut EffectCtx<'_, Msg>,
) {
    if let ClipboardEvent::Changed(snap) = ev {
        let keep = state.screenshot.preview_asset_id();
        state.clipboard.push_snapshot(snap, ctx, keep);
    }
}

pub fn handle_clipboard_bar_pointer(
    state: &mut State,
    ev: PointerEvent,
    ctx: &mut EffectCtx<'_, Msg>,
) {
    match ev.button {
        Some(MouseButton::Left) => {
            if state.clipboard.is_popup_open() {
                close_clipboard_popup_with_cancel(state, ctx);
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
    }
}

pub fn handle_close_clipboard_popup(state: &mut State, ctx: &mut EffectCtx<'_, Msg>) {
    if state.clipboard.is_popup_open() {
        close_clipboard_popup_with_cancel(state, ctx);
        state.play_sound(SoundCue::MenuPopdown, ctx);
    }
}

pub fn close_clipboard_popup_with_cancel(state: &mut State, ctx: &EffectCtx<'_, Msg>) {
    if let Some(pending) = state.clipboard.take_pending_auth()
        && let Ok(dbus) = ctx.dbus()
    {
        let _ = dbus.polkit().cancel_check_authorization(&pending.cancel_id);
    }
    state.clipboard.close_popup();
}

pub fn handle_clipboard_popup_scroll(state: &mut State, sc: ScrollEvent) {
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

pub fn handle_clipboard_copy_entry(state: &mut State, id: u64, ctx: &mut EffectCtx<'_, Msg>) {
    if state.clipboard.entry_is_masked(id) {
        request_clipboard_auth(state, id, ClipboardAuthAction::Copy, ctx);
        return;
    }
    if state.clipboard.copy_entry(id, ctx) {
        close_clipboard_popup_with_cancel(state, ctx);
        state.play_sound(SoundCue::ToggleOn, ctx);
    }
}

pub fn handle_clipboard_open_entry(state: &mut State, id: u64, ctx: &mut EffectCtx<'_, Msg>) {
    if state.clipboard.open_entry(id, ctx) {
        close_clipboard_popup_with_cancel(state, ctx);
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_clipboard_request_reveal(state: &mut State, id: u64, ctx: &mut EffectCtx<'_, Msg>) {
    if !state.clipboard.entry_is_sensitive(id) {
        return;
    }
    if !state.clipboard.entry_is_masked(id) {
        state.clipboard.set_entry_revealed(id, false);
        state.play_sound(SoundCue::ToggleOff, ctx);
    } else {
        request_clipboard_auth(state, id, ClipboardAuthAction::Reveal, ctx);
    }
}

pub fn request_clipboard_auth(
    state: &mut State,
    id: u64,
    action: ClipboardAuthAction,
    ctx: &mut EffectCtx<'_, Msg>,
) {
    if state.clipboard.pending_auth.is_some() || state.clipboard.pending_reveal_id.is_some() {
        return;
    }
    let cancel_id = state.clipboard.begin_auth(id, action);
    #[cfg(not(test))]
    {
        let Ok(dbus) = ctx.dbus() else {
            let _ = state.clipboard.take_pending_auth();
            state.play_sound(SoundCue::DialogError, ctx);
            return;
        };
        // `polkitd` rejects non-empty `details` from non-root callers with `NotAuthorized`.
        // Pass an empty details map so `AllowUserInteraction` invokes the registered Polkit agent.
        let details = HashMap::new();
        let subject = PolkitSubject::current_process();
        if dbus
            .polkit()
            .check_authorization_with(
                &subject,
                CLIPBOARD_POLKIT_ACTION_ID,
                &details,
                PolkitCheckFlags::ALLOW_USER_INTERACTION,
                &cancel_id,
            )
            .is_err()
        {
            let _ = state.clipboard.take_pending_auth();
            state.play_sound(SoundCue::DialogError, ctx);
        }
    }
    #[cfg(test)]
    let _ = (cancel_id, ctx);
}

pub fn finish_clipboard_auth(
    state: &mut State,
    id: u64,
    action: ClipboardAuthAction,
    authorized: bool,
    ctx: &mut EffectCtx<'_, Msg>,
) {
    if !authorized {
        state.play_sound(SoundCue::DialogCancel, ctx);
        return;
    }
    match action {
        ClipboardAuthAction::Reveal => {
            if state.clipboard.set_entry_revealed(id, true) {
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
        }
        ClipboardAuthAction::Copy => {
            if state.clipboard.copy_entry(id, ctx) {
                close_clipboard_popup_with_cancel(state, ctx);
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
        }
    }
}

#[cfg(test)]
pub fn handle_clipboard_reveal_auth_result(
    state: &mut State,
    id: u64,
    authorized: bool,
    ctx: &mut EffectCtx<'_, Msg>,
) {
    let action = match state.clipboard.pending_auth.as_ref() {
        Some(p) if p.id == id => {
            let act = p.action;
            let _ = state.clipboard.take_pending_auth();
            act
        }
        _ => {
            if state.clipboard.pending_reveal_id == Some(id) {
                state.clipboard.pending_reveal_id = None;
            }
            ClipboardAuthAction::Reveal
        }
    };
    finish_clipboard_auth(state, id, action, authorized, ctx);
}

pub fn handle_clipboard_toggle_incognito(state: &mut State, ctx: &mut EffectCtx<'_, Msg>) {
    let next = if state.clipboard.incognito || state.clipboard.privacy_mode == ClipboardPrivacyMode::Paused {
        state.config.general.clipboard_secret_mode.to_privacy_mode()
    } else {
        ClipboardPrivacyMode::Paused
    };
    state.clipboard.set_privacy_mode(next);
    state.play_sound(
        if next == ClipboardPrivacyMode::Paused {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        },
        ctx,
    );
}

pub fn handle_clipboard_cycle_privacy_mode(state: &mut State, ctx: &mut EffectCtx<'_, Msg>) {
    let next = state.clipboard.privacy_mode.cycle_next();
    state.clipboard.set_privacy_mode(next);
    let cue = match next {
        ClipboardPrivacyMode::Masked => SoundCue::ToggleOff,
        ClipboardPrivacyMode::NoSecrets | ClipboardPrivacyMode::Paused => SoundCue::ToggleOn,
    };
    state.play_sound(cue, ctx);
}

pub fn handle_clipboard_pin_entry(state: &mut State, id: u64, ctx: &mut EffectCtx<'_, Msg>) {
    if state.clipboard.toggle_pin(id) {
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_clipboard_delete_entry(state: &mut State, id: u64, ctx: &mut EffectCtx<'_, Msg>) {
    let keep = state.screenshot.preview_asset_id();
    if state.clipboard.delete_entry(id, ctx, keep) {
        state.play_sound(SoundCue::ToggleOff, ctx);
    }
}

pub fn handle_clipboard_clear_unpinned(state: &mut State, ctx: &mut EffectCtx<'_, Msg>) {
    let keep = state.screenshot.preview_asset_id();
    if state.clipboard.clear_unpinned(ctx, keep) {
        state.play_sound(SoundCue::ToggleOff, ctx);
    }
}
