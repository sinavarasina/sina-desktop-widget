//! Launcher logo button and asset loader for the far left of the top bar.

use sina_core::config::expand_tilde_path;
use sina_core::palette::ThemePalette;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{HostEnv, WidgetCtx};
use sina_ui::theme::{BAR_HEIGHT, LOGO_MIN_WIDTH, LOGO_PAD_LEFT, LOGO_PAD_RIGHT};
use waywi::prelude::*;

use crate::WorkspacesMsg;

/// Fallback Nerd Font launcher glyph used when no custom or embedded logo asset is loaded.
const FALLBACK_LOGO_GLYPH: &str = "\u{f30d}";
/// Rasterization target edge size (px) for SVG logos so crisp rendering survives HiDPI scaling.
const LOGO_SVG_RASTER_PX: u32 = 64;

#[cfg(feature = "embedded-logo")]
const EMBEDDED_LOGO_SVG: &str = include_str!("../assets/logo/gentoo-mauve.svg");

#[cfg(feature = "embedded-logo")]
pub(crate) fn tint_embedded_logo_svg(palette: &ThemePalette) -> String {
    EMBEDDED_LOGO_SVG
        .replace("#cba6f7", &palette.accent_hex())
        .replace("rgb(203, 166, 247)", &palette.accent_rgb_css())
}

#[cfg(feature = "embedded-logo")]
fn load_embedded_logo(
    palette: &ThemePalette,
    ctx: &mut WidgetCtx<'_, WorkspacesMsg>,
) -> Option<ImageAsset> {
    let svg = tint_embedded_logo_svg(palette);
    ctx.bridge_mut()
        .load_image_bytes_sized(svg.as_bytes(), LOGO_SVG_RASTER_PX)
        .ok()
}

#[cfg(not(feature = "embedded-logo"))]
fn load_embedded_logo(
    _palette: &ThemePalette,
    _ctx: &mut WidgetCtx<'_, WorkspacesMsg>,
) -> Option<ImageAsset> {
    None
}

/// Loads the configured custom logo from disk or falls back to the palette-tinted embedded SVG
/// (when the `embedded-logo` feature is enabled), returning `(asset, error)`.
pub(crate) fn load_logo_asset(
    logo_path: &str,
    palette: &ThemePalette,
    ctx: &mut WidgetCtx<'_, WorkspacesMsg>,
) -> (Option<ImageAsset>, Option<String>) {
    let trimmed = logo_path.trim();
    if !trimmed.is_empty() {
        let resolved = expand_tilde_path(trimmed);
        if !resolved.is_file() {
            return (None, Some(format!("Not found: {}", resolved.display())));
        }
        return match ctx
            .bridge_mut()
            .load_image_sized(&resolved, LOGO_SVG_RASTER_PX)
        {
            Ok(asset) => (Some(asset), None),
            Err(err) => (None, Some(format!("Load failed: {err}"))),
        };
    }

    (load_embedded_logo(palette, ctx), None)
}

/// Optional multiplicative color tint applied to the top-bar launcher logo (`Image::tint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LogoTintMode {
    #[default]
    None,
    Accent,
    Text,
}

impl LogoTintMode {
    pub const ALL: [Self; 3] = [Self::None, Self::Accent, Self::Text];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Accent => "accent",
            Self::Text => "text",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "Original",
            Self::Accent => "Accent",
            Self::Text => "Text",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "original" | "off" => Some(Self::None),
            "accent" | "theme" => Some(Self::Accent),
            "text" | "mono" | "monochrome" => Some(Self::Text),
            _ => None,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::Accent => 1,
            Self::Text => 2,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Accent,
            2 => Self::Text,
            _ => Self::None,
        }
    }

    #[must_use]
    pub const fn resolve_color(self, palette: &ThemePalette) -> Option<Color> {
        match self {
            Self::None => None,
            Self::Accent => Some(palette.accent),
            Self::Text => Some(palette.text),
        }
    }
}

/// Builds the clickable far-left launcher logo segment.
pub(crate) fn build_logo(
    logo_asset: Option<ImageAsset>,
    tint_mode: LogoTintMode,
    env: &HostEnv<'_>,
) -> Element<WorkspacesMsg> {
    let img: Element<WorkspacesMsg> = if let Some(asset) = logo_asset {
        image(asset)
            .size((px(LOGO_MIN_WIDTH), px(18.0)))
            .fit(ImageFit::Contain)
            .when_some(tint_mode.resolve_color(env.palette), Image::tint)
            .into()
    } else {
        text(FALLBACK_LOGO_GLYPH)
            .font(env.fonts.ui.clone())
            .font_size(px(14.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(env.palette.accent)
            .into()
    };

    row()
        .key("custom-logo")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(env.palette.crust)
        .padding(Edges::new(
            px(0.0),
            px(LOGO_PAD_RIGHT),
            px(0.0),
            px(LOGO_PAD_LEFT),
        ))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(WorkspacesMsg::Hover(BarHoverTarget::Logo))
        .on_leave(WorkspacesMsg::Leave(BarHoverTarget::Logo))
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Left)).then_some(WorkspacesMsg::LogoClick)
        })
        .child(img)
        .into()
}

#[cfg(all(test, feature = "embedded-logo"))]
mod tests {
    use sina_core::palette::{MONOTONE, NORD};

    use super::tint_embedded_logo_svg;

    #[test]
    fn embedded_logo_replaces_both_hex_and_css_rgb_accents() {
        let nord_svg = tint_embedded_logo_svg(&NORD);
        assert!(nord_svg.contains(&NORD.accent_hex()));
        assert!(nord_svg.contains(&NORD.accent_rgb_css()));
        assert!(!nord_svg.contains("#cba6f7"));
        assert!(!nord_svg.contains("rgb(203, 166, 247)"));

        let mono_svg = tint_embedded_logo_svg(&MONOTONE);
        assert!(mono_svg.contains(&MONOTONE.accent_hex()));
        assert!(mono_svg.contains(&MONOTONE.accent_rgb_css()));
    }
}
