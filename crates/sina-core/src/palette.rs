//! Dynamic color palette presets (`ThemePalette`) and global edge geometry (`EdgeStyle`).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use waywi::dbus::PortalColorScheme;
use waywi::prelude::Color;

static EDGE_STYLE_ATOMIC: AtomicU8 = AtomicU8::new(0);
static ROUNDED_STRENGTH_ATOMIC: AtomicU8 = AtomicU8::new(100);
static SHADOW_STRENGTH_ATOMIC: AtomicU8 = AtomicU8::new(50);
static THEME_IS_LIGHT_ATOMIC: AtomicBool = AtomicBool::new(false);

/// Default corner roundness multiplier (`100%` = gentle rounded radii).
pub const DEFAULT_ROUNDED_STRENGTH: u8 = 100;
/// Default drop/inset shadow strength (`50%`; `0%` disables shadows).
pub const DEFAULT_SHADOW_STRENGTH: u8 = 50;

/// User preference for light vs dark appearance persisted under `[theme] color_scheme`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorSchemePreference {
    /// Follows `org.freedesktop.portal.Settings` (`org.freedesktop.appearance` / `color-scheme`),
    /// falling back to standard Linux `GTK_THEME` / `COLORFGBG` environment hints when the portal
    /// reports no preference.
    #[default]
    System,
    Dark,
    Light,
}

impl ColorSchemePreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Dark, Self::Light];

    #[must_use]
    pub const fn id_u8(self) -> u8 {
        match self {
            Self::System => 0,
            Self::Dark => 1,
            Self::Light => 2,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.id_u8() as usize
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Dark,
            2 => Self::Light,
            _ => Self::System,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "Follow System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "system" | "auto" | "follow" | "follow_system" | "follow-system" | "default" => {
                Some(Self::System)
            }
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }

    /// Resolves this user preference into a concrete [`ResolvedColorScheme`] using the live
    /// Freedesktop portal preference when set to [`Self::System`].
    #[must_use]
    pub fn resolve(self, portal: PortalColorScheme) -> ResolvedColorScheme {
        match self {
            Self::System => resolve_system_color_scheme(portal),
            Self::Dark => ResolvedColorScheme::Dark,
            Self::Light => ResolvedColorScheme::Light,
        }
    }
}

/// Concrete light or dark appearance variant resolved for rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ResolvedColorScheme {
    #[default]
    Dark,
    Light,
}

impl ResolvedColorScheme {
    #[must_use]
    pub const fn is_light(self) -> bool {
        matches!(self, Self::Light)
    }
}

/// Parses standard Linux environment color-scheme hints (`GTK_THEME` and `COLORFGBG`) used only
/// when `org.freedesktop.portal.Settings` reports `NoPreference` or is unavailable.
#[must_use]
pub fn detect_env_color_scheme(
    gtk_theme: Option<&str>,
    colorfgbg: Option<&str>,
) -> Option<ResolvedColorScheme> {
    if let Some(raw) = gtk_theme {
        let lower = raw.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            if lower.ends_with(":dark") || lower.ends_with("-dark") || lower == "dark" {
                return Some(ResolvedColorScheme::Dark);
            }
            if lower.ends_with(":light") || lower.ends_with("-light") || lower == "light" {
                return Some(ResolvedColorScheme::Light);
            }
        }
    }
    if let Some(raw) = colorfgbg
        && let Some(bg_str) = raw.trim().rsplit(';').next()
        && let Ok(bg) = bg_str.trim().parse::<u8>()
    {
        return Some(match bg {
            0..=6 | 8 => ResolvedColorScheme::Dark,
            7 | 9..=15 => ResolvedColorScheme::Light,
            _ => ResolvedColorScheme::Dark,
        });
    }
    None
}

/// Resolves the system's active color scheme according to the Freedesktop Desktop Portal
/// specification (`org.freedesktop.portal.Settings` / `org.freedesktop.appearance` /
/// `color-scheme`), with standard Linux environment fallbacks when the portal reports
/// `NoPreference`.
#[must_use]
pub fn resolve_system_color_scheme(portal: PortalColorScheme) -> ResolvedColorScheme {
    match portal {
        PortalColorScheme::PreferDark => ResolvedColorScheme::Dark,
        PortalColorScheme::PreferLight => ResolvedColorScheme::Light,
        PortalColorScheme::NoPreference => {
            let gtk_theme = std::env::var("GTK_THEME").ok();
            let colorfgbg = std::env::var("COLORFGBG").ok();
            detect_env_color_scheme(gtk_theme.as_deref(), colorfgbg.as_deref())
                .unwrap_or(ResolvedColorScheme::Dark)
        }
    }
}

