//! Atomic disk persistence for notifications, cached icon blobs, and DND/Silent mode across reboots.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sina_core::fs_util::write_file_atomic;
use sina_core::widget::RuntimeBridge;
use waywi::dbus::NotificationImageData;
use waywi::prelude::{ImageAsset, RawPixelFormat};

pub const DEFAULT_MAX_RAM_NOTIFICATIONS: usize = 50;
pub const MAX_DISK_NOTIFICATIONS: usize = 500;
const ICON_CACHE_MAGIC: &[u8; 4] = b"WWIC";
const MAX_CACHED_ICON_DIM: u32 = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredNotification {
    pub id: u32,
    pub app_name: String,
    pub app_icon: String,
    pub desktop_entry: Option<String>,
    pub image_path: Option<String>,
    #[serde(default)]
    pub cached_icon_path: Option<String>,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub urgency: u8,
    #[serde(default)]
    pub resident: bool,
    pub received_epoch_secs: u64,
    pub read: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NotificationMode {
    /// Normal mode: notification popups/ticker and notification sounds are both enabled.
    #[default]
    Normal,
    /// No Sound Only: notification popups/ticker still show, but notification sounds are muted.
    Silent,
    /// Full Do Not Disturb: both popups/ticker and sounds are suppressed.
    Dnd,
}

impl NotificationMode {
    #[must_use]
    pub const fn mutes_sounds(self) -> bool {
        matches!(self, Self::Silent | Self::Dnd)
    }

    #[must_use]
    pub const fn suppresses_popups(self) -> bool {
        matches!(self, Self::Dnd)
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::Silent,
            Self::Silent => Self::Dnd,
            Self::Dnd => Self::Normal,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Off",
            Self::Silent => "No Sound",
            Self::Dnd => "DND",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Normal => "\u{f009a}",
            Self::Silent => "\u{f009e}",
            Self::Dnd => "\u{f009b}",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersistedStore {
    pub dnd: bool,
    #[serde(default)]
    pub mode: Option<NotificationMode>,
    pub items: Vec<StoredNotification>,
}

#[must_use]
pub(crate) fn default_store_path() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!(
            "sina-desktop-widget-notif-test-{}.json",
            std::process::id()
        ))
    }
    #[cfg(not(test))]
    {
        waywi::desktop::XdgBaseDirs::from_env()
            .state_home
            .map(|dir| dir.join("sina-desktop-widget").join("notifications.json"))
            .unwrap_or_else(|| PathBuf::from("/tmp/sina-desktop-widget-notifications.json"))
    }
}

#[must_use]
pub(crate) fn icon_cache_dir(store_path: &Path) -> PathBuf {
    store_path
        .parent()
        .unwrap_or_else(|| Path::new("/tmp"))
        .join("icons")
}

#[must_use]
pub(crate) fn load_store_from_disk(path: &Path) -> PersistedStore {
    let Ok(bytes) = std::fs::read(path) else {
        return PersistedStore::default();
    };
    serde_json::from_slice::<PersistedStore>(&bytes).unwrap_or_default()
}

pub(crate) fn save_store_to_disk(path: &Path, store: &PersistedStore) {
    if let Ok(json) = serde_json::to_vec(store) {
        // Best-effort atomic persistence; disk write failures must not panic the UI loop.
        let _ = write_file_atomic(path, &json);
    }
}

pub(crate) fn clear_icon_cache(store_path: &Path) {
    let dir = icon_cache_dir(store_path);
    if dir.exists() {
        // Best-effort cache cleanup; ignore errors if files were already removed externally.
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[must_use]
pub(crate) fn save_cached_icon(store_path: &Path, raw: &NotificationImageData) -> Option<String> {
    if raw.width <= 0 || raw.height <= 0 || raw.bits_per_sample != 8 {
        return None;
    }
    let src_w = u32::try_from(raw.width).ok()?;
    let src_h = u32::try_from(raw.height).ok()?;
    let channels = usize::try_from(raw.channels)
        .ok()
        .filter(|&c| c == 3 || c == 4)?;
    let src_stride = usize::try_from(raw.rowstride)
        .ok()
        .filter(|&s| s >= (src_w as usize) * channels)?;
    let needed = (src_h as usize)
        .saturating_sub(1)
        .saturating_mul(src_stride)
        .saturating_add((src_w as usize) * channels);
    if raw.data.len() < needed {
        return None;
    }

    // Downscale large notification images to at most 64x64 to keep disk cache tiny.
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, MAX_CACHED_ICON_DIM);
    let mut pixels = Vec::with_capacity((dst_w as usize) * (dst_h as usize) * 4);
    for y in 0..dst_h {
        let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(dst_h)) as usize;
        for x in 0..dst_w {
            let sx = ((u64::from(x) * u64::from(src_w)) / u64::from(dst_w)) as usize;
            let off = sy * src_stride + sx * channels;
            let r = raw.data[off];
            let g = raw.data[off + 1];
            let b = raw.data[off + 2];
            let a = if raw.has_alpha && channels == 4 {
                raw.data[off + 3]
            } else {
                255
            };
            pixels.extend_from_slice(&[r, g, b, a]);
        }
    }

    let hash = fnv1a_64(&pixels);
    let dir = icon_cache_dir(store_path);
    let file_path = dir.join(format!("{hash:016x}.rgba"));
    if !file_path.exists() {
        let mut blob = Vec::with_capacity(13 + pixels.len());
        blob.extend_from_slice(ICON_CACHE_MAGIC);
        blob.extend_from_slice(&dst_w.to_le_bytes());
        blob.extend_from_slice(&dst_h.to_le_bytes());
        blob.push(1);
        blob.extend_from_slice(&pixels);
        // Best-effort atomic icon write; missing cached icon gracefully falls back to glyph.
        let _ = write_file_atomic(&file_path, &blob);
    }
    Some(file_path.to_string_lossy().into_owned())
}

#[must_use]
pub(crate) fn load_cached_icon(path: &Path, bridge: &mut dyn RuntimeBridge) -> Option<ImageAsset> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 13 || &bytes[0..4] != ICON_CACHE_MAGIC {
        return None;
    }
    let w = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let h = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let format = if bytes[12] != 0 {
        RawPixelFormat::Rgba8Straight
    } else {
        RawPixelFormat::Rgb8
    };
    let pixels = &bytes[13..];
    bridge
        .load_raw_image(
            w,
            h,
            (w as usize) * format.bytes_per_pixel(),
            format,
            pixels,
        )
        .ok()
}

fn fit_dimensions(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    if w <= max_dim && h <= max_dim {
        return (w.max(1), h.max(1));
    }
    if w >= h {
        let nh = ((u64::from(h) * u64::from(max_dim)) / u64::from(w)).max(1) as u32;
        (max_dim, nh)
    } else {
        let nw = ((u64::from(w) * u64::from(max_dim)) / u64::from(h)).max(1) as u32;
        (nw, max_dim)
    }
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
