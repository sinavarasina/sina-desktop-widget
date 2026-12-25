//! UDisks2 disk management popup state, LUKS passphrase input, and device menu actions.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::Instant;

use sina_core::anim::RevealAnim;
use sina_core::secret::zeroize_string;
use sina_core::types::ThemeFonts;
use sina_core::widget::RuntimeBridge;
use waywi::dbus::UDisksBlockDevice;
use waywi::prelude::*;

use crate::config::DiskConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskMenuAction {
    Mount,
    Unmount { force: bool },
    ToggleAutoMount,
    UnlockPrompt,
    Lock,
    Eject,
    PowerOff,
}

#[derive(Default)]
pub struct DiskUiState {
    pub popup_anim: RevealAnim,
    pub popup_left_x: f32,
    pub scroll_index: usize,
    /// Whether OS system partitions (`/`, `/boot`, EFI, etc.) are shown in a separate section.
    pub show_system: bool,
    /// Currently cycled mount index for the bar/drawer Disk metric badge (middle-click).
    pub selected_mount_idx: usize,
    /// Object path of the block device whose context menu is expanded in the popup.
    pub menu_path: Option<String>,
    /// Object path of the LUKS encrypted block device currently awaiting a passphrase.
    pub unlock_target: Option<String>,
    pub unlock_label: String,
    pub unlock_input: TextInputState,
    pub unlock_cursor_x: f32,
    /// Active D-Bus operation per block or drive object path (`"mounting"`, `"unmounting"`, etc.).
    pub pending_ops: HashMap<String, &'static str>,
    /// Stable device IDs manually unmounted/ejected during their current presence cycle
    /// (prevents auto-remount until unplugged and reinserted).
    pub manually_unmounted_ids: HashSet<String>,
    /// Block object paths already attempted for auto-mount in their current presence cycle
    /// (prevents unbounded retry loops on mount failure).
    pub auto_mount_attempted: HashSet<String>,
    pub anim_tick: u32,
    pub marquee_tick: u32,
    pub last_error: Option<String>,
}

impl fmt::Debug for DiskUiState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiskUiState")
            .field("popup_anim", &self.popup_anim)
            .field("popup_left_x", &self.popup_left_x)
            .field("scroll_index", &self.scroll_index)
            .field("show_system", &self.show_system)
            .field("selected_mount_idx", &self.selected_mount_idx)
            .field("menu_path", &self.menu_path)
            .field("unlock_target", &self.unlock_target)
            .field("unlock_label", &self.unlock_label)
            .field("pending_ops", &self.pending_ops)
            .field("manually_unmounted_ids", &self.manually_unmounted_ids)
            .field("auto_mount_attempted", &self.auto_mount_attempted)
            .field("anim_tick", &self.anim_tick)
            .field("marquee_tick", &self.marquee_tick)
            .field("last_error", &self.last_error)
            .finish_non_exhaustive()
    }
}

impl Drop for DiskUiState {
    fn drop(&mut self) {
        clear_secret_input(&mut self.unlock_input);
    }
}

fn clear_secret_input(input: &mut TextInputState) {
    let mut copy = input.text().to_owned();
    zeroize_string(&mut copy);
    input.clear();
}

impl DiskUiState {
    #[must_use]
    pub const fn is_popup_open(&self) -> bool {
        self.popup_anim.is_open()
    }

    #[must_use]
    pub fn popup_progress(&self) -> f32 {
        self.popup_anim.progress()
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
    pub fn has_pending_ops(&self) -> bool {
        !self.pending_ops.is_empty()
    }

    pub fn advance_pending_tick(&mut self) {
        self.anim_tick = self.anim_tick.wrapping_add(1);
    }

    pub fn advance_marquee(&mut self) {
        self.marquee_tick = self.marquee_tick.wrapping_add(1);
    }

    pub fn toggle_show_system(&mut self) {
        self.show_system = !self.show_system;
        self.menu_path = None;
    }

    #[must_use]
    pub fn pending_dots(&self) -> &'static str {
        match self.anim_tick % 4 {
            0 => ".",
            1 => "..",
            2 => "...",
            _ => "",
        }
    }

    pub fn set_pending(&mut self, object_path: String, label: &'static str) {
        self.pending_ops.insert(object_path, label);
    }

