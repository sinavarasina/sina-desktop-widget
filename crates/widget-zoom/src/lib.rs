//! Modular animated Screen Magnifier widget (Snapshot + Hyprland Live compositor zoom).

pub mod state;
mod view;

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::layout::Viewport;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    SettingControl, SettingEntry, SettingValue, SettingsSection, ToolboxEntry,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{ActiveToolBadge, IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, RuntimeBridge, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{
    CAPTURE_SETTLE_DELAY, DEADZONE_HALF_FRAC, DEFAULT_ZOOM, DEFAULT_ZOOM_PCT,
    LIVE_ZOOM_SETTLE_DELAY, MAX_ZOOM, MIN_ZOOM, ZOOM_STEP_FACTOR, ZoomAdvanceResult, ZoomHudHover,
    ZoomMode, ZoomPhase, ZoomState, clamp_camera,
};

/// Persistent `[tools]` configuration owned by [`ZoomWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoomConfig {
    pub zoom_default_pct: u16,
    pub zoom_default_mode: ZoomMode,
    pub zoom_crisp_pixels: bool,
}

impl Default for ZoomConfig {
    fn default() -> Self {
        Self {
            zoom_default_pct: DEFAULT_ZOOM_PCT,
            zoom_default_mode: ZoomMode::Snapshot,
            zoom_crisp_pixels: false,
        }
    }
}

impl ZoomConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let def = Self::default();
        let zoom_default_pct = doc
            .get_i64_or_legacy("tools", "zoom_default_pct", "general", "zoom_default_pct")
            .map_or(def.zoom_default_pct, |n| n.clamp(150, 500) as u16);
        let zoom_default_mode = doc
            .get_str("tools", "zoom_default_mode")
            .and_then(ZoomMode::parse)
            .unwrap_or(def.zoom_default_mode);
        let zoom_crisp_pixels = doc
            .get_bool("tools", "zoom_crisp_pixels")
            .unwrap_or(def.zoom_crisp_pixels);
        Self {
            zoom_default_pct,
            zoom_default_mode,
            zoom_crisp_pixels,
        }
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_int(
            "tools",
            "zoom_default_pct",
            i64::from(self.zoom_default_pct.clamp(150, 500)),
        );
        doc.set_str(
            "tools",
            "zoom_default_mode",
            self.zoom_default_mode.as_str(),
        );
        doc.set_bool("tools", "zoom_crisp_pixels", self.zoom_crisp_pixels);
    }

    #[must_use]
    pub fn default_zoom_factor(&self) -> f32 {
        (f32::from(self.zoom_default_pct) / 100.0).clamp(1.5, 5.0)
    }
}

/// Local MVU messages handled by [`ZoomWidget`].
#[derive(Clone)]
pub enum ZoomMsg {
    CaptureNow {
        seq: u64,
    },
    Captured {
        seq: u64,
        frame: Arc<std::result::Result<ScreencopyFrame, String>>,
    },
    Close,
    PointerDown(PointerEvent),
    PointerMove(PointerEvent),
    PointerUp,
    Scroll(ScrollEvent),
    Key(KeyEvent),
    Step(i32),
    Reset,
    ToggleFilter,
    ToggleLive,
    Recapture,
    HudHover(bool),
    Hover(ZoomHudHover),
    Leave(ZoomHudHover),
}

impl fmt::Debug for ZoomMsg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CaptureNow { seq } => f.debug_struct("CaptureNow").field("seq", seq).finish(),
            Self::Captured { seq, frame } => f
                .debug_struct("Captured")
                .field("seq", seq)
                .field("ok", &frame.is_ok())
                .finish(),
            Self::Close => f.write_str("Close"),
            Self::PointerDown(ev) => f.debug_tuple("PointerDown").field(ev).finish(),
            Self::PointerMove(ev) => f.debug_tuple("PointerMove").field(ev).finish(),
            Self::PointerUp => f.write_str("PointerUp"),
            Self::Scroll(sc) => f.debug_tuple("Scroll").field(sc).finish(),
            Self::Key(ev) => f.debug_tuple("Key").field(ev).finish(),
            Self::Step(d) => f.debug_tuple("Step").field(d).finish(),
            Self::Reset => f.write_str("Reset"),
            Self::ToggleFilter => f.write_str("ToggleFilter"),
            Self::ToggleLive => f.write_str("ToggleLive"),
            Self::Recapture => f.write_str("Recapture"),
            Self::HudHover(v) => f.debug_tuple("HudHover").field(v).finish(),
            Self::Hover(h) => f.debug_tuple("Hover").field(h).finish(),
            Self::Leave(h) => f.debug_tuple("Leave").field(h).finish(),
        }
    }
}

