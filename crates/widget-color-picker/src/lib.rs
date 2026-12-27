//! Modular native WayWi `screencopy` Color Picker widget.

pub mod state;
mod view;

use std::fmt;
use std::sync::Arc;

use sina_core::config::TomlDoc;
use sina_core::layout::Viewport;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    SettingControl, SettingEntry, SettingValue, SettingsSection, ToolboxEntry,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostEnv, RuntimeBridge, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{CAPTURE_SETTLE_DELAY, ColorFormat, ColorPickerPhase, ColorPickerState};

/// Persistent `[tools]` configuration owned by [`ColorPickerWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColorPickerConfig {
    pub color_picker_format: ColorFormat,
}

impl ColorPickerConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        Self {
            color_picker_format: doc
                .get_str("tools", "color_picker_format")
                .and_then(ColorFormat::parse)
                .unwrap_or_default(),
        }
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_str(
            "tools",
            "color_picker_format",
            self.color_picker_format.as_str(),
        );
    }
}

/// Local MVU messages handled by [`ColorPickerWidget`].
#[derive(Clone)]
pub enum ColorPickerMsg {
    CaptureNow {
        seq: u64,
    },
    Captured {
        seq: u64,
        frame: Arc<std::result::Result<ScreencopyFrame, String>>,
    },
    PointerMove(PointerEvent),
    PointerDown(PointerEvent),
    Scroll(ScrollEvent),
    Key(KeyEvent),
    Close,
}

impl fmt::Debug for ColorPickerMsg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CaptureNow { seq } => f.debug_struct("CaptureNow").field("seq", seq).finish(),
            Self::Captured { seq, frame } => f
                .debug_struct("Captured")
                .field("seq", seq)
                .field("ok", &frame.is_ok())
                .finish(),
            Self::PointerMove(ev) => f.debug_tuple("PointerMove").field(ev).finish(),
            Self::PointerDown(ev) => f.debug_tuple("PointerDown").field(ev).finish(),
            Self::Scroll(sc) => f.debug_tuple("Scroll").field(sc).finish(),
            Self::Key(ev) => f.debug_tuple("Key").field(ev).finish(),
            Self::Close => f.write_str("Close"),
        }
    }
}

/// Modular pixel-loupe color picker widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct ColorPickerWidget {
    pub state: ColorPickerState,
    pub config: ColorPickerConfig,
}

impl ColorPickerWidget {
    fn open(
        &mut self,
        wait_for_compositor_settle: bool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, ColorPickerMsg>,
    ) {
        ctx.close_other_screen_tools(Self::ID);

        if let Some(old_asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(old_asset);
        }

        self.state.format = self.config.color_picker_format;
        let (fx, fy) = resolve_initial_cursor_focus(env.viewport, ctx.bridge());
        let seq =
            self.state
                .begin_capture(env.viewport.bar_width, env.viewport.screen_height, fx, fy);

        if wait_for_compositor_settle {
            ctx.after(CAPTURE_SETTLE_DELAY, ColorPickerMsg::CaptureNow { seq });
        } else {
            dispatch_screencopy(seq, ctx);
        }
    }

