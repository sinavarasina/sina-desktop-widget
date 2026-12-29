//! Hyprland ScreenCast / Share Picker (`--share-picker`) compatible with
//! `xdg-desktop-portal-hyprland` (`screencopy:custom_picker_binary`).

pub mod bridge;
pub mod host;
pub mod preview;
pub mod protocol;
pub mod state;
pub mod view;

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sina_core::config::{RendererMode, TomlDoc};
use sina_core::palette::{ColorPaletteId, ColorSchemePreference, ThemePalette, set_theme_is_light};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, DEFAULT_FONT_MONO, DEFAULT_FONT_UI, ThemeFonts};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::prelude::*;

pub use bridge::SHARE_PICKER_IPC_PREFIX;
use host::SharePickerHost;
pub use state::{PickerHover, PickerMsg, PickerTab, SharePickerState};

/// Messages handled by [`SharePickerWidget`].
#[derive(Debug, Clone)]
pub enum SharePickerMsg {
    Picker(PickerMsg),
    MarqueeTick,
    TogglePopup { anchor_x: Option<f32> },
}

/// Daemon-hosted Hyprland XDPH share picker widget.
#[derive(Debug, Default)]
pub struct SharePickerWidget {
    pub host: SharePickerHost,
}

impl SharePickerWidget {
    fn sync_status(&self, ctx: &mut WidgetCtx<'_, SharePickerMsg>) {
        ctx.emit_action(HostAction::UpdateSharePickerStatus {
            active: self.host.is_active(),
            popup_open: self.host.is_popup_open(),
        });
    }
}

impl Widget for SharePickerWidget {
    type Msg = SharePickerMsg;

    const ID: &'static str = "share_picker";