/// Modular screen magnifier widget implementing [`Widget`].
#[derive(Debug)]
pub struct ZoomWidget {
    pub state: ZoomState,
    pub config: ZoomConfig,
    hover: ZoomHudHover,
    live_badge_tenths: Option<u32>,
    /// Timestamp when Hyprland `cursor:zoom_factor` was last reset from a zoomed Live session,
    /// so Snapshot captures wait for Hyprland's `zoomFactor` animation to return to exact 1:1.
    last_live_reset_at: Option<Instant>,
}

impl Default for ZoomWidget {
    fn default() -> Self {
        Self {
            state: ZoomState::default(),
            config: ZoomConfig::default(),
            hover: ZoomHudHover::None,
            live_badge_tenths: None,
            last_live_reset_at: None,
        }
    }
}

impl ZoomWidget {
    #[must_use]
    pub const fn hover(&self) -> ZoomHudHover {
        self.hover
    }

    fn clear_live_badge(&mut self, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if self.live_badge_tenths.take().is_some() {
            ctx.emit_action(HostAction::UpdateActiveToolBadge(None));
        }
    }

    fn emit_live_badge(&mut self, factor: f32, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        let clamped = factor.max(MIN_ZOOM);
        let tenths = (clamped * 10.0).round() as u32;
        if self.live_badge_tenths != Some(tenths) {
            self.live_badge_tenths = Some(tenths);
            ctx.emit_action(HostAction::UpdateActiveToolBadge(Some(
                ActiveToolBadge::LiveZoom { factor: clamped },
            )));
        }
    }

    fn open_snapshot(
        &mut self,
        wait_for_compositor_settle: bool,
        restore: Option<(f32, f32, f32)>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, ZoomMsg>,
    ) {
        if self.state.is_live() {
            let was_zoomed = self.state.live_last_pushed_zoom > MIN_ZOOM + 0.01
                || self.state.zoom > MIN_ZOOM + 0.01;
            reset_hyprland_live_zoom(ctx.bridge());
            if was_zoomed {
                self.last_live_reset_at = Some(Instant::now());
            }
            self.clear_live_badge(ctx);
        }
        ctx.close_other_screen_tools(Self::ID);

        if let Some(old_asset) = self.state.snapshot.take() {
            ctx.bridge_mut().unload_image(old_asset);
        }

        let (fx, fy) = resolve_initial_cursor_focus(env.viewport, ctx.bridge());
        self.state.default_zoom = self.config.default_zoom_factor();
        let seq = self.state.begin_capture(
            env.viewport.bar_width,
            env.viewport.screen_height,
            fx,
            fy,
            restore,
        );

        let mut settle_delay = if wait_for_compositor_settle {
            CAPTURE_SETTLE_DELAY
        } else {
            Duration::ZERO
        };
        if let Some(reset_at) = self.last_live_reset_at {
            let elapsed = reset_at.elapsed();
            if elapsed < LIVE_ZOOM_SETTLE_DELAY {
                settle_delay = settle_delay.max(LIVE_ZOOM_SETTLE_DELAY - elapsed);
            } else {
                self.last_live_reset_at = None;
            }
        }

        if !settle_delay.is_zero() {
            ctx.after(settle_delay, ZoomMsg::CaptureNow { seq });
        } else {
            dispatch_screencopy(seq, ctx);
        }
    }

    fn open_live(&mut self, target_zoom: f32, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        // Live compositor zoom renders only a small non-exclusive HUD pill and coexists with
        // bar popups, Annotate, Color Picker, and Screenshot.
        if let Ok(hc) = ctx.bridge().hyprland() {
            // Best-effort Hyprland compositor keywords; compositor may be absent in headless tests.
            let _ = hc.keyword("cursor:zoom_detached_camera", "true");
            // Best-effort Hyprland compositor keyword.
            let _ = hc.keyword("cursor:zoom_rigid", "false");
            // Best-effort Hyprland compositor keyword.
            let _ = hc.keyword(
                "cursor:zoom_disable_aa",
                if self.state.crisp_pixels {
                    "true"
                } else {
                    "false"
                },
            );
        }

        if let Some(old_asset) = self.state.begin_live(
            env.viewport.bar_width,
            env.viewport.screen_height,
            target_zoom,
            Instant::now(),
        ) {
            ctx.bridge_mut().unload_image(old_asset);
        }
        self.emit_live_badge(self.state.target_zoom, ctx);
        ctx.play_sound(SoundCue::ToggleOn);
    }

