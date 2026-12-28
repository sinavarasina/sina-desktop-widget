//! Modular PipeWire audio metric and per-app volume mixer widget (`widget-audio`).

pub mod format;
mod icons;
mod popup;
pub mod routing;
pub mod state;

use std::sync::Arc;
use std::time::{Duration, Instant};

use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::metric::{MetricModuleConfig, metric_module};
use sina_ui::theme::{MIXER_TRACK_WIDTH, SEP_WIDTH};
use waywi::prelude::*;

use crate::format::format_audio_metric;
use crate::icons::refresh_stream_icons;
use crate::routing::{BALANCE_TRACK_W, routing_content_height, routing_view_height};
use crate::state::AudioSnapshotExt;
pub use crate::state::{AudioControlTarget, AudioUiState, MixerPopupHover, MixerSliderDrag};

const BALANCE_SCROLL_STEP: f32 = 0.05;
const ROUTING_SCROLL_STEP_PX: f32 = 24.0;
const MIN_VOLUME_STEP_PCT: u8 = 1;
const MAX_VOLUME_STEP_PCT: u8 = 10;
const MIN_MAX_VOLUME_PCT: u16 = 100;
const MAX_MAX_VOLUME_PCT: u16 = 150;
const MAX_VOLUME_STEP_DELTA: i32 = 10;

/// Persistent `[audio]` mixer configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioConfig {
    pub volume_step_pct: u8,
    pub max_volume_pct: u16,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            volume_step_pct: 1,
            max_volume_pct: 150,
        }
    }
}

impl AudioConfig {
    #[must_use]
    pub fn volume_step(&self) -> f32 {
        f32::from(self.volume_step_pct) / 100.0
    }

    #[must_use]
    pub fn max_volume_linear(&self) -> f32 {
        f32::from(self.max_volume_pct) / 100.0
    }
}

/// Messages handled by [`AudioWidget`].
#[derive(Debug, Clone)]
pub enum AudioMsg {
    BarHover(bool),
    BarPointerDown(PointerEvent),
    MasterScroll(ScrollEvent),
    PopupHover(MixerPopupHover),
    PopupLeave(MixerPopupHover),
    MarqueeTick,
    ClosePopup,
    SetTarget(AudioControlTarget),
    ToggleRouting,
    ToggleProfiles,
    RoutingScroll(ScrollEvent),
    AppsScroll(ScrollEvent),
    SelectDevice(u32),
    SelectPort(String),
    SelectProfile {
        card_id: u32,
        profile_name: String,
    },
    BalanceSeekClick(PointerEvent),
    BalanceScroll(ScrollEvent),
    MasterSeekClick(PointerEvent),
    StreamScroll {
        id: u32,
        sc: ScrollEvent,
    },
    StreamSeekClick {
        id: u32,
        ev: PointerEvent,
    },
    CaptureScroll {
        id: u32,
        sc: ScrollEvent,
    },
    CaptureSeekClick {
        id: u32,
        ev: PointerEvent,
    },
    ToggleStreamRoute {
        direction: AudioDirection,
        stream_id: u32,
    },
    MoveStream {
        direction: AudioDirection,
        stream_id: u32,
        device_id: u32,
    },
    SliderDragMove(PointerEvent),
    SliderDragEnd(PointerEvent),
    StreamLineagesResolved(Vec<(u32, bool, sina_core::lineage::ResolvedProcessApp)>),
}

/// PipeWire bar metric cell and per-app mixer/routing/balance popup widget.
#[derive(Debug, Default)]
pub struct AudioWidget {
    pub config: AudioConfig,
    pub audio_target: AudioControlTarget,
    pub ui: AudioUiState,
    pub hovered: MixerPopupHover,
    pub active_drag: Option<MixerSliderDrag>,
    audio: Option<Arc<AudioSnapshot>>,
    requested_desktop_entries: bool,
}

