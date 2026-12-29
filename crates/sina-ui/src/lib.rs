//! Shared theme-aware sharp `0px` UI primitives, Powerline separators, popup shells,
//! rotating reels, tooltips, and metric badges.

pub mod chart;
pub mod metric;
pub mod popup_shell;
pub mod reel;
pub mod scrollbar;
pub mod separators;
pub mod text;
pub mod text_input;
pub mod theme;
pub mod tooltip;

pub use sina_core::palette::{
    ColorPaletteId, ColorSchemePreference, PaletteRole, ResolvedColorScheme, ThemePalette,
};
pub use sina_core::types::ThemeFonts;
