//! Quick Settings handlers: brightness control, power profiles, horizontal tile scroll,
//! and unified pointer-drag handling for all interactive slider bars.

use waywi::dbus::{PowerProfileKind, PowerProfileSnapshot};
use waywi::prelude::*;
use waywi::system::BrightnessSnapshot;

use crate::app::state::{ActiveSliderDrag, SoundCue, State};
use crate::theme::{MIXER_TRACK_WIDTH, MPRIS_SEEK_TRACK_WIDTH};
use crate::widgets::mixer_popup::routing::BALANCE_TRACK_W;
use crate::widgets::quick_menu::quick_settings::{
    QS_BRIGHTNESS_TRACK_W, QS_COL_STEP_PX, qs_max_scroll_x,
};

use super::audio::{
    apply_target_balance_with_sound, set_capture_stream_volume, set_master_volume_with_sound,
    set_playback_stream_volume,
};
use super::events::scroll_direction_y;
use super::mpris::apply_mpris_seek_ratio;

const BRIGHTNESS_SCROLL_STEP: f32 = 5.0;

#[derive(Debug, Clone)]
pub enum BrightnessTargetInfo {
    Backlight {
        name: String,
        percent: f32,
        max_brightness: u64,
    },
    Ddc {
        i2c_bus: u32,
        percent: f32,
    },
}

impl BrightnessTargetInfo {
    #[must_use]
    pub fn percent(&self) -> f32 {
        match self {
            Self::Backlight { percent, .. } | Self::Ddc { percent, .. } => *percent,
        }
    }

    #[must_use]
    pub fn short_label(&self, total_targets: usize) -> String {
        if total_targets <= 1 {
            return String::from("Brightness");
        }
        match self {
            Self::Backlight { name, .. } => {
                let short = name.split('_').next().unwrap_or(name);
                format!("Brightness · {short}")
            }
            Self::Ddc { i2c_bus, .. } => format!("Brightness · DDC {i2c_bus}"),
        }
    }
}

/// Enumerates active brightness targets (internal backlights first, then DDC/CI monitors).
#[must_use]
pub fn brightness_target_count(snap: &BrightnessSnapshot) -> usize {
    snap.backlights.len() + snap.external_monitors.len()
}

/// Resolves the currently selected brightness target from `state.brightness`.
#[must_use]
pub fn active_brightness_target(state: &State) -> Option<(BrightnessTargetInfo, usize)> {
    let snap = state.brightness.as_ref()?;
    let total = brightness_target_count(snap);
    if total == 0 {
        return None;
    }
    let idx = state.quick_menu.brightness_target_idx % total;
    if idx < snap.backlights.len() {
        let bl = &snap.backlights[idx];
        Some((
            BrightnessTargetInfo::Backlight {
                name: bl.name.clone(),
                percent: bl.percent(),
                max_brightness: bl.max_brightness,
            },
            total,
        ))
    } else {
        let mon = &snap.external_monitors[idx - snap.backlights.len()];
        Some((
            BrightnessTargetInfo::Ddc {
                i2c_bus: mon.i2c_bus,
                percent: mon.percent(),
            },
            total,
        ))
    }
}

pub fn handle_brightness_sampled(state: &mut State, snap: BrightnessSnapshot) {
    let total = brightness_target_count(&snap);
    let had_targets = state
        .brightness
        .as_ref()
        .is_some_and(|prev| brightness_target_count(prev) > 0);
    let dragging_brightness = matches!(state.active_drag, Some(ActiveSliderDrag::QsBrightness { .. }));

    // Only suppress incoming polls while the user is actively dragging the slider;
    // once released, WayWi's 250ms post-write readback and monitor OSD updates sync immediately.
    if had_targets && dragging_brightness {
        return;
    }

    if total > 0 {
        state.quick_menu.brightness_target_idx %= total;
    } else {
        state.quick_menu.brightness_target_idx = 0;
    }
    state.brightness = Some(snap);
}

pub fn handle_power_profiles_updated(state: &mut State, snap: PowerProfileSnapshot) {
    state.power_profiles = Some(snap);
}

