//! Modular native WayWi `screencopy` Screenshot widget (Area / Window / Full + preview card).

pub mod state;
mod view;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::layout::Viewport;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    SettingControl, SettingEntry, SettingValue, SettingsSection, ToolboxEntry,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{IpcAction, resolve_next};
use sina_core::widget::{HostEnv, RuntimeBridge, Widget, WidgetCtx};
use waywi::compositor::hyprland::HyprlandClient;
use waywi::desktop::spawn_detached;
use waywi::prelude::*;
use waywi::system::LocalDateTime;

pub use state::{
    CAPTURE_SETTLE_DELAY, DEFAULT_PREVIEW_SECS, PreviewInit, ScreenshotCommitOutcome,
    ScreenshotHover, ScreenshotMode, ScreenshotPhase, ScreenshotPreview, ScreenshotStart,
    ScreenshotState, WindowTarget, crop_and_encode_png, crop_encode_and_save_screenshot,
    default_screenshot_path, resolve_screenshot_path,
};

/// Persistent `[tools]` configuration owned by [`ScreenshotWidget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotConfig {
    pub screenshot_dir: String,
    pub screenshot_copy_default: bool,
    pub screenshot_save_default: bool,
    /// Auto-dismiss timeout in seconds (`0` = disabled, or `2..=15`, default `5`).
    pub screenshot_preview_secs: u8,
}

impl Default for ScreenshotConfig {
    fn default() -> Self {
        Self {
            screenshot_dir: String::new(),
            screenshot_copy_default: true,
            screenshot_save_default: true,
            screenshot_preview_secs: DEFAULT_PREVIEW_SECS,
        }
    }
}

impl ScreenshotConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let def = Self::default();
        let screenshot_dir = doc
            .get_str("tools", "screenshot_dir")
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        let screenshot_copy_default = doc
            .get_bool_or_legacy(
                "tools",
                "screenshot_copy_default",
                "general",
                "screenshot_copy_default",
            )
            .unwrap_or(def.screenshot_copy_default);
        let screenshot_save_default = doc
            .get_bool_or_legacy(
                "tools",
                "screenshot_save_default",
                "general",
                "screenshot_save_default",
            )
            .unwrap_or(def.screenshot_save_default);
        let screenshot_preview_secs = doc
            .get_i64("tools", "screenshot_preview_secs")
            .map_or(def.screenshot_preview_secs, normalize_preview_secs);
        Self {
            screenshot_dir,
            screenshot_copy_default,
            screenshot_save_default,
            screenshot_preview_secs,
        }
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_str("tools", "screenshot_dir", &self.screenshot_dir);
        doc.set_bool(
            "tools",
            "screenshot_copy_default",
            self.screenshot_copy_default,
        );
        doc.set_bool(
            "tools",
            "screenshot_save_default",
            self.screenshot_save_default,
        );
        doc.set_int(
            "tools",
            "screenshot_preview_secs",
            i64::from(normalize_preview_secs(i64::from(
                self.screenshot_preview_secs,
            ))),
        );
    }
}

#[must_use]
fn normalize_preview_secs(raw: i64) -> u8 {
    if raw <= 0 { 0 } else { raw.clamp(2, 15) as u8 }
}

/// Local MVU messages handled by [`ScreenshotWidget`].
#[derive(Clone)]
pub enum ScreenshotMsg {
    CaptureNow {
        seq: u64,
    },
    Captured {
        seq: u64,
        frame: Arc<std::result::Result<ScreencopyFrame, String>>,
    },
    WindowsLoaded {
        seq: u64,
        windows: Arc<Vec<WindowTarget>>,
    },
    Committed {
        seq: u64,
        copy: bool,
        outcome: Arc<std::result::Result<ScreenshotCommitOutcome, String>>,
    },
    SetMode(ScreenshotMode),
    ToggleCopy,
    ToggleSave,
    PointerDown(PointerEvent),
    PointerMove(PointerEvent),
    PointerUp(PointerEvent),
    Key(KeyEvent),
    Close,
    PreviewOpen,
    PreviewCopy,
    PreviewFolder,
    PreviewDelete,
    PreviewDismiss,
    PreviewHover(bool),
    PreviewTimeout(u64),
    Hover(ScreenshotHover),
    Leave(ScreenshotHover),
    /// Deferred thumbnail unload after the shell has applied `HostAction::UnpinAsset`.
    ReleaseThumb(ImageAsset),
}

