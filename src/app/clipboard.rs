//! Bounded Wayland clipboard history state (`ext-data-control-v1` / `zwlr-data-control-v1`)
//! supporting text entries, color swatch detection, PNG/image thumbnails, pinning, and
//! deterministic memory reclamation on eviction/clear.

use std::path::{Path, PathBuf};
use std::sync::atomic::{Ordering, compiler_fence};
use std::time::{Duration, Instant};

use waywi::desktop::spawn_detached;
use waywi::prelude::*;

use super::anim::RevealAnim;

/// Persistent policy for credential-like clipboard items (`[general] clipboard_secret_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClipboardSecretMode {
    /// Store password-manager & heuristic secrets masked (`••••••••••••`); Polkit auth required to Reveal or Copy.
    #[default]
    Masked,
    /// Never store secrets in RAM (`ClipboardSensitivePolicy::Ignore` + drop heuristic secrets + zeroize existing).
    NoMemorySaved,
}

impl ClipboardSecretMode {
    pub const ALL: [Self; 2] = [Self::Masked, Self::NoMemorySaved];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Masked => "masked",
            Self::NoMemorySaved => "no_memory_saved",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Masked => "Masked",
            Self::NoMemorySaved => "No Memory Saved",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "masked" | "mask" | "censor" | "censored" => Some(Self::Masked),
            "no_memory_saved" | "no-memory-saved" | "no_secrets" | "ignore" | "none" => {
                Some(Self::NoMemorySaved)
            }
            _ => None,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Masked => 0,
            Self::NoMemorySaved => 1,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::NoMemorySaved,
            _ => Self::Masked,
        }
    }

    #[must_use]
    pub const fn to_privacy_mode(self) -> ClipboardPrivacyMode {
        match self {
            Self::Masked => ClipboardPrivacyMode::Masked,
            Self::NoMemorySaved => ClipboardPrivacyMode::NoSecrets,
        }
    }
}

/// Active 3-state runtime clipboard privacy mode cycled from Quick Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClipboardPrivacyMode {
    /// Record normally; password-manager and heuristic credentials are stored censored behind Polkit auth.
    #[default]
    Masked,
    /// Record normal items; secrets are never pulled or stored in RAM (zeroized immediately).
    NoSecrets,
    /// Pause all clipboard history recording (full incognito mode).
    Paused,
}

impl ClipboardPrivacyMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Masked => "Masked",
            Self::NoSecrets => "No Secrets",
            Self::Paused => "Paused",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Masked | Self::NoSecrets => "\u{f132}",
            Self::Paused => "\u{f023}",
        }
    }

    #[must_use]
    pub const fn cycle_next(self) -> Self {
        match self {
            Self::Masked => Self::NoSecrets,
            Self::NoSecrets => Self::Paused,
            Self::Paused => Self::Masked,
        }
    }

    #[must_use]
    pub const fn sensitive_policy(self) -> ClipboardSensitivePolicy {
        match self {
            Self::Masked => ClipboardSensitivePolicy::ReadPayload,
            Self::NoSecrets | Self::Paused => ClipboardSensitivePolicy::Ignore,
        }
    }
}

fn zeroize_string(s: &mut String) {
    // SAFETY: Overwriting a UTF-8 `String`'s buffer with ASCII NUL (`0u8`) produces valid UTF-8.
    unsafe {
        s.as_bytes_mut().fill(0);
    }
    compiler_fence(Ordering::SeqCst);
    s.clear();
    s.shrink_to(0);
}

#[must_use]
fn privacy_hint_label(hint: Option<ClipboardPrivacyHint>) -> &'static str {
    match hint {
        Some(ClipboardPrivacyHint::PasswordManager) => "Password Manager",
        Some(ClipboardPrivacyHint::Concealed) => "Concealed",
        _ => "Sensitive",
    }
}