    /// Stable device identifier used for per-device auto-mount persistence (`id_uuid` preferred,
    /// falling back to the parent `UDisksDrive::id`).
    #[must_use]
    pub fn block_auto_mount_id(snap: &UDisksSnapshot, block: &UDisksBlockDevice) -> Option<String> {
        let uuid = block.id_uuid.trim();
        if !uuid.is_empty() {
            return Some(uuid.to_owned());
        }
        snap.drive_for_block(block)
            .map(|d| d.id.trim())
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    }

    /// Marks `block` as manually unmounted/ejected so auto-mount will not remount it until it is
    /// removed from `UDisksSnapshot` (unplugged) and reinserted.
    pub fn record_manual_unmount(&mut self, snap: &UDisksSnapshot, block: &UDisksBlockDevice) {
        if let Some(id) = Self::block_auto_mount_id(snap, block) {
            self.manually_unmounted_ids.insert(id);
        }
    }

    /// Evaluates `snap` (both on initial boot/startup and on hotplug events) and returns block
    /// object paths eligible for automatic non-interactive mounting, pruning vanished devices so
    /// replugged drives mount cleanly again.
    pub fn collect_auto_mount_targets(
        &mut self,
        snap: &UDisksSnapshot,
        cfg: &DiskConfig,
    ) -> Vec<String> {
        let present_paths: HashSet<&str> = snap
            .block_devices
            .iter()
            .map(|b| b.object_path.as_str())
            .collect();
        self.auto_mount_attempted
            .retain(|p| present_paths.contains(p.as_str()));

        let present_ids: HashSet<String> = snap
            .block_devices
            .iter()
            .filter_map(|b| Self::block_auto_mount_id(snap, b))
            .collect();
        self.manually_unmounted_ids
            .retain(|id| present_ids.contains(id));

        let mut targets = Vec::new();
        for block in &snap.block_devices {
            if !block.has_filesystem
                || block.is_mounted()
                || block.hint_ignore
                || block.is_encrypted
                || self.pending_ops.contains_key(&block.object_path)
                || self.auto_mount_attempted.contains(&block.object_path)
            {
                continue;
            }
            let stable_id = Self::block_auto_mount_id(snap, block);
            if stable_id
                .as_deref()
                .is_some_and(|id| self.manually_unmounted_ids.contains(id))
            {
                continue;
            }
            let per_device = stable_id
                .as_deref()
                .is_some_and(|id| cfg.has_auto_mount_id(id));
            let drive = snap.drive_for_block(block);
            let global_removable = cfg.auto_mount_removable
                && !is_system_block(snap, block)
                && (drive.is_some_and(|d| d.removable || d.is_usb()) || block.hint_auto);

            if per_device || global_removable {
                self.auto_mount_attempted.insert(block.object_path.clone());
                targets.push(block.object_path.clone());
            }
        }
        targets
    }

    pub fn clear_settled_pending(&mut self, snap: &UDisksSnapshot) {
        self.pending_ops.retain(|path, op| {
            if let Some(block) = snap.block_devices.iter().find(|b| b.object_path == *path) {
                match *op {
                    "mounting" => !block.is_mounted(),
                    "unmounting" => block.is_mounted(),
                    "unlocking" => !block.is_unlocked(),
                    "locking" => block.is_unlocked(),
                    _ => true,
                }
            } else if let Some(drive) = snap.drives.iter().find(|d| d.object_path == *path) {
                match *op {
                    "ejecting" => drive.media_available,
                    "powering off" => true,
                    _ => false,
                }
            } else {
                false
            }
        });
    }

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    pub fn open_popup(&mut self) {
        self.popup_anim.set_open(true);
        self.last_error = None;
        self.marquee_tick = 0;
    }

    pub fn toggle_popup(&mut self) {
        self.last_error = None;
        self.marquee_tick = 0;
        if !self.popup_anim.toggle() {
            self.menu_path = None;
            self.close_unlock_prompt();
        }
    }

    pub fn close_popup(&mut self) {
        self.popup_anim.set_open(false);
        self.menu_path = None;
        self.close_unlock_prompt();
    }

