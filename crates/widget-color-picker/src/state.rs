//! Native WayWi `screencopy` Color Picker state with pixel-accurate loupe sampling
//! and Wayland clipboard output (`#rrggbb` / `rgb(r, g, b)`).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use waywi::prelude::*;

/// Short compositor settle delay when closing an overlay before `capture_screen`.
pub const CAPTURE_SETTLE_DELAY: Duration = Duration::from_millis(40);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorFormat {
    #[default]
    Hex,
    Rgb,
}

impl ColorFormat {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Rgb => "rgb",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "hex" | "#rrggbb" => Some(Self::Hex),
            "rgb" | "rgba" => Some(Self::Rgb),
            _ => None,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Hex => 0,
            Self::Rgb => 1,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Rgb,
            _ => Self::Hex,
        }
    }

    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Hex => Self::Rgb,
            Self::Rgb => Self::Hex,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
        }
    }

    #[must_use]
    pub fn format_rgba(self, [r, g, b, _]: [u8; 4]) -> String {
        match self {
            Self::Hex => format!("#{r:02x}{g:02x}{b:02x}"),
            Self::Rgb => format!("rgb({r}, {g}, {b})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorPickerPhase {
    #[default]
    Closed,
    Capturing,
    Active,
}

pub struct ColorPickerState {
    pub phase: ColorPickerPhase,
    pub capture_seq: u64,
    pub snapshot: Option<ImageAsset>,
    pub frame: Option<Arc<ScreencopyFrame>>,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub cursor_pos: (f32, f32),
    pub format: ColorFormat,
    pub last_copied: Option<String>,
    pub last_error: Option<String>,
}

impl fmt::Debug for ColorPickerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ColorPickerState")
            .field("phase", &self.phase)
            .field("capture_seq", &self.capture_seq)
            .field("snapshot", &self.snapshot)
            .field("has_frame", &self.frame.is_some())
            .field("viewport_w", &self.viewport_w)
            .field("viewport_h", &self.viewport_h)
            .field("cursor_pos", &self.cursor_pos)
            .field("format", &self.format)
            .field("last_copied", &self.last_copied)
            .field("last_error", &self.last_error)
            .finish()
    }
}

impl Default for ColorPickerState {
    fn default() -> Self {
        Self {
            phase: ColorPickerPhase::Closed,
            capture_seq: 0,
            snapshot: None,
            frame: None,
            viewport_w: 1920.0,
            viewport_h: 1080.0,
            cursor_pos: (960.0, 540.0),
            format: ColorFormat::Hex,
            last_copied: None,
            last_error: None,
        }
    }
}

impl ColorPickerState {
    #[must_use]
    pub const fn is_open_or_capturing(&self) -> bool {
        !matches!(self.phase, ColorPickerPhase::Closed)
    }

    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self.phase, ColorPickerPhase::Active)
    }

    #[must_use]
    pub const fn should_mount_surface(&self) -> bool {
        matches!(self.phase, ColorPickerPhase::Active)
            && self.snapshot.is_some()
            && self.frame.is_some()
    }

    pub fn begin_capture(
        &mut self,
        viewport_w: f32,
        viewport_h: f32,
        cursor_x: f32,
        cursor_y: f32,
    ) -> u64 {
        self.capture_seq = self.capture_seq.wrapping_add(1);
        self.phase = ColorPickerPhase::Capturing;
        self.viewport_w = viewport_w.max(320.0);
        self.viewport_h = viewport_h.max(240.0);
        self.cursor_pos = (
            cursor_x.clamp(0.0, self.viewport_w),
            cursor_y.clamp(0.0, self.viewport_h),
        );
        self.last_error = None;
        self.capture_seq
    }

    pub fn finish_capture(
        &mut self,
        seq: u64,
        asset: ImageAsset,
        frame: Arc<ScreencopyFrame>,
    ) -> Option<ImageAsset> {
        if seq != self.capture_seq || self.phase != ColorPickerPhase::Capturing {
            return Some(asset);
        }
        let prev = self.snapshot.replace(asset);
        self.frame = Some(frame);
        self.phase = ColorPickerPhase::Active;
        prev
    }

    pub fn fail_capture(&mut self, seq: u64, err: String) {
        if seq == self.capture_seq && self.phase == ColorPickerPhase::Capturing {
            self.phase = ColorPickerPhase::Closed;
            self.last_error = Some(err);
        }
    }

    pub fn close_immediate(&mut self) -> Option<ImageAsset> {
        self.capture_seq = self.capture_seq.wrapping_add(1);
        self.phase = ColorPickerPhase::Closed;
        self.frame = None;
        self.snapshot.take()
    }

    pub fn set_cursor(&mut self, x: f32, y: f32) {
        self.cursor_pos = (x.clamp(0.0, self.viewport_w), y.clamp(0.0, self.viewport_h));
    }

    /// Maps logical overlay coordinates `(lx, ly)` to physical pixel coordinates inside `frame`.
    #[must_use]
    pub fn logical_to_pixel(&self, lx: f32, ly: f32) -> Option<(u32, u32)> {
        let frame = self.frame.as_ref()?;
        if frame.width == 0 || frame.height == 0 {
            return None;
        }
        let sx = frame.width as f32 / self.viewport_w.max(1.0);
        let sy = frame.height as f32 / self.viewport_h.max(1.0);
        let max_x = i64::from(frame.width - 1);
        let max_y = i64::from(frame.height - 1);
        let px_x = ((lx * sx).floor() as i64).clamp(0, max_x) as u32;
        let px_y = ((ly * sy).floor() as i64).clamp(0, max_y) as u32;
        Some((px_x, px_y))
    }

    /// Samples the straight RGBA8 color under the current cursor position.
    #[must_use]
    pub fn sampled_rgba(&self) -> [u8; 4] {
        let Some(frame) = self.frame.as_ref() else {
            return [30, 30, 46, 255];
        };
        let Some((px_x, px_y)) = self.logical_to_pixel(self.cursor_pos.0, self.cursor_pos.1) else {
            return [30, 30, 46, 255];
        };
        straight_pixel_rgba(frame, px_x, px_y).unwrap_or([30, 30, 46, 255])
    }

    #[must_use]
    pub fn formatted_current(&self) -> String {
        self.format.format_rgba(self.sampled_rgba())
    }
}

/// Reads pixel `(x, y)` from `frame` as straight (unpremultiplied) RGBA8.
#[must_use]
pub fn straight_pixel_rgba(frame: &ScreencopyFrame, x: u32, y: u32) -> Option<[u8; 4]> {
    let mut px = frame.pixel_rgba(x, y)?;
    if frame.alpha == CaptureAlpha::Premultiplied {
        let a = px[3];
        if a > 0 && a < 255 {
            let aa = u16::from(a);
            px[0] = ((u16::from(px[0]) * 255 + aa / 2) / aa).min(255) as u8;
            px[1] = ((u16::from(px[1]) * 255 + aa / 2) / aa).min(255) as u8;
            px[2] = ((u16::from(px[2]) * 255 + aa / 2) / aa).min(255) as u8;
        } else if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        }
    }
    Some(px)
}