pub fn handle_qs_cycle_power_profile(
    state: &mut State,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    let Some(snap) = state.power_profiles.as_ref() else {
        return;
    };
    if snap.profiles.len() <= 1 {
        return;
    }
    let cur_pos = snap
        .profiles
        .iter()
        .position(|p| p == &snap.active_profile)
        .unwrap_or(0);
    let next: PowerProfileKind = snap.profiles[(cur_pos + 1) % snap.profiles.len()].clone();
    if let Ok(dbus) = ctx.dbus() {
        let _ = dbus.power_profiles().set_profile(next.clone());
    }
    if let Some(pp) = &mut state.power_profiles {
        pp.active_profile = next;
    }
    state.play_sound(SoundCue::ToggleOn, ctx);
}

pub fn handle_qs_scroll_x(state: &mut State, sc: ScrollEvent) {
    let max_scroll = qs_max_scroll_x(state);
    if max_scroll <= 0.5 {
        state.quick_menu.qs_scroll_x = 0.0;
        return;
    }
    let delta_px = if sc.delta_x.get().abs() > 0.1 || sc.discrete_x != 0 {
        if sc.discrete_x != 0 {
            (sc.discrete_x as f32) * (QS_COL_STEP_PX * 0.5)
        } else {
            sc.delta_x.get() * 2.0
        }
    } else {
        let step_y = scroll_direction_y(sc);
        (step_y as f32) * (QS_COL_STEP_PX * 0.5)
    };
    if delta_px.abs() > 0.01 {
        state.quick_menu.qs_scroll_x =
            (state.quick_menu.qs_scroll_x + delta_px).clamp(0.0, max_scroll);
    }
}

