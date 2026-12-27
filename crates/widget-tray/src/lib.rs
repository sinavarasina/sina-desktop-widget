//! Modular StatusNotifierItem system tray widget with DBusMenu popup and attention blink.

mod bar;
mod menu;
mod state;

use std::time::Duration;

use sina_core::config::TomlDoc;
use sina_core::sounds::SoundCue;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{HostAction, HostEnv, Widget, WidgetCtx};
use waywi::dbus::TrayStatus;
use waywi::prelude::*;

pub use menu::tray_menu_left_and_width;
pub use state::{PendingTrayMenu, TrayEntry, TrayMenuPopup};

/// Menu-internal hover target owned locally by [`TrayWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayMenuHover {
    #[default]
    None,
    Back,
    Item(i32),
}

/// Scoped messages for [`TrayWidget`].
#[derive(Debug, Clone)]
pub enum TrayMsg {
    Event(Box<TrayEvent>),
    ItemHover(usize, bool),
    ItemClick { index: usize, ev: PointerEvent },
    MenuHover(TrayMenuHover),
    MenuLeave(TrayMenuHover),
    MenuClick { item_id: i32 },
    MenuBack,
    CloseMenu,
    BlinkTick,
}

/// Modular system tray widget implementing [`Widget`].
#[derive(Debug)]
pub struct TrayWidget {
    pub items: Vec<TrayEntry>,
    pub tray_menu: Option<TrayMenuPopup>,
    pub pending_tray_menu: Option<PendingTrayMenu>,
    pub blink_phase: bool,
    pub enabled: bool,
    menu_hover: TrayMenuHover,
    last_reported_count: usize,
}

impl Default for TrayWidget {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            tray_menu: None,
            pending_tray_menu: None,
            blink_phase: false,
            enabled: true,
            menu_hover: TrayMenuHover::None,
            last_reported_count: 0,
        }
    }
}

impl TrayWidget {
    #[must_use]
    pub fn has_attention_tray(&self) -> bool {
        self.items
            .iter()
            .any(|e| e.snapshot.status == TrayStatus::NeedsAttention)
    }

    fn read_enabled(doc: &TomlDoc) -> bool {
        doc.get_bool_or_legacy("tray", "enabled", "widgets", "show_tray")
            .unwrap_or(true)
    }

    fn sync_tray_count(&mut self, ctx: &mut WidgetCtx<'_, TrayMsg>) {
        let count = if self.enabled { self.items.len() } else { 0 };
        if count != self.last_reported_count {
            self.last_reported_count = count;
            ctx.emit_action(HostAction::UpdateTrayCount(count));
        }
    }

    fn remove_service(
        &mut self,
        service: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, TrayMsg>,
    ) {
        self.items.retain(|e| {
            e.snapshot.service != service
                && (e.snapshot.bus_name.is_empty() || e.snapshot.bus_name != service)
        });
        if self
            .tray_menu
            .as_ref()
            .is_some_and(|m| m.service == service || m.bus_name == service)
        {
            self.tray_menu = None;
            self.menu_hover = TrayMenuHover::None;
        }
        if self
            .pending_tray_menu
            .as_ref()
            .is_some_and(|p| p.service == service || p.bus_name == service)
        {
            self.pending_tray_menu = None;
        }
        if let BarHoverTarget::TrayItem(idx) = env.hovered_bar
            && idx >= self.items.len()
        {
            ctx.emit_action(HostAction::ClearBarHover(env.hovered_bar));
        }
        self.sync_tray_count(ctx);
    }

    fn handle_event(&mut self, ev: TrayEvent, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, TrayMsg>) {
        match ev {
            TrayEvent::ItemRegistered(snap) | TrayEvent::ItemUpdated(snap) => {
                let (bridge, icon_lookup, path_cache) = ctx.asset_tools_mut();
                let (icon, sig) = state::resolve_tray_icon(&snap, icon_lookup, path_cache, bridge);
                state::upsert_tray_entry_into(
                    &mut self.items,
                    TrayEntry {
                        snapshot: snap,
                        icon,
                        icon_signature: sig,
                    },
                );
                self.sync_tray_count(ctx);
            }
            TrayEvent::ItemUnregistered { service } => {
                self.remove_service(&service, env, ctx);
            }
            _ => {}
        }
    }

