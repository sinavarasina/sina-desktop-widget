//! Modular Wayland `Layer::Background` wallpaper widget.

mod config;
mod view;

use sina_core::config::{TomlDoc, expand_tilde_path};
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::widget::{AppEvent, HostEnv, RuntimeBridge, Widget, WidgetCtx};
use waywi::prelude::*;

pub use crate::config::{WallpaperConfig, WallpaperFit};

#[cfg(feature = "embedded-wallpaper")]
const EMBEDDED_WALLPAPER_PNG: &[u8] =
    include_bytes!("../assets/wallpaper/gentoo-wallpaper-base-dark.png");

#[cfg(feature = "embedded-wallpaper")]
const PATH_PLACEHOLDER: &str = "Built-in dark Gentoo";
#[cfg(not(feature = "embedded-wallpaper"))]
const PATH_PLACEHOLDER: &str = "Set custom wallpaper path";

/// Local MVU message type for [`WallpaperWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperMsg {
    Noop,
}

/// Modular `Layer::Background` wallpaper widget with zero-idle-RAM pixel reclamation.
#[derive(Debug, Default)]
pub struct WallpaperWidget {
    pub config: WallpaperConfig,
    asset: Option<ImageAsset>,
    path_error: Option<String>,
    redraw_epoch: u32,
}

impl WallpaperWidget {
    #[must_use]
    pub const fn asset(&self) -> Option<ImageAsset> {
        self.asset
    }

    #[must_use]
    pub fn path_error(&self) -> Option<&str> {
        self.path_error.as_deref()
    }

    fn replace_asset(&mut self, next: Option<ImageAsset>, bridge: &mut dyn RuntimeBridge) {
        if let Some(prev) = self.asset
            && next.is_none_or(|n| n.id != prev.id)
        {
            // Best-effort pixel eviction when swapping or disabling wallpaper.
            let _ = bridge.evict_image_pixels(prev);
        }
        self.asset = next;
    }

    fn reload_current(&mut self, bridge: &mut dyn RuntimeBridge) {
        self.path_error = None;
        if !self.config.enabled {
            self.replace_asset(None, bridge);
            return;
        }
        match load_configured_wallpaper(&self.config, bridge) {
            Ok(asset) => self.replace_asset(asset, bridge),
            Err(err) => {
                self.path_error = Some(err);
                let fallback = load_embedded_wallpaper(bridge);
                self.replace_asset(fallback, bridge);
            }
        }
    }
}

#[cfg(feature = "embedded-wallpaper")]
fn load_embedded_wallpaper(bridge: &mut dyn RuntimeBridge) -> Option<ImageAsset> {
    let wp = bridge.load_image_static(EMBEDDED_WALLPAPER_PNG).ok()?;
    // Reclaim decoded RGBA8 pixels immediately after Wayland commit for 0 B idle RAM.
    let _ = bridge.set_image_retention(wp, AssetRetention::ReclaimAfterPresent);
    Some(wp)
}

#[cfg(not(feature = "embedded-wallpaper"))]
fn load_embedded_wallpaper(_bridge: &mut dyn RuntimeBridge) -> Option<ImageAsset> {
    None
}

fn load_configured_wallpaper(
    cfg: &WallpaperConfig,
    bridge: &mut dyn RuntimeBridge,
) -> std::result::Result<Option<ImageAsset>, String> {
    if !cfg.enabled {
        return Ok(None);
    }
    let trimmed = cfg.path.trim();
    if trimmed.is_empty() {
        #[cfg(feature = "embedded-wallpaper")]
        {
            return load_embedded_wallpaper(bridge)
                .map(Some)
                .ok_or_else(|| String::from("Built-in wallpaper failed to decode"));
        }
        #[cfg(not(feature = "embedded-wallpaper"))]
        {
            return Ok(None);
        }
    }

    let resolved = expand_tilde_path(trimmed);
    if !resolved.is_file() {
        return Err(format!("Not found: {}", resolved.display()));
    }
    let wp = bridge
        .load_image(&resolved)
        .map_err(|e| format!("Load failed: {e}"))?;
    // Reclaim decoded RGBA8 pixels immediately after Wayland commit for 0 B idle RAM.
    let _ = bridge.set_image_retention(wp, AssetRetention::ReclaimAfterPresent);
    Ok(Some(wp))
}