impl AudioWidget {
    /// Returns the most up-to-date audio snapshot (preferring local optimistic edits until the
    /// next authoritative PipeWire snapshot arrives).
    #[must_use]
    pub(crate) fn audio_snap<'a>(&'a self, env: &'a HostEnv<'_>) -> Option<&'a AudioSnapshot> {
        self.audio.as_deref().or(env.snapshots.audio.as_deref())
    }

    fn audio_mut(&mut self, env: &HostEnv<'_>) -> Option<&mut AudioSnapshot> {
        if self.audio.is_none()
            && let Some(snap) = env.snapshots.audio.as_ref()
        {
            self.audio = Some(Arc::clone(snap));
        }
        self.audio.as_mut().map(Arc::make_mut)
    }

    fn adjust_volume_step(&self, current: f32, step: i32) -> f32 {
        (current + (step as f32) * self.config.volume_step())
            .clamp(0.0, self.config.max_volume_linear())
    }

    fn clamp_routing_scroll(&mut self, env: &HostEnv<'_>) {
        let audio = self.audio_snap(env);
        let max_scroll = (routing_content_height(audio, self.audio_target, self.ui.profiles_open)
            - routing_view_height(audio, self.audio_target, self.ui.profiles_open))
        .max(0.0);
        self.ui.routing_scroll_y = self.ui.routing_scroll_y.clamp(0.0, max_scroll);
    }

    fn handle_bar_pointer(
        &mut self,
        ev: PointerEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        match ev.button {
            Some(MouseButton::Left) => {
                let module_left = ev.position.x.get() - ev.local_position.x.get();
                self.ui.popup_left_x = (module_left + SEP_WIDTH).max(8.0);
                if self.ui.is_popup_open() {
                    self.active_drag = None;
                    self.hovered = MixerPopupHover::None;
                    self.ui.close_popup();
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    ctx.close_other_overlays(Self::ID);
                    self.ui.open_popup();
                    ctx.play_sound(SoundCue::MenuPopup);
                }
            }
            Some(MouseButton::Right) => self.toggle_target_mute(env, ctx),
            Some(MouseButton::Middle) => {
                self.audio_target = match self.audio_target {
                    AudioControlTarget::Sink => AudioControlTarget::Source,
                    AudioControlTarget::Source => AudioControlTarget::Sink,
                };
                ctx.play_sound(SoundCue::TabChanged);
            }
            _ => {}
        }
    }

    fn handle_master_scroll(
        &mut self,
        sc: ScrollEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        // Wayland vertical scroll UP produces negative delta_y / discrete_y; negate to raise volume.
        let step = -scroll_direction_y(sc);
        if step == 0 {
            return;
        }
        let is_source = self.audio_target == AudioControlTarget::Source;
        let target_vol = self
            .audio_snap(env)
            .and_then(|a| a.target_volume(is_source));
        let current = target_vol.map_or(0.5, |v| v.linear);
        let muted = target_vol.is_some_and(|v| v.muted);
        let next = self.adjust_volume_step(current, step);
        self.set_master_volume_with_sound(next, !muted, env, ctx);
    }

    fn set_master_volume_with_sound(
        &mut self,
        level: f32,
        play_sound: bool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        let clamped = level.clamp(0.0, self.config.max_volume_linear());
        if let Ok(ac) = ctx.bridge().audio() {
            let target = match self.audio_target {
                AudioControlTarget::Sink => AudioTarget::DefaultSink,
                AudioControlTarget::Source => AudioTarget::DefaultSource,
            };
            // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
            let _ = ac.set_volume(target, clamped);
        }
        let is_source = self.audio_target == AudioControlTarget::Source;
        if let Some(snap) = self.audio_mut(env)
            && let Some(dev) = snap.default_device_mut(is_source)
        {
            dev.volume.linear = clamped;
        }
        if play_sound {
            ctx.play_sound(SoundCue::VolumeChange);
        }
    }

    fn toggle_target_mute(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AudioMsg>) {
        if let Ok(ac) = ctx.bridge().audio() {
            let target = match self.audio_target {
                AudioControlTarget::Sink => AudioTarget::DefaultSink,
                AudioControlTarget::Source => AudioTarget::DefaultSource,
            };
            // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
            let _ = ac.toggle_mute(target);
        }
        let is_source = self.audio_target == AudioControlTarget::Source;
        let mut now_muted = false;
        if let Some(snap) = self.audio_mut(env)
            && let Some(dev) = snap.default_device_mut(is_source)
        {
            dev.volume.muted = !dev.volume.muted;
            now_muted = dev.volume.muted;
        }
        ctx.play_sound(if now_muted {
            SoundCue::ToggleOff
        } else {
            SoundCue::ToggleOn
        });
    }

    fn set_playback_stream_volume(
        &mut self,
        id: u32,
        level: f32,
        play_sound: bool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        let clamped = level.clamp(0.0, self.config.max_volume_linear());
        if let Ok(ac) = ctx.bridge().audio() {
            // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
            let _ = ac.set_volume(AudioTarget::PlaybackStream(id), clamped);
        }
        if let Some(snap) = self.audio_mut(env)
            && let Some(s) = snap
                .streams
                .iter_mut()
                .find(|s| s.id == id && s.direction == AudioDirection::Output)
        {
            s.volume.linear = clamped;
        }
        if play_sound {
            ctx.play_sound(SoundCue::VolumeChange);
        }
    }

    fn set_capture_stream_volume(
        &mut self,
        id: u32,
        level: f32,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        let clamped = level.clamp(0.0, self.config.max_volume_linear());
        if let Ok(ac) = ctx.bridge().audio() {
            // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
            let _ = ac.set_volume(AudioTarget::CaptureStream(id), clamped);
        }
        if let Some(snap) = self.audio_mut(env)
            && let Some(c) = snap
                .streams
                .iter_mut()
                .find(|c| c.id == id && c.direction == AudioDirection::Input)
        {
            c.volume.linear = clamped;
        }
    }

    fn apply_target_balance_with_sound(
        &mut self,
        balance: f32,
        play_sound: bool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        let bal = balance.clamp(-1.0, 1.0);
        if let Ok(ac) = ctx.bridge().audio() {
            let target = match self.audio_target {
                AudioControlTarget::Sink => AudioTarget::DefaultSink,
                AudioControlTarget::Source => AudioTarget::DefaultSource,
            };
            // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
            let _ = ac.set_balance(target, bal);
        }
        let is_source = self.audio_target == AudioControlTarget::Source;
        if let Some(snap) = self.audio_mut(env)
            && let Some(dev) = snap.default_device_mut(is_source)
        {
            let peak = dev.volume.linear.max(0.01);
            update_optimistic_channels(
                &mut dev.volume.channels,
                &dev.volume.channel_map,
                peak,
                bal,
            );
        }
        if play_sound {
            ctx.play_sound(SoundCue::VolumeChange);
        }
    }

    fn handle_slider_drag_move(
        &mut self,
        ev: PointerEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        let Some(drag) = self.active_drag else {
            return;
        };
        let pointer_x = ev.position.x.get();
        match drag {
            MixerSliderDrag::Master { track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_master_volume_with_sound(ratio, false, env, ctx);
            }
            MixerSliderDrag::Stream { id, track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_playback_stream_volume(id, ratio, false, env, ctx);
            }
            MixerSliderDrag::Capture { id, track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_capture_stream_volume(id, ratio, env, ctx);
            }
            MixerSliderDrag::Balance { track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / BALANCE_TRACK_W).clamp(0.0, 1.0);
                let raw = ratio * 2.0 - 1.0;
                let snapped = if raw.abs() < 0.05 { 0.0 } else { raw };
                self.apply_target_balance_with_sound(snapped, false, env, ctx);
            }
        }
    }

    fn handle_slider_drag_end(
        &mut self,
        ev: PointerEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AudioMsg>,
    ) {
        let Some(drag) = self.active_drag.take() else {
            return;
        };
        let pointer_x = ev.position.x.get();
        match drag {
            MixerSliderDrag::Master { track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_master_volume_with_sound(ratio, true, env, ctx);
            }
            MixerSliderDrag::Stream { id, track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_playback_stream_volume(id, ratio, true, env, ctx);
            }
            MixerSliderDrag::Capture { id, track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_capture_stream_volume(id, ratio, env, ctx);
            }
            MixerSliderDrag::Balance { track_left_x } => {
                let ratio = ((pointer_x - track_left_x) / BALANCE_TRACK_W).clamp(0.0, 1.0);
                let raw = ratio * 2.0 - 1.0;
                let snapped = if raw.abs() < 0.05 { 0.0 } else { raw };
                self.apply_target_balance_with_sound(snapped, true, env, ctx);
            }
        }
    }
}