    fn handle_item_click(
        &mut self,
        index: usize,
        ev: PointerEvent,
        ctx: &mut WidgetCtx<'_, TrayMsg>,
    ) {
        let Some(entry) = self.items.get(index) else {
            return;
        };
        let service = entry.snapshot.service.clone();
        let bus_name = entry.snapshot.bus_name.clone();
        let object_path = entry.snapshot.object_path.clone();
        let menu_path = entry.snapshot.menu_path.clone();
        let anchor_x = ev.position.x.get();

        match ev.button {
            Some(MouseButton::Middle) => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort StatusNotifierItem.SecondaryActivate D-Bus call.
                    let _ = dbus
                        .tray()
                        .secondary_activate(&bus_name, &object_path, 0, 0);
                }
            }
            Some(MouseButton::Right) => {
                if let Some(path) = menu_path {
                    let toggle_same = self
                        .tray_menu
                        .as_ref()
                        .is_some_and(|m| m.service == service);
                    if toggle_same {
                        self.tray_menu = None;
                        self.pending_tray_menu = None;
                        self.menu_hover = TrayMenuHover::None;
                        return;
                    }
                    ctx.close_other_overlays(Self::ID);
                    self.pending_tray_menu = Some(PendingTrayMenu {
                        service,
                        bus_name: bus_name.clone(),
                        object_path: object_path.clone(),
                        menu_path: path.clone(),
                        anchor_x,
                    });
                    if let Ok(dbus) = ctx.bridge().dbus()
                        && dbus.tray().menu_layout(&bus_name, &path).is_ok()
                    {
                        return;
                    }
                    self.pending_tray_menu = None;
                }
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Fallback to StatusNotifierItem.ContextMenu when DBusMenu is unavailable.
                    let _ = dbus.tray().context_menu(&bus_name, &object_path, 0, 0);
                }
            }
            _ => {
                self.tray_menu = None;
                self.pending_tray_menu = None;
                self.menu_hover = TrayMenuHover::None;
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort StatusNotifierItem.Activate D-Bus call.
                    let _ = dbus.tray().activate(&bus_name, &object_path, 0, 0);
                }
            }
        }
    }

    fn handle_menu_click(&mut self, item_id: i32, ctx: &mut WidgetCtx<'_, TrayMsg>) {
        if let Some(menu) = self.tray_menu.as_mut() {
            let clicked = menu
                .active_items()
                .iter()
                .find(|i| i.id == item_id)
                .cloned();
            if let Some(item) = clicked
                && !item.children.is_empty()
            {
                let title = item.label.replace('_', "");
                let bus = menu.bus_name.clone();
                let path = menu.menu_path.clone();
                menu.submenu_stack.push((item.id, title, item.children));
                menu.pending_submenu_parent = Some(item.id);
                self.menu_hover = TrayMenuHover::None;
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Async refresh of submenu entries in case items populate lazily on open.
                    let _ = dbus.tray().submenu_layout(&bus, &path, item.id);
                }
                ctx.play_sound(SoundCue::TabChanged);
            } else if let Some(menu) = self.tray_menu.take() {
                self.menu_hover = TrayMenuHover::None;
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort DBusMenu Event("clicked") activation.
                    let _ = dbus
                        .tray()
                        .trigger_menu_item(&menu.bus_name, &menu.menu_path, item_id);
                }
            }
        }
    }
}

impl Widget for TrayWidget {
    type Msg = TrayMsg;

