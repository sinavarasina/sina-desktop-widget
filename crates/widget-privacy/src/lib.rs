//! Modular Privacy status widget: capability-gated camera/mic/screen-share/location indicators,
//! share picker indicator trigger, and active screen tool badge.

mod view;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use sina_core::config::TomlDoc;
use sina_core::lineage::{is_generic_wrapper_name, resolve_pid_app_blocking};
use sina_core::settings::SettingValue;
use sina_core::sounds::SoundCue;
use sina_core::types::{ActiveToolBadge, BarHoverTarget};
use sina_core::widget::{AppEvent, HostAction, HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

use crate::view::build_privacy_pill;

/// Local MVU messages handled by [`PrivacyWidget`].
#[derive(Debug, Clone)]
pub enum PrivacyMsg {
    Sampled(PrivacySnapshot),
    LineagesResolved(Vec<(u32, String)>),
    BarHover(BarHoverTarget),
    BarLeave(BarHoverTarget),
    BarPointerDown(PointerEvent),
    ActiveToolBadgeClick,
}

/// Modular Privacy indicator widget implementing [`Widget`].
#[derive(Debug)]
pub struct PrivacyWidget {
    pub privacy: PrivacySnapshot,
    pub has_camera_hw: bool,
    pub show_privacy: bool,
    pid_app_names: HashMap<u32, String>,
    lineage_in_flight: HashSet<u32>,
}

impl PrivacyWidget {
    #[must_use]
    pub const fn privacy(&self) -> &PrivacySnapshot {
        &self.privacy
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.show_privacy
    }
}

/// Probes whether any V4L2 video capture device (`/dev/video*`) exists on this host so the
/// Camera privacy slot is capability-gated on hosts without a webcam.
#[must_use]
pub fn probe_has_camera_hardware() -> bool {
    let Ok(entries) = std::fs::read_dir("/dev") else {
        return false;
    };
    entries.flatten().any(|e| {
        e.file_name()
            .to_str()
            .is_some_and(|n| n.starts_with("video") && n[5..].chars().all(|c| c.is_ascii_digit()))
    })
}

/// Formats a detailed multi-line hover tooltip for the privacy indicator column.
#[must_use]
pub fn privacy_tooltip(privacy: &PrivacySnapshot, share_picker_active: bool) -> String {
    privacy_tooltip_with_resolved(privacy, share_picker_active, None)
}

fn privacy_tooltip_with_resolved(
    privacy: &PrivacySnapshot,
    share_picker_active: bool,
    resolved_pids: Option<&HashMap<u32, String>>,
) -> String {
    let mut lines = Vec::with_capacity(privacy.active.len() + 2);
    if share_picker_active {
        lines.push(String::from("Share Picker · Click to show/hide"));
    }
    if privacy.active.is_empty() {
        if lines.is_empty() {
            return String::from("Privacy · All sensors idle");
        }
        return lines.join("\n");
    }
    lines.push(String::from("Active Hardware Access"));
    for entry in &privacy.active {
        let kind = match entry.kind {
            PrivacyAccessKind::Camera => "Cam",
            PrivacyAccessKind::Microphone => "Mic",
            PrivacyAccessKind::AudioCapture => "Audio",
            PrivacyAccessKind::ScreenShare => "Screen",
            PrivacyAccessKind::Location => "Loc",
        };
        let resolved_parent = entry
            .pid
            .and_then(|pid| resolved_pids.and_then(|m| m.get(&pid)))
            .map(String::as_str);
        let app = if let Some(parent) = resolved_parent
            && (entry.app_name.is_empty() || is_generic_wrapper_name(&entry.app_name))
        {
            parent
        } else if !entry.app_name.is_empty() {
            entry.app_name.as_str()
        } else if let Some(parent) = resolved_parent {
            parent
        } else {
            entry.node_name.as_deref().unwrap_or("unknown")
        };
        lines.push(format!("{kind}: {app}"));
    }
    lines.join("\n")
}

impl Widget for PrivacyWidget {
    type Msg = PrivacyMsg;

    const ID: &'static str = "privacy";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            privacy: PrivacySnapshot::default(),
            has_camera_hw: probe_has_camera_hardware(),
            show_privacy: doc.get_bool("widgets", "show_privacy").unwrap_or(true),
            pid_app_names: HashMap::new(),
            lineage_in_flight: HashSet::new(),
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            PrivacyMsg::Sampled(snap) => {
                let active_pids: HashSet<u32> = snap.active.iter().filter_map(|e| e.pid).collect();
                self.pid_app_names
                    .retain(|pid, _| active_pids.contains(pid));
                self.lineage_in_flight
                    .retain(|pid| active_pids.contains(pid));

                let mut to_resolve: Vec<u32> = Vec::new();
                for entry in &snap.active {
                    if let Some(pid) = entry.pid
                        && pid > 0
                        && !self.pid_app_names.contains_key(&pid)
                        && self.lineage_in_flight.insert(pid)
                    {
                        to_resolve.push(pid);
                    }
                }
                self.privacy = snap;

                if !to_resolve.is_empty() {
                    if !env.snapshots.desktop_entries_loaded {
                        ctx.emit_action(HostAction::RequestDesktopEntries);
                    }
                    let entries = Arc::clone(&env.snapshots.desktop_entries);
                    let win_hints: Vec<(u32, String)> = env
                        .snapshots
                        .active_client
                        .as_ref()
                        .and_then(|c| c.pid.map(|p| (p, c.class.clone())))
                        .into_iter()
                        .collect();
                    ctx.spawn_blocking(
                        move || {
                            to_resolve
                                .into_iter()
                                .filter_map(|pid| {
                                    resolve_pid_app_blocking(pid, &entries, &win_hints)
                                        .map(|app| (pid, app.display_name))
                                })
                                .collect::<Vec<_>>()
                        },
                        PrivacyMsg::LineagesResolved,
                    );
                }
            }
            PrivacyMsg::LineagesResolved(resolved) => {
                for (pid, name) in resolved {
                    self.lineage_in_flight.remove(&pid);
                    self.pid_app_names.insert(pid, name);
                }
            }
            PrivacyMsg::BarHover(target) => {
                ctx.emit_action(HostAction::SetBarHover(target));
            }
            PrivacyMsg::BarLeave(target) => {
                ctx.emit_action(HostAction::ClearBarHover(target));
            }
            PrivacyMsg::BarPointerDown(ev) => {
                if ev.button == Some(MouseButton::Left) && env.share_picker_active {
                    ctx.emit_action(HostAction::RequestSharePickerToggle {
                        anchor_x: ev.position.x.get(),
                    });
                }
            }
            PrivacyMsg::ActiveToolBadgeClick => {
                ctx.emit_event(AppEvent::ActiveToolBadgeClicked);
            }
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let AppEvent::WidgetVisibilityChanged {
            key: "widgets.show_privacy",
            visible,
        } = *ev
        {
            self.show_privacy = visible;
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated || !self.show_privacy {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .with(System::privacy().every(Duration::from_secs(2), PrivacyMsg::Sampled))
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        if !self.show_privacy {
            return None;
        }
        Some(build_privacy_pill(&self.privacy, self.has_camera_hw, env))
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        match target {
            BarHoverTarget::PrivacyStatus => Some(privacy_tooltip_with_resolved(
                &self.privacy,
                env.share_picker_active,
                Some(&self.pid_app_names),
            )),
            BarHoverTarget::ActiveToolBadge => match env.active_tool_badge? {
                ActiveToolBadge::LiveZoom { factor } => {
                    Some(format!("Live Zoom active ({factor:.1}x)\nClick to exit"))
                }
                ActiveToolBadge::PinnedAnnotations => {
                    Some(String::from("Pinned annotations visible\nClick to edit"))
                }
            },
            _ => None,
        }
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if key == "widgets.show_privacy" && matches!(value, SettingValue::Toggle) {
            self.show_privacy = !self.show_privacy;
            ctx.save_config();
            ctx.play_sound(if self.show_privacy {
                SoundCue::ToggleOn
            } else {
                SoundCue::ToggleOff
            });
            return true;
        }
        false
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.show_privacy = doc.get_bool("widgets", "show_privacy").unwrap_or(true);
    }

    fn write_config(&self, _doc: &mut TomlDoc) {}

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.show_privacy = true;
    }
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn privacy_tooltip_formats_idle_share_picker_and_active_sensors() {
        let idle = PrivacySnapshot::default();
        assert_eq!(privacy_tooltip(&idle, false), "Privacy · All sensors idle");
        assert_eq!(
            privacy_tooltip(&idle, true),
            "Share Picker · Click to show/hide"
        );

        let active = PrivacySnapshot {
            active: vec![
                PrivacyAccessEntry {
                    kind: PrivacyAccessKind::Camera,
                    source: PrivacyAccessSource::PipeWire,
                    app_name: String::from("OBS"),
                    node_name: None,
                    pid: Some(100),
                    device_path: None,
                },
                PrivacyAccessEntry {
                    kind: PrivacyAccessKind::AudioCapture,
                    source: PrivacyAccessSource::PipeWire,
                    app_name: String::new(),
                    node_name: Some(String::from("waywi-capture")),
                    pid: None,
                    device_path: None,
                },
            ],
            camera_in_use: true,
            microphone_in_use: false,
            audio_capture_in_use: true,
            screen_share_in_use: false,
            location_in_use: false,
        };
        let tip = privacy_tooltip(&active, true);
        assert!(tip.contains("Share Picker · Click to show/hide"));
        assert!(tip.contains("Active Hardware Access"));
        assert!(tip.contains("Cam: OBS"));
        assert!(tip.contains("Audio: waywi-capture"));
    }

    #[test]
    fn clicks_emit_share_picker_toggle_and_active_tool_badge_event() {
        let mut bridge = TestBridge::default();
        let mut sounds = SoundEngine::new(true, true);
        let mut icons = XdgIconLookup::new();
        let mut cache = PathAssetCache::default();
        let fonts = ThemeFonts::default();
        let snapshots = SharedSnapshots::default();
        let pins = AssetPinSet::default();
        let env_assets = PathAssetCache::default();
        let mut env = base_env(&fonts, &snapshots, &pins, &env_assets);

        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
        let mut widget = PrivacyWidget::init(&TomlDoc::new(), &env, &mut ctx);
        let (_deferred, _actions) = ctx.into_parts();

        // Active tool tooltips.
        env.active_tool_badge = Some(ActiveToolBadge::LiveZoom { factor: 2.5 });
        assert_eq!(
            widget
                .tooltip(BarHoverTarget::ActiveToolBadge, &env)
                .as_deref(),
            Some("Live Zoom active (2.5x)\nClick to exit")
        );
        env.active_tool_badge = Some(ActiveToolBadge::PinnedAnnotations);
        assert_eq!(
            widget
                .tooltip(BarHoverTarget::ActiveToolBadge, &env)
                .as_deref(),
            Some("Pinned annotations visible\nClick to edit")
        );

        // Clicking privacy bar when share picker active emits RequestSharePickerToggle.
        env.share_picker_active = true;
        let ptr = PointerEvent {
            position: Point::new(px(1420.0), px(12.0)),
            local_position: Point::ZERO,
            button: Some(MouseButton::Left),
            modifiers: Modifiers::empty(),
        };
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
        widget.update(PrivacyMsg::BarPointerDown(ptr), &env, &mut ctx);
        let (_, actions) = ctx.into_parts();
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::RequestSharePickerToggle { anchor_x } if (*anchor_x - 1420.0).abs() < 0.01
        )));

        // Clicking active tool badge emits AppEvent::ActiveToolBadgeClicked.
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
        widget.update(PrivacyMsg::ActiveToolBadgeClick, &env, &mut ctx);
        let (_, actions) = ctx.into_parts();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::Emit(AppEvent::ActiveToolBadgeClicked)))
        );

        // Config toggle hides bar view.
        let mut doc = TomlDoc::new();
        doc.set_bool("widgets", "show_privacy", false);
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, false, &mut icons, &mut cache);
        widget.load_config(&doc, &env, &mut ctx);
        assert!(widget.bar_view(&env).is_none());
    }
}
