//! System tray entry deduplication, icon asset caching, and DBusMenu popup state.

use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;

use sina_core::asset::PathAssetCache;
use sina_core::widget::RuntimeBridge;
use waywi::dbus::{TrayIconPixmap, TrayMenuItem, TrayStatus};
use waywi::desktop::icons::XdgIconLookup;
use waywi::prelude::*;

/// Minimum source raster dimension (2x supersampled for `TRAY_ICON_SIZE`) so both XDG SVGs and
/// StatusNotifier pixmaps downscale cleanly instead of upscaling 16px bitmaps.
const TRAY_ICON_SOURCE_PX: u16 = 32;

/// One registered StatusNotifierItem entry with its resolved icon handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayEntry {
    pub snapshot: TrayItemSnapshot,
    pub icon: Option<ImageAsset>,
    pub icon_signature: String,
}

/// Active DBusMenu popup state with nested submenu navigation stack.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayMenuPopup {
    pub service: String,
    pub bus_name: String,
    pub menu_path: String,
    pub anchor_x: f32,
    pub items: Vec<TrayMenuItem>,
    /// Active submenu navigation stack `(parent_id, label, items)` for nested DBusMenu levels.
    pub submenu_stack: Vec<(i32, String, Vec<TrayMenuItem>)>,
    /// Parent item ID currently awaiting an asynchronous `dbus.tray().submenu_layout(...)` reply.
    pub pending_submenu_parent: Option<i32>,
}

impl TrayMenuPopup {
    #[must_use]
    pub fn active_items(&self) -> &[TrayMenuItem] {
        self.submenu_stack
            .last()
            .map_or(self.items.as_slice(), |(_, _, items)| items.as_slice())
    }

    #[must_use]
    pub fn active_submenu_title(&self) -> Option<&str> {
        self.submenu_stack
            .last()
            .map(|(_, title, _)| title.as_str())
    }
}

/// Pending asynchronous `com.canonical.dbusmenu` layout fetch triggered on tray right-click.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingTrayMenu {
    pub service: String,
    pub bus_name: String,
    pub object_path: String,
    pub menu_path: String,
    pub anchor_x: f32,
}

pub(crate) fn upsert_tray_entry_into(entries: &mut Vec<TrayEntry>, new_entry: TrayEntry) {
    if let Some(pos) = entries
        .iter()
        .position(|e| same_tray_identity(&e.snapshot, &new_entry.snapshot))
    {
        entries[pos] = new_entry;
    } else {
        entries.push(new_entry);
    }
}

fn same_tray_identity(a: &TrayItemSnapshot, b: &TrayItemSnapshot) -> bool {
    if a.service == b.service {
        return true;
    }
    if !a.bus_name.is_empty() && a.bus_name == b.bus_name && a.object_path == b.object_path {
        return true;
    }
    !a.id.is_empty() && a.id == b.id && a.object_path == b.object_path && a.menu_path == b.menu_path
}

/// Resolves a `TrayItemSnapshot` icon into a cached `ImageAsset` without re-decoding unchanged items.
pub(crate) fn resolve_tray_icon(
    entry: &TrayItemSnapshot,
    icon_lookup: &mut XdgIconLookup,
    path_cache: &mut PathAssetCache,
    bridge: &mut dyn RuntimeBridge,
) -> (Option<ImageAsset>, String) {
    let icon_name =
        if entry.status == TrayStatus::NeedsAttention && !entry.attention_icon_name.is_empty() {
            entry.attention_icon_name.as_str()
        } else {
            entry.icon_name.as_str()
        };

    if !icon_name.is_empty() {
        let sig = format!("name:{icon_name}");
        if let Some(&cached) = path_cache.get(&sig) {
            return (Some(cached), sig);
        }
        if let Some(path) = icon_lookup.resolve(icon_name, TRAY_ICON_SOURCE_PX)
            && let Ok(asset) = bridge.load_image_sized(&path, u32::from(TRAY_ICON_SOURCE_PX))
        {
            path_cache.insert(sig.clone(), asset);
            return (Some(asset), sig);
        }
    }

    if let Some(pix) =
        TrayIconPixmap::best_for_size(&entry.icon_pixmap, i32::from(TRAY_ICON_SOURCE_PX))
        && let Some(rgba) = pix.to_rgba()
        && let (Ok(w), Ok(h)) = (u32::try_from(pix.width), u32::try_from(pix.height))
        && let Ok(asset) = bridge.load_raw_image(
            w,
            h,
            (w as usize) * 4,
            RawPixelFormat::Rgba8Straight,
            &rgba,
        )
    {
        let mut hasher = DefaultHasher::new();
        hasher.write(&rgba);
        let sig = format!("pix:{:016x}:{w}x{h}", hasher.finish());
        path_cache.insert(sig.clone(), asset);
        return (Some(asset), sig);
    }

    (None, String::new())
}