/// Maximum total clipboard history entries retained in RAM.
pub const MAX_CLIPBOARD_ENTRIES: usize = 30;
/// Maximum image entries retained in RAM (keeps decoded thumbnail + raw payload bounded).
const MAX_CLIPBOARD_IMAGES: usize = 6;
/// Maximum raw image byte payload kept per clipboard image entry (4 MiB).
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum UTF-8 bytes stored per clipboard text entry (64 KiB).
const MAX_TEXT_BYTES: usize = 64 * 1024;
/// Coalesce window for duplicate back-to-back sensitive offers emitted by GTK3/Firefox on Wayland.
const SENSITIVE_COALESCE_WINDOW: Duration = Duration::from_millis(400);

#[derive(Debug, Clone)]
pub enum ClipboardEntryKind {
    Text {
        content: String,
        /// Parsed CSS/hex swatch color if `content.trim()` is `#rrggbb` or `#rgb`.
        hex_color: Option<Color>,
        /// Heuristic classification when text resembles a secret (API key, JWT, private key, etc.).
        sensitive_reason: Option<&'static str>,
        /// Whether a sensitive entry is temporarily revealed after authentication (reset on close).
        revealed: bool,
    },
    Image {
        mime: String,
        bytes: Vec<u8>,
        thumb: Option<ImageAsset>,
        width_px: u32,
        height_px: u32,
    },
}

#[derive(Debug, Clone)]
pub struct ClipboardEntry {
    pub id: u64,
    pub pinned: bool,
    pub kind: ClipboardEntryKind,
}

impl ClipboardEntry {
    #[must_use]
    pub const fn is_sensitive(&self) -> bool {
        matches!(
            self.kind,
            ClipboardEntryKind::Text {
                sensitive_reason: Some(_),
                ..
            }
        )
    }

    #[must_use]
    pub const fn is_masked(&self) -> bool {
        matches!(
            self.kind,
            ClipboardEntryKind::Text {
                sensitive_reason: Some(_),
                revealed: false,
                ..
            }
        )
    }

    #[must_use]
    pub fn preview_line(&self) -> String {
        match &self.kind {
            ClipboardEntryKind::Text {
                sensitive_reason: Some(reason),
                revealed: false,
                ..
            } => format!("•••••••••••• · {reason}"),
            ClipboardEntryKind::Text { content, .. } => content
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            ClipboardEntryKind::Image {
                mime,
                width_px,
                height_px,
                bytes,
                ..
            } => {
                let kind = mime
                    .strip_prefix("image/")
                    .unwrap_or("img")
                    .to_ascii_uppercase();
                let kib = bytes.len() / 1024;
                if *width_px > 0 && *height_px > 0 {
                    format!("{kind} · {width_px}×{height_px} ({kib} KiB)")
                } else {
                    format!("{kind} image ({kib} KiB)")
                }
            }
        }
    }

    #[must_use]
    pub const fn hex_color(&self) -> Option<Color> {
        match &self.kind {
            ClipboardEntryKind::Text { hex_color, .. } => *hex_color,
            ClipboardEntryKind::Image { .. } => None,
        }
    }

    /// True if this entry can be opened externally via `xdg-open` (any image, URL, or existing path).
    #[must_use]
    pub fn can_open(&self) -> bool {
        match &self.kind {
            ClipboardEntryKind::Image { .. } => true,
            ClipboardEntryKind::Text {
                sensitive_reason: Some(_),
                ..
            } => false,
            ClipboardEntryKind::Text { content, .. } => is_openable_target(content.trim()),
        }
    }
}

#[must_use]
fn is_openable_target(trimmed: &str) -> bool {
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.len() > 2048 {
        return false;
    }
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file://")
    {
        return true;
    }
    trimmed.starts_with('/') && Path::new(trimmed).exists()
}

/// Returns a private per-user runtime staging path for opening in-memory images via `xdg-open`.
#[must_use]
pub fn temp_open_image_path(stem: &str, ext: &str) -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("sina-desktop-widget");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{stem}.{ext}"))
}

/// Action gated behind Polkit authentication for a masked clipboard credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAuthAction {
    Reveal,
    Copy,
}

/// In-flight native Polkit authorization request for a sensitive clipboard entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingClipboardAuth {
    pub id: u64,
    pub action: ClipboardAuthAction,
    pub cancel_id: String,
}

