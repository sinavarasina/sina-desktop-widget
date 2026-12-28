//! Modular real-time audio visualizer widget for the right bar cluster.

mod dsp;
mod view;

use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    QuickSettingTile, SettingControl, SettingEntry, SettingValue, SettingsSection,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::prelude::*;

use crate::view::build_visualizer;

pub use crate::dsp::{
    FFT_SIZE, SCOPE_POINTS, VIZ_BANDS, VU_FRAME_SIZE, VisualizerMode, VisualizerPalette,
    VisualizerState, fft_radix2,
};
pub use crate::view::palette_colors;

/// Local MVU messages handled by [`VisualizerWidget`].
#[derive(Debug, Clone)]
pub enum VisualizerMsg {
    AudioCaptureFrame(Box<AudioCaptureFrame>),
    BarHover,
    BarLeave,
    PointerDown(PointerEvent),
}

/// Modular right-bar Audio Visualizer widget implementing [`Widget`].
#[derive(Debug)]
pub struct VisualizerWidget {
    pub enabled: bool,
    pub state: VisualizerState,
}

impl VisualizerWidget {
    #[must_use]
    pub const fn state(&self) -> &VisualizerState {
        &self.state
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn should_capture(&self, env: &HostEnv<'_>) -> bool {
        env.startup_hydrated
            && !env.bar_occluded
            && self.enabled
            && env.viewport.layout.show_visualizer
            && env.snapshots.has_active_audio_output()
    }

    fn apply_doc(&mut self, doc: &TomlDoc) {
        let show = doc.get_bool("widgets", "show_visualizer").unwrap_or(true);
        let mode = doc
            .get_str("widgets", "visualizer_mode")
            .and_then(VisualizerMode::parse)
            .unwrap_or_default();
        let palette = doc
            .get_str("audio", "visualizer_palette")
            .and_then(VisualizerPalette::parse)
            .unwrap_or_default();
        let gradient = doc.get_bool("audio", "visualizer_gradient").unwrap_or(true);
        let gain_pct = doc
            .get_u16_clamped("audio", "visualizer_gain_pct", 70, 150)
            .unwrap_or(100);

        self.enabled = show;
        self.state.mode = mode;
        self.state.palette = palette;
        self.state.gradient = gradient;
        self.state.gain_pct = gain_pct;
        if !self.enabled {
            self.state.reset_immediate();
        } else {
            self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
        }
    }
}

impl Widget for VisualizerWidget {
    type Msg = VisualizerMsg;