pub fn handle_qs_page_step(
    state: &mut State,
    delta: i32,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    let max_scroll = qs_max_scroll_x(state);
    if max_scroll <= 0.5 || delta == 0 {
        return;
    }
    let next =
        (state.quick_menu.qs_scroll_x + (delta as f32) * QS_COL_STEP_PX).clamp(0.0, max_scroll);
    if (next - state.quick_menu.qs_scroll_x).abs() > 0.5 {
        state.quick_menu.qs_scroll_x = next;
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_qs_brightness_cycle_target(
    state: &mut State,
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) {
    let total = state
        .brightness
        .as_ref()
        .map_or(0, brightness_target_count);
    if total > 1 {
        state.quick_menu.brightness_target_idx =
            (state.quick_menu.brightness_target_idx + 1) % total;
        state.play_sound(SoundCue::TabChanged, ctx);
    }
}

pub fn handle_qs_brightness_pointer(
    state: &mut State,
    ev: PointerEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    if ev.button != Some(MouseButton::Left) {
        return;
    }
    if active_brightness_target(state).is_none() {
        return;
    }
    let track_left_x = ev.position.x.get() - ev.local_position.x.get();
    state.active_drag = Some(ActiveSliderDrag::QsBrightness { track_left_x });
    let pct = ((ev.local_position.x.get() / QS_BRIGHTNESS_TRACK_W).clamp(0.0, 1.0)) * 100.0;
    apply_brightness_percent(state, pct, ctx);
}

pub fn handle_qs_brightness_scroll(
    state: &mut State,
    sc: ScrollEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    let step = -scroll_direction_y(sc);
    if step == 0 {
        return;
    }
    let Some((target, _)) = active_brightness_target(state) else {
        return;
    };
    let next = (target.percent() + (step as f32) * BRIGHTNESS_SCROLL_STEP).clamp(1.0, 100.0);
    apply_brightness_percent(state, next, ctx);
}

pub fn apply_brightness_percent(
    state: &mut State,
    percent: f32,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    let pct = percent.clamp(1.0, 100.0);
    let Some((target, _)) = active_brightness_target(state) else {
        return;
    };
    match target {
        BrightnessTargetInfo::Backlight {
            name,
            max_brightness,
            ..
        } => {
            let sys_ok = ctx.system().set_backlight_percent(&name, pct).is_ok();
            if !sys_ok
                && max_brightness > 0
                && let Ok(dbus) = ctx.dbus()
            {
                let raw = ((f64::from(pct) / 100.0) * (max_brightness as f64))
                    .round()
                    .clamp(1.0, max_brightness as f64) as u32;
                let _ = dbus.logind().set_brightness("backlight", &name, raw);
            }
            if let Some(snap) = &mut state.brightness
                && let Some(bl) = snap.backlights.iter_mut().find(|b| b.name == name)
                && bl.max_brightness > 0
            {
                let raw = ((f64::from(pct) / 100.0) * (bl.max_brightness as f64))
                    .round()
                    .clamp(0.0, bl.max_brightness as f64) as u64;
                bl.brightness = raw;
                bl.actual_brightness = raw;
            }
        }
        BrightnessTargetInfo::Ddc {
            i2c_bus,
            percent: cur_pct,
        } => {
            // Skip redundant writes when vertical drag motion leaves the rounded percentage unchanged.
            if (cur_pct.round() - pct.round()).abs() >= 1.0 {
                ctx.system().set_ddc_brightness(i2c_bus, pct);
            }
            if let Some(snap) = &mut state.brightness
                && let Some(mon) = snap
                    .external_monitors
                    .iter_mut()
                    .find(|m| m.i2c_bus == i2c_bus)
                && mon.max_luminance > 0
            {
                mon.current_luminance = ((pct / 100.0) * f32::from(mon.max_luminance))
                    .round()
                    .clamp(0.0, f32::from(mon.max_luminance))
                    as u16;
            }
        }
    }
}

/// Continues an active slider drag on pointer motion without playing sound spam.
pub fn handle_slider_drag_move(
    state: &mut State,
    ev: PointerEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    let Some(drag) = state.active_drag else {
        return;
    };
    let pointer_x = ev.position.x.get();
    match drag {
        ActiveSliderDrag::MixerMaster { track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_master_volume_with_sound(state, ratio, false, ctx);
        }
        ActiveSliderDrag::MixerStream { id, track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_playback_stream_volume(state, id, ratio, false, ctx);
        }
        ActiveSliderDrag::MixerCapture { id, track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_capture_stream_volume(state, id, ratio, ctx);
        }
        ActiveSliderDrag::MixerBalance { track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / BALANCE_TRACK_W).clamp(0.0, 1.0);
            let raw = ratio * 2.0 - 1.0;
            let snapped = if raw.abs() < 0.05 { 0.0 } else { raw };
            apply_target_balance_with_sound(state, snapped, false, ctx);
        }
        ActiveSliderDrag::MprisSeek { track_left_x } => {
            if let Some(len_us) = state
                .mpris
                .active_player()
                .and_then(|s| s.length_us)
                .filter(|&l| l > 0)
            {
                let ratio = ((pointer_x - track_left_x) / MPRIS_SEEK_TRACK_WIDTH).clamp(0.0, 1.0);
                // Preview smoothly during drag; commit D-Bus seek on pointer release.
                apply_mpris_seek_ratio(state, ratio, len_us, false, ctx);
            }
        }
        ActiveSliderDrag::QsBrightness { track_left_x } => {
            let pct = (((pointer_x - track_left_x) / QS_BRIGHTNESS_TRACK_W).clamp(0.0, 1.0)) * 100.0;
            apply_brightness_percent(state, pct, ctx);
        }
    }
}

/// Finishes an active slider drag on pointer release, playing volume sound feedback once.
pub fn handle_slider_drag_end(
    state: &mut State,
    ev: PointerEvent,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
) {
    let Some(drag) = state.active_drag.take() else {
        return;
    };
    let pointer_x = ev.position.x.get();
    match drag {
        ActiveSliderDrag::MixerMaster { track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_master_volume_with_sound(state, ratio, true, ctx);
        }
        ActiveSliderDrag::MixerStream { id, track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_playback_stream_volume(state, id, ratio, true, ctx);
        }
        ActiveSliderDrag::MixerCapture { id, track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
            set_capture_stream_volume(state, id, ratio, ctx);
        }
        ActiveSliderDrag::MixerBalance { track_left_x } => {
            let ratio = ((pointer_x - track_left_x) / BALANCE_TRACK_W).clamp(0.0, 1.0);
            let raw = ratio * 2.0 - 1.0;
            let snapped = if raw.abs() < 0.05 { 0.0 } else { raw };
            apply_target_balance_with_sound(state, snapped, true, ctx);
        }
        ActiveSliderDrag::MprisSeek { track_left_x } => {
            if let Some(len_us) = state
                .mpris
                .active_player()
                .and_then(|s| s.length_us)
                .filter(|&l| l > 0)
            {
                let ratio = ((pointer_x - track_left_x) / MPRIS_SEEK_TRACK_WIDTH).clamp(0.0, 1.0);
                apply_mpris_seek_ratio(state, ratio, len_us, true, ctx);
            }
        }
        ActiveSliderDrag::QsBrightness { track_left_x } => {
            let pct = (((pointer_x - track_left_x) / QS_BRIGHTNESS_TRACK_W).clamp(0.0, 1.0)) * 100.0;
            apply_brightness_percent(state, pct, ctx);
        }
    }
}