impl fmt::Debug for ScreenshotMsg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CaptureNow { seq } => f.debug_struct("CaptureNow").field("seq", seq).finish(),
            Self::Captured { seq, frame } => f
                .debug_struct("Captured")
                .field("seq", seq)
                .field("ok", &frame.is_ok())
                .finish(),
            Self::WindowsLoaded { seq, windows } => f
                .debug_struct("WindowsLoaded")
                .field("seq", seq)
                .field("count", &windows.len())
                .finish(),
            Self::Committed { seq, copy, outcome } => f
                .debug_struct("Committed")
                .field("seq", seq)
                .field("copy", copy)
                .field("ok", &outcome.is_ok())
                .finish(),
            Self::SetMode(m) => f.debug_tuple("SetMode").field(m).finish(),
            Self::ToggleCopy => f.write_str("ToggleCopy"),
            Self::ToggleSave => f.write_str("ToggleSave"),
            Self::PointerDown(ev) => f.debug_tuple("PointerDown").field(ev).finish(),
            Self::PointerMove(ev) => f.debug_tuple("PointerMove").field(ev).finish(),
            Self::PointerUp(ev) => f.debug_tuple("PointerUp").field(ev).finish(),
            Self::Key(ev) => f.debug_tuple("Key").field(ev).finish(),
            Self::Close => f.write_str("Close"),
            Self::PreviewOpen => f.write_str("PreviewOpen"),
            Self::PreviewCopy => f.write_str("PreviewCopy"),
            Self::PreviewFolder => f.write_str("PreviewFolder"),
            Self::PreviewDelete => f.write_str("PreviewDelete"),
            Self::PreviewDismiss => f.write_str("PreviewDismiss"),
            Self::PreviewHover(v) => f.debug_tuple("PreviewHover").field(v).finish(),
            Self::PreviewTimeout(seq) => f.debug_tuple("PreviewTimeout").field(seq).finish(),
            Self::Hover(h) => f.debug_tuple("Hover").field(h).finish(),
            Self::Leave(h) => f.debug_tuple("Leave").field(h).finish(),
            Self::ReleaseThumb(asset) => f.debug_tuple("ReleaseThumb").field(asset).finish(),
        }
    }
}

/// Modular screenshot widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct ScreenshotWidget {
    pub state: ScreenshotState,
    pub config: ScreenshotConfig,
    hover: ScreenshotHover,
}

impl ScreenshotWidget {
    #[must_use]
    pub const fn hover(&self) -> ScreenshotHover {
        self.hover
    }

    /// Unpins `old_thumb` via `HostAction::UnpinAsset` and schedules a zero-delay check to
    /// unload it once the shell has decremented its pin count (protecting shared assets).
    fn release_preview_thumb(old_thumb: ImageAsset, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        ctx.unpin_asset(old_thumb.id);
        ctx.after(Duration::ZERO, ScreenshotMsg::ReleaseThumb(old_thumb));
    }

    fn open(
        &mut self,
        mode: ScreenshotMode,
        auto_commit_full: bool,
        wait_for_compositor_settle: bool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, ScreenshotMsg>,
    ) {
        ctx.close_other_screen_tools(Self::ID);

        if let Some(old_asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(old_asset);
        }
        if let Some(old_thumb) = self.state.clear_preview_immediate() {
            Self::release_preview_thumb(old_thumb, ctx);
        }
        self.hover = ScreenshotHover::None;

        self.state.copy_to_clipboard = self.config.screenshot_copy_default;
        self.state.save_to_file = self.config.screenshot_save_default;
        let (fx, fy) = resolve_initial_cursor_focus(env.viewport, ctx.bridge());
        let seq = self.state.begin_capture(ScreenshotStart {
            viewport_w: env.viewport.bar_width,
            viewport_h: env.viewport.screen_height,
            cursor_x: fx,
            cursor_y: fy,
            mode,
            auto_commit_full,
            windows: Vec::new(),
        });

        // Query Hyprland window geometry asynchronously so opening Screenshot never blocks the UI loop.
        if !auto_commit_full && let Ok(hc) = ctx.bridge().hyprland() {
            let hc = hc.clone();
            let (ox, oy) = ctx.bridge().outputs().first().map_or((0.0, 0.0), |o| {
                (o.logical_position.x.get(), o.logical_position.y.get())
            });
            let w = env.viewport.bar_width.max(320.0);
            let h = env.viewport.screen_height.max(240.0);
            let active_ws_id = env.snapshots.active_ws_id;
            let active_special = env.snapshots.active_special.clone();
            ctx.spawn_blocking(
                move || {
                    query_workspace_windows_blocking(
                        &hc,
                        ox,
                        oy,
                        w,
                        h,
                        active_ws_id,
                        active_special.as_deref(),
                    )
                },
                move |windows| ScreenshotMsg::WindowsLoaded {
                    seq,
                    windows: Arc::new(windows),
                },
            );
        }

        if wait_for_compositor_settle {
            ctx.after(CAPTURE_SETTLE_DELAY, ScreenshotMsg::CaptureNow { seq });
        } else {
            dispatch_screencopy(seq, ctx);
        }
    }