    const ID: &'static str = "tray";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            enabled: Self::read_enabled(doc),
            ..Self::default()
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            TrayMsg::Event(ev) => self.handle_event(*ev, env, ctx),
            TrayMsg::ItemHover(idx, entered) => {
                let target = BarHoverTarget::TrayItem(idx);
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(target));
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(target));
                }
            }
            TrayMsg::ItemClick { index, ev } => self.handle_item_click(index, ev, ctx),
            TrayMsg::MenuHover(target) => {
                self.menu_hover = target;
            }
            TrayMsg::MenuLeave(target) => {
                if self.menu_hover == target {
                    self.menu_hover = TrayMenuHover::None;
                }
            }
            TrayMsg::MenuClick { item_id } => self.handle_menu_click(item_id, ctx),
            TrayMsg::MenuBack => {
                if let Some(menu) = self.tray_menu.as_mut()
                    && menu.submenu_stack.pop().is_some()
                {
                    menu.pending_submenu_parent = None;
                    self.menu_hover = TrayMenuHover::None;
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            TrayMsg::CloseMenu => {
                self.pending_tray_menu = None;
                self.menu_hover = TrayMenuHover::None;
                if self.tray_menu.take().is_some() {
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            TrayMsg::BlinkTick => {
                self.blink_phase = !self.blink_phase;
            }
        }
    }

    fn on_app_event(
        &mut self,
        ev: &sina_core::widget::AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let sina_core::widget::AppEvent::WidgetVisibilityChanged {
            key: "widgets.show_tray",
            visible,
        } = *ev
        {
            self.enabled = visible;
            if !visible {
                self.tray_menu = None;
                self.pending_tray_menu = None;
            }
            self.sync_tray_count(ctx);
        }
    }

    fn on_dbus_result(
        &mut self,
        res: &DbusActionResult,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if let DbusActionReply::TrayMenu(ref layout) = res.reply {
            if layout.parent_id != 0 {
                if let Some(menu) = self.tray_menu.as_mut()
                    && menu.bus_name == layout.service
                    && menu.menu_path == layout.menu_path
                {
                    if menu.pending_submenu_parent == Some(layout.parent_id) {
                        menu.pending_submenu_parent = None;
                    }
                    if let Some(slot) = menu
                        .submenu_stack
                        .iter_mut()
                        .rev()
                        .find(|(pid, _, _)| *pid == layout.parent_id)
                    {
                        if !layout.items.is_empty() {
                            slot.2 = layout.items.clone();
                        }
                    } else if !layout.items.is_empty() {
                        let title = menu
                            .active_items()
                            .iter()
                            .find(|i| i.id == layout.parent_id)
                            .map(|i| i.label.replace('_', ""))
                            .unwrap_or_else(|| String::from("Submenu"));
                        menu.submenu_stack
                            .push((layout.parent_id, title, layout.items.clone()));
                    }
                }
                return true;
            }
            if let Some(pending) = self.pending_tray_menu.take() {
                if pending.bus_name == layout.service && pending.menu_path == layout.menu_path {
                    if !layout.items.is_empty() {
                        ctx.close_other_overlays(Self::ID);
                        self.menu_hover = TrayMenuHover::None;
                        self.tray_menu = Some(TrayMenuPopup {
                            service: pending.service,
                            bus_name: pending.bus_name,
                            menu_path: pending.menu_path,
                            anchor_x: pending.anchor_x,
                            items: layout.items.clone(),
                            submenu_stack: Vec::new(),
                            pending_submenu_parent: None,
                        });
                    } else if let Ok(dbus) = ctx.bridge().dbus() {
                        // Empty DBusMenu layout; fall back to native SNI ContextMenu.
                        let _ =
                            dbus.tray()
                                .context_menu(&pending.bus_name, &pending.object_path, 0, 0);
                    }
                } else {
                    self.pending_tray_menu = Some(pending);
                }
            }
            return true;
        }

        if res.lane == DbusActionLane::Desktop
            && res.error.is_some()
            && self
                .pending_tray_menu
                .as_ref()
                .is_some_and(|p| p.bus_name == res.target)
        {
            if let Some(pending) = self.pending_tray_menu.take()
                && let Ok(dbus) = ctx.bridge().dbus()
            {
                // DBusMenu fetch failed; fall back to StatusNotifierItem.ContextMenu.
                let _ = dbus
                    .tray()
                    .context_menu(&pending.bus_name, &pending.object_path, 0, 0);
            }
            return true;
        }

        false
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .with(Dbus::tray(|ev| TrayMsg::Event(Box::new(ev))))
            .when(!env.bar_occluded && self.has_attention_tray(), |s| {
                s.with(Timer::every(
                    "tray-blink",
                    Duration::from_millis(500),
                    TrayMsg::BlinkTick,
                ))
            })
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        if !self.enabled || self.items.is_empty() {
            return None;
        }
        Some(bar::build_tray_bar(&self.items, self.blink_phase, env))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if let Some(menu) = &self.tray_menu {
            Surfaces::new().surface(menu::build_tray_menu_surface(menu, self.menu_hover, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, _env: &HostEnv<'_>) -> Option<String> {
        let BarHoverTarget::TrayItem(idx) = target else {
            return None;
        };
        let entry = self.items.get(idx)?;
        let text = if let Some(tip) = &entry.snapshot.tooltip
            && (!tip.title.is_empty() || !tip.description.is_empty())
        {
            if tip.description.is_empty() {
                tip.title.clone()
            } else {
                format!("{}\n{}", tip.title, tip.description)
            }
        } else if !entry.snapshot.title.is_empty() {
            entry.snapshot.title.clone()
        } else {
            entry.snapshot.id.clone()
        };
        Some(text)
    }

    fn is_overlay_open(&self) -> bool {
        self.tray_menu.is_some()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.tray_menu = None;
        self.pending_tray_menu = None;
        self.menu_hover = TrayMenuHover::None;
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            TrayMsg::MenuHover(_)
                | TrayMsg::MenuLeave(_)
                | TrayMsg::MenuClick { .. }
                | TrayMsg::MenuBack
                | TrayMsg::CloseMenu
        )
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.enabled = Self::read_enabled(doc);
        if !self.enabled {
            self.tray_menu = None;
            self.pending_tray_menu = None;
            self.menu_hover = TrayMenuHover::None;
        }
        self.sync_tray_count(ctx);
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
    use waywi::dbus::{DbusBus, DbusClient, TrayCategory, TrayMenuItem, TrayMenuLayout};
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
            let w = (text.chars().count() as f32) * (font_size.get() * 0.6);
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

        fn make_env(&self) -> HostEnv<'_> {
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

        fn dispatch(&mut self, widget: &mut TrayWidget, msg: TrayMsg) -> Vec<HostAction> {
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

    fn make_tray_snap(bus_name: &str) -> TrayItemSnapshot {
        TrayItemSnapshot {
            service: format!("{bus_name}/StatusNotifierItem"),
            bus_name: bus_name.to_owned(),
            object_path: String::from("/StatusNotifierItem"),
            id: String::from("Fcitx"),
            title: String::from("Fcitx Input Method"),
            category: TrayCategory::ApplicationStatus,
            status: TrayStatus::Active,
            icon_name: String::new(),
            icon_theme_path: None,
            icon_pixmap: Vec::new(),
            attention_icon_name: String::new(),
            overlay_icon_name: String::new(),
            tooltip: None,
            menu_path: Some(String::from("/MenuBar")),
            item_is_menu: false,
        }
    }

    #[test]
    fn deduplicates_aliases_updates_count_and_handles_dbus_menu_and_close_overlay() {
        let mut h = Harness::new();
        let doc = TomlDoc::new();
        let mut widget = {
            let env = HostEnv {
                viewport: h.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &h.fonts,
                anim: AnimConfig::default(),
                snapshots: &h.snaps,
                pinned_assets: &h.pins,
                asset_cache: &h.cache,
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
                &mut h.bridge,
                &mut h.sounds,
                false,
                &mut h.icons,
                &mut tmp_cache,
            );
            TrayWidget::init(&doc, &env, &mut ctx)
        };

        let actions = h.dispatch(
            &mut widget,
            TrayMsg::Event(Box::new(TrayEvent::ItemRegistered(make_tray_snap(
                ":1.193",
            )))),
        );
        assert_eq!(widget.items.len(), 1);
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateTrayCount(1)))
        );

        // Same `id` + `object_path` + `menu_path` under different bus alias deduplicates.
        let actions = h.dispatch(
            &mut widget,
            TrayMsg::Event(Box::new(TrayEvent::ItemRegistered(make_tray_snap(":1.19")))),
        );
        assert_eq!(widget.items.len(), 1);
        assert!(actions.is_empty());

        // Tooltip falls back to snapshot title when tooltip struct is None.
        let tip = widget.tooltip(BarHoverTarget::TrayItem(0), &h.make_env());
        assert_eq!(tip.as_deref(), Some("Fcitx Input Method"));

        // Receive root DBusMenu layout -> closes other overlays and mounts tray_menu.
        widget.pending_tray_menu = Some(PendingTrayMenu {
            service: String::from(":1.19/StatusNotifierItem"),
            bus_name: String::from(":1.19"),
            object_path: String::from("/StatusNotifierItem"),
            menu_path: String::from("/MenuBar"),
            anchor_x: 1580.0,
        });
        let mut layout = TrayMenuLayout::default();
        layout.service = String::from(":1.19");
        layout.menu_path = String::from("/MenuBar");
        layout.parent_id = 0;
        layout.items = vec![TrayMenuItem {
            id: 4,
            label: String::from("_Restart"),
            enabled: true,
            visible: true,
            is_separator: false,
            toggle_type: None,
            toggle_state: 0,
            children: vec![TrayMenuItem {
                id: 41,
                label: String::from("Soft Restart"),
                enabled: true,
                visible: true,
                is_separator: false,
                toggle_type: None,
                toggle_state: 0,
                children: Vec::new(),
            }],
        }];
        let menu_res = DbusActionResult {
            lane: DbusActionLane::Desktop,
            bus: DbusBus::Session,
            operation: String::from("dbusmenu.GetLayout"),
            target: String::from(":1.19"),
            reply: DbusActionReply::TrayMenu(Box::new(layout)),
            error: None,
        };
        let (consumed, actions) = {
            let env = HostEnv {
                viewport: h.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &h.fonts,
                anim: AnimConfig::default(),
                snapshots: &h.snaps,
                pinned_assets: &h.pins,
                asset_cache: &h.cache,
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
                &mut h.bridge,
                &mut h.sounds,
                false,
                &mut h.icons,
                &mut tmp_cache,
            );
            let c = widget.on_dbus_result(&menu_res, &env, &mut ctx);
            (c, ctx.into_parts().1)
        };
        assert!(consumed);
        assert!(widget.is_overlay_open());
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::CloseOtherOverlays { keep: "tray" }))
        );

        let (left, width) =
            tray_menu_left_and_width(widget.tray_menu.as_ref().expect("tray menu open"), 1920.0);
        assert!(width >= 200.0);
        assert!(left >= 8.0 && left + width <= 1920.0);

        // Enter submenu -> navigate back -> close_overlay clears menu & pending fetch.
        h.dispatch(&mut widget, TrayMsg::MenuClick { item_id: 4 });
        assert_eq!(
            widget
                .tray_menu
                .as_ref()
                .and_then(TrayMenuPopup::active_submenu_title),
            Some("Restart")
        );
        h.dispatch(&mut widget, TrayMsg::MenuBack);
        assert!(
            widget
                .tray_menu
                .as_ref()
                .and_then(TrayMenuPopup::active_submenu_title)
                .is_none()
        );

        widget.pending_tray_menu = Some(PendingTrayMenu {
            service: String::from(":1.19/StatusNotifierItem"),
            bus_name: String::from(":1.19"),
            object_path: String::from("/StatusNotifierItem"),
            menu_path: String::from("/MenuBar"),
            anchor_x: 1580.0,
        });
        {
            let env = HostEnv {
                viewport: h.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &h.fonts,
                anim: AnimConfig::default(),
                snapshots: &h.snaps,
                pinned_assets: &h.pins,
                asset_cache: &h.cache,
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
                &mut h.bridge,
                &mut h.sounds,
                false,
                &mut h.icons,
                &mut tmp_cache,
            );
            widget.close_overlay(&env, &mut ctx);
        }
        assert!(!widget.is_overlay_open());
        assert!(widget.pending_tray_menu.is_none());

        // Unrelated FileManager1 Desktop error is NOT consumed by TrayWidget.
        let fm_err = DbusActionResult {
            lane: DbusActionLane::Desktop,
            bus: DbusBus::Session,
            operation: String::from("FileManager1.ShowItems"),
            target: String::from("file:///tmp/test.png"),
            reply: DbusActionReply::Unit,
            error: Some(String::from("failed")),
        };
        {
            let env = HostEnv {
                viewport: h.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &h.fonts,
                anim: AnimConfig::default(),
                snapshots: &h.snaps,
                pinned_assets: &h.pins,
                asset_cache: &h.cache,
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
                &mut h.bridge,
                &mut h.sounds,
                false,
                &mut h.icons,
                &mut tmp_cache,
            );
            assert!(!widget.on_dbus_result(&fm_err, &env, &mut ctx));
        }

        // Unregistering item emits UpdateTrayCount(0).
        let actions = h.dispatch(
            &mut widget,
            TrayMsg::Event(Box::new(TrayEvent::ItemUnregistered {
                service: String::from(":1.19/StatusNotifierItem"),
            })),
        );
        assert!(widget.items.is_empty());
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateTrayCount(0)))
        );
        assert!(!widget.affects_bar(&TrayMsg::MenuHover(TrayMenuHover::Back)));
    }
}