    fn init(_doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self::default()
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            SharePickerMsg::Picker(pmsg) => {
                if let Some(confirmed) = self.host.handle_msg(pmsg, ctx) {
                    ctx.play_sound(if confirmed {
                        SoundCue::ToggleOn
                    } else {
                        SoundCue::DialogCancel
                    });
                }
                self.sync_status(ctx);
            }
            SharePickerMsg::MarqueeTick => {
                if let Some(s) = self.host.session.as_mut() {
                    s.marquee_tick = s.marquee_tick.wrapping_add(1);
                }
            }
            SharePickerMsg::TogglePopup { anchor_x } => {
                if self.host.is_active() {
                    if !self.host.is_popup_open() {
                        ctx.close_other_overlays(Self::ID);
                    }
                    let opened = self.host.toggle_popup(anchor_x, ctx);
                    ctx.play_sound(if opened {
                        SoundCue::MenuPopup
                    } else {
                        SoundCue::MenuPopdown
                    });
                    self.sync_status(ctx);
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
        if let AppEvent::SharePickerRequestFile(path) = ev
            && let Some(req) = bridge::read_request_file(path)
        {
            ctx.close_other_overlays(Self::ID);
            let right_margin =
                BarHoverTarget::PrivacyStatus.right_margin_hint(env.clock_alt, env.tray_count);
            let anchor_x = (env.viewport.bar_width - right_margin - 24.0).max(8.0);
            self.host.begin_request(req, anchor_x, ctx);
            ctx.play_sound(SoundCue::MenuPopup);
            self.sync_status(ctx);
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::Hyprland(
            HyprlandEvent::WorkspaceV2 { .. }
            | HyprlandEvent::ActiveWindow { .. }
            | HyprlandEvent::OpenWindow { .. }
            | HyprlandEvent::CloseWindow { .. }
            | HyprlandEvent::MoveWindowV2 { .. }
            | HyprlandEvent::FocusedMonitorV2 { .. },
        ) = ev
            && self.host.is_popup_open()
            && !self.host.is_selecting_region()
            && let Some(s) = self.host.session.as_mut()
        {
            s.request_async_hyprland_refresh(ctx);
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        let live_stream = if env.startup_hydrated
            && self.host.is_popup_open()
            && !self.host.is_selecting_region()
        {
            self.host
                .session
                .as_ref()
                .and_then(SharePickerState::stream_subscription)
                .map(|sub| sub.map(SharePickerMsg::Picker))
        } else {
            None
        };

        Subscriptions::new()
            .when(
                env.startup_hydrated && self.host.is_active() && !self.host.is_selecting_region(),
                |s| {
                    s.with(ForeignToplevel::subscribe(|snap| {
                        SharePickerMsg::Picker(PickerMsg::ToplevelsUpdated(snap))
                    }))
                },
            )
            .when(env.startup_hydrated && self.host.is_popup_open(), |s| {
                s.with(Timer::every(
                    "share-picker-marquee",
                    Duration::from_millis(220),
                    SharePickerMsg::MarqueeTick,
                ))
            })
            .when(
                env.startup_hydrated
                    && self.host.is_popup_open()
                    && !self.host.is_selecting_region(),
                |s| {
                    s.with(Timer::every(
                        "share-picker-auto-refresh",
                        Duration::from_secs(1),
                        SharePickerMsg::Picker(PickerMsg::AutoRefreshTick),
                    ))
                },
            )
            .when_some(live_stream, |s, sub| s.with(sub))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        let surface = if self.host.is_selecting_region() {
            view::build_daemon_region_surface(&self.host, env)
        } else if self.host.is_popup_visible() {
            view::build_daemon_popup_surface(&self.host, env)
        } else {
            None
        };
        Surfaces::new().maybe_surface(surface)
    }

    fn is_animating(&self) -> bool {
        self.host.is_animating_popup()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.host.advance_popup_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.host.is_popup_open() || self.host.is_selecting_region()
    }

    fn is_opaque_fullscreen(&self) -> bool {
        self.host.is_selecting_region()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        // Hide only — never cancel a pending XDPH share request when switching popups.
        self.host.hide_popup();
        self.sync_status(ctx);
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            SharePickerMsg::MarqueeTick
                | SharePickerMsg::Picker(
                    PickerMsg::RegionPointerMove(_)
                        | PickerMsg::Hover(_)
                        | PickerMsg::Leave(_)
                        | PickerMsg::ListScroll(_)
                        | PickerMsg::StreamEvent { .. }
                        | PickerMsg::AutoRefreshTick
                        | PickerMsg::HyprlandRefreshDone { .. }
                )
        )
    }
}

/// Runs the Hyprland share picker and writes `[SELECTION]...` to stdout (with NO trailing `\n`,
/// matching `hyprland-share-picker` byte-for-byte).
#[expect(
    clippy::print_stdout,
    reason = "XDPH custom_picker_binary protocol requires writing raw [SELECTION] to stdout"
)]
#[expect(
    clippy::print_stderr,
    reason = "standalone CLI entrypoint reports fatal startup errors to stderr"
)]
#[expect(
    clippy::exit,
    reason = "standalone CLI entrypoint exits with status 1 on unrecoverable startup error"
)]
pub fn run_standalone(args: &[String]) {
    let allow_token = args.iter().any(|a| a == "--allow-token" || a == "-r");

    if let Some(daemon_outcome) = bridge::try_delegate_to_daemon(allow_token) {
        if let Some(selection) = daemon_outcome {
            print!("{selection}");
            // Best-effort flush before process exit.
            let _ = std::io::stdout().flush();
        }
        return;
    }

    let shared_result: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let capture_slot = Arc::clone(&shared_result);

    let startup_doc = TomlDoc::load_from_path(&TomlDoc::default_config_path());
    let color_scheme = startup_doc
        .get_str("theme", "color_scheme")
        .and_then(ColorSchemePreference::parse)
        .unwrap_or_default()
        .resolve(PortalColorScheme::NoPreference);
    let palette = startup_doc
        .get_str("theme", "palette")
        .and_then(ColorPaletteId::parse)
        .unwrap_or_default()
        .palette_for(color_scheme);
    set_theme_is_light(palette.is_light);
    let fonts = ThemeFonts::new(
        startup_doc
            .get_str("bar", "font_ui")
            .unwrap_or(DEFAULT_FONT_UI),
        startup_doc
            .get_str("bar", "font_mono")
            .unwrap_or(DEFAULT_FONT_MONO),
    );
    let configured_renderer = startup_doc
        .get_str("general", "renderer")
        .and_then(RendererMode::parse)
        .unwrap_or_default();
    let renderer_pref = std::env::var("SINA_RENDERER")
        .ok()
        .and_then(|v| RendererMode::parse(&v))
        .unwrap_or(configured_renderer)
        .to_preference();

    INIT_OPTIONS.with(|cell| {
        *cell.borrow_mut() = Some(StandaloneInit {
            allow_token,
            out_slot: capture_slot,
            palette,
            fonts,
        });
    });

    if let Err(err) = App::new()
        .name("sina-share-picker")
        .renderer(renderer_pref)
        .memory(MemoryConfig::low_memory())
        .run::<SharePickerApp>()
    {
        eprintln!("[XDPH_PICKER_ERROR] {err}");
        std::process::exit(1);
    }

    if let Some(selection) = shared_result.lock().ok().and_then(|mut guard| guard.take()) {
        print!("{selection}");
        // Best-effort flush before process exit.
        let _ = std::io::stdout().flush();
    }
}

