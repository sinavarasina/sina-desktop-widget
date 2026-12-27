//! UDisks2 disk & LUKS management widget, top-bar/drawer metric, storage settings, and popup.

mod config;
mod format;
mod handlers;
mod popup;
mod state;

use std::time::{Duration, Instant};

use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, clean_dbus_error, resolve_next};
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::metric::{MetricModuleConfig, metric_module};
use waywi::prelude::*;

pub use config::DiskConfig;
pub use format::disk_metric;
pub use popup::DISK_POPUP_WIDTH;
pub use state::{DiskMenuAction, DiskUiState, is_system_block};

/// Local hover targets inside the Disk popup surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskPopupHover {
    #[default]
    None,
    Refresh,
    AutoMountToggle,
    SystemToggle,
    UnlockSubmit,
    UnlockCancel,
    Device(usize),
    MenuMount,
    MenuForceUnmount,
    MenuAutoMount,
    MenuCrypt,
    MenuEject,
    MenuPowerOff,
}

/// Messages handled by [`DiskWidget`].
#[derive(Debug, Clone)]
pub enum DiskMsg {
    BarHover,
    BarLeave,
    BarPointerDown(PointerEvent),
    Refresh,
    ToggleSystem,
    ToggleAutoMount,
    DevicePointerDown {
        path: String,
        ev: PointerEvent,
    },
    DeviceMenuAction {
        path: String,
        action: DiskMenuAction,
    },
    UnlockKey(KeyEvent),
    UnlockIme(ImeEvent),
    UnlockSubmit,
    UnlockCancel,
    PopupScroll(ScrollEvent),
    PopupHover(DiskPopupHover),
    PopupLeave(DiskPopupHover),
    PendingTick,
    MarqueeTick,
    ClosePopup,
}

/// Modular UDisks2 disk widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct DiskWidget {
    pub config: DiskConfig,
    pub ui: DiskUiState,
    pub hover: DiskPopupHover,
    pub(crate) cached_udisks: Option<UDisksSnapshot>,
}

impl DiskWidget {
    pub(crate) fn effective_udisks<'a>(&'a self, env: &'a HostEnv<'a>) -> &'a UDisksSnapshot {
        if !env.snapshots.udisks.block_devices.is_empty() || !env.snapshots.udisks.drives.is_empty()
        {
            &env.snapshots.udisks
        } else if let Some(ref cached) = self.cached_udisks {
            cached
        } else {
            &env.snapshots.udisks
        }
    }
}

impl Widget for DiskWidget {
    type Msg = DiskMsg;

