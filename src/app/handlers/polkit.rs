//! Native PolicyKit1 authentication agent event and input handlers.

use waywi::prelude::*;

use crate::app::state::{SoundCue, State};

pub fn handle_polkit_agent_event(
    state: &mut State,
    ev: PolkitAgentEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    match ev {
        PolkitAgentEvent::Ready => {
            state.polkit.agent_ready = true;
            state.polkit.agent_error = None;
        }
        PolkitAgentEvent::BeginAuthentication(req) => {
            state.drun.close();
            state.force_kill.close();
            state.polkit.push_request(*req);
            state.play_sound(SoundCue::MenuPopup, ctx);
        }
        PolkitAgentEvent::CancelAuthentication { cookie } => {
            if state.polkit.finish_cookie(&cookie) {
                state.play_sound(SoundCue::DialogCancel, ctx);
            }
        }
        PolkitAgentEvent::HelperPrompt {
            cookie,
            prompt,
            echo,
        } => {
            if let Some(ch) = state.polkit.active.as_mut()
                && ch.request.cookie == cookie
            {
                let cleaned = prompt.trim().trim_end_matches(':').trim();
                if !cleaned.is_empty() {
                    ch.prompt_label = cleaned.to_owned();
                }
                ch.echo = echo;
                ch.in_flight = false;
                ch.waiting_for_prompt = true;
                ch.clear_input();
                ch.remeasure_cursor(ctx);
            }
        }
        PolkitAgentEvent::HelperInfo { cookie, message } => {
            if let Some(ch) = state.polkit.active.as_mut()
                && ch.request.cookie == cookie
            {
                ch.info_message = Some(message);
            }
        }
        PolkitAgentEvent::HelperError { cookie, message } => {
            if let Some(ch) = state.polkit.active.as_mut()
                && ch.request.cookie == cookie
            {
                ch.error_message = Some(message);
                ch.in_flight = false;
                state.play_sound(SoundCue::DialogError, ctx);
            }
        }
        PolkitAgentEvent::AttemptFailed { cookie } => {
            if let Some(ch) = state.polkit.active.as_mut()
                && ch.request.cookie == cookie
            {
                ch.in_flight = false;
                ch.waiting_for_prompt = false;
                ch.clear_input();
                ch.error_message = Some(String::from("Authentication failed. Try again."));
                state.play_sound(SoundCue::DialogError, ctx);
            }
        }
        PolkitAgentEvent::Completed { cookie, authorized } => {
            if state.polkit.finish_cookie(&cookie) {
                let cue = if authorized {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::DialogCancel
                };
                state.play_sound(cue, ctx);
            }
        }
        PolkitAgentEvent::Error(err) => {
            state.polkit.agent_error = Some(err);
        }
        _ => {}
    }
}

pub fn handle_polkit_submit(state: &mut State, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) {
    let Some(ch) = state.polkit.active.as_mut() else {
        return;
    };
    if ch.in_flight {
        return;
    }
    let cookie = ch.request.cookie.clone();
    let user = ch.target_username();
    let secret = ch.input.text().to_owned();
    let waiting = ch.waiting_for_prompt;

    // Clear password immediately from UI state before spawning helper.
    ch.clear_input();
    ch.error_message = None;
    ch.info_message = Some(String::from("Authenticating..."));
    ch.in_flight = true;
    ch.waiting_for_prompt = false;

    if let Ok(dbus) = ctx.dbus() {
        let polkit = dbus.polkit();
        let res = if waiting {
            polkit.submit_response(&cookie, secret)
        } else {
            polkit.authenticate(&cookie, user, secret)
        };
        if let Err(err) = res
            && let Some(ch) = state.polkit.active.as_mut()
            && ch.request.cookie == cookie
        {
            ch.in_flight = false;
            ch.info_message = None;
            ch.error_message = Some(err.to_string());
            state.play_sound(SoundCue::DialogError, ctx);
        }
    }
}

pub fn handle_polkit_cancel(state: &mut State, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) {
    let Some(cookie) = state
        .polkit
        .active
        .as_ref()
        .map(|c| c.request.cookie.clone())
    else {
        return;
    };
    if let Ok(dbus) = ctx.dbus() {
        let _ = dbus.polkit().cancel(&cookie);
    }
    state.polkit.finish_cookie(&cookie);
    state.play_sound(SoundCue::DialogCancel, ctx);
}

pub fn handle_polkit_key(
    state: &mut State,
    ev: KeyEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    if !state.polkit.is_open() {
        return;
    }
    if ev.key == Key::Tab {
        handle_polkit_cycle_identity(state, ctx);
        return;
    }
    let outcome = match state.polkit.active.as_mut() {
        Some(ch) if !ch.in_flight => ch.input.handle_key(&ev),
        Some(_) if ev.key == Key::Escape => TextInputOutcome::Cancelled,
        _ => return,
    };
    match outcome {
        TextInputOutcome::Cancelled => handle_polkit_cancel(state, ctx),
        TextInputOutcome::Submitted => handle_polkit_submit(state, ctx),
        TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
            if let Some(ch) = state.polkit.active.as_mut() {
                ch.error_message = None;
                ch.remeasure_cursor(ctx);
            }
        }
        TextInputOutcome::Unchanged => {}
    }
}

pub fn handle_polkit_ime(
    state: &mut State,
    ev: ImeEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    let Some(ch) = state.polkit.active.as_mut() else {
        return;
    };
    if ch.in_flight {
        return;
    }
    let outcome = ch.input.handle_ime(&ev);
    if outcome.needs_redraw() {
        ch.error_message = None;
        ch.remeasure_cursor(ctx);
    }
}

pub fn handle_polkit_cycle_identity(
    state: &mut State,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Some(ch) = state.polkit.active.as_mut()
        && ch.request.identities.len() > 1
        && !ch.in_flight
    {
        ch.cycle_identity();
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_polkit_toggle_echo(
    state: &mut State,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Some(ch) = state.polkit.active.as_mut() {
        ch.show_password = !ch.show_password;
        ch.remeasure_cursor(ctx);
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_polkit_toggle_details(
    state: &mut State,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Some(ch) = state.polkit.active.as_mut() {
        ch.details_expanded = !ch.details_expanded;
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}
