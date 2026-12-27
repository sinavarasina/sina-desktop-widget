//! Modular top-bar `drun` application launcher widget.

mod slots;
pub mod state;
mod view;

use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{DRUN_MAX_SLOTS_DEFAULT, DRUN_MAX_SLOTS_MAX, DRUN_MAX_SLOTS_MIN, DrunState};

const SETTING_MAX_SLOTS_KEY: &str = "bar.drun_max_slots";

#[derive(Debug, Clone)]
pub enum DrunMsg {
    Toggle,
    Close,
    Key(KeyEvent),
    Ime(ImeEvent),
    LaunchIndex(usize),
    Scroll(ScrollEvent),
    MarqueeTick,
    HoverSlot(usize),
    LeaveSlot(usize),
}

#[derive(Debug, Default)]
pub struct DrunWidget {
    state: DrunState,
}

impl DrunWidget {
    #[must_use]
    pub const fn state(&self) -> &DrunState {
        &self.state
    }

    pub fn set_test_entries(&mut self, entries: Vec<DesktopEntry>) {
        self.state.set_test_entries(entries);
    }

    fn open_drun(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, DrunMsg>) {
        ctx.close_other_overlays(Self::ID);
        if !self.state.has_test_entries() && !env.snapshots.desktop_entries_loaded {
            ctx.emit_action(HostAction::RequestDesktopEntries);
        }
        let entries = self.state.active_entries_arc(env);
        self.state.open(&entries, &env.fonts.ui, ctx.bridge_mut());
        self.resolve_visible_icons(&entries, ctx);
    }

    fn close_drun(&mut self) {
        self.state.close();
    }

    fn handle_key(&mut self, ev: KeyEvent, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, DrunMsg>) {
        let entries = self.state.active_entries_arc(env);
        match ev.key {
            Key::Down | Key::Tab => {
                let delta = if ev.key == Key::Tab && ev.modifiers.contains(Modifiers::SHIFT) {
                    -1
                } else {
                    1
                };
                self.state.move_selection(delta);
                self.resolve_visible_icons(&entries, ctx);
                return;
            }
            Key::Up => {
                self.state.move_selection(-1);
                self.resolve_visible_icons(&entries, ctx);
                return;
            }
            Key::Right
                if self.state.input.is_empty()
                    || self.state.input.cursor_bytes() == self.state.input.text().len() =>
            {
                self.state.move_selection(1);
                self.resolve_visible_icons(&entries, ctx);
                return;
            }
            Key::Left if self.state.input.is_empty() || self.state.input.cursor_bytes() == 0 => {
                self.state.move_selection(-1);
                self.resolve_visible_icons(&entries, ctx);
                return;
            }
            _ => {}
        }

        let outcome = self.state.input.handle_key(&ev);
        match outcome {
            TextInputOutcome::Cancelled => {
                self.close_drun();
                ctx.play_sound(SoundCue::MenuPopdown);
            }
            TextInputOutcome::Submitted => self.launch_selected(&entries),
            TextInputOutcome::Edited => {
                let had_matches = !self.state.match_indices.is_empty();
                self.state.refresh_matches(&entries);
                self.state.remeasure_input(&env.fonts.ui, ctx.bridge_mut());
                self.resolve_visible_icons(&entries, ctx);
                if had_matches && self.state.match_indices.is_empty() {
                    ctx.play_sound(SoundCue::SearchEmpty);
                }
            }
            TextInputOutcome::CursorMoved => {
                self.state.remeasure_input(&env.fonts.ui, ctx.bridge_mut());
            }
            TextInputOutcome::Unchanged => {}
        }
    }

    fn handle_ime(&mut self, ev: ImeEvent, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, DrunMsg>) {
        let entries = self.state.active_entries_arc(env);
        let outcome = self.state.input.handle_ime(&ev);
        if outcome.text_changed() {
            self.state.refresh_matches(&entries);
            self.resolve_visible_icons(&entries, ctx);
        }
        if outcome.needs_redraw() {
            self.state.remeasure_input(&env.fonts.ui, ctx.bridge_mut());
        }
    }