    fn handle_toggle_live(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if !self.state.is_open_or_capturing() {
            self.state.default_zoom = self.config.default_zoom_factor();
            self.open_live(self.state.default_zoom, env, ctx);
            return;
        }
        if !self.state.is_active() {
            return;
        }
        match self.state.mode {
            ZoomMode::Snapshot => {
                let target = if self.state.target_zoom > MIN_ZOOM + 0.05 {
                    self.state.target_zoom
                } else {
                    self.state.default_zoom
                };
                self.open_live(target, env, ctx);
            }
            ZoomMode::Live => {
                let saved_zoom = self.state.target_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
                let (fx, fy) = resolve_initial_cursor_focus(env.viewport, ctx.bridge());
                self.open_snapshot(true, Some((saved_zoom, fx, fy)), env, ctx);
                ctx.play_sound(SoundCue::ToggleOff);
            }
        }
    }

    fn handle_captured(
        &mut self,
        seq: u64,
        frame: &Arc<std::result::Result<ScreencopyFrame, String>>,
        ctx: &mut WidgetCtx<'_, ZoomMsg>,
    ) {
        if self.state.phase != ZoomPhase::Capturing || self.state.capture_seq != seq {
            return;
        }
        match frame.as_ref() {
            Ok(sc) => {
                match ctx.bridge_mut().load_raw_image(
                    sc.width,
                    sc.height,
                    sc.stride as usize,
                    sc.raw_pixel_format(),
                    sc.as_rgba_bytes(),
                ) {
                    Ok(asset) => {
                        let is_restore = self.state.pending_restore_zoom.is_some();
                        if let Some(prev) = self.state.finish_capture(seq, asset, Instant::now()) {
                            ctx.bridge_mut().unload_image(prev);
                        }
                        if !is_restore {
                            ctx.play_sound(SoundCue::MenuPopup);
                        }
                    }
                    Err(err) => {
                        self.state.fail_capture(seq, err.to_string());
                        ctx.play_sound(SoundCue::DialogError);
                    }
                }
            }
            Err(err) => {
                self.state.fail_capture(seq, err.clone());
                ctx.play_sound(SoundCue::DialogError);
            }
        }
    }

    fn handle_close(&mut self, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if !self.state.is_open_or_capturing() {
            return;
        }
        let was_active = self.state.is_active();
        let was_live = self.state.is_live();
        self.hover = ZoomHudHover::None;
        self.state.begin_close(Instant::now());
        if !self.state.should_mount_surface() {
            if was_live {
                reset_hyprland_live_zoom(ctx.bridge());
                self.clear_live_badge(ctx);
            }
            if let Some(asset) = self.state.close_immediate() {
                ctx.bridge_mut().unload_image(asset);
            }
        }
        if was_active {
            ctx.play_sound(SoundCue::MenuPopdown);
        }
    }

    fn force_close_and_reclaim(&mut self, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if self.state.is_live() {
            let was_zoomed = self.state.live_last_pushed_zoom > MIN_ZOOM + 0.01
                || self.state.zoom > MIN_ZOOM + 0.01;
            reset_hyprland_live_zoom(ctx.bridge());
            if was_zoomed {
                self.last_live_reset_at = Some(Instant::now());
            }
        }
        self.clear_live_badge(ctx);
        self.hover = ZoomHudHover::None;
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
    }

    fn handle_step(&mut self, delta: i32, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if !self.state.is_open_or_capturing() {
            if delta > 0 {
                if self.config.zoom_default_mode == ZoomMode::Live {
                    self.state.default_zoom = self.config.default_zoom_factor();
                    self.open_live(self.state.default_zoom, env, ctx);
                } else {
                    self.open_snapshot(env.has_open_bar_popup, None, env, ctx);
                }
            }
            return;
        }
        if self.state.is_active() {
            self.state.step_zoom(delta, None, Instant::now());
        }
    }

