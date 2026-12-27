//! Modular MPRIS media player widget: bar vinyl pill, transport/seek popup, and D-Bus sync.

mod bar;
mod popup;
mod state;

use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{HostAction, HostEnv, Widget, WidgetCtx};
use sina_ui::theme::{MPRIS_SEEK_TRACK_WIDTH, SEP_WIDTH};
use waywi::prelude::*;

pub use state::{MprisControlAction, MprisState};

const SEEK_STEP_MIN_SECS: u8 = 2;
const SEEK_STEP_MAX_SECS: u8 = 30;
const SEEK_STEP_DEFAULT_SECS: u8 = 5;

/// Persistent MPRIS settings stored under `[mpris]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MprisConfig {
    /// Scroll-wheel seek step in seconds (`2..=30`, default `5`).
    pub seek_step_secs: u8,
}

impl Default for MprisConfig {
    fn default() -> Self {
        Self {
            seek_step_secs: SEEK_STEP_DEFAULT_SECS,
        }
    }
}

/// Popup-internal hover target owned locally by [`MprisWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MprisPopupHover {
    #[default]
    None,
    Prev,
    PlayPause,
    Stop,
    Next,
    Shuffle,
    Loop,
    Seek,
}

/// Scoped messages for [`MprisWidget`].
#[derive(Debug, Clone)]
pub enum MprisMsg {
    Event(Box<MprisEvent>),
    BarHover(bool),
    BarPointerDown(PointerEvent),
    BarScroll(ScrollEvent),
    ControlAction(MprisControlAction),
    PopupHover(MprisPopupHover),
    PopupLeave(MprisPopupHover),
    SeekClick(PointerEvent),
    SeekDragMove(PointerEvent),
    SeekDragEnd(PointerEvent),
    Tick,
    ClosePopup,
}

/// Modular MPRIS widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct MprisWidget {
    pub state: MprisState,
    pub config: MprisConfig,
    popup_hover: MprisPopupHover,
    seek_drag_left_x: Option<f32>,
    last_reported_playing: bool,
}

impl MprisWidget {
    fn read_config(doc: &TomlDoc) -> MprisConfig {
        MprisConfig {
            seek_step_secs: doc
                .get_u8_clamped(
                    "mpris",
                    "seek_step_secs",
                    SEEK_STEP_MIN_SECS,
                    SEEK_STEP_MAX_SECS,
                )
                .unwrap_or(SEEK_STEP_DEFAULT_SECS),
        }
    }

    fn sync_playing_status(&mut self, ctx: &mut WidgetCtx<'_, MprisMsg>) {
        let playing = self.state.is_playing();
        if playing != self.last_reported_playing {
            self.last_reported_playing = playing;
            ctx.emit_action(HostAction::UpdateMprisPlaying(playing));
        }
    }

    fn handle_event(
        &mut self,
        ev: MprisEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, MprisMsg>,
    ) {
        match ev {
            MprisEvent::PlayersUpdated(list) => {
                let (bridge, _, cache) = ctx.asset_tools_mut();
                self.state.set_players(list, env.fonts, cache, bridge);
            }
            MprisEvent::PlayerChanged(snap) => {
                let (bridge, _, cache) = ctx.asset_tools_mut();
                self.state.upsert_player(*snap, env.fonts, cache, bridge);
            }
            MprisEvent::PlayerAdded { service_name } => {
                let found = ctx.bridge().dbus().ok().and_then(|dbus| {
                    dbus.mpris()
                        .cached_snapshots()
                        .and_then(|list| list.into_iter().find(|s| s.service_name == service_name))
                });
                if let Some(snap) = found {
                    let (bridge, _, cache) = ctx.asset_tools_mut();
                    self.state.upsert_player(snap, env.fonts, cache, bridge);
                }
            }
            MprisEvent::PlayerRemoved { service_name } => {
                let (bridge, _, cache) = ctx.asset_tools_mut();
                self.state
                    .remove_player(&service_name, env.fonts, cache, bridge);
            }
            MprisEvent::Seeked {
                service_name,
                position_us,
            } => {
                self.state.apply_seeked(&service_name, position_us);
            }
            _ => {}
        }
        self.sync_playing_status(ctx);
    }

