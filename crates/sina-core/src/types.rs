//! Shared domain value types, bar hover identifiers, metrics, fonts, and input helpers.

use waywi::prelude::*;

use crate::config::MetricWidgetId;

/// Identifies which Hyprland workspace owns an annotation board or focus transition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkspaceKey {
    Numbered(i32),
    Named(String),
    Special(String),
}

impl WorkspaceKey {
    #[must_use]
    pub fn short_label(&self) -> String {
        match self {
            Self::Numbered(id) => format!("WS {id}"),
            Self::Named(name) => {
                let clean = name.strip_prefix("name:").unwrap_or(name).trim();
                let short: String = clean.chars().take(8).collect();
                format!("WS {short}")
            }
            Self::Special(name) => {
                let clean = name.strip_prefix("special:").unwrap_or(name).trim();
                if clean.is_empty() {
                    String::from("SP")
                } else {
                    let short: String = clean.chars().take(7).collect();
                    format!("SP:{short}")
                }
            }
        }
    }
}

/// Top-bar hover targets tracked by the shell for floating tooltips, expandable drawer grace
/// periods, and the clock slide-out menu. Popup-internal hover states live inside each widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BarHoverTarget {
    #[default]
    None,
    Logo,
    SysInfo,
    Workspace(i32),
    NamedWs(u64),
    SpecialWs(u64),
    WindowScroll,
    WindowInfo,
    Notifications,
    VisualizerBar,
    PrivacyStatus,
    ActiveToolBadge,
    MprisBar,
    ClipboardBar,
    CaffeineBadge,
    TrayItem(usize),
    Metric(MetricWidgetId),
    ExpandSign,
    ClockMenu,
    Clock,
}

impl BarHoverTarget {
    #[must_use]
    pub const fn metric_id(self) -> Option<MetricWidgetId> {
        match self {
            Self::Metric(id) => Some(id),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_clock_group(self) -> bool {
        matches!(self, Self::Clock | Self::ClockMenu)
    }

    #[must_use]
    pub const fn is_left_bar(self) -> bool {
        matches!(
            self,
            Self::Logo
                | Self::SysInfo
                | Self::Workspace(_)
                | Self::NamedWs(_)
                | Self::SpecialWs(_)
                | Self::WindowScroll
                | Self::WindowInfo
                | Self::Notifications
        )
    }

    #[must_use]
    pub fn right_margin_hint(self, clock_alt: bool, tray_count: usize) -> f32 {
        let clock_shift = if clock_alt { 148.0 } else { 0.0 };
        match self {
            Self::Clock | Self::ClockMenu => 8.0,
            Self::Metric(
                MetricWidgetId::Gpu
                | MetricWidgetId::Disk
                | MetricWidgetId::Wifi
                | MetricWidgetId::Bluetooth,
            )
            | Self::ExpandSign => 78.0 + clock_shift,
            Self::Metric(MetricWidgetId::Battery) => 112.0 + clock_shift,
            Self::Metric(MetricWidgetId::Network) => 165.0 + clock_shift,
            Self::Metric(MetricWidgetId::Memory) => 205.0 + clock_shift,
            Self::Metric(MetricWidgetId::Cpu) => 255.0 + clock_shift,
            Self::Metric(MetricWidgetId::Audio) => 305.0 + clock_shift,
            Self::TrayItem(idx) => {
                let tail_items = tray_count.saturating_sub(idx + 1) as f32;
                355.0 + clock_shift + tail_items * 26.0
            }
            Self::ClipboardBar | Self::CaffeineBadge => {
                395.0 + clock_shift + (tray_count as f32) * 26.0
            }
            Self::PrivacyStatus | Self::ActiveToolBadge => {
                475.0 + clock_shift + (tray_count as f32) * 26.0
            }
            Self::VisualizerBar => 540.0 + clock_shift + (tray_count as f32) * 26.0,
            _ => 8.0,
        }
    }
}

/// IPC command verb dispatched over the Unix control socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IpcAction {
    Toggle,
    Open,
    Close,
}

/// Resolves the next open/active state from `current` and an [`IpcAction`].
#[must_use]
pub const fn resolve_next(current: bool, action: IpcAction) -> bool {
    match action {
        IpcAction::Toggle => !current,
        IpcAction::Open => true,
        IpcAction::Close => false,
    }
}

/// Active screen tool badge displayed inside the right-bar Privacy pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActiveToolBadge {
    LiveZoom { factor: f32 },
    PinnedAnnotations,
}

/// One icon + text metric row rendered in separate layout columns so PUA icons never collide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricLine {
    pub icon: &'static str,
    pub text: String,
    pub strikethrough: bool,
    pub dimmed: bool,
}

impl MetricLine {
    #[must_use]
    pub fn new(icon: &'static str, text: impl Into<String>) -> Self {
        Self {
            icon,
            text: text.into(),
            strikethrough: false,
            dimmed: false,
        }
    }