    fn handle_reset(&mut self, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if self.state.is_active() {
            self.state.reset_view(Instant::now());
            ctx.play_sound(SoundCue::TabChanged);
        }
    }

    fn handle_toggle_filter(&mut self, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if self.state.is_active() {
            self.state.crisp_pixels = !self.state.crisp_pixels;
            if self.state.mode == ZoomMode::Live
                && let Ok(hc) = ctx.bridge().hyprland()
            {
                // Best-effort Hyprland compositor keyword update.
                let _ = hc.keyword(
                    "cursor:zoom_disable_aa",
                    if self.state.crisp_pixels {
                        "true"
                    } else {
                        "false"
                    },
                );
            }
            ctx.play_sound(if self.state.crisp_pixels {
                SoundCue::ToggleOn
            } else {
                SoundCue::ToggleOff
            });
        }
    }

    fn handle_recapture(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if !self.state.is_active() || self.state.mode != ZoomMode::Snapshot {
            return;
        }
        let restore = Some((
            self.state.target_zoom,
            self.state.target_cam_x,
            self.state.target_cam_y,
        ));
        self.open_snapshot(true, restore, env, ctx);
        ctx.play_sound(SoundCue::TabChanged);
    }

    fn handle_key(&mut self, ev: KeyEvent, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
        if !self.state.is_active() {
            return;
        }

        match ev.key {
            Key::Escape => {
                self.handle_close(ctx);
                return;
            }
            Key::Left => {
                self.pan_by_key(-120.0, 0.0);
                return;
            }
            Key::Right => {
                self.pan_by_key(120.0, 0.0);
                return;
            }
            Key::Up => {
                self.pan_by_key(0.0, -120.0);
                return;
            }
            Key::Down => {
                self.pan_by_key(0.0, 120.0);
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
            Some('q') => self.handle_close(ctx),
            Some('+' | '=') => self.state.step_zoom(1, None, Instant::now()),
            Some('-' | '_') => self.state.step_zoom(-1, None, Instant::now()),
            Some('0' | ' ') => self.handle_reset(ctx),
            Some('p') => self.handle_toggle_filter(ctx),
            Some('l') => self.handle_toggle_live(env, ctx),
            Some('r') => self.handle_recapture(env, ctx),
            _ => {}
        }
    }

    fn pan_by_key(&mut self, dx_screen: f32, dy_screen: f32) {
        if self.state.mode != ZoomMode::Snapshot {
            return;
        }
        let inv = 1.0 / self.state.zoom.max(MIN_ZOOM);
        let (nx, ny) = clamp_camera(
            self.state.target_cam_x + dx_screen * inv,
            self.state.target_cam_y + dy_screen * inv,
            self.state.target_zoom,
            self.state.viewport_w,
            self.state.viewport_h,
        );
        self.state.target_cam_x = nx;
        self.state.target_cam_y = ny;
        self.state.last_tick.get_or_insert_with(Instant::now);
    }
}

impl Widget for ZoomWidget {
    type Msg = ZoomMsg;