pub struct ClipboardState {
    pub entries: Vec<ClipboardEntry>,
    pub popup_anim: RevealAnim,
    pub scroll_index: usize,
    pub popup_left_x: f32,
    /// Active 3-state privacy mode (`Masked` -> `NoSecrets` -> `Paused`).
    pub privacy_mode: ClipboardPrivacyMode,
    /// When `true`, incoming clipboard updates are ignored (mirrors `privacy_mode == Paused`).
    pub incognito: bool,
    /// Number of password-manager / privacy-hinted clipboard offers skipped this session.
    pub blocked_sensitive_count: u32,
    /// Last WayWi privacy hint category observed from a skipped sensitive clipboard offer.
    pub last_privacy_hint: Option<ClipboardPrivacyHint>,
    /// Timestamp of the last counted sensitive offer (coalesces GTK3/Firefox double-offers).
    last_sensitive_at: Option<Instant>,
    /// Sensitive entry currently awaiting Polkit authentication before revealing plaintext.
    pub pending_reveal_id: Option<u64>,
    /// Full in-flight native Polkit authorization context (action + cancellation ID).
    pub pending_auth: Option<PendingClipboardAuth>,
    /// Maximum history items retained (configurable from Config panel).
    pub max_entries: usize,
    /// Whether heuristic secret detection (API keys, JWTs, PEM blocks) masks clipboard text.
    pub mask_secrets: bool,
    next_id: u64,
    next_auth_seq: u64,
}

impl Default for ClipboardState {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            popup_anim: RevealAnim::popup(),
            scroll_index: 0,
            popup_left_x: 0.0,
            privacy_mode: ClipboardPrivacyMode::Masked,
            incognito: false,
            blocked_sensitive_count: 0,
            last_privacy_hint: None,
            last_sensitive_at: None,
            pending_reveal_id: None,
            pending_auth: None,
            max_entries: MAX_CLIPBOARD_ENTRIES,
            mask_secrets: true,
            next_id: 1,
            next_auth_seq: 1,
        }
    }
}

impl ClipboardState {
    #[must_use]
    pub const fn is_popup_open(&self) -> bool {
        self.popup_anim.is_open()
    }

    #[must_use]
    pub fn is_popup_visible(&self) -> bool {
        self.popup_anim.is_visible()
    }

    #[must_use]
    pub fn is_animating_popup(&self) -> bool {
        self.popup_anim.is_animating()
    }

    #[must_use]
    pub fn popup_progress(&self) -> f32 {
        self.popup_anim.progress()
    }

    pub fn open_popup(&mut self) {
        self.popup_anim.set_open(true);
    }

    /// Returns the WayWi sensitive-offer policy matching the active privacy mode.
    #[must_use]
    pub const fn sensitive_policy(&self) -> ClipboardSensitivePolicy {
        if self.incognito {
            ClipboardSensitivePolicy::Ignore
        } else {
            self.privacy_mode.sensitive_policy()
        }
    }

    /// Switches the runtime clipboard privacy mode, immediately zeroizing & removing any stored
    /// credentials when entering [`ClipboardPrivacyMode::NoSecrets`].
    pub fn set_privacy_mode(&mut self, mode: ClipboardPrivacyMode) {
        self.privacy_mode = mode;
        self.incognito = mode == ClipboardPrivacyMode::Paused;
        if mode == ClipboardPrivacyMode::NoSecrets {
            self.purge_and_zeroize_secrets();
        }
    }

    /// Overwrites sensitive string buffers in RAM with zeroes and removes all sensitive entries.
    pub fn purge_and_zeroize_secrets(&mut self) {
        let mut kept = Vec::with_capacity(self.entries.len());
        for mut entry in self.entries.drain(..) {
            if let ClipboardEntryKind::Text {
                ref mut content,
                sensitive_reason: Some(_),
                ..
            } = entry.kind
            {
                zeroize_string(content);
                continue;
            }
            kept.push(entry);
        }
        self.entries = kept;
        self.blocked_sensitive_count = 0;
        self.last_privacy_hint = None;
        self.last_sensitive_at = None;
        self.pending_reveal_id = None;
        self.pending_auth = None;
        self.scroll_index = self.scroll_index.min(self.entries.len().saturating_sub(1));
    }