    #[must_use]
    pub const fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    #[must_use]
    pub const fn dimmed(mut self) -> Self {
        self.dimmed = true;
        self
    }
}

/// Complete bar display data and hover tooltip for one telemetry module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleMetric {
    pub lines: Vec<MetricLine>,
    pub tooltip: String,
    pub inactive: bool,
}

impl ModuleMetric {
    #[must_use]
    pub fn joined_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| format!("{} {}", l.icon, l.text))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Pre-built font family handles shared across all widgets, rebuilt only on config change.
#[derive(Debug, Clone)]
pub struct ThemeFonts {
    pub ui_family: String,
    pub mono_family: String,
    pub ui: Font,
    pub ui_semibold: Font,
    pub ui_bold: Font,
    pub ui_tabular: Font,
    pub ui_semibold_tabular: Font,
    pub ui_bold_tabular: Font,
    pub mono: Font,
    pub epoch: u64,
}

pub const DEFAULT_FONT_UI: &str = "MesloLGS Nerd Font";
pub const DEFAULT_FONT_MONO: &str = "BlexMono Nerd Font";

impl Default for ThemeFonts {
    fn default() -> Self {
        Self::new(DEFAULT_FONT_UI, DEFAULT_FONT_MONO)
    }
}

impl ThemeFonts {
    #[must_use]
    pub fn new(ui_family: impl Into<String>, mono_family: impl Into<String>) -> Self {
        let ui_family = sanitize_font_family(ui_family.into(), DEFAULT_FONT_UI);
        let mono_family = sanitize_font_family(mono_family.into(), DEFAULT_FONT_MONO);
        let ui = Font::family(ui_family.clone());
        let ui_semibold = ui.clone().weight(FontWeight::SemiBold);
        let ui_bold = ui.clone().weight(FontWeight::Bold);
        let ui_tabular = ui.clone().tabular_nums(true);
        let ui_semibold_tabular = ui_semibold.clone().tabular_nums(true);
        let ui_bold_tabular = ui_bold.clone().tabular_nums(true);
        let mono = Font::family(mono_family.clone()).tabular_nums(true);
        Self {
            ui_family,
            mono_family,
            ui,
            ui_semibold,
            ui_bold,
            ui_tabular,
            ui_semibold_tabular,
            ui_bold_tabular,
            mono,
            epoch: 0,
        }
    }

    pub fn update(&mut self, ui_family: impl Into<String>, mono_family: impl Into<String>) -> bool {
        let next_ui = sanitize_font_family(ui_family.into(), DEFAULT_FONT_UI);
        let next_mono = sanitize_font_family(mono_family.into(), DEFAULT_FONT_MONO);
        if self.ui_family == next_ui && self.mono_family == next_mono {
            return false;
        }
        let ui = Font::family(next_ui.clone());
        self.ui_semibold = ui.clone().weight(FontWeight::SemiBold);
        self.ui_bold = ui.clone().weight(FontWeight::Bold);
        self.ui_tabular = ui.clone().tabular_nums(true);
        self.ui_semibold_tabular = self.ui_semibold.clone().tabular_nums(true);
        self.ui_bold_tabular = self.ui_bold.clone().tabular_nums(true);
        self.ui = ui;
        self.mono = Font::family(next_mono.clone()).tabular_nums(true);
        self.ui_family = next_ui;
        self.mono_family = next_mono;
        self.epoch = self.epoch.wrapping_add(1);
        true
    }
}

fn sanitize_font_family(raw: String, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Returns Wayland vertical scroll step (`< 0` = scroll up, `> 0` = scroll down), ignoring
/// zero-delta kinetic stop frames (`stop_y`).
#[must_use]
pub fn scroll_direction_y(sc: ScrollEvent) -> i32 {
    let dy = sc.delta_y.get();
    if sc.discrete_y != 0 {
        sc.discrete_y
    } else if sc.stop_y && dy.abs() <= f32::EPSILON {
        0
    } else if dy > 0.0 {
        1
    } else if dy < 0.0 {
        -1
    } else {
        0
    }
}

/// Strips verbose D-Bus transport prefixes from error strings for compact UI banners.
#[must_use]
pub fn clean_dbus_error(raw: &str) -> String {
    let trimmed = raw
        .trim_start_matches("D-Bus error: ")
        .trim_start_matches("Filesystem.Mount failed: ")
        .trim_start_matches("Filesystem.Unmount failed: ")
        .trim_start_matches("Drive.Eject failed: ")
        .trim_start_matches("Drive.PowerOff failed: ")
        .trim_start_matches("Encrypted.Unlock failed: ")
        .trim_start_matches("Encrypted.Lock failed: ");
    if let Some((_, msg)) = trimmed.split_once(": ") {
        msg.trim().to_owned()
    } else {
        trimmed.trim().to_owned()
    }
}