struct StandaloneInit {
    allow_token: bool,
    out_slot: Arc<Mutex<Option<String>>>,
    palette: &'static ThemePalette,
    fonts: ThemeFonts,
}

std::thread_local! {
    static INIT_OPTIONS: std::cell::RefCell<Option<StandaloneInit>> =
        const { std::cell::RefCell::new(None) };
}

#[derive(Debug)]
struct StandaloneState {
    picker: SharePickerState,
    palette: &'static ThemePalette,
    fonts: ThemeFonts,
}

#[derive(Debug)]
struct SharePickerApp;

impl Application for SharePickerApp {
    type State = StandaloneState;
    type Message = PickerMsg;

    fn init(ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
        let opts = INIT_OPTIONS
            .with(|cell| cell.borrow_mut().take())
            .unwrap_or_else(|| StandaloneInit {
                allow_token: false,
                out_slot: Arc::new(Mutex::new(None)),
                palette: ColorPaletteId::default().palette(),
                fonts: ThemeFonts::default(),
            });
        Ok(StandaloneState {
            picker: SharePickerState::init_from_env(opts.allow_token, opts.out_slot, ctx),
            palette: opts.palette,
            fonts: opts.fonts,
        })
    }

    fn update(
        state: &mut Self::State,
        msg: Self::Message,
        ctx: &mut EffectCtx<'_, Self::Message>,
    ) -> Result<()> {
        state.picker.update(msg, ctx, true);
        Ok(())
    }

    fn view(state: &Self::State) -> Surfaces<Self::Message> {
        view::build_standalone_picker_surfaces(&state.picker, state.palette, &state.fonts)
    }

