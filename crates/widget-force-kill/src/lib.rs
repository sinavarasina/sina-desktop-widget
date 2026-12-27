//! Modular Hyprland Force-Kill confirmation dialog widget.

pub mod state;
mod view;

use std::time::Instant;

use sina_core::config::TomlDoc;
use sina_core::sounds::SoundCue;
use sina_core::types::{IpcAction, resolve_next};
use sina_core::widget::{HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{ForceKillState, ForceKillTarget};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ForceKillHover {
    #[default]
    None,
    Cancel,
    Confirm,
}

#[derive(Debug, Clone)]
pub enum ForceKillMsg {
    Key(KeyEvent),
    Confirm,
    Cancel,
    Hover(ForceKillHover),
    Leave(ForceKillHover),
}

#[derive(Debug, Default)]
pub struct ForceKillWidget {
    state: ForceKillState,
    hovered: ForceKillHover,
}

impl ForceKillWidget {
    #[must_use]
    pub const fn state(&self) -> &ForceKillState {
        &self.state
    }

    fn open_force_kill(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, ForceKillMsg>) {
        let client = ctx
            .bridge()
            .hyprland()
            .ok()
            .and_then(|hc| hc.active_client().ok().flatten())
            .or_else(|| env.snapshots.active_client.clone());

        let Some(c) = client else {
            ctx.play_sound(SoundCue::DialogError);
            return;
        };
        let Some(pid) = c.pid.filter(|&p| p > 0) else {
            ctx.play_sound(SoundCue::DialogError);
            return;
        };

        let class = if c.class.trim().is_empty() {
            String::from("unknown")
        } else {
            c.class
        };
        let title = if c.title.trim().is_empty() {
            class.clone()
        } else {
            c.title
        };

        let icon = resolve_window_icon(&class, ctx);
        self.hovered = ForceKillHover::None;
        self.state.open(ForceKillTarget {
            class,
            title,
            pid,
            icon,
        });
        ctx.play_sound(SoundCue::MenuPopup);
    }

    fn handle_cancel(&mut self, ctx: &mut WidgetCtx<'_, ForceKillMsg>) {
        if self.state.is_open() {
            self.state.close();
            self.hovered = ForceKillHover::None;
            ctx.play_sound(SoundCue::MenuPopdown);
        }
    }

    fn handle_confirm(&mut self, ctx: &mut WidgetCtx<'_, ForceKillMsg>) {
        let Some(target) = self.state.target.clone() else {
            return;
        };
        self.state.close();
        self.hovered = ForceKillHover::None;

        #[cfg(not(test))]
        let killed = std::process::Command::new("kill")
            .args(["-9", &target.pid.to_string()])
            .status()
            .is_ok_and(|s| s.success());
        #[cfg(test)]
        let killed = target.pid > 0;

        if killed {
            ctx.play_sound(SoundCue::TrashEmpty);
            #[cfg(not(test))]
            if let Ok(dbus) = ctx.bridge().dbus() {
                let notif = OutgoingNotification::new("Force Kill")
                    .body(format!(
                        "Force killed {} (PID {})",
                        target.class, target.pid
                    ))
                    .app_name("sina-desktop-widget")
                    .urgency(NotificationUrgency::Critical);
                // Best-effort confirmation notification; the target process is already terminated.
                let _ = dbus.notifications().send(&notif);
            }
        } else {
            ctx.play_sound(SoundCue::DialogError);
        }
    }

    fn handle_key(&mut self, ev: KeyEvent, ctx: &mut WidgetCtx<'_, ForceKillMsg>) {
        if !self.state.is_open() {
            return;
        }
        match ev.key {
            Key::Escape => {
                self.handle_cancel(ctx);
                return;
            }
            Key::Left | Key::Right | Key::Tab => {
                self.state.selected_confirm = !self.state.selected_confirm;
                ctx.play_sound(SoundCue::TabChanged);
                return;
            }
            Key::Enter => {
                if self.state.selected_confirm {
                    self.handle_confirm(ctx);
                } else {
                    self.handle_cancel(ctx);
                }
                return;
            }
            _ => {}
        }

        let ch = ev
            .utf8
            .as_deref()
            .and_then(|s| s.chars().next())
            .map(|c| c.to_ascii_lowercase());
        match ch {
            Some('n' | 'q') => self.handle_cancel(ctx),
            Some('y') => self.handle_confirm(ctx),
            Some('h') => {
                self.state.selected_confirm = false;
                ctx.play_sound(SoundCue::TabChanged);
            }
            Some('l') => {
                self.state.selected_confirm = true;
                ctx.play_sound(SoundCue::TabChanged);
            }
            _ => {}
        }
    }
}

fn resolve_window_icon(class: &str, ctx: &mut WidgetCtx<'_, ForceKillMsg>) -> Option<ImageAsset> {
    let lower = class.to_ascii_lowercase();
    let (bridge, icons, cache) = ctx.asset_tools_mut();
    let path = icons
        .resolve(class, 32)
        .or_else(|| icons.resolve(&lower, 32))?;
    let key = path.to_string_lossy().into_owned();
    if let Some(&cached) = cache.get(&key) {
        return Some(cached);
    }
    let asset = bridge.load_image_sized(&path, 32).ok()?;
    cache.insert(key, asset);
    Some(asset)
}

impl Widget for ForceKillWidget {
    type Msg = ForceKillMsg;

    const ID: &'static str = "force_kill";

    fn init(_doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self::default()
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            ForceKillMsg::Key(ev) => self.handle_key(ev, ctx),
            ForceKillMsg::Confirm => self.handle_confirm(ctx),
            ForceKillMsg::Cancel => self.handle_cancel(ctx),
            ForceKillMsg::Hover(h) => self.hovered = h,
            ForceKillMsg::Leave(h) => {
                if self.hovered == h {
                    self.hovered = ForceKillHover::None;
                }
            }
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
        if !matches!(target, "force-kill" | "forcekill" | "kill" | "kill-active") {
            return false;
        }
        let is_open = self.state.is_open();
        let next = resolve_next(is_open, action);
        if next && !is_open {
            ctx.close_other_overlays(Self::ID);
            self.open_force_kill(env, ctx);
        } else if !next && is_open {
            self.handle_cancel(ctx);
        }
        true
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.state.is_visible()
            && let Some(surface) =
                view::build_force_kill_dialog_surface(&self.state, self.hovered, env)
        {
            Surfaces::one(surface)
        } else {
            Surfaces::none()
        }
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.state.advance_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.state.is_open() {
            self.state.close();
            self.hovered = ForceKillHover::None;
        }
    }

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::layout::Viewport;
    use sina_core::palette::ColorPaletteId;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::{BarHoverTarget, ThemeFonts};
    use sina_core::widget::{HostAction, RuntimeBridge, SharedSnapshots};
    use waywi::app::HeadlessRuntime;
    use waywi::capabilities::{Capabilities, Capability};
    use waywi::clipboard::ClipboardSelection;
    use waywi::desktop::icons::XdgIconLookup;
    use waywi::geometry::{LogicalPx, LogicalSize, Point, ScaleFactor};

    use super::*;

    struct TestBridge<'a, 'b, M>(&'a mut EffectCtx<'b, M>);

    impl<M: 'static> RuntimeBridge for TestBridge<'_, '_, M> {
        fn quit(&mut self) {
            self.0.quit();
        }
        fn trim_memory(&mut self) {
            self.0.trim_memory();
        }
        fn capabilities(&self) -> &Capabilities {
            self.0.capabilities()
        }
        fn outputs(&self) -> &[OutputInfo] {
            self.0.outputs()
        }
        fn memory_config(&self) -> &MemoryConfig {
            self.0.memory_config()
        }
        fn focus(&mut self, surface: SurfaceKey, element: ElementKey) {
            self.0.focus(surface, element);
        }
        fn blur(&mut self, surface: SurfaceKey) {
            self.0.blur(surface);
        }
        fn load_image(&mut self, path: &Path) -> Result<ImageAsset> {
            self.0.load_image(path)
        }
        fn load_image_sized(&mut self, path: &Path, min_svg_px: u32) -> Result<ImageAsset> {
            self.0.load_image_sized(path, min_svg_px)
        }
        fn load_image_bytes(&mut self, bytes: &[u8]) -> Result<ImageAsset> {
            self.0.load_image_bytes(bytes)
        }
        fn load_image_bytes_sized(&mut self, bytes: &[u8], min_svg_px: u32) -> Result<ImageAsset> {
            self.0.load_image_bytes_sized(bytes, min_svg_px)
        }
        fn load_image_static(&mut self, bytes: &'static [u8]) -> Result<ImageAsset> {
            self.0.load_image_static(bytes)
        }
        fn load_image_static_sized(
            &mut self,
            bytes: &'static [u8],
            min_svg_px: u32,
        ) -> Result<ImageAsset> {
            self.0.load_image_static_sized(bytes, min_svg_px)
        }
        fn load_raw_image(
            &mut self,
            width: u32,
            height: u32,
            rowstride: usize,
            format: RawPixelFormat,
            data: &[u8],
        ) -> Result<ImageAsset> {
            self.0
                .load_raw_image(width, height, rowstride, format, data)
        }
        fn set_image_retention(&mut self, asset: ImageAsset, retention: AssetRetention) -> bool {
            self.0.set_image_retention(asset, retention)
        }
        fn evict_image_pixels(&mut self, asset: ImageAsset) -> bool {
            self.0.evict_image_pixels(asset)
        }
        fn unload_image(&mut self, asset: ImageAsset) -> bool {
            self.0.unload_image(asset)
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            self.0.audio()
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            self.0.player()
        }
        fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
            self.0.hyprland()
        }
        fn dbus(&self) -> Result<&waywi::dbus::DbusClient> {
            self.0.dbus()
        }
        fn set_backlight_percent(&mut self, device_name: &str, percent: f32) -> Result<()> {
            self.0.set_backlight_percent(device_name, percent)
        }
        fn set_clipboard_text(&mut self, text: &str) -> Result<()> {
            self.0.set_clipboard_text(text)
        }
        fn set_clipboard_secret_text(&mut self, text: &str) -> Result<()> {
            self.0.set_clipboard_secret_text(text)
        }
        fn set_clipboard(&mut self, offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            self.0.set_clipboard(ClipboardSelection::Clipboard, offers)
        }
        fn set_clipboard_secret(&mut self, offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            self.0
                .set_clipboard_secret(ClipboardSelection::Clipboard, offers)
        }
        fn activate_toplevel(&mut self, id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            self.0.activate_toplevel(id)
        }
        fn measure_text_cursor(
            &mut self,
            text: &str,
            font: &Font,
            font_size: waywi::geometry::LogicalPx,
            cursor_byte: usize,
        ) -> waywi::text::TextCursorMetrics {
            self.0
                .measure_text_cursor(text, font, font_size, cursor_byte)
        }
    }

    #[derive(Clone)]
    enum HarnessMsg {
        Widget(ForceKillMsg),
        Ipc { target: String, action: IpcAction },
        SetActiveClient(Option<Box<ClientInfo>>),
    }

    struct HarnessState {
        widget: ForceKillWidget,
        snapshots: SharedSnapshots,
        fonts: ThemeFonts,
        sounds: SoundEngine,
        icons: XdgIconLookup,
        cache: PathAssetCache,
        pins: AssetPinSet,
        actions: Vec<HostAction>,
    }

    fn make_env<'a>(
        fonts: &'a ThemeFonts,
        snapshots: &'a SharedSnapshots,
        pins: &'a AssetPinSet,
        asset_cache: &'a PathAssetCache,
    ) -> HostEnv<'a> {
        HostEnv {
            viewport: Viewport::new(1920.0, 1080.0),
            palette: ColorPaletteId::CatppuccinMocha.palette(),
            fonts,
            anim: AnimConfig::default(),
            snapshots,
            pinned_assets: pins,
            asset_cache,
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

    struct HarnessApp;

    impl Application for HarnessApp {
        type State = HarnessState;
        type Message = HarnessMsg;

        fn init(_ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
            Ok(HarnessState {
                widget: ForceKillWidget::default(),
                snapshots: SharedSnapshots::default(),
                fonts: ThemeFonts::default(),
                sounds: SoundEngine::new(true, true),
                icons: XdgIconLookup::new(),
                cache: PathAssetCache::default(),
                pins: AssetPinSet::default(),
                actions: Vec::new(),
            })
        }

        fn update(
            state: &mut Self::State,
            msg: Self::Message,
            ctx: &mut EffectCtx<'_, Self::Message>,
        ) -> Result<()> {
            let empty_cache = PathAssetCache::default();
            let mut bridge = TestBridge(ctx);
            match msg {
                HarnessMsg::Widget(m) => {
                    let env = make_env(&state.fonts, &state.snapshots, &state.pins, &empty_cache);
                    let mut wctx = WidgetCtx::new(
                        &mut bridge,
                        &mut state.sounds,
                        false,
                        &mut state.icons,
                        &mut state.cache,
                    );
                    state.widget.update(m, &env, &mut wctx);
                    state.actions.extend(wctx.into_parts().1);
                }
                HarnessMsg::Ipc { target, action } => {
                    let env = make_env(&state.fonts, &state.snapshots, &state.pins, &empty_cache);
                    let mut wctx = WidgetCtx::new(
                        &mut bridge,
                        &mut state.sounds,
                        false,
                        &mut state.icons,
                        &mut state.cache,
                    );
                    state.widget.on_ipc(&target, action, "", &env, &mut wctx);
                    state.actions.extend(wctx.into_parts().1);
                }
                HarnessMsg::SetActiveClient(c) => {
                    state.snapshots.active_client = c.map(|b| *b);
                }
            }
            Ok(())
        }

        fn view(state: &Self::State) -> Surfaces<Self::Message> {
            let env = make_env(&state.fonts, &state.snapshots, &state.pins, &state.cache);
            state.widget.surfaces(&env).map(HarnessMsg::Widget)
        }
    }

    fn test_rt() -> HeadlessRuntime<HarnessApp> {
        sina_core::anim::set_reduced_motion(true);
        let mut caps = Capabilities::new();
        caps.set(Capability::LayerShell, true);
        let outputs = vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("DP-1")),
            description: Some(String::from("Test Monitor")),
            make: String::new(),
            model: String::new(),
            logical_position: Point::ZERO,
            logical_size: LogicalSize::new(LogicalPx(1920.0), LogicalPx(1080.0)),
            physical_size_mm: (600, 340),
            scale_factor: ScaleFactor::ONE,
            refresh_mhz: 144_000,
            transform: waywi::display::OutputTransform::Normal,
        }];
        HeadlessRuntime::<HarnessApp>::new(caps, outputs).expect("headless runtime")
    }

    #[test]
    fn force_kill_dialog_defaults_to_cancel_handles_ipc_aliases_and_renders() {
        let mut rt = test_rt();

        // Without an active client / PID, dialog refuses to open safely.
        rt.enqueue(HarnessMsg::Ipc {
            target: String::from("force-kill"),
            action: IpcAction::Open,
        });
        rt.step().expect("no pid guard");
        assert!(!rt.state().widget.state().is_open());

        // Seed synthetic active client with PID and open via alias `kill-active`.
        rt.enqueue(HarnessMsg::SetActiveClient(Some(Box::new(ClientInfo {
            address: String::from("0x1234"),
            class: String::from("steam_app_1234"),
            title: String::from("Frozen Game"),
            pid: Some(42424),
            mapped: true,
            ..ClientInfo::default()
        }))));
        rt.enqueue(HarnessMsg::Ipc {
            target: String::from("kill-active"),
            action: IpcAction::Open,
        });
        rt.step().expect("open force kill");

        assert!(rt.state().widget.state().is_visible());
        assert!(!rt.state().widget.state().selected_confirm);
        let target = rt
            .state()
            .widget
            .state()
            .target
            .as_ref()
            .expect("target set");
        assert_eq!(target.class, "steam_app_1234");
        assert_eq!(target.pid, 42424);
        assert!(rt.rendered_buffer("screen-force-kill").is_some());

        // Pressing Enter immediately cancels safely because default focus is No.
        rt.enqueue(HarnessMsg::Widget(ForceKillMsg::Key(KeyEvent {
            key: Key::Enter,
            modifiers: Modifiers::empty(),
            repeat: false,
            utf8: None,
        })));
        rt.step().expect("safe default cancel");
        assert!(!rt.state().widget.state().is_open());
        assert!(rt.rendered_buffer("screen-force-kill").is_none());

        // Re-open via `forcekill`, Tab to Yes, Enter confirms and closes cleanly.
        rt.enqueue(HarnessMsg::Ipc {
            target: String::from("forcekill"),
            action: IpcAction::Toggle,
        });
        rt.enqueue(HarnessMsg::Widget(ForceKillMsg::Key(KeyEvent {
            key: Key::Tab,
            modifiers: Modifiers::empty(),
            repeat: false,
            utf8: None,
        })));
        rt.step().expect("tab to confirm");
        assert!(rt.state().widget.state().selected_confirm);
        rt.enqueue(HarnessMsg::Widget(ForceKillMsg::Key(KeyEvent {
            key: Key::Enter,
            modifiers: Modifiers::empty(),
            repeat: false,
            utf8: None,
        })));
        rt.step().expect("confirm kill");
        assert!(!rt.state().widget.state().is_open());
    }
}
