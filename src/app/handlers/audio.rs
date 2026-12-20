//! Audio input handlers: mixer popup toggle, master volume, and per-app streams.

mod icons;

use std::sync::Arc;

use waywi::prelude::*;

use crate::app::audio::AudioSnapshotExt;
use crate::app::state::{ActiveSliderDrag, AudioControlTarget, SoundCue, State};
use crate::theme::{MIXER_TRACK_WIDTH, SEP_WIDTH};
use crate::widgets::mixer_popup::routing::{
    BALANCE_TRACK_W, routing_content_height, routing_view_height,
};

use super::events::scroll_direction_y;
use icons::refresh_stream_icons;

/// Per-app scroll step, matched to the master track and bar module step.
const VOLUME_SCROLL_STEP: f32 = 0.01;
const BALANCE_SCROLL_STEP: f32 = 0.05;
const ROUTING_SCROLL_STEP_PX: f32 = 24.0;

pub fn handle_mixer_bar_pointer(state: &mut State, ev: PointerEvent, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    match ev.button {
        Some(MouseButton::Left) => {
            let module_left = ev.position.x.get() - ev.local_position.x.get();
            state.audio_ui.popup_left_x = (module_left + SEP_WIDTH).max(8.0);
            state.audio_ui.toggle_popup();
            let cue = if state.audio_ui.is_popup_open() {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            };
            state.play_sound(cue, ctx);
        }
        Some(MouseButton::Right) => toggle_target_mute(state, ctx),
        _ => {}
    }
}