    pub fn open_unlock_prompt(&mut self, block_path: String, label: String) {
        self.unlock_target = Some(block_path);
        self.unlock_label = label;
        clear_secret_input(&mut self.unlock_input);
        self.unlock_cursor_x = 0.0;
        self.last_error = None;
    }

    pub fn close_unlock_prompt(&mut self) {
        self.unlock_target = None;
        self.unlock_label.clear();
        clear_secret_input(&mut self.unlock_input);
        self.unlock_cursor_x = 0.0;
    }

    pub fn remeasure_unlock_input(&mut self, fonts: &ThemeFonts, bridge: &mut dyn RuntimeBridge) {
        let masked = self.masked_unlock_text();
        let mut raw = self.unlock_input.display_text();
        let char_count = raw
            .get(..self.unlock_input.display_cursor_bytes())
            .map_or(0, |s| s.chars().count());
        zeroize_string(&mut raw);
        let cursor_byte = "•".len() * char_count;
        let metrics = bridge.measure_text_cursor(&masked, &fonts.ui, px(10.5), cursor_byte);
        self.unlock_cursor_x = metrics.cursor_x.get();
    }

    #[must_use]
    pub fn masked_unlock_text(&self) -> String {
        let mut raw = self.unlock_input.display_text();
        let count = raw.chars().count();
        zeroize_string(&mut raw);
        "•".repeat(count)
    }

    /// Returns user/data/removable UDisks2 block devices (excluding core OS system partitions),
    /// sorted with removable/USB drives first, then mounted volumes, then device name.
    #[must_use]
    pub fn user_blocks<'a>(snap: &'a UDisksSnapshot) -> Vec<&'a UDisksBlockDevice> {
        let mut list: Vec<&'a UDisksBlockDevice> = snap
            .block_devices
            .iter()
            .filter(|b| is_user_relevant_block(b) && !is_system_block(snap, b))
            .collect();

        list.sort_by(|a, b| {
            let a_rem = snap
                .drive_for_block(a)
                .is_some_and(|d| d.removable || d.is_usb());
            let b_rem = snap
                .drive_for_block(b)
                .is_some_and(|d| d.removable || d.is_usb());
            b_rem
                .cmp(&a_rem)
                .then_with(|| b.is_mounted().cmp(&a.is_mounted()))
                .then_with(|| a.device.cmp(&b.device))
        });
        list
    }

    /// Returns core OS system partitions (`/`, `/boot`, EFI, etc.) kept separate from user drives.
    #[must_use]
    pub fn system_blocks<'a>(snap: &'a UDisksSnapshot) -> Vec<&'a UDisksBlockDevice> {
        let mut list: Vec<&'a UDisksBlockDevice> = snap
            .block_devices
            .iter()
            .filter(|b| is_user_relevant_block(b) && is_system_block(snap, b))
            .collect();

        list.sort_by(|a, b| a.device.cmp(&b.device));
        list
    }
}

fn is_user_relevant_block(b: &UDisksBlockDevice) -> bool {
    if b.hint_ignore {
        return false;
    }
    if !(b.has_filesystem || b.is_encrypted) {
        return false;
    }
    if b.device.starts_with("/dev/loop")
        || b.device.starts_with("/dev/ram")
        || b.device.starts_with("/dev/zram")
    {
        return false;
    }
    if b.size_bytes == 0 && !b.is_mounted() {
        return false;
    }
    true
}

