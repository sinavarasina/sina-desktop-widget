//! Notification icon resolution (XDG icon names, paths, cached/raw pixels) and themed icon view.

use std::path::Path;

use sina_core::asset::PathAssetCache;
use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::RuntimeBridge;
use waywi::dbus::NotificationImageData;
use waywi::desktop::icons::XdgIconLookup;
use waywi::prelude::*;

use crate::storage::load_cached_icon;

const NOTIF_ICON_SOURCE_PX: u16 = 32;

/// Source hints used to lazily resolve a notification's icon image.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IconHints<'a> {
    pub app_icon: &'a str,
    pub desktop_entry: Option<&'a str>,
    pub image_path: Option<&'a str>,
    pub cached_icon_path: Option<&'a str>,
    pub image_data: Option<&'a NotificationImageData>,
}

pub(crate) fn resolve_notification_icon(
    hints: IconHints<'_>,
    icon_lookup: &mut XdgIconLookup,
    path_cache: &mut PathAssetCache,
    bridge: &mut dyn RuntimeBridge,
) -> Option<ImageAsset> {
    if let Some(raw) = hints.image_data
        && raw.width > 0
        && raw.height > 0
        && raw.bits_per_sample == 8
        && let (Ok(w), Ok(h)) = (u32::try_from(raw.width), u32::try_from(raw.height))
        && let Some(format) = match (raw.channels, raw.has_alpha) {
            (4, true) => Some(RawPixelFormat::Rgba8Straight),
            (3, false) => Some(RawPixelFormat::Rgb8),
            _ => None,
        }
    {
        let stride =
            usize::try_from(raw.rowstride).unwrap_or((w as usize) * format.bytes_per_pixel());
        if let Ok(asset) = bridge.load_raw_image(w, h, stride, format, &raw.data) {
            return Some(asset);
        }
    }

    if let Some(cached_path) = hints.cached_icon_path
        && !cached_path.is_empty()
    {
        let sig = format!("notif-cached:{cached_path}");
        if let Some(&cached) = path_cache.get(&sig) {
            return Some(cached);
        }
        if let Some(asset) = load_cached_icon(Path::new(cached_path), bridge) {
            path_cache.insert(sig, asset);
            return Some(asset);
        }
    }

    if let Some(path_str) = hints.image_path
        && !path_str.is_empty()
    {
        let normalized = path_str.strip_prefix("file://").unwrap_or(path_str);
        let sig = format!("notif-path:{normalized}");
        if let Some(&cached) = path_cache.get(&sig) {
            return Some(cached);
        }
        if Path::new(normalized).exists()
            && let Ok(asset) =
                bridge.load_image_sized(Path::new(normalized), u32::from(NOTIF_ICON_SOURCE_PX))
        {
            path_cache.insert(sig, asset);
            return Some(asset);
        }
    }

    for candidate in [Some(hints.app_icon), hints.desktop_entry]
        .into_iter()
        .flatten()
    {
        if candidate.is_empty() {
            continue;
        }
        let sig = format!("notif-name:{candidate}");
        if let Some(&cached) = path_cache.get(&sig) {
            return Some(cached);
        }
        if Path::new(candidate).is_absolute()
            && Path::new(candidate).exists()
            && let Ok(asset) =
                bridge.load_image_sized(Path::new(candidate), u32::from(NOTIF_ICON_SOURCE_PX))
        {
            path_cache.insert(sig, asset);
            return Some(asset);
        }
        if let Some(resolved) = icon_lookup.resolve(candidate, NOTIF_ICON_SOURCE_PX)
            && let Ok(asset) = bridge.load_image_sized(&resolved, u32::from(NOTIF_ICON_SOURCE_PX))
        {
            path_cache.insert(sig, asset);
            return Some(asset);
        }
    }

    None
}

/// Renders a clipped square notification image or themed bell/DND fallback glyph.
pub(crate) fn build_notif_icon<M: 'static>(
    asset: Option<ImageAsset>,
    dnd: bool,
    size: f32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<M> {
    if let Some(img) = asset {
        // `ImageFit::Cover` scales non-square icons beyond `size` on the longer axis; clip to
        // the exact square slot so wide/tall notification thumbnails never overflow siblings.
        stack()
            .size((px(size), px(size)))
            .clip(true)
            .child(image(img).size(Size::fill()).fit(ImageFit::Cover))
            .into()
    } else {
        let glyph_px = (size * 0.65).max(12.0);
        stack()
            .size((px(size), px(size)))
            .child(
                text(if dnd { "\u{f009b}" } else { "\u{f009a}" })
                    .font(fonts.ui.clone())
                    .font_size(px(glyph_px))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if dnd { palette.red } else { palette.overlay0 })
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
            .into()
    }
}