pub fn handle_mixer_set_target(
    state: &mut State,
    target: AudioControlTarget,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if state.audio_target != target {
        state.audio_target = target;
        state.audio_ui.profiles_open = false;
        state.audio_ui.routing_scroll_y = 0.0;
        state.audio_ui.expanded_stream_route = None;
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_mixer_toggle_routing(state: &mut State, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    state.audio_ui.routing_open = !state.audio_ui.routing_open;
    state.audio_ui.profiles_open = false;
    state.audio_ui.routing_scroll_y = 0.0;
    if state.audio_ui.routing_open {
        state.audio_ui.expanded_stream_route = None;
    }
    let cue = if state.audio_ui.routing_open {
        SoundCue::MenuPopup
    } else {
        SoundCue::MenuPopdown
    };
    state.play_sound(cue, ctx);
}

pub fn handle_mixer_toggle_profiles(state: &mut State, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    state.audio_ui.profiles_open = !state.audio_ui.profiles_open;
    clamp_routing_scroll(state);
    let cue = if state.audio_ui.profiles_open {
        SoundCue::MenuPopup
    } else {
        SoundCue::MenuPopdown
    };
    state.play_sound(cue, ctx);
}

pub fn handle_mixer_routing_scroll(state: &mut State, sc: ScrollEvent) {
    let step = scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let max_scroll = (routing_content_height(state) - routing_view_height(state)).max(0.0);
    state.audio_ui.routing_scroll_y = (state.audio_ui.routing_scroll_y
        + (step as f32) * ROUTING_SCROLL_STEP_PX)
        .clamp(0.0, max_scroll);
}

pub fn handle_mixer_select_device(state: &mut State, id: u32, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    if let Ok(ac) = ctx.audio() {
        let direction = match state.audio_target {
            AudioControlTarget::Sink => AudioDirection::Output,
            AudioControlTarget::Source => AudioDirection::Input,
        };
        let _ = ac.set_default_device(direction, id);
    }
    if let Some(audio) = &mut state.audio {
        let snap = Arc::make_mut(audio);
        match state.audio_target {
            AudioControlTarget::Sink => {
                snap.default_sink_id = Some(id);
                for sink in &mut snap.sinks {
                    sink.is_default = sink.id == id;
                }
            }
            AudioControlTarget::Source => {
                snap.default_source_id = Some(id);
                for src in &mut snap.sources {
                    src.is_default = src.id == id;
                }
            }
        }
    }
    state.audio_ui.profiles_open = false;
    clamp_routing_scroll(state);
    state.play_sound(SoundCue::TabChanged, ctx);
}

pub fn handle_mixer_select_port(state: &mut State, port_name: String, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    if let Ok(ac) = ctx.audio() {
        let target = match state.audio_target {
            AudioControlTarget::Sink => AudioPortTarget::DefaultSink,
            AudioControlTarget::Source => AudioPortTarget::DefaultSource,
        };
        let _ = ac.set_port(target, &port_name);
    }
    if let Some(audio) = &mut state.audio {
        let is_source = state.audio_target == AudioControlTarget::Source;
        if let Some(dev) = Arc::make_mut(audio).default_device_mut(is_source) {
            dev.active_port = Some(port_name);
        }
    }
    state.play_sound(SoundCue::TabChanged, ctx);
}

pub fn handle_mixer_select_profile(
    state: &mut State,
    card_id: u32,
    profile_name: String,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Ok(ac) = ctx.audio() {
        let _ = ac.set_card_profile(card_id, &profile_name);
    }
    if let Some(audio) = &mut state.audio
        && let Some(card) = Arc::make_mut(audio).cards.iter_mut().find(|c| c.id == card_id)
    {
        card.active_profile = Some(profile_name);
    }
    state.audio_ui.profiles_open = false;
    clamp_routing_scroll(state);
    state.play_sound(SoundCue::TabChanged, ctx);
}

pub fn handle_mixer_balance_seek(state: &mut State, ev: PointerEvent, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    match ev.button {
        Some(MouseButton::Right | MouseButton::Middle) => {
            apply_target_balance_with_sound(state, 0.0, true, ctx);
        }
        Some(MouseButton::Left) => {
            let track_left_x = ev.position.x.get() - ev.local_position.x.get();
            state.active_drag = Some(ActiveSliderDrag::MixerBalance { track_left_x });
            let ratio = (ev.local_position.x.get() / BALANCE_TRACK_W).clamp(0.0, 1.0);
            let raw = ratio * 2.0 - 1.0;
            let snapped = if raw.abs() < 0.05 { 0.0 } else { raw };
            apply_target_balance_with_sound(state, snapped, false, ctx);
        }
        _ => {}
    }
}

pub fn handle_mixer_balance_scroll(state: &mut State, sc: ScrollEvent, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    let step = -scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let is_source = state.audio_target == AudioControlTarget::Source;
    let current = state.audio.as_ref().map_or(0.0, |a| a.target_balance(is_source));
    let raw = (current + (step as f32) * BALANCE_SCROLL_STEP).clamp(-1.0, 1.0);
    let snapped = if raw.abs() < 0.025 { 0.0 } else { raw };
    apply_target_balance_with_sound(state, snapped, true, ctx);
}

pub(crate) fn apply_target_balance_with_sound(
    state: &mut State,
    balance: f32,
    play_sound: bool,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    let bal = balance.clamp(-1.0, 1.0);
    if let Ok(ac) = ctx.audio() {
        let target = match state.audio_target {
            AudioControlTarget::Sink => AudioTarget::DefaultSink,
            AudioControlTarget::Source => AudioTarget::DefaultSource,
        };
        let _ = ac.set_balance(target, bal);
    }
    if let Some(audio) = &mut state.audio {
        let is_source = state.audio_target == AudioControlTarget::Source;
        let snap = Arc::make_mut(audio);
        if let Some(dev) = snap.default_device_mut(is_source) {
            let peak = dev.volume.linear.max(0.01);
            update_optimistic_channels(
                &mut dev.volume.channels,
                &dev.volume.channel_map,
                peak,
                bal,
            );
        }
    }
    if play_sound {
        state.play_sound(SoundCue::VolumeChange, ctx);
    }
}

fn update_optimistic_channels(
    channels: &mut Vec<f32>,
    channel_map: &[AudioChannelPosition],
    peak: f32,
    balance: f32,
) {
    let left_gain = if balance > 0.0 { 1.0 - balance } else { 1.0 };
    let right_gain = if balance < 0.0 { 1.0 + balance } else { 1.0 };
    if channels.len() < 2 {
        *channels = vec![peak * left_gain, peak * right_gain];
        return;
    }
    if channel_map.len() == channels.len() {
        for (vol, &pos) in channels.iter_mut().zip(channel_map.iter()) {
            if pos.is_left() {
                *vol = peak * left_gain;
            } else if pos.is_right() {
                *vol = peak * right_gain;
            }
        }
    } else {
        channels[0] = peak * left_gain;
        channels[1] = peak * right_gain;
    }
}

fn clamp_routing_scroll(state: &mut State) {
    let max_scroll = (routing_content_height(state) - routing_view_height(state)).max(0.0);
    state.audio_ui.routing_scroll_y = state.audio_ui.routing_scroll_y.clamp(0.0, max_scroll);
}

pub fn handle_mixer_master_seek_click(state: &mut State, ev: PointerEvent, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    match ev.button {
        Some(MouseButton::Left) => {
            let track_left_x = ev.position.x.get() - ev.local_position.x.get();
            state.active_drag = Some(ActiveSliderDrag::MixerMaster { track_left_x });
            let ratio = (ev.local_position.x.get() / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_master_volume_with_sound(state, ratio, false, ctx);
        }
        Some(MouseButton::Right) => toggle_target_mute(state, ctx),
        _ => {}
    }
}

pub fn handle_mixer_stream_scroll(
    state: &mut State,
    id: u32,
    sc: ScrollEvent,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    let step = -scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let Some(current) = stream_linear(state, id) else {
        return;
    };
    let next = adjust_step(current, step);
    set_playback_stream_volume(state, id, next, true, ctx);
}

pub fn handle_mixer_stream_seek_click(
    state: &mut State,
    id: u32,
    ev: PointerEvent,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if ev.button != Some(MouseButton::Left) {
        return;
    }
    let track_left_x = ev.position.x.get() - ev.local_position.x.get();
    state.active_drag = Some(ActiveSliderDrag::MixerStream { id, track_left_x });
    let ratio = (ev.local_position.x.get() / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
    set_playback_stream_volume(state, id, ratio, false, ctx);
}

pub fn handle_mixer_capture_scroll(
    state: &mut State,
    id: u32,
    sc: ScrollEvent,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    let step = -scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let Some(current) = capture_linear(state, id) else {
        return;
    };
    let next = adjust_step(current, step);
    set_capture_stream_volume(state, id, next, ctx);
}

pub fn handle_mixer_capture_seek_click(
    state: &mut State,
    id: u32,
    ev: PointerEvent,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if ev.button != Some(MouseButton::Left) {
        return;
    }
    let track_left_x = ev.position.x.get() - ev.local_position.x.get();
    state.active_drag = Some(ActiveSliderDrag::MixerCapture { id, track_left_x });
    let ratio = (ev.local_position.x.get() / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
    set_capture_stream_volume(state, id, ratio, ctx);
}

pub(crate) fn set_playback_stream_volume(
    state: &mut State,
    id: u32,
    level: f32,
    play_sound: bool,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Ok(ac) = ctx.audio() {
        let _ = ac.set_volume(AudioTarget::PlaybackStream(id), level);
    }
    if let Some(audio) = &mut state.audio
        && let Some(s) = Arc::make_mut(audio)
            .streams
            .iter_mut()
            .find(|s| s.id == id && s.direction == AudioDirection::Output)
    {
        s.volume.linear = level;
    }
    if play_sound {
        state.play_sound(SoundCue::VolumeChange, ctx);
    }
}

pub(crate) fn set_capture_stream_volume(
    state: &mut State,
    id: u32,
    level: f32,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Ok(ac) = ctx.audio() {
        let _ = ac.set_volume(AudioTarget::CaptureStream(id), level);
    }
    if let Some(audio) = &mut state.audio
        && let Some(c) = Arc::make_mut(audio)
            .streams
            .iter_mut()
            .find(|c| c.id == id && c.direction == AudioDirection::Input)
    {
        c.volume.linear = level;
    }
}

pub fn handle_mixer_toggle_stream_route(
    state: &mut State,
    direction: AudioDirection,
    stream_id: u32,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if state.audio_ui.expanded_stream_route == Some((direction, stream_id)) {
        state.audio_ui.expanded_stream_route = None;
        state.play_sound(SoundCue::MenuPopdown, ctx);
    } else {
        state.audio_ui.expanded_stream_route = Some((direction, stream_id));
        state.play_sound(SoundCue::MenuPopup, ctx);
    }
}

pub fn handle_mixer_move_stream(
    state: &mut State,
    direction: AudioDirection,
    stream_id: u32,
    device_id: u32,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Ok(ac) = ctx.audio() {
        let _ = ac.move_stream(direction, stream_id, device_id);
    }
    if let Some(audio) = &mut state.audio
        && let Some(stream) = Arc::make_mut(audio)
            .streams
            .iter_mut()
            .find(|s| s.id == stream_id && s.direction == direction)
    {
        stream.device_id = Some(device_id);
    }
    state.audio_ui.expanded_stream_route = None;
    state.play_sound(SoundCue::TabChanged, ctx);
}

pub fn handle_audio_updated(
    state: &mut State,
    snap: Arc<AudioSnapshot>,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Some((dir, stream_id)) = state.audio_ui.expanded_stream_route
        && !snap
            .streams
            .iter()
            .any(|s| s.id == stream_id && s.direction == dir)
    {
        state.audio_ui.expanded_stream_route = None;
    }
    state.audio = Some(snap);
    refresh_stream_icons(state, ctx);
}

pub(crate) fn set_master_volume_with_sound(
    state: &mut State,
    level: f32,
    play_sound: bool,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    if let Ok(ac) = ctx.audio() {
        let target = match state.audio_target {
            AudioControlTarget::Sink => AudioTarget::DefaultSink,
            AudioControlTarget::Source => AudioTarget::DefaultSource,
        };
        let _ = ac.set_volume(target, level);
    }
    if let Some(audio) = &mut state.audio {
        let is_source = state.audio_target == AudioControlTarget::Source;
        if let Some(dev) = Arc::make_mut(audio).default_device_mut(is_source) {
            dev.volume.linear = level;
        }
    }
    if play_sound {
        state.play_sound(SoundCue::VolumeChange, ctx);
    }
}

pub(crate) fn toggle_target_mute(state: &mut State, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
    if let Ok(ac) = ctx.audio() {
        let target = match state.audio_target {
            AudioControlTarget::Sink => AudioTarget::DefaultSink,
            AudioControlTarget::Source => AudioTarget::DefaultSource,
        };
        let _ = ac.toggle_mute(target);
    }
    let mut now_muted = false;
    if let Some(audio) = &mut state.audio {
        let is_source = state.audio_target == AudioControlTarget::Source;
        if let Some(dev) = Arc::make_mut(audio).default_device_mut(is_source) {
            dev.volume.muted = !dev.volume.muted;
            now_muted = dev.volume.muted;
        }
    }
    let cue = if now_muted {
        SoundCue::ToggleOff
    } else {
        SoundCue::ToggleOn
    };
    state.play_sound(cue, ctx);
}

fn stream_linear(state: &State, id: u32) -> Option<f32> {
    state
        .audio
        .as_ref()
        .and_then(|a| a.playback_streams().find(|s| s.id == id))
        .map(|s| s.volume.linear)
}

fn capture_linear(state: &State, id: u32) -> Option<f32> {
    state
        .audio
        .as_ref()
        .and_then(|a| a.capture_streams().find(|c| c.id == id))
        .map(|c| c.volume.linear)
}

fn adjust_step(current: f32, step: i32) -> f32 {
    (current + (step as f32) * VOLUME_SCROLL_STEP).clamp(0.0, 1.5)
}