    fn handle_bar_pointer(&mut self, ev: PointerEvent, ctx: &mut WidgetCtx<'_, MprisMsg>) {
        match ev.button {
            Some(MouseButton::Left) => {
                let module_left = ev.position.x.get() - ev.local_position.x.get();
                self.state.popup_left_x = (module_left + SEP_WIDTH).max(8.0);
                if self.state.is_popup_open() {
                    self.seek_drag_left_x = None;
                    self.popup_hover = MprisPopupHover::None;
                    self.state.close_popup();
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    ctx.close_other_overlays(Self::ID);
                    self.state.open_popup();
                    ctx.play_sound(SoundCue::MenuPopup);
                }
            }
            Some(MouseButton::Right) => {
                if let Some(svc) = self.state.active_player().map(|p| p.service_name.clone()) {
                    if let Ok(dbus) = ctx.bridge().dbus() {
                        // Best-effort MPRIS D-Bus play/pause toggle; player may vanish mid-call.
                        let _ = dbus.mpris().play_pause(&svc);
                    }
                    if let Some(p) = self.state.active_player_mut() {
                        p.status = match p.status {
                            MprisPlaybackStatus::Playing => MprisPlaybackStatus::Paused,
                            _ => MprisPlaybackStatus::Playing,
                        };
                    }
                    self.sync_playing_status(ctx);
                }
            }
            _ => {}
        }
    }

    fn handle_scroll(&mut self, sc: ScrollEvent, ctx: &mut WidgetCtx<'_, MprisMsg>) {
        let step = -scroll_direction_y(sc);
        if step == 0 {
            return;
        }
        let Some(svc) = self.state.active_player().map(|p| p.service_name.clone()) else {
            return;
        };
        let step_us = i64::from(self.config.seek_step_secs) * 1_000_000;
        let delta_us = i64::from(step) * step_us;
        if let Ok(dbus) = ctx.bridge().dbus() {
            // Best-effort MPRIS D-Bus seek; player may reject seek or vanish mid-call.
            let _ = dbus.mpris().seek(&svc, delta_us);
        }
        if let Some(p) = self.state.active_player_mut() {
            let cur = p.position_us.unwrap_or(0);
            let next = (cur + delta_us).max(0);
            p.position_us = Some(p.length_us.map_or(next, |len| next.min(len.max(0))));
        }
    }