    fn handle_captured(
        &mut self,
        seq: u64,
        frame: &Arc<std::result::Result<ScreencopyFrame, String>>,
        ctx: &mut WidgetCtx<'_, ScreenshotMsg>,
    ) {
        if self.state.phase != ScreenshotPhase::Capturing || self.state.capture_seq != seq {
            return;
        }
        match frame.as_ref() {
            Ok(sc) => {
                if self.state.auto_commit_full {
                    let rect = (0.0, 0.0, self.state.viewport_w, self.state.viewport_h);
                    self.commit_frame(Arc::new(sc.clone()), rect, ctx);
                    return;
                }
                match ctx.bridge_mut().load_raw_image(
                    sc.width,
                    sc.height,
                    sc.stride as usize,
                    sc.raw_pixel_format(),
                    sc.as_rgba_bytes(),
                ) {
                    Ok(asset) => {
                        let frame_arc = Arc::new(sc.clone());
                        if let Some(prev) = self.state.finish_capture(seq, asset, frame_arc) {
                            ctx.bridge_mut().unload_image(prev);
                        }
                        ctx.play_sound(SoundCue::MenuPopup);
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

    fn handle_set_mode(&mut self, mode: ScreenshotMode, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        if !self.state.is_active() {
            return;
        }
        self.state.mode = mode;
        self.state.drag_start = None;
        self.state.drag_current = None;
        if mode == ScreenshotMode::Full {
            self.commit_full(ctx);
        } else {
            ctx.play_sound(SoundCue::TabChanged);
        }
    }

    fn handle_toggle_copy(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        self.state.copy_to_clipboard = !self.state.copy_to_clipboard;
        if !self.state.copy_to_clipboard && !self.state.save_to_file {
            self.state.save_to_file = true;
        }
        ctx.play_sound(if self.state.copy_to_clipboard {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        });
    }

    fn handle_toggle_save(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        self.state.save_to_file = !self.state.save_to_file;
        if !self.state.copy_to_clipboard && !self.state.save_to_file {
            self.state.copy_to_clipboard = true;
        }
        ctx.play_sound(if self.state.save_to_file {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        });
    }

    fn commit_current(
        &mut self,
        rect: (f32, f32, f32, f32),
        ctx: &mut WidgetCtx<'_, ScreenshotMsg>,
    ) {
        let Some(frame) = self.state.frame.as_ref().map(Arc::clone) else {
            return;
        };
        self.commit_frame(frame, rect, ctx);
    }

    fn commit_full(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        if !self.state.is_active() {
            return;
        }
        let rect = (0.0, 0.0, self.state.viewport_w, self.state.viewport_h);
        self.commit_current(rect, ctx);
    }

    fn commit_frame(
        &mut self,
        frame: Arc<ScreencopyFrame>,
        rect: (f32, f32, f32, f32),
        ctx: &mut WidgetCtx<'_, ScreenshotMsg>,
    ) {
        let copy = self.state.copy_to_clipboard;
        let save_path = self
            .state
            .save_to_file
            .then(|| resolve_screenshot_path(&self.config.screenshot_dir, LocalDateTime::now()));
        let vw = self.state.viewport_w;
        let vh = self.state.viewport_h;
        let seq = self.state.next_commit_seq();

        // Unmount and unload the fullscreen overlay immediately so the UI never freezes while
        // PNG encoding, disk I/O, and thumbnail downscaling run on WayWi's background worker.
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
        if !self.hover.is_preview() {
            self.hover = ScreenshotHover::None;
        }

        ctx.spawn_blocking(
            move || crop_encode_and_save_screenshot(&frame, rect, vw, vh, save_path),
            move |res| ScreenshotMsg::Committed {
                seq,
                copy,
                outcome: Arc::new(res),
            },
        );
    }

    fn handle_committed(
        &mut self,
        seq: u64,
        copy: bool,
        outcome: &Arc<std::result::Result<ScreenshotCommitOutcome, String>>,
        ctx: &mut WidgetCtx<'_, ScreenshotMsg>,
    ) {
        if seq != self.state.commit_seq {
            return;
        }
        match outcome.as_ref() {
            Ok(done) => {
                if let Some(ref err) = done.save_error {
                    self.state.last_error = Some(err.clone());
                } else if let Some(ref path) = done.saved_path {
                    self.state.last_saved_path = Some(path.clone());
                }
                if copy {
                    // Best-effort clipboard copy; seat may be unavailable in headless tests.
                    let _ = ctx
                        .bridge_mut()
                        .set_clipboard(vec![(String::from("image/png"), done.png_bytes.clone())]);
                }
                if let Ok(thumb) = ctx.bridge_mut().load_raw_image(
                    done.thumb_w,
                    done.thumb_h,
                    (done.thumb_w as usize) * 4,
                    RawPixelFormat::Rgba8Straight,
                    &done.thumb_rgba,
                ) {
                    ctx.pin_asset(thumb.id);
                    if let Some(old_thumb) = self.state.show_preview(PreviewInit {
                        thumb,
                        width_px: done.width_px,
                        height_px: done.height_px,
                        saved_path: done.saved_path.clone(),
                        png_bytes: done.png_bytes.clone(),
                        copied: copy,
                    }) {
                        Self::release_preview_thumb(old_thumb, ctx);
                    }
                }
                ctx.play_sound(SoundCue::ToggleOn);
            }
            Err(err) => {
                self.state.last_error = Some(err.clone());
                ctx.play_sound(SoundCue::DialogError);
            }
        }
    }

    fn handle_key(&mut self, ev: KeyEvent, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        if !self.state.is_active() {
            return;
        }
        match ev.key {
            Key::Escape => {
                self.handle_close(ctx);
                return;
            }
            Key::Enter => {
                if let Some(rect) = self.state.active_selection_rect() {
                    self.commit_current(rect, ctx);
                } else {
                    self.commit_full(ctx);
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
            Some('q') => self.handle_close(ctx),
            Some('1' | 'a') => self.handle_set_mode(ScreenshotMode::Area, ctx),
            Some('2' | 'w') => self.handle_set_mode(ScreenshotMode::Window, ctx),
            Some('3' | 'f') => self.handle_set_mode(ScreenshotMode::Full, ctx),
            Some('c') => self.handle_toggle_copy(ctx),
            Some('s') => self.handle_toggle_save(ctx),
            _ => {}
        }
    }

    fn handle_close(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        if !self.state.is_open_or_capturing() {
            return;
        }
        let was_active = self.state.is_active();
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
        if !self.hover.is_preview() {
            self.hover = ScreenshotHover::None;
        }
        if was_active {
            ctx.play_sound(SoundCue::MenuPopdown);
        }
    }

    fn handle_preview_open(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        let Some(preview) = self.state.preview.as_ref() else {
            return;
        };
        let target_path = if let Some(ref saved) = preview.saved_path {
            Some(saved.clone())
        } else {
            let tmp = temp_open_image_path("screenshot-preview", "png");
            std::fs::write(&tmp, &preview.png_bytes).ok().map(|()| tmp)
        };
        if let Some(path) = target_path {
            let opened_via_portal = ctx.bridge().dbus().is_ok_and(|dbus| {
                dbus.portal()
                    .open_file_uri(&path, &PortalOpenUriOptions::default())
                    .is_ok()
            });
            if !opened_via_portal {
                // Best-effort xdg-open fallback when XDG Desktop Portal is unavailable.
                let _ = spawn_detached("xdg-open", [path.as_os_str()]);
            }
        }
        self.state.dismiss_preview();
        ctx.play_sound(SoundCue::TabChanged);
    }

    fn handle_preview_folder(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        if let Some(saved) = self
            .state
            .preview
            .as_ref()
            .and_then(|p| p.saved_path.as_deref())
        {
            let opened_natively = ctx.bridge().dbus().is_ok_and(|dbus| {
                dbus.file_manager().show_item_paths(&[saved], "").is_ok()
                    || dbus
                        .portal()
                        .open_directory(saved, &PortalOpenUriOptions::default())
                        .is_ok()
            });
            if !opened_natively && let Some(dir) = saved.parent() {
                // Best-effort xdg-open fallback when D-Bus file manager is unavailable.
                let _ = spawn_detached("xdg-open", [dir.as_os_str()]);
            }
            self.state.dismiss_preview();
            ctx.play_sound(SoundCue::TabChanged);
        }
    }

    fn handle_preview_copy(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        if let Some(preview) = self.state.preview.as_mut() {
            let png_bytes = preview.png_bytes.clone();
            preview.copied = true;
            // Best-effort clipboard copy; seat may be unavailable in headless tests.
            let _ = ctx
                .bridge_mut()
                .set_clipboard(vec![(String::from("image/png"), png_bytes)]);
            ctx.play_sound(SoundCue::ToggleOn);
        }
    }

    fn handle_preview_delete(&mut self, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
        let path = self
            .state
            .preview
            .as_mut()
            .and_then(|p| p.saved_path.take());
        self.state.delete_saved_file(path);
        self.state.dismiss_preview();
        ctx.play_sound(SoundCue::ToggleOff);
    }
}

impl Widget for ScreenshotWidget {
    type Msg = ScreenshotMsg;

    const ID: &'static str = "screenshot";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = ScreenshotConfig::from_doc(doc);
        let state = ScreenshotState {
            copy_to_clipboard: config.screenshot_copy_default,
            save_to_file: config.screenshot_save_default,
            ..ScreenshotState::default()
        };
        Self {
            state,
            config,
            hover: ScreenshotHover::None,
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            ScreenshotMsg::CaptureNow { seq } => {
                if self.state.phase == ScreenshotPhase::Capturing && self.state.capture_seq == seq {
                    dispatch_screencopy(seq, ctx);
                }
            }
            ScreenshotMsg::Captured { seq, frame } => self.handle_captured(seq, &frame, ctx),
            ScreenshotMsg::WindowsLoaded { seq, windows } => {
                if self.state.capture_seq == seq && self.state.is_open_or_capturing() {
                    self.state.windows = (*windows).clone();
                }
            }
            ScreenshotMsg::Committed { seq, copy, outcome } => {
                self.handle_committed(seq, copy, &outcome, ctx);
            }
            ScreenshotMsg::SetMode(mode) => self.handle_set_mode(mode, ctx),
            ScreenshotMsg::ToggleCopy => self.handle_toggle_copy(ctx),
            ScreenshotMsg::ToggleSave => self.handle_toggle_save(ctx),
            ScreenshotMsg::PointerDown(ev) => {
                if !self.state.is_active() {
                    return;
                }
                match ev.button {
                    Some(MouseButton::Right) => self.handle_close(ctx),
                    Some(MouseButton::Left) => {
                        let x = ev.position.x.get().clamp(0.0, self.state.viewport_w);
                        let y = ev.position.y.get().clamp(0.0, self.state.viewport_h);
                        self.state.cursor_pos = (x, y);
                        match self.state.mode {
                            ScreenshotMode::Area => {
                                self.state.drag_start = Some((x, y));
                                self.state.drag_current = Some((x, y));
                            }
                            ScreenshotMode::Window => {
                                if let Some(rect) = self.state.active_selection_rect() {
                                    self.commit_current(rect, ctx);
                                }
                            }
                            ScreenshotMode::Full => self.commit_full(ctx),
                        }
                    }
                    _ => {}
                }
            }
            ScreenshotMsg::PointerMove(ev) => {
                if !self.state.is_active() {
                    return;
                }
                if self.state.mode == ScreenshotMode::Area && self.state.drag_start.is_none() {
                    return;
                }
                let x = ev.position.x.get().clamp(0.0, self.state.viewport_w);
                let y = ev.position.y.get().clamp(0.0, self.state.viewport_h);
                self.state.cursor_pos = (x, y);
                if self.state.drag_start.is_some() {
                    self.state.drag_current = Some((x, y));
                }
            }
            ScreenshotMsg::PointerUp(ev) => {
                if !self.state.is_active()
                    || self.state.mode != ScreenshotMode::Area
                    || self.state.drag_start.is_none()
                {
                    return;
                }
                let x = ev.position.x.get().clamp(0.0, self.state.viewport_w);
                let y = ev.position.y.get().clamp(0.0, self.state.viewport_h);
                self.state.drag_current = Some((x, y));
                if let Some(rect) = self.state.active_selection_rect() {
                    self.commit_current(rect, ctx);
                } else {
                    self.state.drag_start = None;
                    self.state.drag_current = None;
                }
            }
            ScreenshotMsg::Key(ev) => self.handle_key(ev, ctx),
            ScreenshotMsg::Close => self.handle_close(ctx),
            ScreenshotMsg::PreviewOpen => self.handle_preview_open(ctx),
            ScreenshotMsg::PreviewCopy => self.handle_preview_copy(ctx),
            ScreenshotMsg::PreviewFolder => self.handle_preview_folder(ctx),
            ScreenshotMsg::PreviewDelete => self.handle_preview_delete(ctx),
            ScreenshotMsg::PreviewDismiss => {
                if self.state.preview.is_some() {
                    self.state.dismiss_preview();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            ScreenshotMsg::PreviewHover(hovered) => {
                if let Some(p) = self.state.preview.as_mut() {
                    p.hovered = hovered;
                }
            }
            ScreenshotMsg::PreviewTimeout(seq) => {
                if self
                    .state
                    .preview
                    .as_ref()
                    .is_some_and(|p| p.seq == seq && !p.hovered)
                {
                    self.state.dismiss_preview();
                }
            }
            ScreenshotMsg::Hover(target) => self.hover = target,
            ScreenshotMsg::Leave(target) => {
                if self.hover == target {
                    self.hover = ScreenshotHover::None;
                }
            }
            ScreenshotMsg::ReleaseThumb(asset) => {
                if !env.is_asset_pinned(asset.id) {
                    ctx.bridge_mut().unload_image(asset);
                }
            }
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
        if !matches!(target, "screenshot" | "shot" | "ss") {
            return false;
        }

        let mut mode_opt = None;
        let mut explicit_settle = false;
        for token in args.split_whitespace() {
            match token.to_ascii_lowercase().as_str() {
                "area" | "region" => mode_opt = Some(ScreenshotMode::Area),
                "window" | "win" => mode_opt = Some(ScreenshotMode::Window),
                "full" | "screen" | "output" => mode_opt = Some(ScreenshotMode::Full),
                "settle" => explicit_settle = true,
                _ => {}
            }
        }

        let effective_action = if mode_opt.is_some() && action == IpcAction::Toggle {
            IpcAction::Open
        } else {
            action
        };
        let is_open = self.state.is_open_or_capturing();
        let next = resolve_next(is_open, effective_action);
        if next && !is_open {
            let mode = mode_opt.unwrap_or(ScreenshotMode::Area);
            let auto_commit_full = mode_opt == Some(ScreenshotMode::Full);
            let wait_settle = explicit_settle || env.has_open_bar_popup;
            self.open(mode, auto_commit_full, wait_settle, env, ctx);
        } else if !next && is_open {
            self.handle_close(ctx);
        }
        true
    }

    fn subscriptions(&self, _env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        let secs = self.config.screenshot_preview_secs;
        if secs == 0 {
            return Subscriptions::none();
        }
        Subscriptions::new().when_some(self.state.active_preview_timeout_seq(), |s, seq| {
            s.with(Timer::once(
                ("screenshot-preview-timeout", seq),
                Duration::from_secs(u64::from(secs)),
                ScreenshotMsg::PreviewTimeout(seq),
            ))
        })
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        let mut surfaces = Surfaces::new();
        if self.state.should_mount_surface() {
            surfaces = surfaces.maybe_surface(view::build_screenshot_surface(
                &self.state,
                self.hover,
                env,
            ));
        }
        if self.state.has_visible_preview() {
            surfaces = surfaces.maybe_surface(view::build_screenshot_preview_surface(
                &self.state,
                self.hover,
                env,
            ));
        }
        surfaces
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating_preview()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.state.is_animating_preview()
            && let Some(old_thumb) = self.state.advance_preview_animation(now)
        {
            if self.hover.is_preview() {
                self.hover = ScreenshotHover::None;
            }
            Self::release_preview_thumb(old_thumb, ctx);
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_open_or_capturing()
    }

    fn is_opaque_fullscreen(&self) -> bool {
        self.state.should_mount_surface()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
        if !self.hover.is_preview() {
            self.hover = ScreenshotHover::None;
        }
    }

    fn close_screen_tool(
        &mut self,
        _requester: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
        if !self.hover.is_preview() {
            self.hover = ScreenshotHover::None;
        }
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            ScreenshotMsg::PointerMove(_)
                | ScreenshotMsg::Hover(_)
                | ScreenshotMsg::Leave(_)
                | ScreenshotMsg::PreviewHover(_)
                | ScreenshotMsg::ReleaseThumb(_)
        )
    }

    fn toolbox_entry(&self) -> Option<ToolboxEntry> {
        Some(ToolboxEntry {
            id: "screenshot",
            ipc_target: "screenshot",
            icon: "\u{f030}",
            label: "Screenshot",
            accent: PaletteRole::Blue,
        })
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Tools,
                "Screenshot",
                "tools.screenshot_dir",
                "Save Directory",
                SettingControl::TextInput {
                    value: self.config.screenshot_dir.clone(),
                    placeholder: "~/Pictures/Screenshots",
                    error: None,
                },
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Screenshot",
                "tools.screenshot_copy_default",
                "Copy to Clipboard",
                SettingControl::Toggle(self.config.screenshot_copy_default),
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Screenshot",
                "tools.screenshot_save_default",
                "Save to File",
                SettingControl::Toggle(self.config.screenshot_save_default),
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Screenshot",
                "tools.screenshot_preview_secs",
                "Preview Timeout",
                SettingControl::Stepper {
                    value: i64::from(self.config.screenshot_preview_secs),
                    min: 0,
                    max: 15,
                    step: 1,
                    suffix: if self.config.screenshot_preview_secs == 0 {
                        " (off)"
                    } else {
                        "s"
                    },
                },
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
            ("tools.screenshot_dir", SettingValue::ApplyText(raw)) => {
                let next = raw.trim().to_owned();
                if next != self.config.screenshot_dir {
                    self.config.screenshot_dir = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("tools.screenshot_dir", SettingValue::ClearText) => {
                if !self.config.screenshot_dir.is_empty() {
                    self.config.screenshot_dir.clear();
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("tools.screenshot_copy_default", SettingValue::Toggle) => {
                self.config.screenshot_copy_default = !self.config.screenshot_copy_default;
                if !self.config.screenshot_copy_default && !self.config.screenshot_save_default {
                    self.config.screenshot_save_default = true;
                }
                self.state.copy_to_clipboard = self.config.screenshot_copy_default;
                self.state.save_to_file = self.config.screenshot_save_default;
                ctx.save_config();
                ctx.play_sound(if self.config.screenshot_copy_default {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("tools.screenshot_save_default", SettingValue::Toggle) => {
                self.config.screenshot_save_default = !self.config.screenshot_save_default;
                if !self.config.screenshot_copy_default && !self.config.screenshot_save_default {
                    self.config.screenshot_copy_default = true;
                }
                self.state.copy_to_clipboard = self.config.screenshot_copy_default;
                self.state.save_to_file = self.config.screenshot_save_default;
                ctx.save_config();
                ctx.play_sound(if self.config.screenshot_save_default {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("tools.screenshot_preview_secs", SettingValue::Step(delta)) => {
                let cur = self.config.screenshot_preview_secs;
                let next = if cur == 0 && *delta > 0 {
                    2
                } else if (cur == 2 || cur == 0) && *delta < 0 {
                    0
                } else {
                    (i32::from(cur) + *delta).clamp(2, 15) as u8
                };
                if next != cur {
                    self.config.screenshot_preview_secs = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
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
        self.config = ScreenshotConfig::from_doc(doc);
        self.state.copy_to_clipboard = self.config.screenshot_copy_default;
        self.state.save_to_file = self.config.screenshot_save_default;
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = ScreenshotConfig::default();
        self.state.copy_to_clipboard = self.config.screenshot_copy_default;
        self.state.save_to_file = self.config.screenshot_save_default;
    }
}

fn dispatch_screencopy(seq: u64, ctx: &mut WidgetCtx<'_, ScreenshotMsg>) {
    ctx.capture_screen(
        ScreencopyTarget::Output(Output::Primary),
        ScreencopyOptions::new(),
        move |res| ScreenshotMsg::Captured {
            seq,
            frame: Arc::new(res.map_err(|e| e.to_string())),
        },
    );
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

/// Queries mapped, visible windows on the active workspace in front-to-back focus order
/// (intended to run off the UI thread via `ctx.spawn_blocking`).
fn query_workspace_windows_blocking(
    hc: &HyprlandClient,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    active_ws_id: i32,
    active_special: Option<&str>,
) -> Vec<WindowTarget> {
    let Ok(mut clients) = hc.clients() else {
        return Vec::new();
    };

    clients.sort_by_key(|c| c.focus_history_id);

    let mut out = Vec::new();
    for c in clients {
        if !c.mapped || c.hidden || c.size.0 <= 2 || c.size.1 <= 2 {
            continue;
        }
        let on_active = if let Some(sp) = active_special {
            c.workspace.name == sp
        } else {
            c.workspace.id == active_ws_id
        };
        if !on_active {
            continue;
        }
        let rx = (c.at.0 as f32 - ox).clamp(0.0, w);
        let ry = (c.at.1 as f32 - oy).clamp(0.0, h);
        let rw = (c.size.0 as f32).min(w - rx);
        let rh = (c.size.1 as f32).min(h - ry);
        if rw >= 4.0 && rh >= 4.0 {
            out.push(WindowTarget {
                title: c.title,
                class: c.class,
                x: rx,
                y: ry,
                w: rw,
                h: rh,
            });
        }
    }
    out
}

/// Returns a private per-user runtime staging path for opening in-memory images via `xdg-open`.
#[must_use]
fn temp_open_image_path(stem: &str, ext: &str) -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("sina-desktop-widget");
    // Directory creation errors surface cleanly on the subsequent `fs::write`.
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{stem}.{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_frame(width: u32, height: u32) -> ScreencopyFrame {
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        for y in 0..height {
            for x in 0..width {
                let off = ((y * width + x) as usize) * 4;
                rgba[off] = ((x * 255) / width.max(1)) as u8;
                rgba[off + 1] = ((y * 255) / height.max(1)) as u8;
                rgba[off + 2] = 0x99;
                rgba[off + 3] = 0xff;
            }
        }
        ScreencopyFrame::from_rgba(width, height, CaptureAlpha::Opaque, rgba)
    }

    #[test]
    fn crop_and_encode_png_produces_valid_header_and_dimensions() {
        let sc = synthetic_frame(320, 180);
        let (png_bytes, pw, ph) =
            crop_and_encode_png(&sc, (192.0, 108.0, 960.0, 540.0), 1920.0, 1080.0)
                .expect("PNG crop & encode succeeds");
        assert_eq!((pw, ph), (160, 90));
        assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn delete_saved_file_removes_file_and_clears_last_saved_path() {
        let sc = synthetic_frame(64, 36);
        let (png_bytes, _, _) =
            crop_and_encode_png(&sc, (0.0, 0.0, 1920.0, 1080.0), 1920.0, 1080.0).unwrap();
        let tmp_file =
            std::env::temp_dir().join(format!("sina-shot-unit-delete-{}.png", std::process::id()));
        std::fs::write(&tmp_file, &png_bytes).expect("write temp screenshot");
        assert!(tmp_file.exists());

        let mut st = ScreenshotState {
            last_saved_path: Some(tmp_file.clone()),
            ..ScreenshotState::default()
        };
        assert!(st.delete_saved_file(Some(tmp_file.clone())));
        assert!(!tmp_file.exists());
        assert!(st.last_saved_path.is_none());
    }

    #[test]
    fn config_supports_legacy_general_fallback_and_preview_secs_normalization() {
        let mut legacy = TomlDoc::new();
        legacy.set_bool("general", "screenshot_copy_default", false);
        legacy.set_bool("general", "screenshot_save_default", true);
        let cfg = ScreenshotConfig::from_doc(&legacy);
        assert!(!cfg.screenshot_copy_default);
        assert!(cfg.screenshot_save_default);
        assert_eq!(cfg.screenshot_preview_secs, 5);
        assert!(cfg.screenshot_dir.is_empty());

        let mut modern = TomlDoc::new();
        modern.set_str("tools", "screenshot_dir", "~/Shots");
        modern.set_bool("tools", "screenshot_copy_default", true);
        modern.set_bool("tools", "screenshot_save_default", false);
        modern.set_int("tools", "screenshot_preview_secs", 0);
        let cfg2 = ScreenshotConfig::from_doc(&modern);
        assert_eq!(cfg2.screenshot_dir, "~/Shots");
        assert!(cfg2.screenshot_copy_default);
        assert!(!cfg2.screenshot_save_default);
        assert_eq!(cfg2.screenshot_preview_secs, 0);

        let mut out = TomlDoc::new();
        cfg2.write_to_doc(&mut out);
        assert_eq!(ScreenshotConfig::from_doc(&out), cfg2);

        assert_eq!(normalize_preview_secs(1), 2);
        assert_eq!(normalize_preview_secs(20), 15);
        assert_eq!(normalize_preview_secs(0), 0);
    }
}