    const ID: &'static str = "zoom";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = ZoomConfig::from_doc(doc);
        let state = ZoomState {
            default_zoom: config.default_zoom_factor(),
            crisp_pixels: config.zoom_crisp_pixels,
            ..ZoomState::default()
        };
        Self {
            state,
            config,
            hover: ZoomHudHover::None,
            live_badge_tenths: None,
            last_live_reset_at: None,
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            ZoomMsg::CaptureNow { seq } => {
                if self.state.phase == ZoomPhase::Capturing && self.state.capture_seq == seq {
                    dispatch_screencopy(seq, ctx);
                }
            }
            ZoomMsg::Captured { seq, frame } => self.handle_captured(seq, &frame, ctx),
            ZoomMsg::Close => self.handle_close(ctx),
            ZoomMsg::PointerDown(ev) => {
                if !self.state.is_active() || self.state.mode != ZoomMode::Snapshot {
                    return;
                }
                match ev.button {
                    Some(MouseButton::Left) => {
                        self.state
                            .begin_drag(ev.position.x.get(), ev.position.y.get());
                    }
                    Some(MouseButton::Right) => self.handle_close(ctx),
                    Some(MouseButton::Middle) => self.handle_reset(ctx),
                    _ => {}
                }
            }
            ZoomMsg::PointerMove(ev) => {
                if self.state.is_active() && self.state.mode == ZoomMode::Snapshot {
                    self.state.on_pointer_move(
                        ev.position.x.get(),
                        ev.position.y.get(),
                        Instant::now(),
                    );
                }
            }
            ZoomMsg::PointerUp => self.state.end_drag(),
            ZoomMsg::Scroll(sc) => {
                if !self.state.is_active() {
                    return;
                }
                let dir = scroll_direction_y(sc);
                if dir != 0 {
                    let step = if dir < 0 { 1 } else { -1 };
                    self.state.step_zoom(
                        step,
                        Some((sc.position.x.get(), sc.position.y.get())),
                        Instant::now(),
                    );
                }
            }
            ZoomMsg::Key(ev) => self.handle_key(ev, env, ctx),
            ZoomMsg::Step(delta) => self.handle_step(delta, env, ctx),
            ZoomMsg::Reset => self.handle_reset(ctx),
            ZoomMsg::ToggleFilter => self.handle_toggle_filter(ctx),
            ZoomMsg::ToggleLive => self.handle_toggle_live(env, ctx),
            ZoomMsg::Recapture => self.handle_recapture(env, ctx),
            ZoomMsg::HudHover(over) => self.state.pointer_over_hud = over,
            ZoomMsg::Hover(target) => self.hover = target,
            ZoomMsg::Leave(target) => {
                if self.hover == target {
                    self.hover = ZoomHudHover::None;
                }
            }
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, AppEvent::ActiveToolBadgeClicked) && self.state.is_live() {
            self.handle_close(ctx);
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(target, "zoom" | "magnifier" | "mag") {
            return false;
        }
        let arg = args.trim().to_ascii_lowercase();
        match arg.as_str() {
            "in" | "+" => {
                self.handle_step(1, env, ctx);
                return true;
            }
            "out" | "-" => {
                self.handle_step(-1, env, ctx);
                return true;
            }
            "reset" | "center" => {
                self.handle_reset(ctx);
                return true;
            }
            "live" => {
                self.handle_toggle_live(env, ctx);
                return true;
            }
            _ => {}
        }

        let is_open = self.state.is_open_or_capturing() && !self.state.is_closing();
        let next = resolve_next(is_open, action);
        if next && !is_open {
            self.state.default_zoom = self.config.default_zoom_factor();
            if arg != "snapshot" && self.config.zoom_default_mode == ZoomMode::Live {
                self.open_live(self.state.default_zoom, env, ctx);
            } else {
                let wait_settle =
                    arg == "settle" || env.has_open_bar_popup || self.state.should_mount_surface();
                self.open_snapshot(wait_settle, None, env, ctx);
            }
        } else if !next && self.state.is_open_or_capturing() {
            self.handle_close(ctx);
        }
        true
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if !self.state.should_mount_surface() {
            return Surfaces::none();
        }
        Surfaces::new().maybe_surface(view::build_zoom_surface(&self.state, self.hover, env))
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if !self.state.is_animating() {
            return;
        }
        let res = self.state.advance(now);
        if let Some(old_snapshot) = res.unloaded_snapshot {
            ctx.bridge_mut().unload_image(old_snapshot);
        }
        if let Some(live_z) = res.live_zoom_update {
            if let Ok(hc) = ctx.bridge().hyprland() {
                // Best-effort Hyprland compositor zoom_factor update.
                let _ = hc.keyword("cursor:zoom_factor", &format!("{live_z:.3}"));
                if res.live_finished {
                    // Best-effort Hyprland compositor AA reset on exit.
                    let _ = hc.keyword("cursor:zoom_disable_aa", "false");
                }
            }
            if res.live_finished {
                self.last_live_reset_at = Some(now);
                self.clear_live_badge(ctx);
            } else {
                self.emit_live_badge(live_z, ctx);
            }
        } else if res.live_finished {
            reset_hyprland_live_zoom(ctx.bridge());
            self.last_live_reset_at = Some(now);
            self.clear_live_badge(ctx);
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_open_or_capturing()
    }

    fn is_opaque_fullscreen(&self) -> bool {
        self.state.should_mount_surface() && !self.state.is_live()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.state.is_open_or_capturing() {
            self.force_close_and_reclaim(ctx);
        }
    }

    fn close_if_conflicting(
        &mut self,
        requester: Option<&str>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match requester {
            // Explicit `close all` always exits zoom.
            None => self.close_overlay(env, ctx),
            // Screenshot, Color Picker, Polkit, and Force-Kill coexist with active Zoom.
            Some("screenshot" | "color_picker" | "polkit" | "force_kill") => {}
            // Bar popups and launchers preserve Live HUD zoom; only close opaque Snapshot zoom.
            Some(_) => {
                if !self.state.is_live() {
                    self.close_overlay(env, ctx);
                }
            }
        }
    }

    fn close_screen_tool(
        &mut self,
        requester: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match requester {
            // Screenshot and Color Picker can capture/sample while Zoom is active.
            "screenshot" | "color_picker" => {}
            // Annotate coexists with Live Zoom; only Snapshot Zoom conflicts with fullscreen draw.
            "annotate" => {
                if !self.state.is_live() {
                    self.close_overlay(env, ctx);
                }
            }
            _ => self.close_overlay(env, ctx),
        }
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            ZoomMsg::PointerMove(_) | ZoomMsg::Hover(_) | ZoomMsg::Leave(_) | ZoomMsg::HudHover(_)
        )
    }