    pub fn close_popup(&mut self) {
        self.popup_anim.set_open(false);
        self.pending_reveal_id = None;
        self.pending_auth = None;
        self.mask_all_sensitive();
    }

    /// Allocates a unique Polkit cancellation ID and records the pending auth request.
    pub fn begin_auth(&mut self, id: u64, action: ClipboardAuthAction) -> String {
        let seq = self.next_auth_seq;
        self.next_auth_seq = self.next_auth_seq.wrapping_add(1);
        let cancel_id = format!("sina-clip-auth-{}-{seq}", std::process::id());
        self.pending_reveal_id = Some(id);
        self.pending_auth = Some(PendingClipboardAuth {
            id,
            action,
            cancel_id: cancel_id.clone(),
        });
        cancel_id
    }

    /// Clears any in-flight Polkit auth state and returns its cancellation ID if active.
    pub fn take_pending_auth(&mut self) -> Option<PendingClipboardAuth> {
        self.pending_reveal_id = None;
        self.pending_auth.take()
    }

    pub fn mask_all_sensitive(&mut self) {
        for entry in &mut self.entries {
            if let ClipboardEntryKind::Text { revealed, .. } = &mut entry.kind {
                *revealed = false;
            }
        }
    }

    pub fn set_entry_revealed(&mut self, id: u64, value: bool) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id)
            && let ClipboardEntryKind::Text {
                sensitive_reason: Some(_),
                revealed,
                ..
            } = &mut entry.kind
        {
            *revealed = value;
            return true;
        }
        false
    }

    #[must_use]
    pub fn entry_is_masked(&self, id: u64) -> bool {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .is_some_and(ClipboardEntry::is_masked)
    }

    #[must_use]
    pub fn entry_is_sensitive(&self, id: u64) -> bool {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .is_some_and(ClipboardEntry::is_sensitive)
    }

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    /// Returns the parsed swatch color if the most recent clipboard entry is a hex color literal.
    #[must_use]
    pub fn latest_hex_color(&self) -> Option<Color> {
        self.entries.first().and_then(ClipboardEntry::hex_color)
    }

    /// True if any clipboard image entry currently holds `id` as its live thumbnail asset.
    #[must_use]
    pub fn uses_asset(&self, id: AssetId) -> bool {
        self.entries.iter().any(|e| {
            matches!(
                e.kind,
                ClipboardEntryKind::Image {
                    thumb: Some(asset),
                    ..
                } if asset.id == id
            )
        })
    }

    /// Ensures every image entry has a live decoded thumbnail in WayWi's asset cache before
    /// displaying the Clipboard popup (re-hydrating any asset that was evicted or unloaded).
    pub fn ensure_thumbs_loaded(&mut self, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) {
        for entry in &mut self.entries {
            if let ClipboardEntryKind::Image {
                bytes,
                thumb,
                width_px,
                height_px,
                ..
            } = &mut entry.kind
            {
                let stale = thumb.is_none_or(|a| ctx.image_retention(a).is_none());
                if stale && let Ok(asset) = ctx.load_image_bytes(bytes) {
                    *width_px = asset.width;
                    *height_px = asset.height;
                    *thumb = Some(asset);
                }
            }
        }
    }

    /// Unloads decoded clipboard thumbnail assets when the popup closes to keep idle RAM minimal,
    /// preserving any asset still referenced by `keep_asset` (e.g. an active screenshot preview).
    pub fn evict_thumbs(
        &mut self,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
        keep_asset: Option<AssetId>,
    ) {
        for entry in &mut self.entries {
            if let ClipboardEntryKind::Image { thumb, .. } = &mut entry.kind
                && let Some(asset) = thumb.take()
                && keep_asset != Some(asset.id)
            {
                ctx.unload_image(asset);
            }
        }
    }

    /// Records a new Wayland clipboard snapshot, deduplicating existing entries and enforcing
    /// bounded RAM/image limits.
    pub fn push_snapshot(
        &mut self,
        snap: ClipboardSnapshot,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
        keep_asset: Option<AssetId>,
    ) {
        if snap.selection != ClipboardSelection::Clipboard || snap.cleared {
            return;
        }
        if self.incognito || self.privacy_mode == ClipboardPrivacyMode::Paused {
            return;
        }
        if snap.is_sensitive() {
            if self.privacy_mode == ClipboardPrivacyMode::NoSecrets {
                if let Some(mut txt) = snap.text {
                    zeroize_string(&mut txt);
                }
                return;
            }
            if let Some(raw_text) = snap.text
                && !raw_text.trim().is_empty()
                && raw_text.len() <= MAX_TEXT_BYTES
            {
                if let Some(pos) = self.entries.iter().position(|e| {
                    matches!(&e.kind, ClipboardEntryKind::Text { content, .. } if content == &raw_text)
                }) {
                    let existing = self.entries.remove(pos);
                    self.insert_sorted_top(existing);
                    return;
                }
                let entry = ClipboardEntry {
                    id: self.alloc_id(),
                    pinned: false,
                    kind: ClipboardEntryKind::Text {
                        content: raw_text,
                        hex_color: None,
                        sensitive_reason: Some(privacy_hint_label(snap.privacy_hint)),
                        revealed: false,
                    },
                };
                self.insert_sorted_top(entry);
                self.enforce_limits(ctx, keep_asset);
                return;
            }
            let now = Instant::now();
            let is_duplicate_burst = self.last_privacy_hint == snap.privacy_hint
                && self
                    .last_sensitive_at
                    .is_some_and(|prev| now.duration_since(prev) < SENSITIVE_COALESCE_WINDOW);
            if !is_duplicate_burst {
                self.blocked_sensitive_count = self.blocked_sensitive_count.saturating_add(1);
            }
            self.last_privacy_hint = snap.privacy_hint;
            self.last_sensitive_at = Some(now);
            return;
        }

        if let Some(mut raw_text) = snap.text {
            if raw_text.trim().is_empty() || raw_text.len() > MAX_TEXT_BYTES {
                return;
            }
            let heuristic_reason = classify_sensitive_text(&raw_text);
            if self.privacy_mode == ClipboardPrivacyMode::NoSecrets && heuristic_reason.is_some() {
                zeroize_string(&mut raw_text);
                return;
            }
            if let Some(pos) = self.entries.iter().position(|e| {
                matches!(&e.kind, ClipboardEntryKind::Text { content, .. } if content == &raw_text)
            }) {
                let existing = self.entries.remove(pos);
                self.insert_sorted_top(existing);
                return;
            }
            let sensitive_reason = if self.mask_secrets {
                heuristic_reason
            } else {
                None
            };
            let hex_color = if sensitive_reason.is_some() {
                None
            } else {
                parse_hex_color(raw_text.trim())
            };
            let entry = ClipboardEntry {
                id: self.alloc_id(),
                pinned: false,
                kind: ClipboardEntryKind::Text {
                    content: raw_text,
                    hex_color,
                    sensitive_reason,
                    revealed: false,
                },
            };
            self.insert_sorted_top(entry);
            self.enforce_limits(ctx, keep_asset);
            return;
        }

        let Some(mime) = snap.primary_mime else {
            return;
        };
        if !mime.starts_with("image/") || snap.bytes.is_empty() || snap.bytes.len() > MAX_IMAGE_BYTES
        {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| {
            matches!(&e.kind, ClipboardEntryKind::Image { bytes, .. } if bytes == &snap.bytes)
        }) {
            let mut existing = self.entries.remove(pos);
            if self.is_popup_visible()
                && let ClipboardEntryKind::Image {
                    bytes,
                    thumb,
                    width_px,
                    height_px,
                    ..
                } = &mut existing.kind
                && thumb.is_none_or(|a| ctx.image_retention(a).is_none())
                && let Ok(asset) = ctx.load_image_bytes(bytes)
            {
                *width_px = asset.width;
                *height_px = asset.height;
                *thumb = Some(asset);
            }
            self.insert_sorted_top(existing);
            return;
        }

        let (thumb, width_px, height_px) = if self.is_popup_visible() {
            let loaded = ctx.load_image_bytes(&snap.bytes).ok();
            let (w, h) = loaded.map_or((0, 0), |a| (a.width, a.height));
            (loaded, w, h)
        } else if let Some((w, h)) = png_ihdr_dimensions(&snap.bytes) {
            // Popup is closed: read PNG dimensions directly from IHDR in O(1) without blocking
            // the UI thread on a full-resolution decode just to unload it immediately.
            (None, w, h)
        } else {
            let loaded = ctx.load_image_bytes(&snap.bytes).ok();
            let (w, h) = loaded.map_or((0, 0), |a| (a.width, a.height));
            if let Some(asset) = loaded
                && keep_asset != Some(asset.id)
            {
                ctx.unload_image(asset);
            }
            (None, w, h)
        };
        let entry = ClipboardEntry {
            id: self.alloc_id(),
            pinned: false,
            kind: ClipboardEntryKind::Image {
                mime,
                bytes: snap.bytes,
                thumb,
                width_px,
                height_px,
            },
        };
        self.insert_sorted_top(entry);
        self.enforce_limits(ctx, keep_asset);
    }

    /// Drops decoded image thumbnail textures under system memory pressure while preserving raw
    /// bytes for lazy reload the next time the clipboard popup opens.
    pub fn evict_thumbs_if_idle(
        &mut self,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
        keep_asset: Option<AssetId>,
    ) {
        if self.is_popup_visible() {
            return;
        }
        for entry in &mut self.entries {
            if let ClipboardEntryKind::Image { thumb, .. } = &mut entry.kind
                && let Some(asset) = thumb.take()
                && keep_asset != Some(asset.id)
            {
                ctx.unload_image(asset);
            }
        }
    }

    /// Re-publishes entry `id` to the Wayland clipboard and bubbles it to the top of its section.
    pub fn copy_entry(
        &mut self,
        id: u64,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
    ) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let res = match &self.entries[pos].kind {
            ClipboardEntryKind::Text {
                content,
                sensitive_reason: Some(_),
                ..
            } => ctx.set_clipboard_secret_text(content.clone()),
            ClipboardEntryKind::Text { content, .. } => ctx.set_clipboard_text(content.clone()),
            ClipboardEntryKind::Image { mime, bytes, .. } => ctx.set_clipboard(
                ClipboardSelection::Clipboard,
                vec![(mime.clone(), bytes.clone())],
            ),
        };
        let entry = self.entries.remove(pos);
        self.insert_sorted_top(entry);
        res.is_ok()
    }

    /// Opens entry `id` via native XDG Desktop Portal (`OpenURI`/`OpenFile`), falling back to
    /// `xdg-open` if the session portal is unavailable.
    pub fn open_entry(&self, id: u64, ctx: &EffectCtx<'_, crate::app::msg::Msg>) -> bool {
        let Some(entry) = self.entries.iter().find(|e| e.id == id) else {
            return false;
        };
        match &entry.kind {
            ClipboardEntryKind::Image { mime, bytes, .. } => {
                let ext = match mime.as_str() {
                    "image/jpeg" | "image/jpg" => "jpg",
                    "image/webp" => "webp",
                    "image/gif" => "gif",
                    _ => "png",
                };
                let path = temp_open_image_path(&format!("clipboard-{id}"), ext);
                if std::fs::write(&path, bytes).is_err() {
                    return false;
                }
                if let Ok(dbus) = ctx.dbus()
                    && dbus
                        .portal()
                        .open_file_uri(&path, &PortalOpenUriOptions::default())
                        .is_ok()
                {
                    return true;
                }
                spawn_detached("xdg-open", [path.as_os_str()]).is_ok()
            }
            ClipboardEntryKind::Text { content, .. } => {
                let trimmed = content.trim();
                if !is_openable_target(trimmed) {
                    return false;
                }
                if let Ok(dbus) = ctx.dbus() {
                    let portal_res = if trimmed.starts_with('/') {
                        dbus.portal()
                            .open_file_uri(Path::new(trimmed), &PortalOpenUriOptions::default())
                    } else {
                        dbus.portal()
                            .open_uri(trimmed, &PortalOpenUriOptions::default())
                    };
                    if portal_res.is_ok() {
                        return true;
                    }
                }
                spawn_detached("xdg-open", [trimmed]).is_ok()
            }
        }
    }

    pub fn toggle_pin(&mut self, id: u64) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let mut entry = self.entries.remove(pos);
        entry.pinned = !entry.pinned;
        self.insert_sorted_top(entry);
        true
    }

    pub fn delete_entry(
        &mut self,
        id: u64,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
        keep_asset: Option<AssetId>,
    ) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let removed = self.entries.remove(pos);
        unload_entry_asset(&removed, ctx, keep_asset);
        if self.scroll_index >= self.entries.len() && self.scroll_index > 0 {
            self.scroll_index = self.entries.len().saturating_sub(1);
        }
        true
    }

    /// Removes all unpinned clipboard entries and clears skipped privacy-shield status counters,
    /// unloading image assets and shrinking heap capacity.
    pub fn clear_unpinned(
        &mut self,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
        keep_asset: Option<AssetId>,
    ) -> bool {
        let before = self.entries.len();
        let had_blocked = self.blocked_sensitive_count > 0 || self.last_privacy_hint.is_some();
        let mut kept = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            if entry.pinned {
                kept.push(entry);
            } else {
                unload_entry_asset(&entry, ctx, keep_asset);
            }
        }
        kept.shrink_to_fit();
        self.entries = kept;
        self.scroll_index = 0;
        self.blocked_sensitive_count = 0;
        self.last_privacy_hint = None;
        self.last_sensitive_at = None;
        self.entries.len() != before || had_blocked
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    /// Inserts pinned entries at index 0 and unpinned entries immediately after all pinned entries.
    fn insert_sorted_top(&mut self, entry: ClipboardEntry) {
        if entry.pinned {
            self.entries.insert(0, entry);
        } else {
            let idx = self
                .entries
                .iter()
                .position(|e| !e.pinned)
                .unwrap_or(self.entries.len());
            self.entries.insert(idx, entry);
        }
    }

    fn enforce_limits(
        &mut self,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
        keep_asset: Option<AssetId>,
    ) {
        // Cap image entries first (oldest unpinned images evicted first).
        let mut image_count = self
            .entries
            .iter()
            .filter(|e| matches!(e.kind, ClipboardEntryKind::Image { .. }))
            .count();
        while image_count > MAX_CLIPBOARD_IMAGES {
            let Some(pos) = self.entries.iter().rposition(|e| {
                !e.pinned && matches!(e.kind, ClipboardEntryKind::Image { .. })
            }) else {
                break;
            };
            let removed = self.entries.remove(pos);
            unload_entry_asset(&removed, ctx, keep_asset);
            image_count -= 1;
        }

        // Cap total entries (oldest unpinned entries evicted first).
        let cap = self.max_entries.max(5);
        while self.entries.len() > cap {
            let Some(pos) = self.entries.iter().rposition(|e| !e.pinned) else {
                break;
            };
            let removed = self.entries.remove(pos);
            unload_entry_asset(&removed, ctx, keep_asset);
        }
    }
}