    fn subscriptions(state: &Self::State) -> Subscriptions<Self::Message> {
        let live_stream = if !state.picker.selecting_region {
            state.picker.stream_subscription()
        } else {
            None
        };
        Subscriptions::new()
            .when(!state.picker.selecting_region, |s| {
                s.with(ForeignToplevel::subscribe(PickerMsg::ToplevelsUpdated))
                    .with(Timer::every(
                        "share-picker-auto-refresh",
                        Duration::from_secs(1),
                        PickerMsg::AutoRefreshTick,
                    ))
            })
            .when_some(live_stream, |s, sub| s.with(sub))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use sina_core::palette::ColorPaletteId;
    use sina_core::types::ThemeFonts;
    use waywi::app::HeadlessRuntime;
    use waywi::capabilities::{Capabilities, Capability};
    use waywi::geometry::{LogicalSize, Point, ScaleFactor};
    use waywi::prelude::*;

    use super::state::{PickerMsg, PickerTab, SharePickerState};
    use super::view;

    struct TestPickerApp;

    impl Application for TestPickerApp {
        type State = SharePickerState;
        type Message = PickerMsg;

        fn init(ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
            let out = TEST_OUT.with(|c| c.borrow().clone());
            Ok(SharePickerState::init_with_raw_lists(
                true,
                "4:DP-1:0:0:1920:1080;",
                "42[HC>]firefox[HT>]Docs — Firefox[HE>]18000006[HA>]",
                "101[HN>]1:1[HM>]4:DP-1[HE>]102[HN>]4:code[HM>]4:DP-1[HE>]",
                out,
                ctx,
            ))
        }

        fn update(
            state: &mut Self::State,
            msg: Self::Message,
            ctx: &mut EffectCtx<'_, Self::Message>,
        ) -> Result<()> {
            state.update(msg, ctx, true);
            Ok(())
        }

        fn view(state: &Self::State) -> Surfaces<Self::Message> {
            let fonts = ThemeFonts::default();
            view::build_standalone_picker_surfaces(
                state,
                ColorPaletteId::CatppuccinMocha.palette(),
                &fonts,
            )
        }

        fn subscriptions(state: &Self::State) -> Subscriptions<Self::Message> {
            Subscriptions::new().when_some(state.stream_subscription(), |s, sub| s.with(sub))
        }
    }

    std::thread_local! {
        static TEST_OUT: std::cell::RefCell<Arc<Mutex<Option<String>>>> =
            std::cell::RefCell::new(Arc::new(Mutex::new(None)));
    }

    #[test]
    fn share_picker_renders_all_four_tabs_and_emits_xdph_selection() {
        let out = Arc::new(Mutex::new(None));
        TEST_OUT.with(|c| *c.borrow_mut() = Arc::clone(&out));

        let mut caps = Capabilities::new();
        caps.set(Capability::LayerShell, true);
        caps.set(Capability::Screencopy, true);
        caps.set(Capability::ToplevelScreencopy, true);
        let outputs = vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("DP-1")),
            description: Some(String::from("Xiaomi Monitor (DP-1)")),
            make: String::new(),
            model: String::new(),
            logical_position: Point::ZERO,
            logical_size: LogicalSize::new(px(1920.0), px(1080.0)),
            physical_size_mm: (600, 340),
            scale_factor: ScaleFactor::ONE,
            refresh_mhz: 144_000,
            transform: waywi::display::OutputTransform::Normal,
        }];

        let mut rt = HeadlessRuntime::<TestPickerApp>::new(caps, outputs).unwrap();
        rt.step().unwrap();

        assert_eq!(rt.state().monitors[0].name, "DP-1");
        assert_eq!(rt.state().workspaces[0].name, "1");
        assert_eq!(rt.state().workspaces[1].name, "code");

        for tab in PickerTab::ALL {
            rt.enqueue(PickerMsg::SelectTab(tab));
            rt.step().unwrap();
            let buf = rt
                .rendered_buffer("sina-share-picker")
                .expect("share picker surface renders");
            assert!(buf.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        }

        rt.enqueue(PickerMsg::SelectTab(PickerTab::Workspaces));
        rt.enqueue(PickerMsg::SelectIndex(1));
        rt.enqueue(PickerMsg::ToggleRemember);
        rt.enqueue(PickerMsg::Confirm);
        rt.step().unwrap();

        let emitted = out.lock().unwrap().clone();
        assert_eq!(emitted.as_deref(), Some("[SELECTION]r/workspace-id:102"));
    }

    #[test]
    fn share_picker_live_stream_updates_in_place_refreshes_and_unsubscribes_for_region_drag() {
        use super::preview::PreviewContent;

        let out = Arc::new(Mutex::new(None));
        TEST_OUT.with(|c| *c.borrow_mut() = Arc::clone(&out));

        let mut caps = Capabilities::new();
        caps.set(Capability::LayerShell, true);
        caps.set(Capability::Screencopy, true);
        caps.set(Capability::ToplevelScreencopy, true);
        let outputs = vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("DP-1")),
            description: Some(String::from("Primary Monitor (DP-1)")),
            make: String::new(),
            model: String::new(),
            logical_position: Point::ZERO,
            logical_size: LogicalSize::new(px(1920.0), px(1080.0)),
            physical_size_mm: (600, 340),
            scale_factor: ScaleFactor::ONE,
            refresh_mhz: 144_000,
            transform: waywi::display::OutputTransform::Normal,
        }];

        let mut rt = HeadlessRuntime::<TestPickerApp>::new(caps, outputs).unwrap();
        rt.step().unwrap();

        let streams = rt.active_capture_streams();
        assert_eq!(streams.len(), 1);
        assert_eq!(
            streams[0].1,
            ScreencopyTarget::Output(Output::Named(String::from("DP-1")))
        );

        let stream_key = ("share-picker-live", String::from("mon:DP-1"), 0u64);
        let pixels_1 = [40, 120, 220, 255].repeat(4 * 4);
        let asset_1 = rt
            .push_capture_stream_pixels(
                stream_key.clone(),
                4,
                4,
                RawPixelFormat::Rgba8Premultiplied,
                &pixels_1,
                Vec::new(),
            )
            .unwrap()
            .expect("live frame asset created");
        rt.step().unwrap();

        match rt.state().current_preview() {
            PreviewContent::LiveImage {
                asset,
                width,
                height,
                ..
            } => {
                assert_eq!(asset, asset_1);
                assert_eq!((width, height), (4, 4));
            }
            other => panic!("expected LiveImage preview, got {other:?}"),
        }

        // Second frame updates the same dynamic ImageAsset handle in place.
        let pixels_2 = [220, 80, 40, 255].repeat(4 * 4);
        let asset_2 = rt
            .push_capture_stream_pixels(
                stream_key.clone(),
                4,
                4,
                RawPixelFormat::Rgba8Premultiplied,
                &pixels_2,
                Vec::new(),
            )
            .unwrap()
            .expect("live frame asset updated");
        rt.step().unwrap();
        assert_eq!(asset_1.id, asset_2.id);

        // Refresh bumps generation and rejects stale events from generation 0.
        rt.enqueue(PickerMsg::RefreshPreview);
        rt.step().unwrap();
        assert_eq!(rt.state().stream_gen, 1);
        assert!(rt.state().live_preview.is_none());
        rt.enqueue(PickerMsg::StreamEvent {
            cache_key: String::from("mon:DP-1"),
            generation: 0,
            event: CaptureStreamEvent::Stopped,
        });
        rt.step().unwrap();
        assert!(rt.state().failed_stream_keys.is_empty());

        // Entering region selection captures the frozen drag background and immediately
        // unsubscribes the live capture stream; cancelling restores the live stream.
        rt.set_synthetic_screencopy(Some(ScreencopyFrame::from_rgba(
            4,
            4,
            CaptureAlpha::Opaque,
            [10, 20, 30, 255].repeat(4 * 4),
        )));
        rt.enqueue(PickerMsg::StartRegionSelect);
        rt.step().unwrap();
        assert!(rt.state().selecting_region);
        assert!(rt.state().region_bg_asset.is_some());
        assert!(rt.active_capture_streams().is_empty());

        rt.enqueue(PickerMsg::RegionCancel);
        rt.step().unwrap();
        assert!(!rt.state().selecting_region);
        assert!(rt.state().region_bg_asset.is_none());
        assert_eq!(rt.active_capture_streams().len(), 1);
    }

    #[test]
    fn share_picker_inactive_workspace_falls_back_across_multiple_window_candidates() {
        use waywi::wayland_ext::{
            ForeignToplevelId, ForeignToplevelInfo, ForeignToplevelSnapshot, ForeignToplevelState,
        };

        let out = Arc::new(Mutex::new(None));
        TEST_OUT.with(|c| *c.borrow_mut() = Arc::clone(&out));

        let mut caps = Capabilities::new();
        caps.set(Capability::LayerShell, true);
        caps.set(Capability::Screencopy, true);
        caps.set(Capability::ToplevelScreencopy, true);
        let outputs = vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("DP-1")),
            description: Some(String::from("Primary Monitor (DP-1)")),
            make: String::new(),
            model: String::new(),
            logical_position: Point::ZERO,
            logical_size: LogicalSize::new(px(1920.0), px(1080.0)),
            physical_size_mm: (600, 340),
            scale_factor: ScaleFactor::ONE,
            refresh_mhz: 144_000,
            transform: waywi::display::OutputTransform::Normal,
        }];

        let mut rt = HeadlessRuntime::<TestPickerApp>::new(caps, outputs).unwrap();
        rt.step().unwrap();

        // Populate two mapped Hyprland windows on inactive workspace "code" (largest first).
        let clients = vec![
            ClientInfo {
                address: String::from("0xaaa1"),
                class: String::from("code"),
                title: String::from("Editor"),
                mapped: true,
                size: (1200, 900),
                workspace: HyprlandWorkspaceRef {
                    id: 4,
                    name: String::from("code"),
                    ..HyprlandWorkspaceRef::default()
                },
                ..ClientInfo::default()
            },
            ClientInfo {
                address: String::from("0xbbb2"),
                class: String::from("foot"),
                title: String::from("Terminal"),
                mapped: true,
                size: (600, 400),
                workspace: HyprlandWorkspaceRef {
                    id: 4,
                    name: String::from("code"),
                    ..HyprlandWorkspaceRef::default()
                },
                ..ClientInfo::default()
            },
        ];
        rt.enqueue(PickerMsg::HyprlandRefreshDone {
            clients,
            workspaces: Vec::new(),
        });
        rt.enqueue(PickerMsg::ToplevelsUpdated(ForeignToplevelSnapshot {
            can_control: true,
            toplevels: vec![
                ForeignToplevelInfo {
                    id: ForeignToplevelId(1),
                    identifier: Some(String::from("aaa1")),
                    title: String::from("Editor"),
                    app_id: String::from("code"),
                    state: ForeignToplevelState::empty(),
                    outputs: Vec::new(),
                    parent: None,
                    can_control: true,
                },
                ForeignToplevelInfo {
                    id: ForeignToplevelId(2),
                    identifier: Some(String::from("bbb2")),
                    title: String::from("Terminal"),
                    app_id: String::from("foot"),
                    state: ForeignToplevelState::empty(),
                    outputs: Vec::new(),
                    parent: None,
                    can_control: true,
                },
            ],
        }));
        rt.enqueue(PickerMsg::SelectTab(PickerTab::Workspaces));
        rt.enqueue(PickerMsg::SelectIndex(1));
        rt.step().unwrap();

        // Picks the largest window ("0xaaa1") first.
        let spec1 = rt
            .state()
            .active_stream_spec()
            .expect("first candidate active");
        assert!(spec1.cache_key.contains("0xaaa1"));

        // If the first candidate stream stops/fails, automatically advances to the second window.
        rt.enqueue(PickerMsg::StreamEvent {
            cache_key: spec1.cache_key.clone(),
            generation: spec1.generation,
            event: CaptureStreamEvent::Stopped,
        });
        rt.step().unwrap();

        let spec2 = rt
            .state()
            .active_stream_spec()
            .expect("fallback candidate active");
        assert!(spec2.cache_key.contains("0xbbb2"));
        assert_ne!(spec1.cache_key, spec2.cache_key);
    }
}