impl Widget for WallpaperWidget {
    type Msg = WallpaperMsg;

    const ID: &'static str = "wallpaper";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = WallpaperConfig::from_doc(doc);
        #[cfg_attr(
            test,
            expect(
                unused_mut,
                reason = "mutation runs only in non-test builds where initial wallpaper decode is eager"
            )
        )]
        let mut widget = Self {
            config,
            asset: None,
            path_error: None,
            redraw_epoch: 0,
        };
        #[cfg(not(test))]
        if widget.config.enabled {
            widget.reload_current(ctx.bridge_mut());
        }
        #[cfg(test)]
        let _ = ctx; // Skip eager disk/embedded decode during headless unit-test init.
        widget
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            WallpaperMsg::Noop => {}
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, AppEvent::SessionUnlocked) && self.config.enabled {
            if self.asset.is_none() {
                self.reload_current(ctx.bridge_mut());
            }
            self.redraw_epoch = self.redraw_epoch.wrapping_add(1);
        }
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if !self.config.enabled {
            return Surfaces::none();
        }
        let Some(asset) = self.asset else {
            return Surfaces::none();
        };
        Surfaces::new().surface(view::build_wallpaper_surface(
            asset,
            self.config.fit,
            self.config.resolve_tint(env.palette.accent),
            env.viewport.bar_width,
            env.viewport.screen_height,
            env.palette,
            self.redraw_epoch,
        ))
    }

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Appearance,
                "Wallpaper",
                "wallpaper.enabled",
                "Enable Wallpaper",
                SettingControl::Toggle(self.config.enabled),
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Wallpaper",
                "wallpaper.path",
                "Path",
                SettingControl::TextInput {
                    value: self.config.path.clone(),
                    placeholder: PATH_PLACEHOLDER,
                    error: self.path_error.clone(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Wallpaper",
                "wallpaper.fit",
                "Fit Mode",
                SettingControl::Dropdown {
                    selected: self.config.fit.index(),
                    options: WallpaperFit::ALL
                        .iter()
                        .map(|f| f.label().to_owned())
                        .collect(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Wallpaper",
                "wallpaper.dim_percent",
                "Dimming",
                SettingControl::Stepper {
                    value: i64::from(self.config.dim_percent),
                    min: 0,
                    max: 70,
                    step: 5,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Wallpaper",
                "wallpaper.theme_tint",
                "Theme Mood Tint",
                SettingControl::Toggle(self.config.theme_tint),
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
            ("wallpaper.enabled", SettingValue::Toggle) => {
                self.config.enabled = !self.config.enabled;
                self.reload_current(ctx.bridge_mut());
                ctx.save_config();
                ctx.play_sound(if self.config.enabled {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("wallpaper.path", SettingValue::ApplyText(raw)) => {
                let candidate = raw.trim().to_owned();
                if self.config.enabled {
                    let probe = WallpaperConfig {
                        enabled: true,
                        path: candidate.clone(),
                        fit: self.config.fit,
                        dim_percent: self.config.dim_percent,
                        theme_tint: self.config.theme_tint,
                    };
                    match load_configured_wallpaper(&probe, ctx.bridge_mut()) {
                        Ok(asset) => {
                            self.config.path = candidate;
                            self.path_error = None;
                            self.replace_asset(asset, ctx.bridge_mut());
                            ctx.save_config();
                            ctx.play_sound(SoundCue::ToggleOn);
                        }
                        Err(err) => {
                            self.path_error = Some(err);
                            ctx.play_sound(SoundCue::DialogError);
                        }
                    }
                } else if !candidate.is_empty() && !expand_tilde_path(&candidate).is_file() {
                    self.path_error = Some(format!(
                        "Not found: {}",
                        expand_tilde_path(&candidate).display()
                    ));
                    ctx.play_sound(SoundCue::DialogError);
                } else {
                    self.config.path = candidate;
                    self.path_error = None;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::ToggleOn);
                }
                true
            }
            ("wallpaper.path", SettingValue::ClearText) => {
                self.config.path.clear();
                self.path_error = None;
                if self.config.enabled {
                    let fallback = load_embedded_wallpaper(ctx.bridge_mut());
                    self.replace_asset(fallback, ctx.bridge_mut());
                }
                ctx.save_config();
                ctx.play_sound(SoundCue::DialogCancel);
                true
            }
            ("wallpaper.fit", SettingValue::SelectIndex(idx)) => {
                self.config.fit = WallpaperFit::from_index(*idx);
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("wallpaper.dim_percent", SettingValue::Step(delta)) => {
                let next =
                    (i64::from(self.config.dim_percent) + i64::from(*delta) * 5).clamp(0, 70);
                self.config.dim_percent = next as u8;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("wallpaper.theme_tint", SettingValue::Toggle) => {
                self.config.theme_tint = !self.config.theme_tint;
                ctx.save_config();
                ctx.play_sound(if self.config.theme_tint {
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
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let next = WallpaperConfig::from_doc(doc);
        if next == self.config {
            return;
        }
        let reload_needed = next.enabled != self.config.enabled || next.path != self.config.path;
        self.config = next;
        if reload_needed {
            self.reload_current(ctx.bridge_mut());
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = WallpaperConfig::default();
        self.reload_current(ctx.bridge_mut());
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
    use sina_core::widget::SharedSnapshots;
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
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_bytes_sized(
            &mut self,
            _bytes: &[u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_raw_image(
            &mut self,
            _width: u32,
            _height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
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
            Err(Error::invalid_state("stub bridge"))
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn dbus(&self) -> Result<&waywi::dbus::DbusClient> {
            Err(Error::invalid_state("stub bridge"))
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

    #[test]
    fn settings_entries_and_mutations_work_cleanly() {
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
            WallpaperWidget::init(&doc, &env, &mut ctx)
        };

        assert!(!widget.affects_bar(&WallpaperMsg::Noop));
        let entries = widget.settings_entries(&env);
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].key, "wallpaper.enabled");
        assert_eq!(entries[1].key, "wallpaper.path");
        assert_eq!(entries[2].key, "wallpaper.fit");
        assert_eq!(entries[3].key, "wallpaper.dim_percent");
        assert_eq!(entries[4].key, "wallpaper.theme_tint");

        let mut ctx = WidgetCtx::new(
            &mut bridge,
            &mut sounds,
            false,
            &mut icons,
            &mut asset_cache,
        );
        assert!(widget.apply_setting(
            "wallpaper.dim_percent",
            &SettingValue::Step(1),
            &env,
            &mut ctx,
        ));
        assert_eq!(widget.config.dim_percent, 5);
        assert!(widget.apply_setting(
            "wallpaper.theme_tint",
            &SettingValue::Toggle,
            &env,
            &mut ctx,
        ));
        assert!(widget.config.theme_tint);
        assert!(widget.apply_setting(
            "wallpaper.path",
            &SettingValue::ApplyText(String::from("/nonexistent/wallpaper/missing.png")),
            &env,
            &mut ctx,
        ));
        assert!(widget.path_error().is_some());

        assert!(widget.apply_setting(
            "wallpaper.fit",
            &SettingValue::SelectIndex(2),
            &env,
            &mut ctx,
        ));
        assert_eq!(widget.config.fit, WallpaperFit::Fill);

        assert!(widget.apply_setting("wallpaper.path", &SettingValue::ClearText, &env, &mut ctx,));
        assert!(widget.path_error().is_none());
        assert!(widget.config.path.is_empty());

        let mut out_doc = TomlDoc::new();
        widget.write_config(&mut out_doc);
        assert_eq!(out_doc.get_str("wallpaper", "fit"), Some("fill"));
    }
}