/// Updates the active global light-theme flag read by shared UI shadow helpers.
pub fn set_theme_is_light(is_light: bool) {
    THEME_IS_LIGHT_ATOMIC.store(is_light, Ordering::Relaxed);
}

/// Returns `true` when the currently active resolved palette is a Light variant.
#[inline]
#[must_use]
pub fn current_theme_is_light() -> bool {
    THEME_IS_LIGHT_ATOMIC.load(Ordering::Relaxed)
}

/// Global corner edge geometry preset persisted under `[theme] edge_style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EdgeStyle {
    #[default]
    Sharp,
    Rounded,
}

impl EdgeStyle {
    pub const ALL: [Self; 2] = [Self::Sharp, Self::Rounded];

    #[must_use]
    pub const fn id_u8(self) -> u8 {
        match self {
            Self::Sharp => 0,
            Self::Rounded => 1,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.id_u8() as usize
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Rounded,
            _ => Self::Sharp,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sharp => "sharp",
            Self::Rounded => "rounded",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sharp => "Sharp",
            Self::Rounded => "Rounded",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sharp" | "square" | "flat" | "0" => Some(Self::Sharp),
            "rounded" | "round" | "gentle" | "soft" => Some(Self::Rounded),
            _ => None,
        }
    }

    /// Returns the proportional, layout-preserving radii table for this style.
    #[must_use]
    pub const fn radii(self) -> EdgeRadii {
        match self {
            Self::Sharp => EdgeRadii::SHARP,
            Self::Rounded => EdgeRadii::ROUNDED,
        }
    }
}

/// Subtle, layout-preserving corner radii (logical px) shared across all cards, controls,
/// tooltips, and top-bar geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeRadii {
    /// Outer popup cards, modals, and dialog shells.
    pub card: f32,
    /// Inner sub-cards, preview stages, charts, and notification cards.
    pub panel: f32,
    /// Buttons, list rows, dropdowns, text inputs, quick tiles, and slider tracks.
    pub control: f32,
    /// Small badges, tabs, chips, and switch tracks.
    pub chip: f32,
    /// Floating hover tooltips.
    pub tooltip: f32,
    /// Subtle outer corner radius on top-bar end modules.
    pub bar_edge: f32,
    /// Gentle Bézier vertex fillet radius on top-bar Powerline/slant separators.
    pub sep_fillet: f32,
}

impl EdgeRadii {
    pub const SHARP: Self = Self {
        card: 0.0,
        panel: 0.0,
        control: 0.0,
        chip: 0.0,
        tooltip: 0.0,
        bar_edge: 0.0,
        sep_fillet: 0.0,
    };

    pub const ROUNDED: Self = Self {
        card: 6.0,
        panel: 5.0,
        control: 4.0,
        chip: 3.0,
        tooltip: 5.0,
        bar_edge: 4.5,
        sep_fillet: 4.6,
    };

    /// Computes rounded radii scaled by `percent` (`25..=200`, where `100` matches `ROUNDED`).
    #[must_use]
    pub fn rounded_scaled(percent: u8) -> Self {
        if percent == 0 {
            return Self::SHARP;
        }
        let s = f32::from(percent.clamp(25, 200)) / 100.0;
        Self {
            card: (Self::ROUNDED.card * s).min(16.0),
            panel: (Self::ROUNDED.panel * s).min(14.0),
            control: (Self::ROUNDED.control * s).min(10.0),
            chip: (Self::ROUNDED.chip * s).min(8.0),
            tooltip: (Self::ROUNDED.tooltip * s).min(12.0),
            bar_edge: (Self::ROUNDED.bar_edge * s).min(10.0),
            sep_fillet: (Self::ROUNDED.sep_fillet * s).min(8.5),
        }
    }

    #[must_use]
    pub const fn is_rounded(self) -> bool {
        self.card > 0.0
    }
}

/// Updates the active global [`EdgeStyle`] read by shared UI primitives.
pub fn set_edge_style(style: EdgeStyle) {
    EDGE_STYLE_ATOMIC.store(style.id_u8(), Ordering::Relaxed);
}

/// Returns the active global [`EdgeStyle`].
#[inline]
#[must_use]
pub fn current_edge_style() -> EdgeStyle {
    EdgeStyle::from_index(usize::from(EDGE_STYLE_ATOMIC.load(Ordering::Relaxed)))
}