    fn handle_control_action(
        &mut self,
        action: MprisControlAction,
        ctx: &mut WidgetCtx<'_, MprisMsg>,
    ) {
        let Some(snap) = self.state.active_player().cloned() else {
            return;
        };
        let svc = &snap.service_name;
        match action {
            MprisControlAction::PlayPause => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort MPRIS play/pause command.
                    let _ = dbus.mpris().play_pause(svc);
                }
                if let Some(p) = self.state.active_player_mut() {
                    p.status = match p.status {
                        MprisPlaybackStatus::Playing => MprisPlaybackStatus::Paused,
                        _ => MprisPlaybackStatus::Playing,
                    };
                }
                self.sync_playing_status(ctx);
            }
            MprisControlAction::Stop => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort MPRIS stop command.
                    let _ = dbus.mpris().stop(svc);
                }
                if let Some(p) = self.state.active_player_mut() {
                    p.status = MprisPlaybackStatus::Stopped;
                    p.position_us = Some(0);
                }
                self.sync_playing_status(ctx);
            }
            MprisControlAction::Previous => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort MPRIS previous-track command.
                    let _ = dbus.mpris().previous(svc);
                }
            }
            MprisControlAction::Next => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort MPRIS next-track command.
                    let _ = dbus.mpris().next(svc);
                }
            }
            MprisControlAction::ToggleShuffle => {
                let next = !snap.shuffle;
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort MPRIS shuffle property write.
                    let _ = dbus.mpris().set_shuffle(svc, next);
                }
                if let Some(p) = self.state.active_player_mut() {
                    p.shuffle = next;
                }
            }
            MprisControlAction::CycleLoop => {
                let next = match snap.loop_status {
                    MprisLoopStatus::None => MprisLoopStatus::Playlist,
                    MprisLoopStatus::Playlist => MprisLoopStatus::Track,
                    MprisLoopStatus::Track => MprisLoopStatus::None,
                };
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort MPRIS loop-status property write.
                    let _ = dbus.mpris().set_loop_status(svc, next);
                }
                if let Some(p) = self.state.active_player_mut() {
                    p.loop_status = next;
                }
            }
        }
    }

    fn handle_seek_click(&mut self, ev: PointerEvent, ctx: &WidgetCtx<'_, MprisMsg>) {
        if ev.button != Some(MouseButton::Left) {
            return;
        }
        let Some(len_us) = self
            .state
            .active_player()
            .and_then(|s| s.length_us)
            .filter(|&l| l > 0)
        else {
            return;
        };
        let track_left_x = ev.position.x.get() - ev.local_position.x.get();
        self.seek_drag_left_x = Some(track_left_x);
        let ratio = (ev.local_position.x.get() / MPRIS_SEEK_TRACK_WIDTH).clamp(0.0, 1.0);
        self.apply_seek_ratio(ratio, len_us, true, ctx);
    }

    fn handle_seek_drag_move(&mut self, ev: PointerEvent, ctx: &WidgetCtx<'_, MprisMsg>) {
        let Some(track_left_x) = self.seek_drag_left_x else {
            return;
        };
        if let Some(len_us) = self
            .state
            .active_player()
            .and_then(|s| s.length_us)
            .filter(|&l| l > 0)
        {
            let ratio =
                ((ev.position.x.get() - track_left_x) / MPRIS_SEEK_TRACK_WIDTH).clamp(0.0, 1.0);
            // Preview smoothly during drag; commit D-Bus seek on pointer release.
            self.apply_seek_ratio(ratio, len_us, false, ctx);
        }
    }

    fn handle_seek_drag_end(&mut self, ev: PointerEvent, ctx: &WidgetCtx<'_, MprisMsg>) {
        let Some(track_left_x) = self.seek_drag_left_x.take() else {
            return;
        };
        if let Some(len_us) = self
            .state
            .active_player()
            .and_then(|s| s.length_us)
            .filter(|&l| l > 0)
        {
            let ratio =
                ((ev.position.x.get() - track_left_x) / MPRIS_SEEK_TRACK_WIDTH).clamp(0.0, 1.0);
            self.apply_seek_ratio(ratio, len_us, true, ctx);
        }
    }

    fn apply_seek_ratio(
        &mut self,
        ratio: f32,
        len_us: i64,
        commit_dbus: bool,
        ctx: &WidgetCtx<'_, MprisMsg>,
    ) {
        let target_us = ((len_us as f64) * f64::from(ratio.clamp(0.0, 1.0))).round() as i64;
        if commit_dbus
            && let Some(snap) = self.state.active_player().cloned()
            && let Ok(dbus) = ctx.bridge().dbus()
        {
            if let Some(track_id) = &snap.track_id {
                // Best-effort MPRIS SetPosition D-Bus call.
                let _ = dbus
                    .mpris()
                    .set_position(&snap.service_name, track_id, target_us);
            } else if let Some(cur) = snap.position_us {
                // Fallback MPRIS Seek when player omits `mpris:trackid`.
                let _ = dbus.mpris().seek(&snap.service_name, target_us - cur);
            }
        }
        if let Some(p) = self.state.active_player_mut() {
            p.position_us = Some(target_us);
        }
    }
}

impl Widget for MprisWidget {
    type Msg = MprisMsg;

