//! Dynamic color palette presets (`ThemePalette`) and global edge geometry (`EdgeStyle`).

use std::sync::atomic::{AtomicU8, Ordering};

use waywi::prelude::Color;

static EDGE_STYLE_ATOMIC: AtomicU8 = AtomicU8::new(0);
static ROUNDED_STRENGTH_ATOMIC: AtomicU8 = AtomicU8::new(100);
static SHADOW_STRENGTH_ATOMIC: AtomicU8 = AtomicU8::new(50);

/// Default corner roundness multiplier (`100%` = gentle rounded radii).
pub const DEFAULT_ROUNDED_STRENGTH: u8 = 100;
/// Default drop/inset shadow strength (`50%`; `0%` disables shadows).
pub const DEFAULT_SHADOW_STRENGTH: u8 = 50;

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
            Self::Sharp => "Sharp (0px)",
            Self::Rounded => "Rounded (Gentle)",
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
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::Monotone => "Monotone",
            Self::TokyoNight => "Tokyo Night",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::Nord => "Nord",
            Self::RosePine => "Rose Pine",
            Self::Kanagawa => "Kanagawa",
            Self::EverforestDark => "Everforest Dark",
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
        match self {
            Self::CatppuccinMocha => &CATPPUCCIN_MOCHA,
            Self::Monotone => &MONOTONE,
            Self::TokyoNight => &TOKYO_NIGHT,
            Self::GruvboxDark => &GRUVBOX_DARK,
            Self::Nord => &NORD,
            Self::RosePine => &ROSE_PINE,
            Self::Kanagawa => &KANAGAWA,
            Self::EverforestDark => &EVERFOREST_DARK,
        }
    }
}

/// Complete semantic color palette shared across top bar, popups, screen tools, and visualizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub id: ColorPaletteId,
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

/// Minimal neutral monochrome graphite palette with crisp luminance hierarchy.
pub const MONOTONE: ThemePalette = ThemePalette {
    id: ColorPaletteId::Monotone,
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

pub const TOKYO_NIGHT: ThemePalette = ThemePalette {
    id: ColorPaletteId::TokyoNight,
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

pub const GRUVBOX_DARK: ThemePalette = ThemePalette {
    id: ColorPaletteId::GruvboxDark,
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

pub const NORD: ThemePalette = ThemePalette {
    id: ColorPaletteId::Nord,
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

pub const ROSE_PINE: ThemePalette = ThemePalette {
    id: ColorPaletteId::RosePine,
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

pub const KANAGAWA: ThemePalette = ThemePalette {
    id: ColorPaletteId::Kanagawa,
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

pub const EVERFOREST_DARK: ThemePalette = ThemePalette {
    id: ColorPaletteId::EverforestDark,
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
