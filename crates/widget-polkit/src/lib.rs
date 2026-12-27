//! Modular PolicyKit1 authentication agent widget.

pub mod state;
mod view;

use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::secret::zeroize_string;
use sina_core::sounds::SoundCue;
use sina_core::widget::{HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{PolkitChallenge, PolkitUiState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PolkitHover {
    #[default]
    None,
    Identity,
    DetailsToggle,
    ToggleEcho,
    Cancel,
    Submit,
}

#[derive(Debug, Clone)]
pub enum PolkitMsg {
    AgentEvent(Box<PolkitAgentEvent>),
    Key(KeyEvent),
    Ime(ImeEvent),
    Submit,
    Cancel,
    CycleIdentity,
    ToggleEcho,
    ToggleDetails,
    MarqueeTick,
    Hover(PolkitHover),
    Leave(PolkitHover),
}

#[derive(Debug, Default)]
pub struct PolkitWidget {
    state: PolkitUiState,
    hovered: PolkitHover,
}

impl PolkitWidget {
    #[must_use]
    pub const fn state(&self) -> &PolkitUiState {
        &self.state
    }

    fn handle_agent_event(
        &mut self,
        ev: PolkitAgentEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, PolkitMsg>,
    ) {
        match ev {
            PolkitAgentEvent::Ready => {
                self.state.agent_ready = true;
                self.state.agent_error = None;
            }
            PolkitAgentEvent::BeginAuthentication(req) => {
                ctx.close_other_overlays(Self::ID);
                self.state.push_request(*req);
                ctx.play_sound(SoundCue::MenuPopup);
            }
            PolkitAgentEvent::CancelAuthentication { cookie } => {
                if self.state.finish_cookie(&cookie) {
                    self.hovered = PolkitHover::None;
                    ctx.play_sound(SoundCue::DialogCancel);
                }
            }
            PolkitAgentEvent::HelperPrompt {
                cookie,
                prompt,
                echo,
            } => {
                if let Some(ch) = self.state.active.as_mut()
                    && ch.request.cookie == cookie
                {
                    let cleaned = prompt.trim().trim_end_matches(':').trim();
                    if !cleaned.is_empty() {
                        ch.prompt_label = cleaned.to_owned();
                    }
                    ch.echo = echo;
                    ch.in_flight = false;
                    ch.waiting_for_prompt = true;
                    ch.clear_input();
                    ch.remeasure_cursor(&env.fonts.ui, ctx.bridge_mut());
                }
            }
            PolkitAgentEvent::HelperInfo { cookie, message } => {
                if let Some(ch) = self.state.active.as_mut()
                    && ch.request.cookie == cookie
                {
                    ch.info_message = Some(message);
                }
            }
            PolkitAgentEvent::HelperError { cookie, message } => {
                if let Some(ch) = self.state.active.as_mut()
                    && ch.request.cookie == cookie
                {
                    ch.error_message = Some(message);
                    ch.in_flight = false;
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
            PolkitAgentEvent::AttemptFailed { cookie } => {
                if let Some(ch) = self.state.active.as_mut()
                    && ch.request.cookie == cookie
                {
                    ch.in_flight = false;
                    ch.waiting_for_prompt = false;
                    ch.clear_input();
                    ch.error_message = Some(String::from("Authentication failed. Try again."));
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
            PolkitAgentEvent::Completed { cookie, authorized } => {
                if self.state.finish_cookie(&cookie) {
                    self.hovered = PolkitHover::None;
                    let cue = if authorized {
                        SoundCue::ToggleOn
                    } else {
                        SoundCue::DialogCancel
                    };
                    ctx.play_sound(cue);
                }
            }
            PolkitAgentEvent::Error(err) => {
                self.state.agent_error = Some(err);
            }
            _ => {}
        }
    }

    fn handle_submit(&mut self, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        let Some(ch) = self.state.active.as_mut() else {
            return;
        };
        if ch.in_flight {
            return;
        }
        let cookie = ch.request.cookie.clone();
        let user = ch.target_username();
        let mut secret = ch.input.text().to_owned();
        let waiting = ch.waiting_for_prompt;

        // Clear and zeroize password immediately from UI state before spawning helper.
        ch.clear_input();
        ch.error_message = None;
        ch.info_message = Some(String::from("Authenticating..."));
        ch.in_flight = true;
        ch.waiting_for_prompt = false;

        let res = match ctx.bridge().dbus() {
            Ok(dbus) => {
                let polkit = dbus.polkit();
                if waiting {
                    polkit.submit_response(&cookie, secret)
                } else {
                    polkit.authenticate(&cookie, user, secret)
                }
            }
            Err(err) => {
                zeroize_string(&mut secret);
                Err(err)
            }
        };

        if let Err(err) = res
            && let Some(ch) = self.state.active.as_mut()
            && ch.request.cookie == cookie
        {
            ch.in_flight = false;
            ch.info_message = None;
            ch.error_message = Some(err.to_string());
            ctx.play_sound(SoundCue::DialogError);
        }
    }

    fn handle_cancel(&mut self, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        let Some(cookie) = self.state.active.as_ref().map(|c| c.request.cookie.clone()) else {
            return;
        };
        if let Ok(dbus) = ctx.bridge().dbus() {
            // Best-effort cancellation notification to polkitd; local UI state is dismissed regardless.
            let _ = dbus.polkit().cancel(&cookie);
        }
        self.state.finish_cookie(&cookie);
        self.hovered = PolkitHover::None;
        ctx.play_sound(SoundCue::DialogCancel);
    }

    fn handle_key(&mut self, ev: KeyEvent, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        if !self.state.is_open() {
            return;
        }
        if ev.key == Key::Tab {
            self.handle_cycle_identity(ctx);
            return;
        }
        let outcome = match self.state.active.as_mut() {
            Some(ch) if !ch.in_flight => ch.input.handle_key(&ev),
            Some(_) if ev.key == Key::Escape => TextInputOutcome::Cancelled,
            _ => return,
        };
        match outcome {
            TextInputOutcome::Cancelled => self.handle_cancel(ctx),
            TextInputOutcome::Submitted => self.handle_submit(ctx),
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                if let Some(ch) = self.state.active.as_mut() {
                    ch.error_message = None;
                    ch.remeasure_cursor(&env.fonts.ui, ctx.bridge_mut());
                }
            }
            TextInputOutcome::Unchanged => {}
        }
    }

    fn handle_ime(&mut self, ev: ImeEvent, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        let Some(ch) = self.state.active.as_mut() else {
            return;
        };
        if ch.in_flight {
            return;
        }
        let outcome = ch.input.handle_ime(&ev);
        if outcome.needs_redraw() {
            ch.error_message = None;
            ch.remeasure_cursor(&env.fonts.ui, ctx.bridge_mut());
        }
    }

    fn handle_cycle_identity(&mut self, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        if let Some(ch) = self.state.active.as_mut()
            && ch.request.identities.len() > 1
            && !ch.in_flight
        {
            ch.cycle_identity();
            ctx.play_sound(SoundCue::TabChanged);
        }
    }

    fn handle_toggle_echo(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        if let Some(ch) = self.state.active.as_mut() {
            ch.show_password = !ch.show_password;
            ch.remeasure_cursor(&env.fonts.ui, ctx.bridge_mut());
            ctx.play_sound(SoundCue::TabChanged);
        }
    }

    fn handle_toggle_details(&mut self, ctx: &mut WidgetCtx<'_, PolkitMsg>) {
        if let Some(ch) = self.state.active.as_mut() {
            ch.details_expanded = !ch.details_expanded;
            ctx.play_sound(SoundCue::TabChanged);
        }
    }
}

impl Widget for PolkitWidget {
    type Msg = PolkitMsg;

    const ID: &'static str = "polkit";

    fn init(_doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self::default()
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            PolkitMsg::AgentEvent(ev) => self.handle_agent_event(*ev, env, ctx),
            PolkitMsg::Key(ev) => self.handle_key(ev, env, ctx),
            PolkitMsg::Ime(ev) => self.handle_ime(ev, env, ctx),
            PolkitMsg::Submit => self.handle_submit(ctx),
            PolkitMsg::Cancel => self.handle_cancel(ctx),
            PolkitMsg::CycleIdentity => self.handle_cycle_identity(ctx),
            PolkitMsg::ToggleEcho => self.handle_toggle_echo(env, ctx),
            PolkitMsg::ToggleDetails => self.handle_toggle_details(ctx),
            PolkitMsg::MarqueeTick => {
                self.state.marquee_tick = self.state.marquee_tick.wrapping_add(1);
            }
            PolkitMsg::Hover(h) => self.hovered = h,
            PolkitMsg::Leave(h) => {
                if self.hovered == h {
                    self.hovered = PolkitHover::None;
                }
            }
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::new()
            .when(env.startup_hydrated && !cfg!(test), |s| {
                s.with(Dbus::polkit_agent(|ev| PolkitMsg::AgentEvent(Box::new(ev))))
            })
            .when(self.state.is_open(), |s| {
                s.with(Timer::every(
                    "polkit-marquee",
                    Duration::from_millis(200),
                    PolkitMsg::MarqueeTick,
                ))
            })
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.state.is_visible()
            && let Some(surface) = view::build_polkit_dialog_surface(&self.state, self.hovered, env)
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

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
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

    struct HarnessState {
        widget: PolkitWidget,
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
        type Message = PolkitMsg;

        fn init(_ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
            Ok(HarnessState {
                widget: PolkitWidget::default(),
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
            let env = make_env(&state.fonts, &state.snapshots, &state.pins, &empty_cache);
            let mut bridge = TestBridge(ctx);
            let mut wctx = WidgetCtx::new(
                &mut bridge,
                &mut state.sounds,
                false,
                &mut state.icons,
                &mut state.cache,
            );
            state.widget.update(msg, &env, &mut wctx);
            state.actions.extend(wctx.into_parts().1);
            Ok(())
        }

        fn view(state: &Self::State) -> Surfaces<Self::Message> {
            let env = make_env(&state.fonts, &state.snapshots, &state.pins, &state.cache);
            state.widget.surfaces(&env)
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
    fn polkit_dialog_redacts_debug_handles_dbus_error_retry_and_queue() {
        let mut rt = test_rt();
        let req1 = PolkitAuthRequest {
            cookie: String::from("cookie-1"),
            action_id: String::from("org.freedesktop.policykit.exec"),
            message: String::from("Authentication is required to run as administrator"),
            icon_name: String::from("dialog-password"),
            details: HashMap::from([(String::from("program"), String::from("/usr/bin/gparted"))]),
            identities: vec![
                PolkitIdentity::unix_user(1000, Some(String::from("sina"))),
                PolkitIdentity::unix_user(0, Some(String::from("root"))),
            ],
        };
        let req2 = PolkitAuthRequest {
            cookie: String::from("cookie-2"),
            action_id: String::from("org.freedesktop.udisks2.filesystem-mount"),
            message: String::from("Mount internal disk"),
            icon_name: String::new(),
            details: HashMap::new(),
            identities: vec![PolkitIdentity::unix_user(1000, Some(String::from("sina")))],
        };

        rt.enqueue(PolkitMsg::AgentEvent(Box::new(PolkitAgentEvent::Ready)));
        rt.enqueue(PolkitMsg::AgentEvent(Box::new(
            PolkitAgentEvent::BeginAuthentication(Box::new(req1)),
        )));
        rt.enqueue(PolkitMsg::AgentEvent(Box::new(
            PolkitAgentEvent::BeginAuthentication(Box::new(req2)),
        )));
        rt.step().expect("open polkit");

        assert!(rt.state().widget.state().agent_ready);
        assert!(rt.state().widget.state().is_visible());
        assert_eq!(rt.state().widget.state().queue.len(), 1);
        assert!(rt.rendered_buffer("screen-polkit-dialog").is_some());
        assert!(
            rt.state().actions.iter().any(|a| matches!(
                a,
                HostAction::CloseOtherOverlays {
                    keep: PolkitWidget::ID
                }
            )),
            "BeginAuthentication must close other overlays"
        );

        let initial_idx = rt
            .state()
            .widget
            .state()
            .active
            .as_ref()
            .expect("active challenge")
            .selected_identity_idx;

        rt.enqueue(PolkitMsg::Key(KeyEvent {
            key: Key::Tab,
            modifiers: Modifiers::empty(),
            repeat: false,
            utf8: None,
        }));
        rt.enqueue(PolkitMsg::ToggleDetails);
        rt.enqueue(PolkitMsg::ToggleEcho);
        for ch in "s3cr3t".chars() {
            rt.enqueue(PolkitMsg::Key(KeyEvent {
                key: Key::from_keysym(ch as u32),
                modifiers: Modifiers::empty(),
                repeat: false,
                utf8: Some(ch.to_string().into()),
            }));
        }
        rt.step().expect("type secret");

        let ch = rt
            .state()
            .widget
            .state()
            .active
            .as_ref()
            .expect("active challenge");
        assert_ne!(ch.selected_identity_idx, initial_idx);
        assert!(ch.details_expanded);
        assert!(ch.show_password);
        assert_eq!(ch.input.text(), "s3cr3t");
        let dbg_str = format!("{ch:?}");
        assert!(
            !dbg_str.contains("s3cr3t") && dbg_str.contains("<redacted>"),
            "PolkitChallenge Debug must redact password input"
        );

        // Submit without D-Bus must immediately clear input, clear in_flight & info_message,
        // display the D-Bus error, and play DialogError instead of hanging on "Authenticating...".
        rt.enqueue(PolkitMsg::Submit);
        rt.step().expect("submit without dbus");
        let ch = rt
            .state()
            .widget
            .state()
            .active
            .as_ref()
            .expect("active challenge");
        assert!(ch.input.text().is_empty());
        assert!(!ch.in_flight);
        assert!(ch.info_message.is_none());
        assert!(ch.error_message.is_some());
        assert!(
            rt.state()
                .sounds
                .played_cues
                .contains(&SoundCue::DialogError)
        );

        // AttemptFailed & HelperPrompt transitions.
        rt.enqueue(PolkitMsg::AgentEvent(Box::new(
            PolkitAgentEvent::AttemptFailed {
                cookie: String::from("cookie-1"),
            },
        )));
        rt.enqueue(PolkitMsg::AgentEvent(Box::new(
            PolkitAgentEvent::HelperPrompt {
                cookie: String::from("cookie-1"),
                prompt: String::from("OTP Code:"),
                echo: true,
            },
        )));
        rt.step().expect("helper prompt");
        let ch = rt
            .state()
            .widget
            .state()
            .active
            .as_ref()
            .expect("active challenge");
        assert_eq!(ch.prompt_label, "OTP Code");
        assert!(ch.echo);
        assert!(ch.waiting_for_prompt);

        // Completed promotes queued cookie-2; Cancel dismisses modal cleanly.
        rt.enqueue(PolkitMsg::AgentEvent(Box::new(
            PolkitAgentEvent::Completed {
                cookie: String::from("cookie-1"),
                authorized: true,
            },
        )));
        rt.step().expect("promote queued");
        assert_eq!(
            rt.state()
                .widget
                .state()
                .active
                .as_ref()
                .expect("promoted")
                .request
                .cookie,
            "cookie-2"
        );
        assert!(rt.state().widget.state().queue.is_empty());

        rt.enqueue(PolkitMsg::Cancel);
        rt.step().expect("cancel polkit");
        assert!(!rt.state().widget.state().is_open());
        assert!(rt.rendered_buffer("screen-polkit-dialog").is_none());
    }
}