#[must_use]
pub fn is_system_block(snap: &UDisksSnapshot, b: &UDisksBlockDevice) -> bool {
    // Removable or USB drives are always treated as user drives, never hidden as OS system disks.
    if snap
        .drive_for_block(b)
        .is_some_and(|d| d.removable || d.is_usb())
    {
        return false;
    }

    for mp in &b.mount_points {
        if matches!(
            mp.as_str(),
            "/" | "/boot"
                | "/boot/efi"
                | "/efi"
                | "/usr"
                | "/var"
                | "/nix"
                | "/opt"
                | "/etc"
                | "/sysroot"
        ) || mp.starts_with("/boot/")
            || mp.starts_with("/var/")
            || mp.starts_with("/snap/")
        {
            return true;
        }
    }

    if !b.is_mounted() && b.hint_system {
        if b.id_type.eq_ignore_ascii_case("swap") {
            return true;
        }
        let label = b.id_label.trim();
        if label.eq_ignore_ascii_case("root")
            || label.eq_ignore_ascii_case("boot")
            || label.eq_ignore_ascii_case("efi")
            || label.eq_ignore_ascii_case("esp")
            || label.eq_ignore_ascii_case("recovery")
        {
            return true;
        }
        // Small unmounted internal FAT partitions (<= 2 GiB) are typically EFI system partitions.
        if b.id_type.eq_ignore_ascii_case("vfat") && b.size_bytes <= 2_147_483_648 {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use sina_core::config::TomlDoc;
    use waywi::dbus::{UDisksBlockDevice, UDisksDrive, UDisksSnapshot};

    use crate::config::DiskConfig;

    use super::DiskUiState;

    fn usb_snapshot(mounted: bool, present: bool) -> UDisksSnapshot {
        if !present {
            return UDisksSnapshot::default();
        }
        UDisksSnapshot {
            drives: vec![UDisksDrive {
                object_path: String::from("/org/freedesktop/UDisks2/drives/usb0"),
                id: String::from("SanDisk-USB-001"),
                removable: true,
                connection_bus: String::from("usb"),
                media_available: true,
                ..UDisksDrive::default()
            }],
            block_devices: vec![UDisksBlockDevice {
                object_path: String::from("/org/freedesktop/UDisks2/block_devices/sda1"),
                drive_path: Some(String::from("/org/freedesktop/UDisks2/drives/usb0")),
                device: String::from("/dev/sda1"),
                id_uuid: String::from("AABB-1122"),
                id_type: String::from("exfat"),
                has_filesystem: true,
                mount_points: if mounted {
                    vec![String::from("/run/media/sina/USB")]
                } else {
                    Vec::new()
                },
                size_bytes: 32_000_000_000,
                ..UDisksBlockDevice::default()
            }],
        }
    }

    #[test]
    fn auto_mount_covers_boot_hotplug_per_uuid_and_manual_unmount_guard() {
        let mut ui = DiskUiState::default();
        let mut cfg = DiskConfig::default();

        // Disabled by default -> nothing mounted.
        let snap = usb_snapshot(false, true);
        assert!(ui.collect_auto_mount_targets(&snap, &cfg).is_empty());

        // Enabling global removable auto-mount picks up the unmounted USB on boot/hotplug once.
        cfg.auto_mount_removable = true;
        let first = ui.collect_auto_mount_targets(&snap, &cfg);
        assert_eq!(first, vec!["/org/freedesktop/UDisks2/block_devices/sda1"]);
        // Duplicate snapshot does not retry endlessly.
        assert!(ui.collect_auto_mount_targets(&snap, &cfg).is_empty());

        // Manual unmount suppresses auto-remount until the drive is physically unplugged & replugged.
        ui.record_manual_unmount(&snap, &snap.block_devices[0]);
        ui.auto_mount_attempted.clear();
        assert!(ui.collect_auto_mount_targets(&snap, &cfg).is_empty());

        // Unplug clears both presence-scoped guards; replug mounts cleanly again.
        let empty = usb_snapshot(false, false);
        assert!(ui.collect_auto_mount_targets(&empty, &cfg).is_empty());
        assert_eq!(
            ui.collect_auto_mount_targets(&snap, &cfg),
            vec!["/org/freedesktop/UDisks2/block_devices/sda1"]
        );

        // Per-UUID whitelist works even when global removable toggle is OFF and persists in TOML.
        let mut cfg_round = DiskConfig {
            auto_mount_removable: false,
            auto_mount_uuids: Vec::new(),
            show_system_default: true,
        };
        assert!(cfg_round.toggle_auto_mount_id(String::from("AABB-1122")));
        let mut doc = TomlDoc::new();
        cfg_round.write_to_doc(&mut doc);
        let parsed = TomlDoc::parse(&doc.to_toml());
        let roundtrip = DiskConfig::from_doc(&parsed);
        assert!(roundtrip.has_auto_mount_id("AABB-1122"));
        assert!(!roundtrip.auto_mount_removable);
        assert!(roundtrip.show_system_default);
        let mut ui2 = DiskUiState::default();
        assert_eq!(
            ui2.collect_auto_mount_targets(&snap, &roundtrip),
            vec!["/org/freedesktop/UDisks2/block_devices/sda1"]
        );
    }
}
