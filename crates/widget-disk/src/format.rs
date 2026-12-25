//! Compact top-bar/drawer Disk metric and tooltip formatting.

use std::borrow::Cow;

use sina_core::types::{MetricLine, ModuleMetric};
use waywi::dbus::UDisksSnapshot;
use waywi::system::DiskMount;

use crate::state::DiskUiState;

const GB: f64 = 1_000_000_000.0;

/// Formats the compact 2-line Disk metric and multi-mount + UDisks2 tooltip.
#[must_use]
pub fn disk_metric(
    disk_mounts: &[DiskMount],
    udisks: &UDisksSnapshot,
    ui: &DiskUiState,
) -> ModuleMetric {
    let selected_mount = disk_mounts
        .get(ui.selected_mount_idx)
        .or_else(|| {
            disk_mounts
                .iter()
                .find(|m| m.mount_point.as_os_str() == "/")
        })
        .or_else(|| disk_mounts.first());

    let (disk_total_gb, disk_used_gb, disk_free_gb, disk_pct_used, disk_pct_free) =
        if let Some(m) = selected_mount {
            let total_b = m.total.as_bytes() as f64;
            let used_b = m.used.as_bytes() as f64;
            let free_b = m.free.as_bytes() as f64;
            let (pct_u, pct_f) = if total_b > 0.0 {
                (
                    ((used_b / total_b) * 100.0) as f32,
                    ((free_b / total_b) * 100.0) as f32,
                )
            } else {
                (0.0, 0.0)
            };
            (total_b / GB, used_b / GB, free_b / GB, pct_u, pct_f)
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0)
        };

    let selected_path = selected_mount
        .map(|m| m.mount_point.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("/"));

    let line1 = if selected_path == "/" || disk_mounts.len() <= 1 {
        format!("{disk_used_gb:>5.1}G Used")
    } else {
        let short = selected_mount
            .and_then(|m| m.mount_point.file_name())
            .map(|s| s.to_string_lossy())
            .unwrap_or(Cow::Borrowed(&selected_path));
        let short_trunc: String = short.chars().take(5).collect();
        format!("{disk_used_gb:>5.1}G /{short_trunc}")
    };
    let line2 = format!("{disk_free_gb:>5.1}G Free");

    let mut tip = if let Some(m) = selected_mount {
        format!(
            "Path: {selected_path} ({} · {})\nTotal: {disk_total_gb:.1} GB\nUsed: {disk_used_gb:.1} GB ({disk_pct_used:.0}%)\nFree: {disk_free_gb:.1} GB ({disk_pct_free:.0}%)",
            m.device, m.fs_type
        )
    } else {
        format!(
            "Path: /\nTotal: {disk_total_gb:.1} GB\nUsed: {disk_used_gb:.1} GB ({disk_pct_used:.0}%)\nFree: {disk_free_gb:.1} GB ({disk_pct_free:.0}%)"
        )
    };

    if disk_mounts.len() > 1 {
        tip.push_str("\n\nMounted Filesystems:");
        for (idx, m) in disk_mounts.iter().enumerate() {
            let marker = if idx == ui.selected_mount_idx {
                "\u{25b8}"
            } else {
                " "
            };
            let used = m.used.as_bytes() as f64 / GB;
            let total = m.total.as_bytes() as f64 / GB;
            let pct = m.usage_percent();
            tip.push_str(&format!(
                "\n{marker} {} ({}) {used:.1}/{total:.1}GB ({pct:.0}%)",
                m.mount_point.display(),
                m.fs_type
            ));
        }
    }

    let removable = udisks.removable_volumes();
    if !removable.is_empty() {
        tip.push_str("\n\nRemovable / UDisks2:");
        for b in removable {
            let status = if let Some(op) = ui.pending_ops.get(&b.object_path) {
                format!("{op}{}", ui.pending_dots())
            } else if b.is_mounted() {
                format!("mounted @ {}", b.mount_points.join(", "))
            } else if b.is_encrypted && !b.is_unlocked() {
                String::from("locked (LUKS)")
            } else {
                String::from("unmounted")
            };
            let size_gb = b.size_bytes as f64 / GB;
            tip.push_str(&format!(
                "\n• {} ({size_gb:.1}GB {}) — {status}",
                b.display_label(),
                if b.id_type.is_empty() {
                    b.device.as_str()
                } else {
                    b.id_type.as_str()
                }
            ));
        }
    }

    ModuleMetric {
        lines: vec![
            MetricLine::new("\u{f0a0}", line1),
            MetricLine::new("\u{f0a0}", line2),
        ],
        tooltip: tip,
        inactive: false,
    }
}
