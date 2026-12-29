//! Launcher logo button and asset loader for the far left of the top bar.

use std::path::{Path, PathBuf};

use sina_core::config::expand_tilde_path;
use sina_core::palette::ThemePalette;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{HostEnv, WidgetCtx};
use sina_ui::theme::{BAR_HEIGHT, LOGO_MIN_WIDTH, LOGO_PAD_LEFT, LOGO_PAD_RIGHT};
use waywi::prelude::*;

use crate::WorkspacesMsg;

/// Fallback Nerd Font Linux Tux penguin glyph (`nf-fa-linux`) used when no custom,
/// auto-detected distro, or embedded logo asset is available.
const FALLBACK_LOGO_GLYPH: &str = "\u{f17c}";
/// Rasterization target edge size (px) for SVG logos so crisp rendering survives HiDPI scaling.
const LOGO_SVG_RASTER_PX: u32 = 64;
/// Supported image extensions ordered by scaling crispness for direct logo lookup.
const DIRECT_LOGO_EXTS: [&str; 3] = ["svg", "png", "webp"];
/// Standard Freedesktop `os-release(5)` locations in priority order.
const OS_RELEASE_PATHS: [&str; 2] = ["/etc/os-release", "/usr/lib/os-release"];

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

/// Result of resolving and decoding the top-bar launcher logo.
pub(crate) struct LoadedLogo {
    pub asset: Option<ImageAsset>,
    pub error: Option<String>,
    pub uses_embedded: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct OsReleaseLogoMeta {
    logo: Option<String>,
    id: Option<String>,
    id_like: Vec<String>,
}

fn unquote_os_release_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\'
                && let Some(escaped) = chars.next()
            {
                out.push(escaped);
                continue;
            }
            out.push(ch);
        }
        return out;
    }
    if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

fn parse_os_release_logo_meta(contents: &str) -> OsReleaseLogoMeta {
    let mut meta = OsReleaseLogoMeta::default();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let value = unquote_os_release_value(val);
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "LOGO" => meta.logo = Some(value.to_owned()),
            "ID" => meta.id = Some(value.to_ascii_lowercase()),
            "ID_LIKE" => {
                meta.id_like = value
                    .split_ascii_whitespace()
                    .map(str::to_ascii_lowercase)
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            _ => {}
        }
    }
    meta
}

fn read_os_release_logo_meta() -> OsReleaseLogoMeta {
    for path in OS_RELEASE_PATHS {
        if let Ok(contents) = std::fs::read_to_string(path) {
            return parse_os_release_logo_meta(&contents);
        }
    }
    OsReleaseLogoMeta::default()
}

fn push_unique_candidate(out: &mut Vec<String>, candidate: String) {
    if !candidate.is_empty() && !out.iter().any(|existing| existing == &candidate) {
        out.push(candidate);
    }
}

fn push_distro_id_variants(out: &mut Vec<String>, id: &str) {
    let clean = id.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return;
    }
    push_unique_candidate(out, format!("distributor-logo-{clean}"));
    push_unique_candidate(out, format!("{clean}-logo-icon"));
    push_unique_candidate(out, format!("{clean}-logo"));
    push_unique_candidate(out, clean);
}

/// Ordered candidate icon names derived from Freedesktop `os-release(5)` fields.
fn distro_logo_candidates(meta: &OsReleaseLogoMeta) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(logo) = meta.logo.as_deref() {
        push_unique_candidate(&mut out, logo.trim().to_owned());
    }
    if let Some(id) = meta.id.as_deref() {
        push_distro_id_variants(&mut out, id);
    }
    push_unique_candidate(&mut out, String::from("distributor-logo"));
    for like in &meta.id_like {
        push_distro_id_variants(&mut out, like);
    }
    out
}

fn push_unique_dir(out: &mut Vec<PathBuf>, dir: PathBuf) {
    if !out.iter().any(|existing| existing == &dir) {
        out.push(dir);
    }
}

/// Standard top-level icon/pixmap directories where distros install standalone logo files
/// (for example `/usr/share/icons/cachyos.svg` or `/usr/share/pixmaps/archlinux-logo.svg`).
fn direct_logo_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(data_home) = std::env::var("XDG_DATA_HOME")
        && !data_home.trim().is_empty()
    {
        push_unique_dir(&mut dirs, PathBuf::from(data_home.trim()).join("icons"));
    } else if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        push_unique_dir(
            &mut dirs,
            PathBuf::from(home.trim()).join(".local/share/icons"),
        );
    }

    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| String::from("/usr/local/share:/usr/share"));
    for raw_base in data_dirs.split(':').filter(|s| !s.trim().is_empty()) {
        let base = PathBuf::from(raw_base.trim());
        push_unique_dir(&mut dirs, base.join("icons"));
        push_unique_dir(&mut dirs, base.join("pixmaps"));
    }
    push_unique_dir(&mut dirs, PathBuf::from("/usr/share/distro-logos"));
    dirs
}

fn has_supported_logo_ext(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    DIRECT_LOGO_EXTS
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")))
}