/// Updates the active global corner roundness strength (`0..=200`, `100` = default gentle).
pub fn set_rounded_strength(percent: u8) {
    ROUNDED_STRENGTH_ATOMIC.store(percent.min(200), Ordering::Relaxed);
}

/// Returns the active global corner roundness strength (`0..=200`).
#[inline]
#[must_use]
pub fn current_rounded_strength() -> u8 {
    ROUNDED_STRENGTH_ATOMIC.load(Ordering::Relaxed)
}

/// Updates the active global shadow strength (`0..=100`, `0` = disabled).
pub fn set_shadow_strength(percent: u8) {
    SHADOW_STRENGTH_ATOMIC.store(percent.min(100), Ordering::Relaxed);
}

/// Returns the active global shadow strength (`0..=100`).
#[inline]
#[must_use]
pub fn current_shadow_strength() -> u8 {
    SHADOW_STRENGTH_ATOMIC.load(Ordering::Relaxed)
}

/// Returns the active global [`EdgeRadii`] design tokens.
#[inline]
#[must_use]
pub fn current_edge_radii() -> EdgeRadii {
    match current_edge_style() {
        EdgeStyle::Sharp => EdgeRadii::SHARP,
        EdgeStyle::Rounded => EdgeRadii::rounded_scaled(current_rounded_strength()),
    }
}

/// Semantic palette role used by descriptors (Quick Settings tiles, Toolbox entries) so
/// widgets stay theme-aware without hardcoding RGB values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PaletteRole {
    #[default]
    Accent,
    Blue,
    Teal,
    Green,
    Peach,
    Red,
    Text,
    Subtext1,
    Overlay0,
}

/// User-selectable color palette preset persisted under `[theme] palette`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorPaletteId {
    #[default]
    CatppuccinMocha,
    Monotone,
    TokyoNight,
    GruvboxDark,
    Nord,
    RosePine,
    Kanagawa,
    EverforestDark,
}

impl ColorPaletteId {
    pub const ALL: [Self; 8] = [
        Self::CatppuccinMocha,
        Self::Monotone,
        Self::TokyoNight,
        Self::GruvboxDark,
        Self::Nord,
        Self::RosePine,
        Self::Kanagawa,
        Self::EverforestDark,
    ];

    #[must_use]
    pub const fn id_u8(self) -> u8 {
        match self {
            Self::CatppuccinMocha => 0,
            Self::Monotone => 1,
            Self::TokyoNight => 2,
            Self::GruvboxDark => 3,
            Self::Nord => 4,
            Self::RosePine => 5,
            Self::Kanagawa => 6,
            Self::EverforestDark => 7,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.id_u8() as usize
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Monotone,
            2 => Self::TokyoNight,
            3 => Self::GruvboxDark,
            4 => Self::Nord,
            5 => Self::RosePine,
            6 => Self::Kanagawa,
            7 => Self::EverforestDark,
            _ => Self::CatppuccinMocha,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CatppuccinMocha => "catppuccin_mocha",
            Self::Monotone => "monotone",
            Self::TokyoNight => "tokyo_night",
            Self::GruvboxDark => "gruvbox_dark",
            Self::Nord => "nord",
            Self::RosePine => "rose_pine",
            Self::Kanagawa => "kanagawa",
            Self::EverforestDark => "everforest_dark",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CatppuccinMocha => "Catppuccin",
            Self::Monotone => "Monotone",
            Self::TokyoNight => "Tokyo Night",
            Self::GruvboxDark => "Gruvbox",
            Self::Nord => "Nord",
            Self::RosePine => "Rose Pine",
            Self::Kanagawa => "Kanagawa",
            Self::EverforestDark => "Everforest",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "catppuccin_mocha" | "catppuccin-mocha" | "catppuccin" | "mocha" => {
                Some(Self::CatppuccinMocha)
            }
            "monotone" | "mono" | "minimal_neutral" | "minimal-neutral" | "neutral" => {
                Some(Self::Monotone)
            }
            "tokyo_night" | "tokyo-night" | "tokyonight" => Some(Self::TokyoNight),
            "gruvbox_dark" | "gruvbox-dark" | "gruvbox" => Some(Self::GruvboxDark),
            "nord" => Some(Self::Nord),
            "rose_pine" | "rose-pine" | "rosepine" => Some(Self::RosePine),
            "kanagawa" => Some(Self::Kanagawa),
            "everforest_dark" | "everforest-dark" | "everforest" => Some(Self::EverforestDark),
            _ => None,
        }
    }