    const ID: &'static str = "mpris";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            config: Self::read_config(doc),
            ..Self::default()
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            MprisMsg::Event(ev) => self.handle_event(*ev, env, ctx),
            MprisMsg::BarHover(entered) => {
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::MprisBar));
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::MprisBar));
                }
            }
            MprisMsg::BarPointerDown(ev) => self.handle_bar_pointer(ev, ctx),
            MprisMsg::BarScroll(sc) => self.handle_scroll(sc, ctx),
            MprisMsg::ControlAction(action) => self.handle_control_action(action, ctx),
            MprisMsg::PopupHover(target) => {
                self.popup_hover = target;
            }
            MprisMsg::PopupLeave(target) => {
                if self.popup_hover == target {
                    self.popup_hover = MprisPopupHover::None;
                }
            }
            MprisMsg::SeekClick(ev) => self.handle_seek_click(ev, ctx),
            MprisMsg::SeekDragMove(ev) => self.handle_seek_drag_move(ev, ctx),
            MprisMsg::SeekDragEnd(ev) => self.handle_seek_drag_end(ev, ctx),
            MprisMsg::Tick => self.state.advance_tick(),
            MprisMsg::ClosePopup => {
                self.seek_drag_left_x = None;
                self.popup_hover = MprisPopupHover::None;
                if self.state.is_popup_open() {
                    self.state.close_popup();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(target, "mpris" | "media" | "player") {
            return false;
        }
        let was_open = self.state.is_popup_open();
        let next = resolve_next(was_open, action);
        if next {
            ctx.close_other_overlays(Self::ID);
            self.state.open_popup();
        } else {
            self.seek_drag_left_x = None;
            self.popup_hover = MprisPopupHover::None;
            self.state.close_popup();
        }
        if was_open != self.state.is_popup_open() {
            ctx.play_sound(if self.state.is_popup_open() {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            });
        }
        true
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .with(Dbus::mpris(|ev| MprisMsg::Event(Box::new(ev))))
            .when(
                !env.bar_occluded
                    && (self.state.has_active_session() || self.state.is_popup_open()),
                |s| {
                    s.with(Timer::every(
                        "mpris-tick",
                        Duration::from_millis(200),
                        MprisMsg::Tick,
                    ))
                },
            )
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        if !env.show_mpris {
            return None;
        }
        Some(bar::build_mpris_bar(&self.state, env))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.state.is_popup_visible() {
            Surfaces::new().surface(popup::build_mpris_popup_surface(
                &self.state,
                self.popup_hover,
                self.seek_drag_left_x.is_some(),
                env,
            ))
        } else {
            Surfaces::none()
        }
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating_popup() || self.state.is_animating_bar()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.state.is_animating_popup() {
            self.state.advance_popup_animation(now);
        }
        if self.state.is_animating_bar() {
            let inner_w = env.viewport.layout.mpris_bar_text_inner_w();
            self.state.advance_bar_animation(now, inner_w);
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_popup_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.seek_drag_left_x = None;
        self.popup_hover = MprisPopupHover::None;
        self.state.close_popup();
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            MprisMsg::PopupHover(_)
                | MprisMsg::PopupLeave(_)
                | MprisMsg::SeekClick(_)
                | MprisMsg::SeekDragMove(_)
                | MprisMsg::SeekDragEnd(_)
                | MprisMsg::Tick
                | MprisMsg::ClosePopup
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![SettingEntry::new(
            SettingsSection::Audio,
            "Media (MPRIS)",
            "mpris.seek_step_secs",
            "Seek Scroll Step",
            SettingControl::Stepper {
                value: i64::from(self.config.seek_step_secs),
                min: i64::from(SEEK_STEP_MIN_SECS),
                max: i64::from(SEEK_STEP_MAX_SECS),
                step: 1,
                suffix: "s",
            },
        )]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if key != "mpris.seek_step_secs" {
            return false;
        }
        if let SettingValue::Step(delta) = *value {
            let cur = i64::from(self.config.seek_step_secs);
            let next = (cur + i64::from(delta))
                .clamp(i64::from(SEEK_STEP_MIN_SECS), i64::from(SEEK_STEP_MAX_SECS))
                as u8;
            if next != self.config.seek_step_secs {
                self.config.seek_step_secs = next;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
            }
        }
        true
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.config = Self::read_config(doc);
        if !env.show_mpris {
            self.seek_drag_left_x = None;
            self.popup_hover = MprisPopupHover::None;
            self.state.close_popup();
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_int(
            "mpris",
            "seek_step_secs",
            i64::from(self.config.seek_step_secs),
        );
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = MprisConfig::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::layout::Viewport;
    use sina_core::palette::CATPPUCCIN_MOCHA;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::ThemeFonts;
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
    use waywi::compositor::hyprland::HyprlandClient;
    use waywi::dbus::DbusClient;
    use waywi::desktop::icons::XdgIconLookup;
    use waywi::text::TextCursorMetrics;
    use waywi::{Error, ErrorDomain, ErrorKind};

    struct MockBridge {
        caps: Capabilities,
        mem: MemoryConfig,
    }

    impl MockBridge {
        fn new() -> Self {
            Self {
                caps: Capabilities::new(),
                mem: MemoryConfig::balanced(),
            }
        }

        fn err() -> Error {
            Error::new(ErrorKind::NotAvailable, ErrorDomain::Runtime, "mock")
        }
    }

    impl RuntimeBridge for MockBridge {
        fn quit(&mut self) {}
        fn trim_memory(&mut self) {}
        fn capabilities(&self) -> &Capabilities {
            &self.caps
        }
        fn outputs(&self) -> &[OutputInfo] {
            &[]
        }
        fn memory_config(&self) -> &MemoryConfig {
            &self.mem
        }
        fn focus(&mut self, _surface: SurfaceKey, _element: ElementKey) {}
        fn blur(&mut self, _surface: SurfaceKey) {}
        fn load_image(&mut self, _path: &Path) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_bytes_sized(
            &mut self,
            _bytes: &[u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_raw_image(
            &mut self,
            _width: u32,
            _height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _retention: AssetRetention) -> bool {
            false
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn unload_image(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            Err(Self::err())
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(Self::err())
        }
        fn hyprland(&self) -> Result<&HyprlandClient> {
            Err(Self::err())
        }
        fn dbus(&self) -> Result<&DbusClient> {
            Err(Self::err())
        }
        fn set_backlight_percent(&mut self, _device_name: &str, _percent: f32) -> Result<()> {
            Err(Self::err())
        }
        fn set_clipboard_text(&mut self, _text: &str) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret_text(&mut self, _text: &str) -> Result<()> {
            Ok(())
        }
        fn set_clipboard(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn activate_toplevel(&mut self, _id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            Err(Self::err())
        }
        fn measure_text_cursor(
            &mut self,
            text: &str,
            _font: &Font,
            font_size: waywi::geometry::LogicalPx,
            _cursor_byte: usize,
        ) -> TextCursorMetrics {
            let w = (text.chars().count() as f32) * (font_size.get() * 0.65);
            TextCursorMetrics {
                size: LogicalSize::new(px(w), px(font_size.get() * 1.2)),
                cursor_x: px(w),
                cursor_y: px(0.0),
                line_height: px(font_size.get() * 1.2),
            }
        }
    }

    struct Harness {
        bridge: MockBridge,
        sounds: SoundEngine,
        icons: XdgIconLookup,
        cache: PathAssetCache,
        pins: AssetPinSet,
        fonts: ThemeFonts,
        snaps: SharedSnapshots,
        viewport: Viewport,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                bridge: MockBridge::new(),
                sounds: SoundEngine::new(true, true),
                icons: XdgIconLookup::new(),
                cache: PathAssetCache::default(),
                pins: AssetPinSet::default(),
                fonts: ThemeFonts::default(),
                snaps: SharedSnapshots::default(),
                viewport: Viewport::default(),
            }
        }

        #[expect(
            dead_code,
            reason = "helper kept for standalone env assertions in tests"
        )]
        fn env(&self) -> HostEnv<'_> {
            HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
                startup_hydrated: true,
                bar_occluded: false,
                has_open_bar_popup: false,
                caffeine_active: false,
                clock_24h: true,
                clock_alt: false,
                clock_slide_pinned: false,
                tray_count: 0,
                hovered_bar: BarHoverTarget::None,
                hover_anchor_x: None,
                last_picked_color: None,
                active_tool_badge: None,
                share_picker_active: false,
                share_picker_popup_open: false,
                show_mpris: true,
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            }
        }

        fn init_widget(&mut self, doc: &TomlDoc) -> MprisWidget {
            let env = HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
                startup_hydrated: true,
                bar_occluded: false,
                has_open_bar_popup: false,
                caffeine_active: false,
                clock_24h: true,
                clock_alt: false,
                clock_slide_pinned: false,
                tray_count: 0,
                hovered_bar: BarHoverTarget::None,
                hover_anchor_x: None,
                last_picked_color: None,
                active_tool_badge: None,
                share_picker_active: false,
                share_picker_popup_open: false,
                show_mpris: true,
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut tmp_cache = PathAssetCache::default();
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                false,
                &mut self.icons,
                &mut tmp_cache,
            );
            MprisWidget::init(doc, &env, &mut ctx)
        }

        fn dispatch(&mut self, widget: &mut MprisWidget, msg: MprisMsg) -> Vec<HostAction> {
            let env = HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
                startup_hydrated: true,
                bar_occluded: false,
                has_open_bar_popup: false,
                caffeine_active: false,
                clock_24h: true,
                clock_alt: false,
                clock_slide_pinned: false,
                tray_count: 0,
                hovered_bar: BarHoverTarget::None,
                hover_anchor_x: None,
                last_picked_color: None,
                active_tool_badge: None,
                share_picker_active: false,
                share_picker_popup_open: false,
                show_mpris: true,
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut tmp_cache = PathAssetCache::default();
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                false,
                &mut self.icons,
                &mut tmp_cache,
            );
            widget.update(msg, &env, &mut ctx);
            ctx.into_parts().1
        }
    }

    #[test]
    fn playback_transitions_emit_update_mpris_playing_and_bar_click_closes_other_overlays() {
        let mut h = Harness::new();
        let doc = TomlDoc::new();
        let mut widget = h.init_widget(&doc);

        let actions = h.dispatch(
            &mut widget,
            MprisMsg::Event(Box::new(MprisEvent::PlayersUpdated(vec![MprisSnapshot {
                service_name: String::from("org.mpris.MediaPlayer2.mpd"),
                identity: Some(String::from("MPD")),
                status: MprisPlaybackStatus::Playing,
                artist: Some(String::from("Walkure")),
                title: Some(String::from(
                    "Ikenai Borderline ~ Extended Album Edition Walkure Attack!",
                )),
                position_us: Some(10_000_000),
                length_us: Some(100_000_000),
                ..MprisSnapshot::default()
            }]))),
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateMprisPlaying(true)))
        );
        assert!(widget.state.popup_title_overflows());
        assert!(!widget.state.popup_sub_overflows());

        // Left-clicking bar pill closes other overlays before opening MPRIS popup.
        let actions = h.dispatch(
            &mut widget,
            MprisMsg::BarPointerDown(PointerEvent {
                position: Point::new(px(1200.0), px(12.0)),
                local_position: Point::new(px(12.0), px(12.0)),
                button: Some(MouseButton::Left),
                modifiers: Modifiers::empty(),
            }),
        );
        assert!(widget.is_overlay_open());
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::CloseOtherOverlays { keep: "mpris" }))
        );

        // Pausing emits UpdateMprisPlaying(false).
        let actions = h.dispatch(
            &mut widget,
            MprisMsg::ControlAction(MprisControlAction::PlayPause),
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateMprisPlaying(false)))
        );
    }

    #[test]
    fn seek_drag_updates_position_and_config_round_trips() {
        let mut h = Harness::new();
        let mut doc = TomlDoc::new();
        doc.set_int("mpris", "seek_step_secs", 12);
        let mut widget = h.init_widget(&doc);
        assert_eq!(widget.config.seek_step_secs, 12);

        let mut out_doc = TomlDoc::new();
        widget.write_config(&mut out_doc);
        assert_eq!(out_doc.get_i64("mpris", "seek_step_secs"), Some(12));

        h.dispatch(
            &mut widget,
            MprisMsg::Event(Box::new(MprisEvent::PlayersUpdated(vec![MprisSnapshot {
                service_name: String::from("org.mpris.MediaPlayer2.mpd"),
                status: MprisPlaybackStatus::Playing,
                position_us: Some(0),
                length_us: Some(200_000_000),
                ..MprisSnapshot::default()
            }]))),
        );

        let w = MPRIS_SEEK_TRACK_WIDTH;
        h.dispatch(
            &mut widget,
            MprisMsg::SeekClick(PointerEvent {
                position: Point::new(px(300.0 + w * 0.5), px(100.0)),
                local_position: Point::new(px(w * 0.5), px(3.0)),
                button: Some(MouseButton::Left),
                modifiers: Modifiers::empty(),
            }),
        );
        assert!(widget.seek_drag_left_x.is_some());
        assert_eq!(
            widget.state.active_player().and_then(|p| p.position_us),
            Some(100_000_000)
        );

        h.dispatch(
            &mut widget,
            MprisMsg::SeekDragMove(PointerEvent {
                position: Point::new(px(300.0 + w * 0.75), px(100.0)),
                local_position: Point::new(px(w * 0.75), px(3.0)),
                button: None,
                modifiers: Modifiers::empty(),
            }),
        );
        assert_eq!(
            widget.state.active_player().and_then(|p| p.position_us),
            Some(150_000_000)
        );

        h.dispatch(
            &mut widget,
            MprisMsg::SeekDragEnd(PointerEvent {
                position: Point::new(px(300.0 + w * 0.9), px(100.0)),
                local_position: Point::new(px(w * 0.9), px(3.0)),
                button: Some(MouseButton::Left),
                modifiers: Modifiers::empty(),
            }),
        );
        assert!(widget.seek_drag_left_x.is_none());
        let pos = widget
            .state
            .active_player()
            .and_then(|p| p.position_us)
            .expect("position updated");
        assert!((pos - 180_000_000).abs() <= 1_000);
        assert!(!widget.affects_bar(&MprisMsg::PopupHover(MprisPopupHover::PlayPause)));
    }
}
