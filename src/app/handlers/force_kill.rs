//! Native Hyprland Force-Kill confirmation handlers (`sina-desktop-widget force-kill`).

use waywi::prelude::*;

use crate::app::force_kill::ForceKillTarget;
use crate::app::state::{SoundCue, State};

pub fn open_force_kill(state: &mut State, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) {
    let client = ctx
        .hyprland()
        .ok()
        .and_then(|hc| hc.active_client().ok().flatten())
        .or_else(|| state.window_info.client.clone());

    let Some(c) = client else {
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    };
    let Some(pid) = c.pid.filter(|&p| p > 0) else {
        state.play_sound(SoundCue::DialogError, ctx);
        return;
    };

    let class = if c.class.trim().is_empty() {
        String::from("unknown")
    } else {
        c.class
    };
    let title = if c.title.trim().is_empty() {
        class.clone()
    } else {
        c.title
    };

    let icon = resolve_window_icon(&class, state, ctx);
    state.force_kill.open(ForceKillTarget {
        class,
        title,
        pid,
        icon,
    });
    state.play_sound(SoundCue::MenuPopup, ctx);
}

pub fn handle_force_kill_cancel(state: &mut State, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    if state.force_kill.is_open() {
        state.force_kill.close();
        state.play_sound(SoundCue::MenuPopdown, ctx);
    }
}

pub fn handle_force_kill_confirm(state: &mut State, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    let Some(target) = state.force_kill.target.clone() else {
        return;
    };
    state.force_kill.close();

    #[cfg(not(test))]
    let killed = std::process::Command::new("kill")
        .args(["-9", &target.pid.to_string()])
        .status()
        .is_ok_and(|s| s.success());
    #[cfg(test)]
    let killed = target.pid > 0;

    if killed {
        state.play_sound(SoundCue::TrashEmpty, ctx);
        #[cfg(not(test))]
        if let Ok(dbus) = ctx.dbus() {
            let notif = OutgoingNotification::new("Force Kill")
                .body(format!("Force killed {} (PID {})", target.class, target.pid))
                .app_name("sina-desktop-widget")
                .urgency(NotificationUrgency::Critical);
            let _ = dbus.notifications().send(&notif);
        }
    } else {
        state.play_sound(SoundCue::DialogError, ctx);
    }
}

pub fn handle_force_kill_key(
    state: &mut State,
    ev: KeyEvent,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if !state.force_kill.is_open() {
        return;
    }
    match ev.key {
        Key::Escape => {
            handle_force_kill_cancel(state, ctx);
            return;
        }
        Key::Left | Key::Right | Key::Tab => {
            state.force_kill.selected_confirm = !state.force_kill.selected_confirm;
            state.play_sound(SoundCue::TabChanged, ctx);
            return;
        }
        Key::Enter => {
            if state.force_kill.selected_confirm {
                handle_force_kill_confirm(state, ctx);
            } else {
                handle_force_kill_cancel(state, ctx);
            }
            return;
        }
        _ => {}
    }

    let ch = ev
        .utf8
        .as_deref()
        .and_then(|s| s.chars().next())
        .map(|c| c.to_ascii_lowercase());
    match ch {
        Some('n' | 'q') => handle_force_kill_cancel(state, ctx),
        Some('y') => handle_force_kill_confirm(state, ctx),
        Some('h') => {
            state.force_kill.selected_confirm = false;
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        Some('l') => {
            state.force_kill.selected_confirm = true;
            state.play_sound(SoundCue::TabChanged, ctx);
        }
        _ => {}
    }
}

fn resolve_window_icon(
    class: &str,
    state: &mut State,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) -> Option<ImageAsset> {
    let lower = class.to_ascii_lowercase();
    let path = state
        .icon_lookup
        .resolve(class, 32)
        .or_else(|| state.icon_lookup.resolve(&lower, 32))?;
    let key = path.to_string_lossy().into_owned();
    if let Some(&cached) = state.path_asset_cache.get(&key) {
        return Some(cached);
    }
    let asset = ctx.load_image_sized(&path, 32).ok()?;
    state.path_asset_cache.insert(key, asset);
    Some(asset)
}