    #[must_use]
    pub const fn palette(self) -> &'static ThemePalette {
        self.palette_for(ResolvedColorScheme::Dark)
    }

    #[must_use]
    pub const fn palette_for(self, scheme: ResolvedColorScheme) -> &'static ThemePalette {
        match (self, scheme) {
            (Self::CatppuccinMocha, ResolvedColorScheme::Dark) => &CATPPUCCIN_MOCHA,
            (Self::CatppuccinMocha, ResolvedColorScheme::Light) => &CATPPUCCIN_LATTE,
            (Self::Monotone, ResolvedColorScheme::Dark) => &MONOTONE,
            (Self::Monotone, ResolvedColorScheme::Light) => &MONOTONE_LIGHT,
            (Self::TokyoNight, ResolvedColorScheme::Dark) => &TOKYO_NIGHT,
            (Self::TokyoNight, ResolvedColorScheme::Light) => &TOKYO_NIGHT_DAY,
            (Self::GruvboxDark, ResolvedColorScheme::Dark) => &GRUVBOX_DARK,
            (Self::GruvboxDark, ResolvedColorScheme::Light) => &GRUVBOX_LIGHT,
            (Self::Nord, ResolvedColorScheme::Dark) => &NORD,
            (Self::Nord, ResolvedColorScheme::Light) => &NORD_LIGHT,
            (Self::RosePine, ResolvedColorScheme::Dark) => &ROSE_PINE,
            (Self::RosePine, ResolvedColorScheme::Light) => &ROSE_PINE_DAWN,
            (Self::Kanagawa, ResolvedColorScheme::Dark) => &KANAGAWA,
            (Self::Kanagawa, ResolvedColorScheme::Light) => &KANAGAWA_LOTUS,
            (Self::EverforestDark, ResolvedColorScheme::Dark) => &EVERFOREST_DARK,
            (Self::EverforestDark, ResolvedColorScheme::Light) => &EVERFOREST_LIGHT,
        }
    }
}

/// Complete semantic color palette shared across top bar, popups, screen tools, and visualizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub id: ColorPaletteId,
    pub is_light: bool,
    pub accent: Color,
    pub red: Color,
    pub peach: Color,
    pub green: Color,
    pub teal: Color,
    pub blue: Color,
    pub text: Color,
    pub subtext1: Color,
    pub subtext0: Color,
    pub overlay0: Color,
    pub surface1: Color,
    pub surface0: Color,
    pub mantle: Color,
    pub crust: Color,
}

impl ThemePalette {
    /// Compact cache key encoding both palette family (`0..127`) and light/dark polarity (`0x80`).
    #[inline]
    #[must_use]
    pub const fn cache_key_u8(&self) -> u8 {
        (self.id.id_u8() & 0x7f) | if self.is_light { 0x80 } else { 0 }
    }
    /// Resolves a semantic [`PaletteRole`] into a concrete [`Color`].
    #[must_use]
    pub const fn role(&self, role: PaletteRole) -> Color {
        match role {
            PaletteRole::Accent => self.accent,
            PaletteRole::Blue => self.blue,
            PaletteRole::Teal => self.teal,
            PaletteRole::Green => self.green,
            PaletteRole::Peach => self.peach,
            PaletteRole::Red => self.red,
            PaletteRole::Text => self.text,
            PaletteRole::Subtext1 => self.subtext1,
            PaletteRole::Overlay0 => self.overlay0,
        }
    }

    /// Formats `self.accent` as lowercase `#rrggbb` for SVG fill tinting.
    #[must_use]
    pub fn accent_hex(&self) -> String {
        format!(
            "#{:02x}{:02x}{:02x}",
            self.accent.r, self.accent.g, self.accent.b
        )
    }

    /// Formats `self.accent` as CSS `rgb(r, g, b)` for inline SVG style attributes.
    #[must_use]
    pub fn accent_rgb_css(&self) -> String {
        format!(
            "rgb({}, {}, {})",
            self.accent.r, self.accent.g, self.accent.b
        )
    }
}

pub const CATPPUCCIN_MOCHA: ThemePalette = ThemePalette {
    id: ColorPaletteId::CatppuccinMocha,
    is_light: false,
    accent: Color::rgb(203, 166, 247),
    red: Color::rgb(243, 139, 168),
    peach: Color::rgb(250, 179, 135),
    green: Color::rgb(166, 227, 161),
    teal: Color::rgb(148, 226, 213),
    blue: Color::rgb(137, 180, 250),
    text: Color::rgb(205, 214, 244),
    subtext1: Color::rgb(186, 194, 222),
    subtext0: Color::rgb(166, 173, 200),
    overlay0: Color::rgb(108, 112, 134),
    surface1: Color::rgb(69, 71, 90),
    surface0: Color::rgb(49, 50, 68),
    mantle: Color::rgb(24, 24, 37),
    crust: Color::rgb(17, 17, 27),
};