    fn handle_launch_index(&mut self, match_pos: usize, env: &HostEnv<'_>) {
        let entries = self.state.active_entries_arc(env);
        let Some(&entry_idx) = self.state.match_indices.get(match_pos) else {
            return;
        };
        let Some(entry) = entries.get(entry_idx) else {
            return;
        };
        *self
            .state
            .launch_counts
            .entry(entry.id.clone())
            .or_insert(0) += 1;
        // Best-effort application launch; desktop entry exec errors are non-fatal to the launcher UI.
        let _ = entry.launch();
        self.close_drun();
    }

    fn launch_selected(&mut self, entries: &[DesktopEntry]) {
        if let Some(entry) = self.state.selected_entry(entries) {
            *self
                .state
                .launch_counts
                .entry(entry.id.clone())
                .or_insert(0) += 1;
            // Best-effort application launch; desktop entry exec errors are non-fatal to the launcher UI.
            let _ = entry.launch();
            self.close_drun();
        }
    }

    fn resolve_visible_icons(&self, entries: &[DesktopEntry], ctx: &mut WidgetCtx<'_, DrunMsg>) {
        let visible: Vec<usize> = self.state.visible_match_indices().to_vec();
        let (bridge, icons, cache) = ctx.asset_tools_mut();
        for entry_idx in visible {
            if let Some(entry) = entries.get(entry_idx) {
                // Icon lookup is best-effort; slots fall back to a vector glyph when missing.
                let _ = DrunState::resolve_entry_icon(entry, icons, cache, bridge);
            }
        }
    }
}

impl Widget for DrunWidget {
    type Msg = DrunMsg;