    fn handle_captured(
        &mut self,
        seq: u64,
        frame: &Arc<std::result::Result<ScreencopyFrame, String>>,
        ctx: &mut WidgetCtx<'_, ColorPickerMsg>,
    ) {
        if self.state.phase != ColorPickerPhase::Capturing || self.state.capture_seq != seq {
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

    fn commit_color_pick(&mut self, ctx: &mut WidgetCtx<'_, ColorPickerMsg>) {
        let rgba = self.state.sampled_rgba();
        let color = Color::rgba(rgba[0], rgba[1], rgba[2], 255);
        let formatted = self.state.format.format_rgba(rgba);
        // Best-effort clipboard copy; Wayland clipboard seat may be unavailable in tests.
        let _ = ctx.bridge_mut().set_clipboard_text(&formatted);
        self.state.last_copied = Some(formatted.clone());
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
        ctx.emit_event(AppEvent::ColorPicked { color, formatted });
        ctx.play_sound(SoundCue::ToggleOn);
    }

    fn handle_close(&mut self, ctx: &mut WidgetCtx<'_, ColorPickerMsg>) {
        if !self.state.is_open_or_capturing() {
            return;
        }
        let was_active = self.state.is_active();
        if let Some(asset) = self.state.close_immediate() {
            ctx.bridge_mut().unload_image(asset);
        }
        if was_active {
            ctx.play_sound(SoundCue::MenuPopdown);
        }
    }

    fn handle_key(&mut self, ev: KeyEvent, ctx: &mut WidgetCtx<'_, ColorPickerMsg>) {
        if !self.state.is_active() {
            return;
        }
        match ev.key {
            Key::Escape => {
                self.handle_close(ctx);
                return;
            }
            Key::Enter => {
                self.commit_color_pick(ctx);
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
            Some('f' | 'r' | 'h') => {
                self.state.format = self.state.format.toggle();
                ctx.play_sound(SoundCue::TabChanged);
            }
            _ => {}
        }
    }
}

impl Widget for ColorPickerWidget {
    type Msg = ColorPickerMsg;

    const ID: &'static str = "color_picker";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = ColorPickerConfig::from_doc(doc);
        let state = ColorPickerState {
            format: config.color_picker_format,
            ..ColorPickerState::default()
        };
        Self { state, config }
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            ColorPickerMsg::CaptureNow { seq } => {
                if self.state.phase == ColorPickerPhase::Capturing && self.state.capture_seq == seq
                {
                    dispatch_screencopy(seq, ctx);
                }
            }
            ColorPickerMsg::Captured { seq, frame } => self.handle_captured(seq, &frame, ctx),
            ColorPickerMsg::PointerMove(ev) => {
                if self.state.is_active() {
                    self.state
                        .set_cursor(ev.position.x.get(), ev.position.y.get());
                }
            }
            ColorPickerMsg::PointerDown(ev) => {
                if !self.state.is_active() {
                    return;
                }
                match ev.button {
                    Some(MouseButton::Left) => {
                        self.state
                            .set_cursor(ev.position.x.get(), ev.position.y.get());
                        self.commit_color_pick(ctx);
                    }
                    Some(MouseButton::Right) => {
                        self.state.format = self.state.format.toggle();
                        ctx.play_sound(SoundCue::TabChanged);
                    }
                    _ => {}
                }
            }
            ColorPickerMsg::Scroll(sc) => {
                if self.state.is_active() && scroll_direction_y(sc) != 0 {
                    self.state.format = self.state.format.toggle();
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            ColorPickerMsg::Key(ev) => self.handle_key(ev, ctx),
            ColorPickerMsg::Close => self.handle_close(ctx),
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
        if !matches!(target, "colorpicker" | "picker" | "color" | "eyedropper") {
            return false;
        }
        let is_open = self.state.is_open_or_capturing();
        let next = resolve_next(is_open, action);
        if next && !is_open {
            let wait_settle = args.trim().eq_ignore_ascii_case("settle") || env.has_open_bar_popup;
            self.open(wait_settle, env, ctx);
        } else if !next && is_open {
            self.handle_close(ctx);
        }
        true
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if !self.state.should_mount_surface() {
            return Surfaces::none();
        }
        Surfaces::new().maybe_surface(view::build_color_picker_surface(&self.state, env))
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
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(msg, ColorPickerMsg::PointerMove(_))
    }

    fn toolbox_entry(&self) -> Option<ToolboxEntry> {
        Some(ToolboxEntry {
            id: "color_picker",
            ipc_target: "colorpicker",
            icon: "\u{f1fb}",
            label: "Color Picker",
            accent: PaletteRole::Peach,
        })
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![SettingEntry::new(
            SettingsSection::Tools,
            "Color Picker",
            "tools.color_picker_format",
            "Default Format",
            SettingControl::Dropdown {
                selected: self.config.color_picker_format.index(),
                options: vec![
                    String::from("HEX (#rrggbb)"),
                    String::from("RGB (rgb(r, g, b))"),
                ],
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
        if key == "tools.color_picker_format"
            && let SettingValue::SelectIndex(idx) = value
        {
            let next = ColorFormat::from_index(*idx);
            if next != self.config.color_picker_format {
                self.config.color_picker_format = next;
                self.state.format = next;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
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
        self.config = ColorPickerConfig::from_doc(doc);
        self.state.format = self.config.color_picker_format;
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = ColorPickerConfig::default();
        self.state.format = self.config.color_picker_format;
    }
}

fn dispatch_screencopy(seq: u64, ctx: &mut WidgetCtx<'_, ColorPickerMsg>) {
    ctx.capture_screen(
        ScreencopyTarget::Output(Output::Primary),
        ScreencopyOptions::new(),
        move |res| ColorPickerMsg::Captured {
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
    fn samples_pixel_and_formats_hex_and_rgb() {
        let mut frame = synthetic_frame(192, 108);
        let off = ((54 * 192 + 96) as usize) * 4;
        frame.rgba[off..off + 4].copy_from_slice(&[0xcb, 0xa6, 0xf7, 0xff]);

        let mut st = ColorPickerState {
            phase: ColorPickerPhase::Active,
            frame: Some(Arc::new(frame)),
            viewport_w: 1920.0,
            viewport_h: 1080.0,
            ..ColorPickerState::default()
        };
        st.set_cursor(965.0, 545.0);
        assert_eq!(st.logical_to_pixel(965.0, 545.0), Some((96, 54)));
        assert_eq!(st.sampled_rgba(), [0xcb, 0xa6, 0xf7, 0xff]);
        assert_eq!(st.formatted_current(), "#cba6f7");

        st.format = st.format.toggle();
        assert_eq!(st.format, ColorFormat::Rgb);
        assert_eq!(st.formatted_current(), "rgb(203, 166, 247)");
    }

    #[test]
    fn config_round_trips_color_format() {
        let mut doc = TomlDoc::new();
        doc.set_str("tools", "color_picker_format", "rgb");
        let cfg = ColorPickerConfig::from_doc(&doc);
        assert_eq!(cfg.color_picker_format, ColorFormat::Rgb);

        let mut out = TomlDoc::new();
        cfg.write_to_doc(&mut out);
        assert_eq!(ColorPickerConfig::from_doc(&out), cfg);
    }
}