pub const CATPPUCCIN_LATTE: ThemePalette = ThemePalette {
    id: ColorPaletteId::CatppuccinMocha,
    is_light: true,
    accent: Color::rgb(136, 57, 239),
    red: Color::rgb(210, 15, 57),
    peach: Color::rgb(220, 96, 10),
    green: Color::rgb(48, 146, 36),
    teal: Color::rgb(23, 136, 144),
    blue: Color::rgb(30, 102, 245),
    text: Color::rgb(52, 55, 75),
    subtext1: Color::rgb(76, 79, 105),
    subtext0: Color::rgb(92, 95, 119),
    overlay0: Color::rgb(116, 120, 142),
    surface1: Color::rgb(182, 187, 202),
    surface0: Color::rgb(214, 219, 230),
    mantle: Color::rgb(230, 233, 239),
    crust: Color::rgb(239, 241, 245),
};

/// Minimal neutral monochrome graphite palette with crisp luminance hierarchy.
pub const MONOTONE: ThemePalette = ThemePalette {
    id: ColorPaletteId::Monotone,
    is_light: false,
    accent: Color::rgb(218, 218, 224),
    red: Color::rgb(208, 164, 168),
    peach: Color::rgb(204, 190, 174),
    green: Color::rgb(176, 198, 180),
    teal: Color::rgb(174, 194, 196),
    blue: Color::rgb(180, 188, 202),
    text: Color::rgb(236, 236, 240),
    subtext1: Color::rgb(198, 198, 206),
    subtext0: Color::rgb(158, 158, 168),
    overlay0: Color::rgb(112, 112, 122),
    surface1: Color::rgb(66, 66, 74),
    surface0: Color::rgb(42, 42, 48),
    mantle: Color::rgb(23, 23, 27),
    crust: Color::rgb(14, 14, 17),
};

/// Minimal neutral monochrome paper light palette with crisp ink hierarchy.
pub const MONOTONE_LIGHT: ThemePalette = ThemePalette {
    id: ColorPaletteId::Monotone,
    is_light: true,
    accent: Color::rgb(42, 42, 50),
    red: Color::rgb(158, 66, 74),
    peach: Color::rgb(154, 102, 54),
    green: Color::rgb(58, 126, 72),
    teal: Color::rgb(50, 118, 124),
    blue: Color::rgb(62, 92, 144),
    text: Color::rgb(24, 24, 30),
    subtext1: Color::rgb(58, 58, 68),
    subtext0: Color::rgb(88, 88, 98),
    overlay0: Color::rgb(118, 118, 130),
    surface1: Color::rgb(196, 196, 206),
    surface0: Color::rgb(220, 220, 228),
    mantle: Color::rgb(235, 235, 240),
    crust: Color::rgb(246, 246, 249),
};

pub const TOKYO_NIGHT: ThemePalette = ThemePalette {
    id: ColorPaletteId::TokyoNight,
    is_light: false,
    accent: Color::rgb(187, 154, 247),
    red: Color::rgb(247, 118, 142),
    peach: Color::rgb(255, 158, 100),
    green: Color::rgb(158, 206, 106),
    teal: Color::rgb(115, 218, 202),
    blue: Color::rgb(122, 162, 247),
    text: Color::rgb(192, 202, 245),
    subtext1: Color::rgb(169, 177, 214),
    subtext0: Color::rgb(140, 149, 189),
    overlay0: Color::rgb(86, 95, 137),
    surface1: Color::rgb(59, 66, 97),
    surface0: Color::rgb(41, 46, 66),
    mantle: Color::rgb(26, 27, 38),
    crust: Color::rgb(22, 22, 30),
};

pub const TOKYO_NIGHT_DAY: ThemePalette = ThemePalette {
    id: ColorPaletteId::TokyoNight,
    is_light: true,
    accent: Color::rgb(120, 71, 189),
    red: Color::rgb(198, 42, 68),
    peach: Color::rgb(177, 92, 0),
    green: Color::rgb(72, 126, 48),
    teal: Color::rgb(0, 113, 151),
    blue: Color::rgb(46, 104, 196),
    text: Color::rgb(44, 51, 82),
    subtext1: Color::rgb(66, 74, 108),
    subtext0: Color::rgb(90, 99, 132),
    overlay0: Color::rgb(118, 126, 156),
    surface1: Color::rgb(176, 182, 202),
    surface0: Color::rgb(206, 210, 224),
    mantle: Color::rgb(224, 226, 235),
    crust: Color::rgb(236, 238, 244),
};