    fn toolbox_entry(&self) -> Option<ToolboxEntry> {
        Some(ToolboxEntry {
            id: "zoom",
            ipc_target: "zoom",
            icon: "\u{f00e}",
            label: "Magnifier",
            accent: PaletteRole::Accent,
        })
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Tools,
                "Magnifier",
                "tools.zoom_default_pct",
                "Default Zoom",
                SettingControl::Stepper {
                    value: i64::from(self.config.zoom_default_pct),
                    min: 150,
                    max: 500,
                    step: 20,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Magnifier",
                "tools.zoom_default_mode",
                "Default Mode",
                SettingControl::Dropdown {
                    selected: self.config.zoom_default_mode.index(),
                    options: vec![
                        ZoomMode::Snapshot.label().to_owned(),
                        ZoomMode::Live.label().to_owned(),
                    ],
                },
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Magnifier",
                "tools.zoom_crisp_pixels",
                "Crisp Pixels (Nearest)",
                SettingControl::Toggle(self.config.zoom_crisp_pixels),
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
            ("tools.zoom_default_pct", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.zoom_default_pct);
                let next = (cur + delta * 20).clamp(150, 500) as u16;
                if next != self.config.zoom_default_pct {
                    self.config.zoom_default_pct = next;
                    self.state.default_zoom = self.config.default_zoom_factor();
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("tools.zoom_default_mode", SettingValue::SelectIndex(idx)) => {
                let next = ZoomMode::from_index(*idx);
                if next != self.config.zoom_default_mode {
                    self.config.zoom_default_mode = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("tools.zoom_crisp_pixels", SettingValue::Toggle) => {
                self.config.zoom_crisp_pixels = !self.config.zoom_crisp_pixels;
                self.state.crisp_pixels = self.config.zoom_crisp_pixels;
                if self.state.is_live()
                    && let Ok(hc) = ctx.bridge().hyprland()
                {
                    // Best-effort Hyprland compositor AA update while live zoom is running.
                    let _ = hc.keyword(
                        "cursor:zoom_disable_aa",
                        if self.state.crisp_pixels {
                            "true"
                        } else {
                            "false"
                        },
                    );
                }
                ctx.save_config();
                ctx.play_sound(if self.config.zoom_crisp_pixels {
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
        self.config = ZoomConfig::from_doc(doc);
        self.state.default_zoom = self.config.default_zoom_factor();
        self.state.crisp_pixels = self.config.zoom_crisp_pixels;
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = ZoomConfig::default();
        self.state.default_zoom = self.config.default_zoom_factor();
        self.state.crisp_pixels = self.config.zoom_crisp_pixels;
    }
}

fn dispatch_screencopy(seq: u64, ctx: &mut WidgetCtx<'_, ZoomMsg>) {
    ctx.capture_screen(
        ScreencopyTarget::Output(Output::Primary),
        ScreencopyOptions::new(),
        move |res| ZoomMsg::Captured {
            seq,
            frame: Arc::new(res.map_err(|e| e.to_string())),
        },
    );
}

fn reset_hyprland_live_zoom(bridge: &dyn RuntimeBridge) {
    if let Ok(hc) = bridge.hyprland() {
        // Best-effort Hyprland zoom reset; compositor may be absent in headless tests.
        let _ = hc.keyword("cursor:zoom_factor", "1.0");
        // Best-effort Hyprland AA reset.
        let _ = hc.keyword("cursor:zoom_disable_aa", "false");
    }
}

fn resolve_initial_cursor_focus(viewport: Viewport, bridge: &dyn RuntimeBridge) -> (f32, f32) {
    let w = viewport.bar_width.max(320.0);
    let h = viewport.screen_height.max(240.0);
    let (ox, oy) = bridge.outputs().first().map_or((0.0, 0.0), |o| {
        (o.logical_position.x.get(), o.logical_position.y.get())
    });
    if let Ok(hc) = bridge.hyprland()
        && let Ok(pos) = hc.cursor_pos()
    {
        return (
            (pos.x as f32 - ox).clamp(0.0, w),
            (pos.y as f32 - oy).clamp(0.0, h),
        );
    }
    (w * 0.5, h * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn zoom_config_supports_legacy_general_fallback_and_round_trip() {
        let mut legacy = TomlDoc::new();
        legacy.set_int("general", "zoom_default_pct", 320);
        let cfg = ZoomConfig::from_doc(&legacy);
        assert_eq!(cfg.zoom_default_pct, 320);
        assert_eq!(cfg.zoom_default_mode, ZoomMode::Snapshot);
        assert!(!cfg.zoom_crisp_pixels);

        let mut modern = TomlDoc::new();
        modern.set_int("tools", "zoom_default_pct", 999);
        modern.set_str("tools", "zoom_default_mode", "live");
        modern.set_bool("tools", "zoom_crisp_pixels", true);
        let cfg2 = ZoomConfig::from_doc(&modern);
        assert_eq!(cfg2.zoom_default_pct, 500);
        assert_eq!(cfg2.zoom_default_mode, ZoomMode::Live);
        assert!(cfg2.zoom_crisp_pixels);

        let mut out = TomlDoc::new();
        cfg2.write_to_doc(&mut out);
        assert_eq!(ZoomConfig::from_doc(&out), cfg2);
    }

    #[test]
    fn live_zoom_animates_to_target_and_closes_cleanly() {
        let mut st = ZoomState::default();
        let mut now = Instant::now();
        let prev = st.begin_live(1920.0, 1080.0, DEFAULT_ZOOM, now);
        assert!(prev.is_none());
        assert!(st.is_live());
        assert!(st.should_mount_surface());

        for _ in 0..60 {
            now += Duration::from_millis(16);
            let _ = st.advance(now);
        }
        assert!((st.zoom - DEFAULT_ZOOM).abs() < 0.05);

        st.begin_close(now);
        assert!(st.is_closing());
        let mut finished = false;
        for _ in 0..60 {
            now += Duration::from_millis(16);
            let res = st.advance(now);
            if res.live_finished {
                finished = true;
                break;
            }
        }
        assert!(finished);
        assert_eq!(st.phase, ZoomPhase::Closed);
        assert!(!st.should_mount_surface());
    }

    #[test]
    fn deadzone_edge_pan_stays_still_in_center_and_glides_at_edges() {
        let mut st = ZoomState {
            mode: ZoomMode::Snapshot,
            phase: ZoomPhase::Active,
            viewport_w: 1920.0,
            viewport_h: 1080.0,
            zoom: DEFAULT_ZOOM,
            target_zoom: DEFAULT_ZOOM,
            cam_x: 960.0,
            cam_y: 540.0,
            target_cam_x: 960.0,
            target_cam_y: 540.0,
            ..ZoomState::default()
        };
        let now = Instant::now();

        st.on_pointer_move(960.0, 540.0, now);
        assert!(st.edge_pan_velocity().is_none());

        st.on_pointer_move(1880.0, 540.0, now);
        let vel = st.edge_pan_velocity().expect("outer right edge glides");
        assert!(vel.0 > 0.0);
        assert!(vel.1.abs() <= f32::EPSILON);

        // Hovering HUD pauses edge follow.
        st.pointer_over_hud = true;
        assert!(st.edge_pan_velocity().is_none());
    }
}