    const ID: &'static str = "disk";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = DiskConfig::from_doc(doc);
        let mut ui = DiskUiState::default();
        ui.show_system = config.show_system_default;
        Self {
            config,
            ui,
            hover: DiskPopupHover::None,
            cached_udisks: None,
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            DiskMsg::BarHover => {
                ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::Metric(
                    MetricWidgetId::Disk,
                )));
            }
            DiskMsg::BarLeave => {
                ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::Metric(
                    MetricWidgetId::Disk,
                )));
            }
            DiskMsg::BarPointerDown(ev) => handlers::handle_bar_pointer(self, ev, env, ctx),
            DiskMsg::Refresh => handlers::handle_refresh(self, env, ctx),
            DiskMsg::ToggleSystem => {
                self.ui.toggle_show_system();
                ctx.play_sound(if self.ui.show_system {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
            }
            DiskMsg::ToggleAutoMount => handlers::handle_toggle_auto_mount(self, env, ctx),
            DiskMsg::DevicePointerDown { path, ev } => {
                handlers::handle_device_pointer(self, path, ev, env, ctx);
            }
            DiskMsg::DeviceMenuAction { path, action } => {
                handlers::handle_device_menu_action(self, path, action, env, ctx);
            }
            DiskMsg::UnlockKey(ev) => handlers::handle_unlock_key(self, &ev, env, ctx),
            DiskMsg::UnlockIme(ev) => handlers::handle_unlock_ime(self, &ev, env, ctx),
            DiskMsg::UnlockSubmit => handlers::handle_unlock_submit(self, ctx),
            DiskMsg::UnlockCancel => {
                self.ui.close_unlock_prompt();
                ctx.play_sound(SoundCue::DialogCancel);
            }
            DiskMsg::PopupScroll(sc) => handlers::handle_popup_scroll(self, sc, env),
            DiskMsg::PopupHover(target) => self.hover = target,
            DiskMsg::PopupLeave(target) => {
                if self.hover == target {
                    self.hover = DiskPopupHover::None;
                }
            }
            DiskMsg::PendingTick => self.ui.advance_pending_tick(),
            DiskMsg::MarqueeTick => self.ui.advance_marquee(),
            DiskMsg::ClosePopup => {
                if self.ui.is_popup_open() {
                    self.ui.close_popup();
                    self.hover = DiskPopupHover::None;
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            SystemEvent::UDisksUpdated(snap) => {
                handlers::handle_udisks_updated(self, snap, ctx);
            }
            SystemEvent::DiskMountsUpdated(mounts)
                if mounts.is_empty() || self.ui.selected_mount_idx >= mounts.len() =>
            {
                self.ui.selected_mount_idx = 0;
            }
            _ => {}
        }
    }

    fn on_dbus_result(
        &mut self,
        res: &DbusActionResult,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !res.target.starts_with("/org/freedesktop/UDisks2/") {
            return false;
        }
        self.ui.pending_ops.remove(&res.target);
        self.ui.last_error = res.error.as_deref().map(clean_dbus_error);
        if self.ui.last_error.is_none() {
            ctx.emit_action(HostAction::RequestDiskMountsRefresh);
        } else {
            ctx.play_sound(SoundCue::DialogError);
        }
        true
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(
            target.trim().to_ascii_lowercase().as_str(),
            "disk" | "disks" | "udisks" | "storage"
        ) {
            return false;
        }
        let was_open = self.ui.is_popup_open();
        let next = resolve_next(was_open, action);
        if next {
            ctx.close_other_overlays(Self::ID);
            if self.ui.popup_left_x <= 0.0 {
                self.ui.popup_left_x = (env.viewport.bar_width - 420.0).max(8.0);
            }
            if env.snapshots.udisks.block_devices.is_empty()
                && let Ok(dbus) = ctx.bridge().dbus()
                && let Some(snap) = dbus.udisks().cached_snapshot()
            {
                self.cached_udisks = Some(snap);
            }
            self.ui.open_popup();
        } else {
            self.ui.close_popup();
            self.hover = DiskPopupHover::None;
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

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .when(self.ui.has_pending_ops(), |s| {
                s.with(Timer::every(
                    "disk-pending-tick",
                    Duration::from_millis(280),
                    DiskMsg::PendingTick,
                ))
            })
            .when(self.ui.is_popup_open(), |s| {
                s.with(Timer::every(
                    "disk-marquee",
                    Duration::from_millis(200),
                    DiskMsg::MarqueeTick,
                ))
            })
    }

    fn right_metric(
        &self,
        id: MetricWidgetId,
        env: &HostEnv<'_>,
        fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        if id != MetricWidgetId::Disk {
            return None;
        }
        Some(metric_module(
            env.palette,
            env.fonts,
            MetricModuleConfig {
                key: "mod-disk",
                metric: disk_metric(
                    &env.snapshots.disk_mounts,
                    self.effective_udisks(env),
                    &self.ui,
                ),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Disk)),
                fixed_width,
                on_hover: Some(DiskMsg::BarHover),
                on_leave: Some(DiskMsg::BarLeave),
                on_pointer_down: Some(DiskMsg::BarPointerDown),
                on_scroll: None,
            },
        ))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.ui.is_popup_visible() {
            Surfaces::new().surface(popup::build_disk_popup_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::Metric(MetricWidgetId::Disk) {
            Some(
                disk_metric(
                    &env.snapshots.disk_mounts,
                    self.effective_udisks(env),
                    &self.ui,
                )
                .tooltip,
            )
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
        self.ui.close_popup();
        self.hover = DiskPopupHover::None;
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        matches!(
            msg,
            DiskMsg::BarHover | DiskMsg::BarLeave | DiskMsg::BarPointerDown(_) | DiskMsg::Refresh
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::System,
                "Storage",
                "disk.auto_mount_removable",
                "Auto-Mount Removable",
                SettingControl::Toggle(self.config.auto_mount_removable),
            ),
            SettingEntry::new(
                SettingsSection::System,
                "Storage",
                "disk.show_system_default",
                "Show System Partitions",
                SettingControl::Toggle(self.config.show_system_default),
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match (key, value) {
            ("disk.auto_mount_removable", SettingValue::Toggle) => {
                handlers::handle_toggle_auto_mount(self, env, ctx);
                true
            }
            ("disk.show_system_default", SettingValue::Toggle) => {
                self.config.show_system_default = !self.config.show_system_default;
                self.ui.show_system = self.config.show_system_default;
                ctx.save_config();
                ctx.play_sound(if self.config.show_system_default {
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
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let prev_default = self.config.show_system_default;
        self.config = DiskConfig::from_doc(doc);
        if self.config.show_system_default != prev_default {
            self.ui.show_system = self.config.show_system_default;
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = DiskConfig::default();
        self.ui.show_system = self.config.show_system_default;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::palette::ColorPaletteId;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::ThemeFonts;
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
    use waywi::desktop::icons::XdgIconLookup;
    use waywi::system::{ByteSize, DiskMount};

    use super::*;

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
        fn load_image(&mut self, _path: &std::path::Path) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_sized(&mut self, _path: &std::path::Path, _min: u32) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_bytes_sized(&mut self, _bytes: &[u8], _min: u32) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min: u32,
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_raw_image(
            &mut self,
            _w: u32,
            _h: u32,
            _rs: usize,
            _fmt: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _ret: AssetRetention) -> bool {
            false
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn unload_image(&mut self, _asset: ImageAsset) -> bool {
            false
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
            Err(WaywiError::invalid_state("no dbus in unit test"))
        }
        fn set_backlight_percent(&mut self, _dev: &str, _pct: f32) -> Result<()> {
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
            _font_size: LogicalPx,
            _cursor_byte: usize,
        ) -> waywi::text::TextCursorMetrics {
            waywi::text::TextCursorMetrics::default()
        }
    }

    fn make_env<'a>(
        snapshots: &'a SharedSnapshots,
        fonts: &'a ThemeFonts,
        pins: &'a AssetPinSet,
        cache: &'a PathAssetCache,
    ) -> HostEnv<'a> {
        HostEnv {
            viewport: sina_core::layout::Viewport::default(),
            palette: ColorPaletteId::CatppuccinMocha.palette(),
            fonts,
            anim: AnimConfig::default(),
            snapshots,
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
    fn metric_formatting_middle_click_cycle_settings_and_async_refresh() {
        let snaps = SharedSnapshots {
            disk_mounts: vec![
                DiskMount {
                    device: String::from("/dev/nvme0n1p2"),
                    mount_point: PathBuf::from("/"),
                    fs_type: String::from("btrfs"),
                    total: ByteSize::from_bytes(500_000_000_000),
                    available: ByteSize::from_bytes(320_000_000_000),
                    free: ByteSize::from_bytes(320_000_000_000),
                    used: ByteSize::from_bytes(180_000_000_000),
                },
                DiskMount {
                    device: String::from("/dev/sdb1"),
                    mount_point: PathBuf::from("/run/media/sina/Ventoy"),
                    fs_type: String::from("exfat"),
                    total: ByteSize::from_bytes(64_000_000_000),
                    available: ByteSize::from_bytes(44_000_000_000),
                    free: ByteSize::from_bytes(44_000_000_000),
                    used: ByteSize::from_bytes(20_000_000_000),
                },
            ],
            ..SharedSnapshots::default()
        };

        let fonts = ThemeFonts::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::with_cap(16);
        let env = make_env(&snaps, &fonts, &pins, &cache);
        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::default();
        let mut icons = XdgIconLookup::new();
        let mut mut_cache = PathAssetCache::with_cap(16);

        let mut doc = TomlDoc::new();
        doc.set_bool("disk", "show_system_default", true);
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);
        let mut widget = DiskWidget::init(&doc, &env, &mut ctx);
        assert!(widget.config.show_system_default);
        assert!(widget.ui.show_system);

        // Root metric formatting matches original exact format.
        let m0 = disk_metric(&snaps.disk_mounts, &snaps.udisks, &widget.ui);
        assert_eq!(
            m0.joined_text(),
            "\u{f0a0} 180.0G Used\n\u{f0a0} 320.0G Free"
        );

        // Middle-click cycles to second mount.
        widget.update(
            DiskMsg::BarPointerDown(PointerEvent {
                position: Point::new(px(1400.0), px(12.0)),
                local_position: Point::ZERO,
                button: Some(MouseButton::Middle),
                modifiers: Modifiers::empty(),
            }),
            &env,
            &mut ctx,
        );
        assert_eq!(widget.ui.selected_mount_idx, 1);
        let m1 = disk_metric(&snaps.disk_mounts, &snaps.udisks, &widget.ui);
        assert!(m1.joined_text().contains("/Vento"));

        // Settings entries expose both Storage toggles and mutate config cleanly.
        let entries = widget.settings_entries(&env);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, "disk.auto_mount_removable");
        assert_eq!(entries[1].key, "disk.show_system_default");
        assert!(widget.apply_setting(
            "disk.show_system_default",
            &SettingValue::Toggle,
            &env,
            &mut ctx
        ));
        assert!(!widget.config.show_system_default);
        assert!(!widget.ui.show_system);

        // Successful UDisks2 D-Bus result emits RequestDiskMountsRefresh (no sync read_disk_mounts).
        let ok_res = DbusActionResult {
            lane: DbusActionLane::Desktop,
            bus: DbusBus::System,
            operation: String::from("Filesystem.Mount"),
            target: String::from("/org/freedesktop/UDisks2/block_devices/sdb1"),
            error: None,
            reply: DbusActionReply::Unit,
        };
        assert!(widget.on_dbus_result(&ok_res, &env, &mut ctx));
        let (_, actions) = ctx.into_parts();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::RequestDiskMountsRefresh))
        );

        // Failed UDisks2 D-Bus result cleans error and does NOT refresh mounts.
        let mut ctx2 = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);
        let err_res = DbusActionResult {
            lane: DbusActionLane::Desktop,
            bus: DbusBus::System,
            operation: String::from("Filesystem.Mount"),
            target: String::from("/org/freedesktop/UDisks2/block_devices/sdb1"),
            error: Some(String::from(
                "Filesystem.Mount failed: org.freedesktop.UDisks2.Error.NotAuthorizedDismissed: Polkit authentication dismissed",
            )),
            reply: DbusActionReply::Unit,
        };
        assert!(widget.on_dbus_result(&err_res, &env, &mut ctx2));
        assert_eq!(
            widget.ui.last_error.as_deref(),
            Some("Polkit authentication dismissed")
        );
        let (_, actions2) = ctx2.into_parts();
        assert!(
            !actions2
                .iter()
                .any(|a| matches!(a, HostAction::RequestDiskMountsRefresh))
        );
    }
}