pub const GRUVBOX_DARK: ThemePalette = ThemePalette {
    id: ColorPaletteId::GruvboxDark,
    is_light: false,
    accent: Color::rgb(211, 134, 155),
    red: Color::rgb(251, 73, 52),
    peach: Color::rgb(254, 128, 25),
    green: Color::rgb(184, 187, 38),
    teal: Color::rgb(142, 192, 124),
    blue: Color::rgb(131, 165, 152),
    text: Color::rgb(235, 219, 178),
    subtext1: Color::rgb(213, 196, 161),
    subtext0: Color::rgb(189, 174, 147),
    overlay0: Color::rgb(146, 131, 116),
    surface1: Color::rgb(80, 73, 69),
    surface0: Color::rgb(60, 56, 54),
    mantle: Color::rgb(40, 40, 40),
    crust: Color::rgb(29, 32, 33),
};

pub const GRUVBOX_LIGHT: ThemePalette = ThemePalette {
    id: ColorPaletteId::GruvboxDark,
    is_light: true,
    accent: Color::rgb(143, 63, 113),
    red: Color::rgb(157, 0, 6),
    peach: Color::rgb(175, 58, 3),
    green: Color::rgb(108, 116, 14),
    teal: Color::rgb(66, 123, 88),
    blue: Color::rgb(7, 102, 120),
    text: Color::rgb(52, 48, 46),
    subtext1: Color::rgb(80, 73, 69),
    subtext0: Color::rgb(102, 92, 84),
    overlay0: Color::rgb(124, 111, 100),
    surface1: Color::rgb(189, 174, 147),
    surface0: Color::rgb(220, 206, 174),
    mantle: Color::rgb(238, 224, 188),
    crust: Color::rgb(251, 241, 199),
};

pub const NORD: ThemePalette = ThemePalette {
    id: ColorPaletteId::Nord,
    is_light: false,
    accent: Color::rgb(136, 192, 208),
    red: Color::rgb(191, 97, 106),
    peach: Color::rgb(208, 135, 112),
    green: Color::rgb(163, 190, 140),
    teal: Color::rgb(143, 188, 187),
    blue: Color::rgb(129, 161, 193),
    text: Color::rgb(236, 239, 244),
    subtext1: Color::rgb(229, 233, 240),
    subtext0: Color::rgb(216, 222, 233),
    overlay0: Color::rgb(123, 136, 161),
    surface1: Color::rgb(76, 86, 106),
    surface0: Color::rgb(59, 66, 82),
    mantle: Color::rgb(46, 52, 64),
    crust: Color::rgb(36, 41, 51),
};

pub const NORD_LIGHT: ThemePalette = ThemePalette {
    id: ColorPaletteId::Nord,
    is_light: true,
    accent: Color::rgb(62, 104, 148),
    red: Color::rgb(168, 62, 74),
    peach: Color::rgb(174, 92, 54),
    green: Color::rgb(78, 126, 62),
    teal: Color::rgb(48, 122, 126),
    blue: Color::rgb(68, 108, 152),
    text: Color::rgb(42, 48, 60),
    subtext1: Color::rgb(62, 70, 88),
    subtext0: Color::rgb(82, 92, 114),
    overlay0: Color::rgb(112, 124, 148),
    surface1: Color::rgb(184, 194, 212),
    surface0: Color::rgb(214, 221, 232),
    mantle: Color::rgb(229, 233, 240),
    crust: Color::rgb(240, 243, 248),
};

pub const ROSE_PINE: ThemePalette = ThemePalette {
    id: ColorPaletteId::RosePine,
    is_light: false,
    accent: Color::rgb(196, 167, 231),
    red: Color::rgb(235, 111, 146),
    peach: Color::rgb(246, 193, 119),
    green: Color::rgb(156, 207, 216),
    teal: Color::rgb(156, 207, 216),
    blue: Color::rgb(110, 168, 198),
    text: Color::rgb(224, 222, 244),
    subtext1: Color::rgb(186, 182, 212),
    subtext0: Color::rgb(144, 140, 170),
    overlay0: Color::rgb(110, 106, 134),
    surface1: Color::rgb(64, 61, 82),
    surface0: Color::rgb(38, 35, 58),
    mantle: Color::rgb(31, 29, 46),
    crust: Color::rgb(25, 23, 36),
};