    const ID: &'static str = "visualizer";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let mut widget = Self {
            enabled: true,
            state: VisualizerState::default(),
        };
        widget.apply_doc(doc);
        widget
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            VisualizerMsg::AudioCaptureFrame(frame) => {
                if self.enabled && env.viewport.layout.show_visualizer {
                    self.state.ingest_frame(&frame);
                } else {
                    self.state.reset_immediate();
                }
            }
            VisualizerMsg::BarHover => {
                ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::VisualizerBar));
            }
            VisualizerMsg::BarLeave => {
                ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::VisualizerBar));
            }
            VisualizerMsg::PointerDown(ev) => match ev.button {
                Some(MouseButton::Left) => {
                    self.state.mode = self.state.mode.next();
                    self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                Some(MouseButton::Right) => {
                    self.state.mode = self.state.mode.prev();
                    self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                Some(MouseButton::Middle) => {
                    self.enabled = false;
                    self.state.reset_immediate();
                    ctx.emit_event(AppEvent::WidgetVisibilityChanged {
                        key: "widgets.show_visualizer",
                        visible: false,
                    });
                    ctx.save_config();
                    ctx.play_sound(SoundCue::ToggleOff);
                }
                _ => {}
            },
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, SystemEvent::AudioUpdated(_) | SystemEvent::TimeTick(_))
            && !self.should_capture(env)
        {
            self.state.mark_silent();
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let AppEvent::WidgetVisibilityChanged {
            key: "widgets.show_visualizer",
            visible,
        } = *ev
        {
            self.enabled = visible;
            if !self.enabled {
                self.state.reset_immediate();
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
        if !matches!(target, "visualizer" | "viz" | "spectrum") {
            return false;
        }
        let want_on = resolve_next(self.enabled, action);
        if want_on != self.enabled {
            self.enabled = want_on;
            if !want_on {
                self.state.reset_immediate();
            }
            ctx.emit_event(AppEvent::WidgetVisibilityChanged {
                key: "widgets.show_visualizer",
                visible: want_on,
            });
            ctx.save_config();
            ctx.play_sound(if want_on {
                SoundCue::ToggleOn
            } else {
                SoundCue::ToggleOff
            });
        }
        true
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !self.should_capture(env) {
            return Subscriptions::none();
        }
        let needs_pcm = self.state.mode.needs_pcm();
        let cfg = AudioCaptureConfig::new()
            .native_sample_rate()
            .channels(2)
            .frame_size(if needs_pcm { FFT_SIZE } else { VU_FRAME_SIZE })
            .update_interval(Duration::from_millis(33))
            .include_pcm(needs_pcm)
            .silence_threshold(2e-4);
        Subscriptions::new().with(Audio::capture(
            "bar-visualizer",
            AudioCaptureTarget::DefaultOutputMonitor,
            cfg,
            |frame| VisualizerMsg::AudioCaptureFrame(Box::new(frame)),
        ))
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        build_visualizer(self.enabled, &self.state, env)
    }

    fn tooltip(&self, target: BarHoverTarget, _env: &HostEnv<'_>) -> Option<String> {
        if target != BarHoverTarget::VisualizerBar {
            return None;
        }
        Some(format!(
            "Audio Visualizer · {}\nLeft / Right-click: switch mode\nMiddle-click: disable",
            self.state.mode.label()
        ))
    }

    fn is_animating(&self) -> bool {
        self.state.is_decaying()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.state.advance_decay(now);
    }

    fn quick_settings_tiles(&self, _env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
        vec![QuickSettingTile {
            id: "visualizer",
            icon: "\u{f080}",
            title: "Visualizer",
            status: String::from(if self.enabled { "Visible" } else { "Hidden" }),
            active: self.enabled,
            accent: PaletteRole::Accent,
            has_secondary_action: false,
        }]
    }

    fn on_quick_tile(
        &mut self,
        tile_id: &str,
        _button: MouseButton,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if tile_id != "visualizer" {
            return false;
        }
        self.enabled = !self.enabled;
        if !self.enabled {
            self.state.reset_immediate();
        }
        ctx.emit_event(AppEvent::WidgetVisibilityChanged {
            key: "widgets.show_visualizer",
            visible: self.enabled,
        });
        ctx.save_config();
        ctx.play_sound(if self.enabled {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        });
        true
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Audio,
                "Visualizer",
                "audio.visualizer_mode",
                "Visualizer Mode",
                SettingControl::Dropdown {
                    selected: self.state.mode.index(),
                    options: VisualizerMode::ALL
                        .iter()
                        .map(|m| m.label().to_owned())
                        .collect(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Audio,
                "Visualizer",
                "audio.visualizer_palette",
                "Visualizer Palette",
                SettingControl::Dropdown {
                    selected: self.state.palette.index(),
                    options: VisualizerPalette::ALL
                        .iter()
                        .map(|p| p.label().to_owned())
                        .collect(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Audio,
                "Visualizer",
                "audio.visualizer_gradient",
                "Visualizer Gradient",
                SettingControl::Toggle(self.state.gradient),
            ),
            SettingEntry::new(
                SettingsSection::Audio,
                "Visualizer",
                "audio.visualizer_gain_pct",
                "Visualizer Gain",
                SettingControl::Stepper {
                    value: i64::from(self.state.gain_pct),
                    min: 70,
                    max: 150,
                    step: 10,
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
            ("widgets.show_visualizer", SettingValue::Toggle) => {
                self.enabled = !self.enabled;
                if !self.enabled {
                    self.state.reset_immediate();
                }
                ctx.emit_event(AppEvent::WidgetVisibilityChanged {
                    key: "widgets.show_visualizer",
                    visible: self.enabled,
                });
                ctx.save_config();
                ctx.play_sound(if self.enabled {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("audio.visualizer_mode", SettingValue::SelectIndex(idx)) => {
                let next = VisualizerMode::from_index(*idx);
                if next != self.state.mode {
                    self.state.mode = next;
                    self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("audio.visualizer_palette", SettingValue::SelectIndex(idx)) => {
                let next = VisualizerPalette::from_index(*idx);
                if next != self.state.palette {
                    self.state.palette = next;
                    self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("audio.visualizer_gradient", SettingValue::Toggle) => {
                self.state.gradient = !self.state.gradient;
                self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
                ctx.save_config();
                ctx.play_sound(if self.state.gradient {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("audio.visualizer_gain_pct", SettingValue::Step(delta)) => {
                let next = (i32::from(self.state.gain_pct) + delta * 10).clamp(70, 150) as u16;
                if next != self.state.gain_pct {
                    self.state.gain_pct = next;
                    self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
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
        self.apply_doc(doc);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_str("widgets", "visualizer_mode", self.state.mode.as_str());
        doc.set_str("audio", "visualizer_palette", self.state.palette.as_str());
        doc.set_bool("audio", "visualizer_gradient", self.state.gradient);
        doc.set_int(
            "audio",
            "visualizer_gain_pct",
            i64::from(self.state.gain_pct.clamp(70, 150)),
        );
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.enabled = true;
        self.state.mode = VisualizerMode::default();
        self.state.palette = VisualizerPalette::default();
        self.state.gradient = true;
        self.state.gain_pct = 100;
        self.state.frame_seq = self.state.frame_seq.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;
    use std::path::Path;
    use std::sync::Arc;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::layout::Viewport;
    use sina_core::palette::{CATPPUCCIN_MOCHA, NORD};
    use sina_core::sounds::SoundEngine;
    use sina_core::types::ThemeFonts;
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
    use waywi::compositor::hyprland::HyprlandClient;
    use waywi::dbus::DbusClient;
    use waywi::desktop::icons::XdgIconLookup;
    use waywi::{Error, ErrorDomain, ErrorKind};

    use super::*;

    struct TestBridge {
        caps: Capabilities,
        mem: MemoryConfig,
    }

    impl Default for TestBridge {
        fn default() -> Self {
            Self {
                caps: Capabilities::new(),
                mem: MemoryConfig::balanced(),
            }
        }
    }

    fn unsupported() -> Error {
        Error::new(ErrorKind::NotSupported, ErrorDomain::Runtime, "test stub")
    }

    impl RuntimeBridge for TestBridge {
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
            Err(unsupported())
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_bytes_sized(
            &mut self,
            _bytes: &[u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_raw_image(
            &mut self,
            _width: u32,
            _height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(unsupported())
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
            Err(unsupported())
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(unsupported())
        }
        fn hyprland(&self) -> Result<&HyprlandClient> {
            Err(unsupported())
        }
        fn dbus(&self) -> Result<&DbusClient> {
            Err(unsupported())
        }
        fn set_backlight_percent(&mut self, _device_name: &str, _percent: f32) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard_text(&mut self, _text: &str) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard_secret_text(&mut self, _text: &str) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard_secret(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Err(unsupported())
        }
        fn activate_toplevel(&mut self, _id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            Err(unsupported())
        }
        fn measure_text_cursor(
            &mut self,
            _text: &str,
            _font: &Font,
            _font_size: waywi::geometry::LogicalPx,
            _cursor_byte: usize,
        ) -> waywi::text::TextCursorMetrics {
            waywi::text::TextCursorMetrics::default()
        }
    }

    fn base_env<'a>(
        fonts: &'a ThemeFonts,
        snapshots: &'a SharedSnapshots,
        pins: &'a AssetPinSet,
        assets: &'a PathAssetCache,
    ) -> HostEnv<'a> {
        HostEnv {
            viewport: Viewport::new(1920.0, 1080.0),
            palette: &CATPPUCCIN_MOCHA,
            fonts,
            anim: AnimConfig::default(),
            snapshots,
            pinned_assets: pins,
            asset_cache: assets,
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

    fn sample_frame() -> AudioCaptureFrame {
        let mut pcm = Vec::with_capacity(FFT_SIZE * 2);
        for i in 0..FFT_SIZE {
            let t = i as f32 / 48_000.0;
            let l = (TAU * 440.0 * t).sin() * 0.65;
            let r = (TAU * 2_000.0 * t).sin() * 0.55;
            pcm.push(l);
            pcm.push(r);
        }
        AudioCaptureFrame {
            peak_left: 0.65,
            peak_right: 0.55,
            rms_left: 0.45,
            rms_right: 0.38,
            peak_db: -3.7,
            silent: false,
            sample_rate: 48_000,
            channels: 2,
            pcm: Arc::from(pcm),
        }
    }

    #[test]
    fn palette_colors_follow_active_theme_palette() {
        let (low, mid, high, peak) = palette_colors(VisualizerPalette::ThemeGradient, &NORD);
        assert_eq!(
            (low, mid, high, peak),
            (NORD.blue, NORD.accent, NORD.peach, NORD.text)
        );

        let (low, mid, high, peak) = palette_colors(VisualizerPalette::AccentMono, &NORD);
        assert_eq!(
            (low, mid, high, peak),
            (NORD.surface1, NORD.accent, NORD.accent, NORD.text)
        );

        let (low, mid, high, peak) = palette_colors(VisualizerPalette::Monotone, &NORD);
        assert_eq!(
            (low, mid, high, peak),
            (NORD.surface1, NORD.overlay0, NORD.subtext1, NORD.text)
        );

        let (low, mid, high, peak) = palette_colors(VisualizerPalette::Spectrum, &NORD);
        assert_eq!(
            (low, mid, high, peak),
            (NORD.teal, NORD.green, NORD.peach, NORD.red)
        );
    }

    #[test]
    fn pointer_clicks_settings_ipc_and_capture_gating() {
        let mut bridge = TestBridge::default();
        let mut sounds = SoundEngine::new(true, true);
        let mut icons = XdgIconLookup::new();
        let mut cache = PathAssetCache::default();
        let fonts = ThemeFonts::default();
        let mut snapshots = SharedSnapshots::default();
        let pins = AssetPinSet::default();
        let env_assets = PathAssetCache::default();

        let env = base_env(&fonts, &snapshots, &pins, &env_assets);
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
        let mut widget = VisualizerWidget::init(&TomlDoc::new(), &env, &mut ctx);
        let (_deferred, _actions) = ctx.into_parts();

        // Capture is gated off when no active audio output exists.
        assert!(!widget.should_capture(&env));
        assert!(widget.bar_view(&env).is_none());

        snapshots.has_active_mpris_playing = true;
        let active_env = base_env(&fonts, &snapshots, &pins, &env_assets);
        assert!(widget.should_capture(&active_env));

        // Feed audio frame across all 7 modes via Left-click.
        let frame = sample_frame();
        for expected in VisualizerMode::ALL {
            assert_eq!(widget.state.mode, expected);
            let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
            widget.update(
                VisualizerMsg::AudioCaptureFrame(Box::new(frame.clone())),
                &active_env,
                &mut ctx,
            );
            assert!(widget.bar_view(&active_env).is_some());
            widget.update(
                VisualizerMsg::PointerDown(PointerEvent {
                    position: Point::new(px(1200.0), px(12.0)),
                    local_position: Point::ZERO,
                    button: Some(MouseButton::Left),
                    modifiers: Modifiers::empty(),
                }),
                &active_env,
                &mut ctx,
            );
        }
        assert_eq!(widget.state.mode, VisualizerMode::Bars);

        // Settings entries and mutations.
        let entries = widget.settings_entries(&active_env);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].key, "audio.visualizer_mode");
        assert_eq!(entries[1].key, "audio.visualizer_palette");
        assert_eq!(entries[2].key, "audio.visualizer_gradient");
        assert_eq!(entries[3].key, "audio.visualizer_gain_pct");

        {
            let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
            assert!(widget.apply_setting(
                "audio.visualizer_palette",
                &SettingValue::SelectIndex(3),
                &active_env,
                &mut ctx
            ));
            assert!(widget.apply_setting(
                "audio.visualizer_gradient",
                &SettingValue::Toggle,
                &active_env,
                &mut ctx
            ));
            assert!(widget.apply_setting(
                "audio.visualizer_gain_pct",
                &SettingValue::Step(2),
                &active_env,
                &mut ctx
            ));
            assert!(widget.on_ipc("viz", IpcAction::Close, "", &active_env, &mut ctx));
            let (_deferred, actions) = ctx.into_parts();
            assert!(actions.iter().any(|act| matches!(
                act,
                HostAction::Emit(AppEvent::WidgetVisibilityChanged {
                    key: "widgets.show_visualizer",
                    visible: false
                })
            )));
        }
        assert_eq!(widget.state.palette, VisualizerPalette::Spectrum);
        assert!(!widget.state.gradient);
        assert_eq!(widget.state.gain_pct, 120);
        assert!(!widget.enabled);
        assert!(!widget.state.is_visible());

        // Config round-trip (visibility key is persisted by sina-shell via WidgetVisibilityChanged).
        let mut doc = TomlDoc::new();
        doc.set_bool("widgets", "show_visualizer", widget.enabled);
        widget.write_config(&mut doc);
        let parsed = TomlDoc::parse(&doc.to_toml());
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
        let reloaded = VisualizerWidget::init(&parsed, &active_env, &mut ctx);
        assert!(!reloaded.enabled);
        assert_eq!(reloaded.state.palette, VisualizerPalette::Spectrum);
        assert!(!reloaded.state.gradient);
        assert_eq!(reloaded.state.gain_pct, 120);
    }
}