impl Widget for AudioWidget {
    type Msg = AudioMsg;

    const ID: &'static str = "audio";

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let mut widget = Self {
            audio: env.snapshots.audio.as_ref().map(Arc::clone),
            ..Self::default()
        };
        widget.load_config(doc, env, ctx);
        widget
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            AudioMsg::BarHover(entered) => {
                let target = BarHoverTarget::Metric(MetricWidgetId::Audio);
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(target));
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(target));
                }
            }
            AudioMsg::BarPointerDown(ev) => self.handle_bar_pointer(ev, env, ctx),
            AudioMsg::MasterScroll(sc) => self.handle_master_scroll(sc, env, ctx),
            AudioMsg::PopupHover(target) => {
                self.hovered = target;
            }
            AudioMsg::PopupLeave(target) => {
                if self.hovered == target {
                    self.hovered = MixerPopupHover::None;
                }
            }
            AudioMsg::MarqueeTick => self.ui.advance_marquee(),
            AudioMsg::ClosePopup => {
                self.active_drag = None;
                self.hovered = MixerPopupHover::None;
                if self.ui.is_popup_open() {
                    self.ui.close_popup();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            AudioMsg::SetTarget(target) => {
                if self.audio_target != target {
                    self.audio_target = target;
                    self.ui.profiles_open = false;
                    self.ui.routing_scroll_y = 0.0;
                    self.ui.expanded_stream_route = None;
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            AudioMsg::ToggleRouting => {
                self.ui.routing_open = !self.ui.routing_open;
                self.ui.profiles_open = false;
                self.ui.routing_scroll_y = 0.0;
                if self.ui.routing_open {
                    self.ui.expanded_stream_route = None;
                }
                ctx.play_sound(if self.ui.routing_open {
                    SoundCue::MenuPopup
                } else {
                    SoundCue::MenuPopdown
                });
            }
            AudioMsg::ToggleProfiles => {
                self.ui.profiles_open = !self.ui.profiles_open;
                self.clamp_routing_scroll(env);
                ctx.play_sound(if self.ui.profiles_open {
                    SoundCue::MenuPopup
                } else {
                    SoundCue::MenuPopdown
                });
            }
            AudioMsg::RoutingScroll(sc) => {
                let step = scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let audio = self.audio_snap(env);
                let max_scroll =
                    (routing_content_height(audio, self.audio_target, self.ui.profiles_open)
                        - routing_view_height(audio, self.audio_target, self.ui.profiles_open))
                    .max(0.0);
                self.ui.routing_scroll_y = (self.ui.routing_scroll_y
                    + (step as f32) * ROUTING_SCROLL_STEP_PX)
                    .clamp(0.0, max_scroll);
            }
            AudioMsg::AppsScroll(sc) => {
                let step = scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let count = self.audio_snap(env).map_or(0, |a| {
                    if self.audio_target == AudioControlTarget::Source {
                        a.capture_streams().count()
                    } else {
                        a.playback_streams().count()
                    }
                });
                let max_idx = count.saturating_sub(1);
                let next = if step > 0 {
                    self.ui.scroll_index.saturating_add(step as usize)
                } else {
                    self.ui
                        .scroll_index
                        .saturating_sub(step.unsigned_abs() as usize)
                };
                self.ui.scroll_index = next.min(max_idx);
            }
            AudioMsg::SelectDevice(id) => {
                if let Ok(ac) = ctx.bridge().audio() {
                    let direction = match self.audio_target {
                        AudioControlTarget::Sink => AudioDirection::Output,
                        AudioControlTarget::Source => AudioDirection::Input,
                    };
                    // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
                    let _ = ac.set_default_device(direction, id);
                }
                let target = self.audio_target;
                if let Some(snap) = self.audio_mut(env) {
                    match target {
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
                self.ui.profiles_open = false;
                self.clamp_routing_scroll(env);
                ctx.play_sound(SoundCue::TabChanged);
            }
            AudioMsg::SelectPort(port_name) => {
                if let Ok(ac) = ctx.bridge().audio() {
                    let target = match self.audio_target {
                        AudioControlTarget::Sink => AudioPortTarget::DefaultSink,
                        AudioControlTarget::Source => AudioPortTarget::DefaultSource,
                    };
                    // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
                    let _ = ac.set_port(target, &port_name);
                }
                let is_source = self.audio_target == AudioControlTarget::Source;
                if let Some(snap) = self.audio_mut(env)
                    && let Some(dev) = snap.default_device_mut(is_source)
                {
                    dev.active_port = Some(port_name);
                }
                ctx.play_sound(SoundCue::TabChanged);
            }
            AudioMsg::SelectProfile {
                card_id,
                profile_name,
            } => {
                if let Ok(ac) = ctx.bridge().audio() {
                    // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
                    let _ = ac.set_card_profile(card_id, &profile_name);
                }
                if let Some(snap) = self.audio_mut(env)
                    && let Some(card) = snap.cards.iter_mut().find(|c| c.id == card_id)
                {
                    card.active_profile = Some(profile_name);
                }
                self.ui.profiles_open = false;
                self.clamp_routing_scroll(env);
                ctx.play_sound(SoundCue::TabChanged);
            }
            AudioMsg::BalanceSeekClick(ev) => match ev.button {
                Some(MouseButton::Right | MouseButton::Middle) => {
                    self.apply_target_balance_with_sound(0.0, true, env, ctx);
                }
                Some(MouseButton::Left) => {
                    let track_left_x = ev.position.x.get() - ev.local_position.x.get();
                    self.active_drag = Some(MixerSliderDrag::Balance { track_left_x });
                    let ratio = (ev.local_position.x.get() / BALANCE_TRACK_W).clamp(0.0, 1.0);
                    let raw = ratio * 2.0 - 1.0;
                    let snapped = if raw.abs() < 0.05 { 0.0 } else { raw };
                    self.apply_target_balance_with_sound(snapped, false, env, ctx);
                }
                _ => {}
            },
            AudioMsg::BalanceScroll(sc) => {
                let step = -scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let is_source = self.audio_target == AudioControlTarget::Source;
                let current = self
                    .audio_snap(env)
                    .map_or(0.0, |a| a.target_balance(is_source));
                let raw = (current + (step as f32) * BALANCE_SCROLL_STEP).clamp(-1.0, 1.0);
                let snapped = if raw.abs() < 0.025 { 0.0 } else { raw };
                self.apply_target_balance_with_sound(snapped, true, env, ctx);
            }
            AudioMsg::MasterSeekClick(ev) => match ev.button {
                Some(MouseButton::Left) => {
                    let track_left_x = ev.position.x.get() - ev.local_position.x.get();
                    self.active_drag = Some(MixerSliderDrag::Master { track_left_x });
                    let ratio = (ev.local_position.x.get() / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                    self.set_master_volume_with_sound(ratio, false, env, ctx);
                }
                Some(MouseButton::Right) => self.toggle_target_mute(env, ctx),
                _ => {}
            },
            AudioMsg::StreamScroll { id, sc } => {
                let step = -scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let Some(current) = self
                    .audio_snap(env)
                    .and_then(|a| a.playback_streams().find(|s| s.id == id))
                    .map(|s| s.volume.linear)
                else {
                    return;
                };
                let next = self.adjust_volume_step(current, step);
                self.set_playback_stream_volume(id, next, true, env, ctx);
            }
            AudioMsg::StreamSeekClick { id, ev } => {
                if ev.button != Some(MouseButton::Left) {
                    return;
                }
                let track_left_x = ev.position.x.get() - ev.local_position.x.get();
                self.active_drag = Some(MixerSliderDrag::Stream { id, track_left_x });
                let ratio = (ev.local_position.x.get() / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_playback_stream_volume(id, ratio, false, env, ctx);
            }
            AudioMsg::CaptureScroll { id, sc } => {
                let step = -scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let Some(current) = self
                    .audio_snap(env)
                    .and_then(|a| a.capture_streams().find(|c| c.id == id))
                    .map(|c| c.volume.linear)
                else {
                    return;
                };
                let next = self.adjust_volume_step(current, step);
                self.set_capture_stream_volume(id, next, env, ctx);
            }
            AudioMsg::CaptureSeekClick { id, ev } => {
                if ev.button != Some(MouseButton::Left) {
                    return;
                }
                let track_left_x = ev.position.x.get() - ev.local_position.x.get();
                self.active_drag = Some(MixerSliderDrag::Capture { id, track_left_x });
                let ratio = (ev.local_position.x.get() / MIXER_TRACK_WIDTH).clamp(0.0, 1.0);
                self.set_capture_stream_volume(id, ratio, env, ctx);
            }
            AudioMsg::ToggleStreamRoute {
                direction,
                stream_id,
            } => {
                if self.ui.expanded_stream_route == Some((direction, stream_id)) {
                    self.ui.expanded_stream_route = None;
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    self.ui.expanded_stream_route = Some((direction, stream_id));
                    ctx.play_sound(SoundCue::MenuPopup);
                }
            }
            AudioMsg::MoveStream {
                direction,
                stream_id,
                device_id,
            } => {
                if let Ok(ac) = ctx.bridge().audio() {
                    // Best-effort PipeWire command; authoritative snapshot follows via AudioUpdated.
                    let _ = ac.move_stream(direction, stream_id, device_id);
                }
                if let Some(snap) = self.audio_mut(env)
                    && let Some(stream) = snap
                        .streams
                        .iter_mut()
                        .find(|s| s.id == stream_id && s.direction == direction)
                {
                    stream.device_id = Some(device_id);
                }
                self.ui.expanded_stream_route = None;
                ctx.play_sound(SoundCue::TabChanged);
            }
            AudioMsg::SliderDragMove(ev) => self.handle_slider_drag_move(ev, env, ctx),
            AudioMsg::SliderDragEnd(ev) => self.handle_slider_drag_end(ev, env, ctx),
            AudioMsg::StreamLineagesResolved(resolved) => {
                icons::apply_resolved_stream_lineages(resolved, &mut self.ui, ctx);
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::AudioUpdated(snap) = ev {
            if let Some((dir, stream_id)) = self.ui.expanded_stream_route
                && !snap
                    .streams
                    .iter()
                    .any(|s| s.id == stream_id && s.direction == dir)
            {
                self.ui.expanded_stream_route = None;
            }
            self.audio = Some(Arc::clone(snap));
            refresh_stream_icons(
                snap,
                &mut self.ui,
                &mut self.requested_desktop_entries,
                env,
                ctx,
            );
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, AppEvent::DesktopEntriesLoaded)
            && let Some(snap) = self
                .audio
                .as_ref()
                .map(Arc::clone)
                .or_else(|| env.snapshots.audio.as_ref().map(Arc::clone))
        {
            refresh_stream_icons(
                &snap,
                &mut self.ui,
                &mut self.requested_desktop_entries,
                env,
                ctx,
            );
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        let normalized = target.trim().to_ascii_lowercase();
        if !matches!(normalized.as_str(), "volume" | "audio" | "mixer" | "vol") {
            return false;
        }
        let was_open = self.ui.is_popup_open();
        let next = resolve_next(was_open, action);
        if next {
            ctx.close_other_overlays(Self::ID);
            if self.ui.popup_left_x <= 0.0 {
                self.ui.popup_left_x = (env.viewport.bar_width - 340.0).max(8.0);
            }
            self.ui.open_popup();
        } else {
            self.active_drag = None;
            self.hovered = MixerPopupHover::None;
            self.ui.close_popup();
        }
        if was_open != self.ui.is_popup_open() {
            ctx.play_sound(if self.ui.is_popup_open() {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            });
        }
        true
    }

    fn subscriptions(&self, _env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::none().when(self.ui.is_popup_open(), |s| {
            s.with(Timer::every(
                "mixer-marquee",
                Duration::from_millis(200),
                AudioMsg::MarqueeTick,
            ))
        })
    }

    fn right_metric(
        &self,
        id: MetricWidgetId,
        env: &HostEnv<'_>,
        fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        if id != MetricWidgetId::Audio {
            return None;
        }
        Some(metric_module(
            env.palette,
            env.fonts,
            MetricModuleConfig {
                key: "mod-wireplumber",
                metric: format_audio_metric(self.audio_snap(env), self.audio_target),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Audio)),
                fixed_width,
                on_hover: Some(AudioMsg::BarHover(true)),
                on_leave: Some(AudioMsg::BarHover(false)),
                on_pointer_down: Some(AudioMsg::BarPointerDown),
                on_scroll: Some(AudioMsg::MasterScroll),
            },
        ))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.ui.is_popup_visible() {
            Surfaces::new().surface(popup::build_mixer_popup_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::Metric(MetricWidgetId::Audio) {
            Some(format_audio_metric(self.audio_snap(env), self.audio_target).tooltip)
        } else {
            None
        }
    }

    fn is_animating(&self) -> bool {
        self.ui.is_animating_popup()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.ui.advance_popup_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.ui.is_popup_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.active_drag = None;
        self.hovered = MixerPopupHover::None;
        self.ui.close_popup();
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            AudioMsg::PopupHover(_)
                | AudioMsg::PopupLeave(_)
                | AudioMsg::MarqueeTick
                | AudioMsg::ToggleRouting
                | AudioMsg::ToggleProfiles
                | AudioMsg::RoutingScroll(_)
                | AudioMsg::AppsScroll(_)
                | AudioMsg::ToggleStreamRoute { .. }
                | AudioMsg::MoveStream { .. }
                | AudioMsg::StreamScroll { .. }
                | AudioMsg::StreamSeekClick { .. }
                | AudioMsg::CaptureScroll { .. }
                | AudioMsg::CaptureSeekClick { .. }
                | AudioMsg::SelectProfile { .. }
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Audio,
                "Mixer",
                "audio.volume_step_pct",
                "Volume Scroll Step",
                SettingControl::Stepper {
                    value: i64::from(self.config.volume_step_pct),
                    min: i64::from(MIN_VOLUME_STEP_PCT),
                    max: i64::from(MAX_VOLUME_STEP_PCT),
                    step: 1,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Audio,
                "Mixer",
                "audio.max_volume_pct",
                "Max Volume Boost",
                SettingControl::Stepper {
                    value: i64::from(self.config.max_volume_pct),
                    min: i64::from(MIN_MAX_VOLUME_PCT),
                    max: i64::from(MAX_MAX_VOLUME_PCT),
                    step: i64::from(MAX_VOLUME_STEP_DELTA),
                    suffix: "%",
                },
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match (key, value) {
            ("audio.volume_step_pct", SettingValue::Step(delta)) => {
                let next = (i32::from(self.config.volume_step_pct) + *delta).clamp(
                    i32::from(MIN_VOLUME_STEP_PCT),
                    i32::from(MAX_VOLUME_STEP_PCT),
                ) as u8;
                if next != self.config.volume_step_pct {
                    self.config.volume_step_pct = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("audio.max_volume_pct", SettingValue::Step(delta)) => {
                let step_delta = if delta.abs() >= MAX_VOLUME_STEP_DELTA {
                    *delta
                } else {
                    *delta * MAX_VOLUME_STEP_DELTA
                };
                let next = (i32::from(self.config.max_volume_pct) + step_delta)
                    .clamp(i32::from(MIN_MAX_VOLUME_PCT), i32::from(MAX_MAX_VOLUME_PCT))
                    as u16;
                if next != self.config.max_volume_pct {
                    self.config.max_volume_pct = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let Some(step) = doc.get_u8_clamped(
            "audio",
            "volume_step_pct",
            MIN_VOLUME_STEP_PCT,
            MAX_VOLUME_STEP_PCT,
        ) {
            self.config.volume_step_pct = step;
        }
        if let Some(max_pct) = doc.get_u16_clamped(
            "audio",
            "max_volume_pct",
            MIN_MAX_VOLUME_PCT,
            MAX_MAX_VOLUME_PCT,
        ) {
            self.config.max_volume_pct = max_pct;
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_int(
            "audio",
            "volume_step_pct",
            i64::from(self.config.volume_step_pct),
        );
        doc.set_int(
            "audio",
            "max_volume_pct",
            i64::from(self.config.max_volume_pct),
        );
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = AudioConfig::default();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_config_clamps_and_round_trips_toml() {
        let mut doc = TomlDoc::new();
        doc.set_int("audio", "volume_step_pct", 5);
        doc.set_int("audio", "max_volume_pct", 120);

        let mut widget = AudioWidget::default();
        widget.config.volume_step_pct = doc
            .get_u8_clamped("audio", "volume_step_pct", 1, 10)
            .unwrap();
        widget.config.max_volume_pct = doc
            .get_u16_clamped("audio", "max_volume_pct", 100, 150)
            .unwrap();

        let mut out = TomlDoc::new();
        widget.write_config(&mut out);
        assert_eq!(out.get_i64("audio", "volume_step_pct"), Some(5));
        assert_eq!(out.get_i64("audio", "max_volume_pct"), Some(120));
        assert!((widget.config.volume_step() - 0.05).abs() < 1e-6);
        assert!((widget.config.max_volume_linear() - 1.2).abs() < 1e-6);
    }

    #[test]
    fn adjust_volume_step_respects_configured_step_and_ceiling() {
        let widget = AudioWidget {
            config: AudioConfig {
                volume_step_pct: 5,
                max_volume_pct: 120,
            },
            ..AudioWidget::default()
        };
        assert!((widget.adjust_volume_step(0.5, 1) - 0.55).abs() < 1e-6);
        assert!((widget.adjust_volume_step(1.18, 1) - 1.20).abs() < 1e-6);
        assert!((widget.adjust_volume_step(0.02, -1) - 0.0).abs() < 1e-6);
    }
}