pub const ROSE_PINE_DAWN: ThemePalette = ThemePalette {
    id: ColorPaletteId::RosePine,
    is_light: true,
    accent: Color::rgb(128, 92, 164),
    red: Color::rgb(180, 66, 98),
    peach: Color::rgb(186, 112, 34),
    green: Color::rgb(40, 105, 131),
    teal: Color::rgb(68, 128, 142),
    blue: Color::rgb(40, 105, 131),
    text: Color::rgb(72, 67, 100),
    subtext1: Color::rgb(96, 91, 124),
    subtext0: Color::rgb(116, 111, 144),
    overlay0: Color::rgb(138, 133, 162),
    surface1: Color::rgb(204, 198, 204),
    surface0: Color::rgb(232, 224, 220),
    mantle: Color::rgb(242, 233, 225),
    crust: Color::rgb(250, 244, 237),
};

pub const KANAGAWA: ThemePalette = ThemePalette {
    id: ColorPaletteId::Kanagawa,
    is_light: false,
    accent: Color::rgb(149, 127, 184),
    red: Color::rgb(228, 104, 118),
    peach: Color::rgb(255, 160, 102),
    green: Color::rgb(152, 187, 108),
    teal: Color::rgb(122, 168, 159),
    blue: Color::rgb(126, 156, 216),
    text: Color::rgb(220, 215, 186),
    subtext1: Color::rgb(200, 192, 147),
    subtext0: Color::rgb(166, 166, 156),
    overlay0: Color::rgb(114, 113, 105),
    surface1: Color::rgb(84, 84, 109),
    surface0: Color::rgb(54, 54, 70),
    mantle: Color::rgb(31, 31, 40),
    crust: Color::rgb(22, 22, 29),
};

pub const KANAGAWA_LOTUS: ThemePalette = ThemePalette {
    id: ColorPaletteId::Kanagawa,
    is_light: true,
    accent: Color::rgb(98, 76, 131),
    red: Color::rgb(196, 62, 74),
    peach: Color::rgb(184, 96, 26),
    green: Color::rgb(88, 124, 54),
    teal: Color::rgb(78, 122, 116),
    blue: Color::rgb(72, 108, 162),
    text: Color::rgb(64, 64, 78),
    subtext1: Color::rgb(84, 84, 100),
    subtext0: Color::rgb(106, 106, 122),
    overlay0: Color::rgb(128, 126, 134),
    surface1: Color::rgb(194, 188, 162),
    surface0: Color::rgb(222, 215, 178),
    mantle: Color::rgb(235, 228, 188),
    crust: Color::rgb(244, 238, 200),
};

pub const EVERFOREST_DARK: ThemePalette = ThemePalette {
    id: ColorPaletteId::EverforestDark,
    is_light: false,
    accent: Color::rgb(167, 192, 128),
    red: Color::rgb(230, 126, 128),
    peach: Color::rgb(230, 152, 117),
    green: Color::rgb(167, 192, 128),
    teal: Color::rgb(131, 192, 146),
    blue: Color::rgb(127, 187, 179),
    text: Color::rgb(211, 198, 170),
    subtext1: Color::rgb(185, 176, 154),
    subtext0: Color::rgb(157, 169, 160),
    overlay0: Color::rgb(122, 132, 120),
    surface1: Color::rgb(79, 88, 88),
    surface0: Color::rgb(61, 72, 77),
    mantle: Color::rgb(45, 53, 59),
    crust: Color::rgb(35, 42, 46),
};

pub const EVERFOREST_LIGHT: ThemePalette = ThemePalette {
    id: ColorPaletteId::EverforestDark,
    is_light: true,
    accent: Color::rgb(96, 122, 24),
    red: Color::rgb(198, 66, 70),
    peach: Color::rgb(188, 92, 34),
    green: Color::rgb(96, 122, 24),
    teal: Color::rgb(46, 126, 98),
    blue: Color::rgb(48, 118, 132),
    text: Color::rgb(68, 80, 86),
    subtext1: Color::rgb(90, 102, 108),
    subtext0: Color::rgb(112, 124, 126),
    overlay0: Color::rgb(134, 144, 138),
    surface1: Color::rgb(198, 192, 168),
    surface0: Color::rgb(226, 220, 196),
    mantle: Color::rgb(240, 235, 212),
    crust: Color::rgb(252, 246, 224),
};

#[cfg(test)]
mod tests {
    use super::*;