fn unload_entry_asset(
    entry: &ClipboardEntry,
    ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
    keep_asset: Option<AssetId>,
) -> bool {
    if let ClipboardEntryKind::Image {
        thumb: Some(asset), ..
    } = entry.kind
        && keep_asset != Some(asset.id)
    {
        ctx.unload_image(asset);
        true
    } else {
        false
    }
}

/// Reads `(width, height)` from a PNG IHDR chunk in O(1) without decoding pixel data.
#[must_use]
fn png_ihdr_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[0..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

/// Heuristic classifier for manually copied sensitive secrets (API keys, PEM private keys,
/// JWTs, auth headers, credentials in URLs, and secret env assignments).
#[must_use]
pub fn classify_sensitive_text(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. PEM / SSH private keys.
    if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
        return Some("Private Key");
    }

    // 2. Bearer / Basic HTTP authorization headers.
    if trimmed.len() >= 20
        && (starts_with_ci(trimmed, "Bearer ") || starts_with_ci(trimmed, "Basic "))
        && !trimmed.contains('\n')
    {
        return Some("Auth Token");
    }

    // 3. Well-known API key & PAT prefixes (single token, no whitespace).
    if !trimmed.contains(char::is_whitespace) && trimmed.len() >= 16 {
        const TOKEN_PREFIXES: &[&str] = &[
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "github_pat_",
            "glpat-",
            "sk-",
            "sk_live_",
            "sk_test_",
            "rk_live_",
            "pk_live_",
            "AKIA",
            "ASIA",
            "xoxb-",
            "xoxp-",
            "xoxa-",
            "AIza",
            "npm_",
            "pypi-",
            "hf_",
            "SG.",
            "whsec_",
        ];
        if TOKEN_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
            return Some("API Key");
        }
        // JWT (`eyJ<header>.eyJ<payload>.<sig>`).
        if trimmed.starts_with("eyJ") && trimmed.len() >= 36 {
            let mut parts = trimmed.split('.');
            if let (Some(h), Some(p), Some(s), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && h.len() >= 8
                && p.len() >= 8
                && s.len() >= 8
            {
                return Some("JWT Token");
            }
        }
    }

    // 4. URL containing embedded `user:pass@host` credentials.
    if let Some((_, after_scheme)) = trimmed.split_once("://")
        && let Some(authority) = after_scheme.split('/').next()
        && let Some((userinfo, host)) = authority.split_once('@')
        && !host.is_empty()
        && let Some((u, p)) = userinfo.split_once(':')
        && !u.is_empty()
        && !p.is_empty()
    {
        return Some("Credential URL");
    }

    // 5. Key=Value secret env assignments (`PASSWORD=...`, `API_KEY=...`, `TOKEN=...`, etc.).
    const SECRET_KEYS: &[&str] = &[
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "API_KEY",
        "APIKEY",
        "ACCESS_TOKEN",
        "AUTH_TOKEN",
        "PRIVATE_KEY",
        "CLIENT_SECRET",
        "DATABASE_URL",
        "DB_PASS",
    ];
    for line in trimmed.lines().take(12) {
        let l = line.trim().strip_prefix("export ").unwrap_or(line.trim());
        if let Some((lhs, rhs)) = l.split_once('=') {
            let key = lhs.trim();
            let val = rhs.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty()
                && !key.contains(char::is_whitespace)
                && val.len() >= 4
                && SECRET_KEYS
                    .iter()
                    .any(|sk| key.to_ascii_uppercase().contains(sk))
            {
                return Some("Secret Env");
            }
        }
    }

    None
}

#[inline]
fn starts_with_ci(haystack: &str, prefix: &str) -> bool {
    haystack
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// Parses `#rrggbb` or `#rgb` hex color strings into a [`Color`].
#[must_use]
pub fn parse_hex_color(s: &str) -> Option<Color> {
    let hex = s.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color::rgb(r, g, b))
        }
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(Color::rgb(r, g, b))
        }
        _ => None,
    }
}

/// Probes whether any V4L2 video capture device (`/dev/video*`) exists on this host so the
/// Camera privacy slot is capability-gated on hosts without a webcam.
#[must_use]
pub fn probe_has_camera_hardware() -> bool {
    let Ok(entries) = std::fs::read_dir("/dev") else {
        return false;
    };
    entries.flatten().any(|e| {
        e.file_name()
            .to_str()
            .is_some_and(|n| n.starts_with("video") && n[5..].chars().all(|c| c.is_ascii_digit()))
    })
}