    const ID: &'static str = "drun";

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let mut widget = Self::default();
        widget.load_config(doc, env, ctx);
        widget
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            DrunMsg::Toggle => {
                if self.state.is_open() {
                    self.close_drun();
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    self.open_drun(env, ctx);
                    ctx.play_sound(SoundCue::MenuPopup);
                }
            }
            DrunMsg::Close => {
                if self.state.is_open() {
                    self.close_drun();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            DrunMsg::Key(ev) => self.handle_key(ev, env, ctx),
            DrunMsg::Ime(ev) => self.handle_ime(ev, env, ctx),
            DrunMsg::LaunchIndex(idx) => self.handle_launch_index(idx, env),
            DrunMsg::Scroll(sc) => {
                let step = scroll_direction_y(sc);
                if step != 0 {
                    let entries = self.state.active_entries_arc(env);
                    self.state.move_selection(step as isize);
                    self.resolve_visible_icons(&entries, ctx);
                }
            }
            DrunMsg::MarqueeTick => {
                self.state.marquee_tick = self.state.marquee_tick.wrapping_add(1);
            }
            DrunMsg::HoverSlot(idx) => {
                self.state.hovered_slot = Some(idx);
            }
            DrunMsg::LeaveSlot(idx) => {
                if self.state.hovered_slot == Some(idx) {
                    self.state.hovered_slot = None;
                }
            }
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, AppEvent::DesktopEntriesLoaded) && self.state.is_open() {
            let entries = self.state.active_entries_arc(env);
            self.state.refresh_matches(&entries);
            self.resolve_visible_icons(&entries, ctx);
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
        if !matches!(target, "drun" | "launcher" | "app" | "apps") {
            return false;
        }
        let was_open = self.state.is_open();
        let next = resolve_next(was_open, action);
        if next {
            self.open_drun(env, ctx);
        } else {
            self.close_drun();
        }
        let now_open = self.state.is_open();
        if was_open != now_open {
            ctx.play_sound(if now_open {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            });
        }
        true
    }

    fn subscriptions(&self, _env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::new().when(
            self.state.is_open() && !self.state.match_indices.is_empty(),
            |s| {
                s.with(Timer::every(
                    "drun-marquee",
                    Duration::from_millis(200),
                    DrunMsg::MarqueeTick,
                ))
            },
        )
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.state.is_visible() {
            Surfaces::one(view::build_drun_surface(&self.state, env))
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
        self.close_drun();
    }

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![SettingEntry::new(
            SettingsSection::Bar,
            "Launcher & Logo",
            SETTING_MAX_SLOTS_KEY,
            "Launcher Visible Slots",
            SettingControl::Stepper {
                value: i64::from(self.state.max_slots),
                min: i64::from(DRUN_MAX_SLOTS_MIN),
                max: i64::from(DRUN_MAX_SLOTS_MAX),
                step: 1,
                suffix: "",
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
        if key == SETTING_MAX_SLOTS_KEY
            && let SettingValue::Step(delta) = *value
        {
            let next = (i64::from(self.state.max_slots) + i64::from(delta))
                .clamp(i64::from(DRUN_MAX_SLOTS_MIN), i64::from(DRUN_MAX_SLOTS_MAX));
            if let Ok(slots) = u8::try_from(next)
                && slots != self.state.max_slots
            {
                self.state.set_max_slots(slots);
                ctx.save_config();
            }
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
        let slots = doc
            .get_u8_clamped(
                "bar",
                "drun_max_slots",
                DRUN_MAX_SLOTS_MIN,
                DRUN_MAX_SLOTS_MAX,
            )
            .unwrap_or(DRUN_MAX_SLOTS_DEFAULT);
        self.state.set_max_slots(slots);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_int("bar", "drun_max_slots", i64::from(self.state.max_slots));
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.state.set_max_slots(DRUN_MAX_SLOTS_DEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::layout::Viewport;
    use sina_core::palette::ColorPaletteId;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::{BarHoverTarget, ThemeFonts};
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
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
        Widget(DrunMsg),
        Ipc { target: String, action: IpcAction },
        SetSnapshots(Vec<DesktopEntry>),
        ApplySetting(SettingValue),
    }

    struct HarnessState {
        widget: DrunWidget,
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

        fn init(ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
            let mut st = HarnessState {
                widget: DrunWidget::default(),
                snapshots: SharedSnapshots::default(),
                fonts: ThemeFonts::default(),
                sounds: SoundEngine::new(true, true),
                icons: XdgIconLookup::new(),
                cache: PathAssetCache::default(),
                pins: AssetPinSet::default(),
                actions: Vec::new(),
            };
            let doc = TomlDoc::new();
            let empty_cache = PathAssetCache::default();
            let mut bridge = TestBridge(ctx);
            let env = make_env(&st.fonts, &st.snapshots, &st.pins, &empty_cache);
            let mut wctx = WidgetCtx::new(
                &mut bridge,
                &mut st.sounds,
                false,
                &mut st.icons,
                &mut st.cache,
            );
            st.widget = DrunWidget::init(&doc, &env, &mut wctx);
            Ok(st)
        }

        fn update(
            state: &mut Self::State,
            msg: Self::Message,
            ctx: &mut EffectCtx<'_, Self::Message>,
        ) -> Result<()> {
            let empty_cache = PathAssetCache::default();
            let mut bridge = TestBridge(ctx);
            let actions = match msg {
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
                    wctx.into_parts().1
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
                    wctx.into_parts().1
                }
                HarnessMsg::SetSnapshots(entries) => {
                    state.snapshots.desktop_entries = Arc::from(entries);
                    state.snapshots.desktop_entries_loaded = true;
                    let env = make_env(&state.fonts, &state.snapshots, &state.pins, &empty_cache);
                    let mut wctx = WidgetCtx::new(
                        &mut bridge,
                        &mut state.sounds,
                        false,
                        &mut state.icons,
                        &mut state.cache,
                    );
                    state
                        .widget
                        .on_app_event(&AppEvent::DesktopEntriesLoaded, &env, &mut wctx);
                    wctx.into_parts().1
                }
                HarnessMsg::ApplySetting(val) => {
                    let env = make_env(&state.fonts, &state.snapshots, &state.pins, &empty_cache);
                    let mut wctx = WidgetCtx::new(
                        &mut bridge,
                        &mut state.sounds,
                        false,
                        &mut state.icons,
                        &mut state.cache,
                    );
                    state
                        .widget
                        .apply_setting(SETTING_MAX_SLOTS_KEY, &val, &env, &mut wctx);
                    wctx.into_parts().1
                }
            };
            state.actions.extend(actions);
            Ok(())
        }

        fn view(state: &Self::State) -> Surfaces<Self::Message> {
            let env = make_env(&state.fonts, &state.snapshots, &state.pins, &state.cache);
            state.widget.surfaces(&env).map(HarnessMsg::Widget)
        }
    }

    fn sample_desktop_entry(id: &str, name: &str) -> DesktopEntry {
        DesktopEntry {
            id: id.to_owned(),
            path: PathBuf::from(format!("/usr/share/applications/{id}")),
            name: name.to_owned(),
            generic_name: None,
            comment: None,
            exec: Some(String::from("true")),
            try_exec: None,
            working_dir: None,
            icon: None,
            categories: Vec::new(),
            keywords: Vec::new(),
            mime_types: Vec::new(),
            terminal: false,
            no_display: false,
            hidden: false,
            only_show_in: Vec::new(),
            not_show_in: Vec::new(),
            startup_wm_class: None,
            dbus_activatable: false,
            actions: Vec::new(),
        }
    }

    fn key_ev(key: Key, utf8: Option<&str>) -> KeyEvent {
        KeyEvent {
            key,
            modifiers: Modifiers::empty(),
            utf8: utf8.map(|s| SharedStr::from(s.to_owned())),
            repeat: false,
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
    fn drun_requests_async_entries_filters_navigates_and_renders() {
        let mut rt = test_rt();
        rt.enqueue(HarnessMsg::Ipc {
            target: String::from("drun"),
            action: IpcAction::Open,
        });
        rt.step().expect("open drun");
        assert!(rt.state().widget.state().is_open());
        assert!(
            rt.state()
                .actions
                .iter()
                .any(|a| matches!(a, HostAction::RequestDesktopEntries)),
            "must emit HostAction::RequestDesktopEntries instead of scanning synchronously"
        );

        rt.enqueue(HarnessMsg::SetSnapshots(vec![
            sample_desktop_entry("alacritty.desktop", "Alacritty"),
            sample_desktop_entry("firefox.desktop", "Firefox"),
            sample_desktop_entry("foot.desktop", "Foot Terminal"),
            sample_desktop_entry("gimp.desktop", "GNU Image Manipulation Program"),
            sample_desktop_entry("thunar.desktop", "Thunar"),
            sample_desktop_entry("wezterm.desktop", "WezTerm"),
        ]));
        rt.step().expect("entries loaded");
        assert_eq!(rt.state().widget.state().visible_match_indices().len(), 5);
        assert!(rt.rendered_buffer("bar-drun").is_some());

        for _ in 0..5 {
            rt.enqueue(HarnessMsg::Widget(DrunMsg::Key(key_ev(Key::Down, None))));
        }
        rt.step().expect("navigate past top 5");
        assert_eq!(rt.state().widget.state().selected_index(), 5);
        assert_eq!(rt.state().widget.state().scroll_start, 1);

        let w_before = rt.state().widget.state().input_box_width(1920.0);
        for ch in "thunar".chars() {
            let s = ch.to_string();
            rt.enqueue(HarnessMsg::Widget(DrunMsg::Key(key_ev(
                Key::Space,
                Some(&s),
            ))));
        }
        rt.step().expect("filter thunar");
        assert_eq!(rt.state().widget.state().visible_match_indices().len(), 1);
        assert_eq!(
            rt.state()
                .widget
                .state()
                .selected_entry(&rt.state().snapshots.desktop_entries)
                .map(|e| e.name.as_str()),
            Some("Thunar")
        );
        assert!(rt.state().widget.state().measured_text_w > 0.0);
        assert!(rt.state().widget.state().input_box_width(1920.0) >= w_before);

        rt.enqueue(HarnessMsg::ApplySetting(SettingValue::Step(2)));
        rt.step().expect("step max slots");
        assert_eq!(rt.state().widget.state().max_slots, 7);

        let mut doc = TomlDoc::new();
        rt.state().widget.write_config(&mut doc);
        assert_eq!(doc.get_i64("bar", "drun_max_slots"), Some(7));

        rt.enqueue(HarnessMsg::Widget(DrunMsg::Key(key_ev(Key::Escape, None))));
        rt.step().expect("close drun");
        assert!(!rt.state().widget.state().is_open());
    }
}