    fn rel_luminance(c: Color) -> f64 {
        let lin = |ch: u8| {
            let s = f64::from(ch) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast_ratio(a: Color, b: Color) -> f64 {
        let la = rel_luminance(a);
        let lb = rel_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn all_palettes_round_trip_string_and_index() {
        for pal_id in ColorPaletteId::ALL {
            assert_eq!(ColorPaletteId::from_index(pal_id.index()), pal_id);
            assert_eq!(ColorPaletteId::parse(pal_id.as_str()), Some(pal_id));
            assert_eq!(pal_id.palette().id, pal_id);
        }
        assert_eq!(
            ColorPaletteId::parse("minimal_neutral"),
            Some(ColorPaletteId::Monotone)
        );
        assert_eq!(
            ColorPaletteId::parse("mocha"),
            Some(ColorPaletteId::CatppuccinMocha)
        );
    }

    #[test]
    fn color_scheme_preference_round_trips_and_follows_portal_and_env() {
        for pref in ColorSchemePreference::ALL {
            assert_eq!(ColorSchemePreference::from_index(pref.index()), pref);
            assert_eq!(ColorSchemePreference::parse(pref.as_str()), Some(pref));
        }
        assert_eq!(
            ColorSchemePreference::System.resolve(PortalColorScheme::PreferDark),
            ResolvedColorScheme::Dark
        );
        assert_eq!(
            ColorSchemePreference::System.resolve(PortalColorScheme::PreferLight),
            ResolvedColorScheme::Light
        );
        assert_eq!(
            ColorSchemePreference::Dark.resolve(PortalColorScheme::PreferLight),
            ResolvedColorScheme::Dark
        );
        assert_eq!(
            ColorSchemePreference::Light.resolve(PortalColorScheme::PreferDark),
            ResolvedColorScheme::Light
        );

        assert_eq!(
            detect_env_color_scheme(Some("Adwaita:dark"), None),
            Some(ResolvedColorScheme::Dark)
        );
        assert_eq!(
            detect_env_color_scheme(Some("Adwaita:light"), None),
            Some(ResolvedColorScheme::Light)
        );
        assert_eq!(
            detect_env_color_scheme(Some("Colloid-Light"), None),
            Some(ResolvedColorScheme::Light)
        );
        assert_eq!(
            detect_env_color_scheme(None, Some("15;0")),
            Some(ResolvedColorScheme::Dark)
        );
        assert_eq!(
            detect_env_color_scheme(None, Some("0;15")),
            Some(ResolvedColorScheme::Light)
        );
        assert_eq!(
            detect_env_color_scheme(None, Some("0;default;15")),
            Some(ResolvedColorScheme::Light)
        );
        assert_eq!(detect_env_color_scheme(None, None), None);
    }

    #[test]
    fn all_sixteen_dark_and_light_palettes_have_distinct_keys_and_wcag_contrast() {
        let mut keys = std::collections::HashSet::new();
        for pal_id in ColorPaletteId::ALL {
            for scheme in [ResolvedColorScheme::Dark, ResolvedColorScheme::Light] {
                let p = pal_id.palette_for(scheme);
                assert_eq!(p.id, pal_id);
                assert_eq!(p.is_light, scheme.is_light());
                assert!(
                    keys.insert(p.cache_key_u8()),
                    "duplicate cache_key_u8 for {pal_id:?}/{scheme:?}"
                );
                let l_crust = rel_luminance(p.crust);
                let l_text = rel_luminance(p.text);
                if p.is_light {
                    assert!(
                        l_crust > l_text,
                        "{pal_id:?} light crust must be brighter than text"
                    );
                } else {
                    assert!(
                        l_crust < l_text,
                        "{pal_id:?} dark crust must be darker than text"
                    );
                }
                let text_crust = contrast_ratio(p.text, p.crust);
                let text_mantle = contrast_ratio(p.text, p.mantle);
                let accent_crust = contrast_ratio(p.accent, p.crust);
                assert!(
                    text_crust >= 5.0,
                    "{pal_id:?}/{scheme:?} text/crust contrast too low: {text_crust:.2}"
                );
                assert!(
                    text_mantle >= 4.5,
                    "{pal_id:?}/{scheme:?} text/mantle contrast too low: {text_mantle:.2}"
                );
                assert!(
                    accent_crust >= 3.2,
                    "{pal_id:?}/{scheme:?} accent/crust contrast too low: {accent_crust:.2}"
                );
            }
        }
        assert_eq!(keys.len(), 16);
    }
}
