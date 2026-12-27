//! Modular desktop-layer Yuki Nagato (`yuki_nagato_gekitou_wii`) companion sprite widget.

mod config;
mod state;
mod view;

use std::time::Instant;

use sina_core::config::TomlDoc;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::widget::{AppEvent, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::prelude::*;

pub use crate::config::{
    DEFAULT_DESKTOP_POS_X_PCT, DESKTOP_SPRITE_CENTER_X_RATIO, DesktopPoseMode, DesktopSpriteConfig,
};
pub use crate::state::{
    BlinkPhase, DESKTOP_VARIANTS, DesktopSpriteState, LoadedVariantAssets, MouthFrame,
    PoseGeometry, SliceRect, SpriteFadePhase, VariantSpec,
};

/// Local MVU message type for [`DesktopSpriteWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopSpriteMsg {
    BlinkTick,
    MouthTick,
}

/// Modular `Layer::Bottom` rotating Yuki Nagato sprite widget with lazy post-Frame-1 hydration.
#[derive(Debug, Default)]
pub struct DesktopSpriteWidget {
    pub config: DesktopSpriteConfig,
    pub state: DesktopSpriteState,
}

impl Widget for DesktopSpriteWidget {
    type Msg = DesktopSpriteMsg;

    const ID: &'static str = "desktop_sprite";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = DesktopSpriteConfig::from_doc(doc);
        let mut state = DesktopSpriteState::default();
        if let DesktopPoseMode::Pinned(idx) = config.desktop_pose {
            state.active_idx = idx % DESKTOP_VARIANTS.len();
        }
        // Assets decode lazily in `on_hydrate` so Frame 1 paints without WebP decode overhead.
        Self { config, state }
    }

    fn on_hydrate(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.config.desktop_enabled {
            self.state.ensure_loaded(ctx.bridge_mut());
        }
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            DesktopSpriteMsg::BlinkTick => self.state.step_blink(),
            DesktopSpriteMsg::MouthTick => self.state.step_mouth(),
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::TimeTick(_) = ev {
            let auto_rotate = self.config.desktop_pose == DesktopPoseMode::Auto;
            self.state
                .tick_second_with(self.config.rotate_interval_secs, auto_rotate);
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            AppEvent::WorkspaceChanged { prev, current }
                if prev != current
                    && self.config.rotate_on_workspace
                    && self.config.desktop_pose == DesktopPoseMode::Auto =>
            {
                self.state.rotate_instant(ctx.bridge_mut());
            }
            AppEvent::NotificationReceived if self.config.mouth_on_notification => {
                self.state.trigger_mouth_react();
            }
            _ => {}
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if env.bar_occluded || self.state.is_fading() || !self.state.is_visible() {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .with(Timer::once(
                ("desktop-sprite-blink", self.state.blink as u8),
                self.state.blink.duration(),
                DesktopSpriteMsg::BlinkTick,
            ))
            .when_some(self.state.mouth_timer(), |s, (nonce, step, dur)| {
                s.with(Timer::once(
                    ("desktop-sprite-mouth", nonce, step),
                    dur,
                    DesktopSpriteMsg::MouthTick,
                ))
            })
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        Surfaces::new().maybe_surface(view::build_desktop_sprite_surface(
            &self.config,
            &self.state,
            env.viewport,
        ))
    }

    fn is_animating(&self) -> bool {
        self.state.is_fading()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.state.is_fading() {
            self.state.advance_fade(now, ctx.bridge_mut());
        }
    }

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.desktop_enabled",
                "Desktop Sprite",
                SettingControl::Toggle(self.config.desktop_enabled),
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.desktop_pose",
                "Desktop Pose",
                SettingControl::Dropdown {
                    selected: self.config.desktop_pose.index(),
                    options: DesktopPoseMode::LABELS
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.desktop_scale_pct",
                "Desktop Scale",
                SettingControl::Stepper {
                    value: i64::from(self.config.desktop_scale_pct),
                    min: 70,
                    max: 115,
                    step: 5,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.desktop_pos_x_pct",
                "Horizontal Pos",
                SettingControl::Stepper {
                    value: i64::from(self.config.desktop_pos_x_pct),
                    min: 10,
                    max: 90,
                    step: 2,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.rotate_on_workspace",
                "Workspace Rotate",
                SettingControl::Toggle(self.config.rotate_on_workspace),
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.rotate_interval_secs",
                "Rotate Interval",
                SettingControl::Stepper {
                    value: i64::from(self.config.rotate_interval_secs),
                    min: 30,
                    max: 600,
                    step: 30,
                    suffix: "s",
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.mouth_on_notification",
                "Notif Mouth React",
                SettingControl::Toggle(self.config.mouth_on_notification),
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
            ("sprite.desktop_enabled", SettingValue::Toggle) => {
                self.config.desktop_enabled = !self.config.desktop_enabled;
                if self.config.desktop_enabled {
                    if let DesktopPoseMode::Pinned(idx) = self.config.desktop_pose {
                        self.state.active_idx = idx % DESKTOP_VARIANTS.len();
                    }
                    self.state.ensure_loaded(ctx.bridge_mut());
                } else {
                    self.state.unload_and_evict(ctx.bridge_mut());
                }
                ctx.save_config();
                ctx.play_sound(if self.config.desktop_enabled {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("sprite.desktop_pose", SettingValue::SelectIndex(idx)) => {
                let mode = DesktopPoseMode::from_index(*idx);
                self.config.desktop_pose = mode;
                if let DesktopPoseMode::Pinned(pose_idx) = mode {
                    self.state.set_pose_instant(pose_idx, ctx.bridge_mut());
                }
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("sprite.desktop_scale_pct", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.desktop_scale_pct);
                let next = (cur + delta * 5).clamp(70, 115) as u16;
                if next != self.config.desktop_scale_pct {
                    self.config.desktop_scale_pct = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("sprite.desktop_pos_x_pct", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.desktop_pos_x_pct);
                let next = (cur + delta * 2).clamp(10, 90) as u8;
                if next != self.config.desktop_pos_x_pct {
                    self.config.desktop_pos_x_pct = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("sprite.rotate_on_workspace", SettingValue::Toggle) => {
                self.config.rotate_on_workspace = !self.config.rotate_on_workspace;
                ctx.save_config();
                ctx.play_sound(if self.config.rotate_on_workspace {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("sprite.rotate_interval_secs", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.rotate_interval_secs);
                let next = (cur + delta * 30).clamp(30, 600) as u16;
                if next != self.config.rotate_interval_secs {
                    self.config.rotate_interval_secs = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("sprite.mouth_on_notification", SettingValue::Toggle) => {
                self.config.mouth_on_notification = !self.config.mouth_on_notification;
                ctx.save_config();
                ctx.play_sound(if self.config.mouth_on_notification {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let next = DesktopSpriteConfig::from_doc(doc);
        if next == self.config {
            return;
        }
        let prev = self.config;
        self.config = next;

        if !env.startup_hydrated {
            if let DesktopPoseMode::Pinned(idx) = self.config.desktop_pose {
                self.state.active_idx = idx % DESKTOP_VARIANTS.len();
            }
            return;
        }

        if prev.desktop_enabled != self.config.desktop_enabled {
            if self.config.desktop_enabled {
                if let DesktopPoseMode::Pinned(idx) = self.config.desktop_pose {
                    self.state.active_idx = idx % DESKTOP_VARIANTS.len();
                }
                self.state.ensure_loaded(ctx.bridge_mut());
            } else {
                self.state.unload_and_evict(ctx.bridge_mut());
            }
        } else if prev.desktop_pose != self.config.desktop_pose
            && self.config.desktop_enabled
            && let DesktopPoseMode::Pinned(pose_idx) = self.config.desktop_pose
        {
            self.state.set_pose_instant(pose_idx, ctx.bridge_mut());
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = DesktopSpriteConfig::default();
        if env.startup_hydrated && self.config.desktop_enabled {
            self.state.ensure_loaded(ctx.bridge_mut());
        }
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
    use sina_core::types::{BarHoverTarget, ThemeFonts};
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
    use waywi::desktop::icons::XdgIconLookup;

    struct DummyBridge {
        caps: Capabilities,
        mem: MemoryConfig,
    }

    impl DummyBridge {
        fn new() -> Self {
            Self {
                caps: Capabilities::default(),
                mem: MemoryConfig::balanced(),
            }
        }
    }

    impl RuntimeBridge for DummyBridge {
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
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_bytes_sized(
            &mut self,
            _bytes: &[u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_raw_image(
            &mut self,
            _width: u32,
            _height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _retention: AssetRetention) -> bool {
            true
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            true
        }
        fn unload_image(&mut self, _asset: ImageAsset) -> bool {
            true
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn dbus(&self) -> Result<&waywi::dbus::DbusClient> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn set_backlight_percent(&mut self, _device_name: &str, _percent: f32) -> Result<()> {
            Ok(())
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
            Ok(())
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

    fn make_env<'a>(
        fonts: &'a ThemeFonts,
        snaps: &'a SharedSnapshots,
        pins: &'a AssetPinSet,
        cache: &'a PathAssetCache,
    ) -> HostEnv<'a> {
        HostEnv {
            viewport: Viewport::default(),
            palette: &CATPPUCCIN_MOCHA,
            fonts,
            anim: AnimConfig::default(),
            snapshots: snaps,
            pinned_assets: pins,
            asset_cache: cache,
            startup_hydrated: false,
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

    #[test]
    fn desktop_sprite_widget_exposes_all_seven_settings_and_mutates_config() {
        let fonts = ThemeFonts::default();
        let snaps = SharedSnapshots::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::default();
        let env = make_env(&fonts, &snaps, &pins, &cache);

        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::new(true, true);
        let mut icons = XdgIconLookup::new();
        let mut asset_cache = PathAssetCache::default();

        let doc = TomlDoc::new();
        let mut widget = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            DesktopSpriteWidget::init(&doc, &env, &mut ctx)
        };

        assert!(!widget.state.is_visible());
        assert!(!widget.affects_bar(&DesktopSpriteMsg::BlinkTick));

        let entries = widget.settings_entries(&env);
        assert_eq!(entries.len(), 7);
        let keys: Vec<&str> = entries.iter().map(|e| e.key).collect();
        assert_eq!(
            keys,
            vec![
                "sprite.desktop_enabled",
                "sprite.desktop_pose",
                "sprite.desktop_scale_pct",
                "sprite.desktop_pos_x_pct",
                "sprite.rotate_on_workspace",
                "sprite.rotate_interval_secs",
                "sprite.mouth_on_notification",
            ]
        );

        let mut ctx = WidgetCtx::new(
            &mut bridge,
            &mut sounds,
            false,
            &mut icons,
            &mut asset_cache,
        );
        assert!(widget.apply_setting(
            "sprite.desktop_pos_x_pct",
            &SettingValue::Step(-5),
            &env,
            &mut ctx,
        ));
        assert_eq!(widget.config.desktop_pos_x_pct, 64);

        assert!(widget.apply_setting(
            "sprite.desktop_scale_pct",
            &SettingValue::Step(-2),
            &env,
            &mut ctx,
        ));
        assert_eq!(widget.config.desktop_scale_pct, 90);

        assert!(widget.apply_setting(
            "sprite.desktop_pose",
            &SettingValue::SelectIndex(2),
            &env,
            &mut ctx,
        ));
        assert_eq!(widget.config.desktop_pose, DesktopPoseMode::Pinned(1));

        let mut out_doc = TomlDoc::new();
        widget.write_config(&mut out_doc);
        assert_eq!(out_doc.get_i64("sprite", "desktop_pos_x_pct"), Some(64));
        assert_eq!(out_doc.get_i64("sprite", "desktop_scale_pct"), Some(90));
        assert_eq!(out_doc.get_str("sprite", "desktop_pose"), Some("glasses"));
    }
}