fn find_direct_logo_file(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return None;
    }
    for dir in dirs {
        if has_supported_logo_ext(trimmed) {
            let candidate = dir.join(trimmed);
            if candidate.is_file() {
                return Some(candidate);
            }
            continue;
        }
        for ext in DIRECT_LOGO_EXTS {
            let candidate = dir.join(format!("{trimmed}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn load_distro_logo(ctx: &mut WidgetCtx<'_, WorkspacesMsg>) -> Option<ImageAsset> {
    let meta = read_os_release_logo_meta();
    let candidates = distro_logo_candidates(&meta);
    let direct_dirs = direct_logo_dirs();
    let preferred_px = u16::try_from(LOGO_SVG_RASTER_PX).unwrap_or(64);
    let (bridge, icon_lookup, _) = ctx.asset_tools_mut();

    for name in &candidates {
        if let Some(path) = icon_lookup.resolve(name, preferred_px)
            && let Ok(asset) = bridge.load_image_sized(&path, LOGO_SVG_RASTER_PX)
        {
            return Some(asset);
        }
        if let Some(path) = find_direct_logo_file(name, &direct_dirs)
            && let Ok(asset) = bridge.load_image_sized(&path, LOGO_SVG_RASTER_PX)
        {
            return Some(asset);
        }
    }
    None
}

/// Loads the configured custom logo from disk, or auto-detects the host Linux distribution's
/// built-in logo via `/etc/os-release` and standard XDG icon/pixmap paths, falling back to
/// the optional `embedded-logo` asset and finally the Tux penguin glyph.
pub(crate) fn load_logo_asset(
    logo_path: &str,
    palette: &ThemePalette,
    ctx: &mut WidgetCtx<'_, WorkspacesMsg>,
) -> LoadedLogo {
    let trimmed = logo_path.trim();
    if !trimmed.is_empty() {
        let resolved = expand_tilde_path(trimmed);
        if !resolved.is_file() {
            return LoadedLogo {
                asset: None,
                error: Some(format!("Not found: {}", resolved.display())),
                uses_embedded: false,
            };
        }
        return match ctx
            .bridge_mut()
            .load_image_sized(&resolved, LOGO_SVG_RASTER_PX)
        {
            Ok(asset) => LoadedLogo {
                asset: Some(asset),
                error: None,
                uses_embedded: false,
            },
            Err(err) => LoadedLogo {
                asset: None,
                error: Some(format!("Load failed: {err}")),
                uses_embedded: false,
            },
        };
    }

    if let Some(asset) = load_distro_logo(ctx) {
        return LoadedLogo {
            asset: Some(asset),
            error: None,
            uses_embedded: false,
        };
    }

    if let Some(asset) = load_embedded_logo(palette, ctx) {
        return LoadedLogo {
            asset: Some(asset),
            error: None,
            uses_embedded: true,
        };
    }

    LoadedLogo {
        asset: None,
        error: None,
        uses_embedded: false,
    }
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
        let glyph_color = match tint_mode {
            LogoTintMode::Text => env.palette.text,
            LogoTintMode::None | LogoTintMode::Accent => env.palette.accent,
        };
        text(FALLBACK_LOGO_GLYPH)
            .font(env.fonts.ui.clone())
            .font_size(px(14.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(glyph_color)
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{
        FALLBACK_LOGO_GLYPH, OsReleaseLogoMeta, distro_logo_candidates, find_direct_logo_file,
        parse_os_release_logo_meta,
    };

    #[test]
    fn fallback_logo_glyph_is_linux_tux() {
        assert_eq!(FALLBACK_LOGO_GLYPH, "\u{f17c}");
    }

    #[test]
    fn os_release_parser_extracts_logo_id_and_id_like() {
        let sample = r#"
# comment
NAME="CachyOS Linux"
ID=cachyos
ID_LIKE="arch linux"
LOGO="cachyos"
"#;
        let meta = parse_os_release_logo_meta(sample);
        assert_eq!(
            meta,
            OsReleaseLogoMeta {
                logo: Some(String::from("cachyos")),
                id: Some(String::from("cachyos")),
                id_like: vec![String::from("arch"), String::from("linux")],
            }
        );
    }

    #[test]
    fn distro_logo_candidates_prioritize_logo_then_id_then_generic_then_id_like() {
        let meta = OsReleaseLogoMeta {
            logo: Some(String::from("cachyos")),
            id: Some(String::from("cachyos")),
            id_like: vec![String::from("arch")],
        };
        let candidates = distro_logo_candidates(&meta);
        assert_eq!(candidates.first().map(String::as_str), Some("cachyos"));
        let id_pos = candidates
            .iter()
            .position(|c| c == "distributor-logo-cachyos")
            .unwrap();
        let generic_pos = candidates
            .iter()
            .position(|c| c == "distributor-logo")
            .unwrap();
        let like_pos = candidates.iter().position(|c| c == "arch-logo").unwrap();
        assert!(id_pos < generic_pos);
        assert!(generic_pos < like_pos);
        // "cachyos" should appear only once despite matching both LOGO and ID.
        assert_eq!(
            candidates
                .iter()
                .filter(|c| c.as_str() == "cachyos")
                .count(),
            1
        );
    }

    #[test]
    fn direct_logo_lookup_prefers_svg_and_rejects_path_traversal() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sina-distro-logo-test-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let png = dir.join("mydistro.png");
        let svg = dir.join("mydistro.svg");
        fs::write(&png, b"png").unwrap();
        assert_eq!(
            find_direct_logo_file("mydistro", std::slice::from_ref(&dir)),
            Some(png.clone())
        );

        fs::write(&svg, b"<svg/>").unwrap();
        assert_eq!(
            find_direct_logo_file("mydistro", std::slice::from_ref(&dir)),
            Some(svg)
        );
        assert_eq!(
            find_direct_logo_file("mydistro.png", std::slice::from_ref(&dir)),
            Some(png)
        );
        assert_eq!(
            find_direct_logo_file("../etc/passwd", std::slice::from_ref(&dir)),
            None
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "embedded-logo")]
    #[test]
    fn embedded_logo_replaces_both_hex_and_css_rgb_accents() {
        use sina_core::palette::{MONOTONE, NORD};

        use super::tint_embedded_logo_svg;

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
