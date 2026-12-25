//! Dual-backend (`iwd` + `NetworkManager`) compact top-bar/drawer Wi-Fi metric formatting,
//! rich band/channel/bitrate tooltip, and marquee predicate.

use sina_core::types::{MetricLine, ModuleMetric};
use sina_core::widget::SharedSnapshots;
use sina_ui::text::marquee_slice;
use waywi::dbus::{IwdSnapshot, PrimaryWifiBackend};

use crate::state::{WifiBand, WifiUiState, format_band_channel};

/// True when the active Wi-Fi SSID (Station or SoftAP) is longer than the compact 7-char bar slot.
#[must_use]
pub fn wifi_bar_needs_marquee(
    snapshots: &SharedSnapshots,
    iwd: &IwdSnapshot,
    selected_interface: Option<&str>,
) -> bool {
    let Some(dev) = WifiUiState::active_device(snapshots, iwd, selected_interface) else {
        return false;
    };
    if dev.ap_started {
        return dev
            .ap_ssid
            .as_deref()
            .is_some_and(|s| s.chars().count() > 7);
    }
    if dev.powered {
        return dev
            .connected_ssid
            .as_deref()
            .is_some_and(|s| s.chars().count() > 7);
    }
    false
}

/// Formats the compact 2-line Wi-Fi metric (status/SSID + signal strength / AP band)
/// rendered in the bar or expandable `exp` drawer next to Bluetooth.
#[must_use]
pub fn wifi_metric(
    snapshots: &SharedSnapshots,
    iwd: &IwdSnapshot,
    selected_interface: Option<&str>,
    marquee_tick: u32,
) -> ModuleMetric {
    let Some(dev) = WifiUiState::active_device(snapshots, iwd, selected_interface) else {
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f1eb}", "N/A"),
                MetricLine::new("\u{f012}", "N/A"),
            ],
            tooltip: String::from("Wi-Fi\nStatus: unavailable"),
            inactive: false,
        };
    };

    let backend_tag = match dev.backend {
        PrimaryWifiBackend::Iwd => "iwd",
        PrimaryWifiBackend::NetworkManager => "NetworkManager",
        PrimaryWifiBackend::None => "none",
    };

    let mut extra = Vec::new();
    if let Some(mhz) = dev.freq_mhz {
        extra.push(format!("Band: {}", format_band_channel(mhz)));
    }
    if let Some(mbps) = dev.bitrate_mbps {
        extra.push(format!("Link: {mbps} Mbps"));
    }
    if let Some(ip) = dev.ipv4.as_deref() {
        extra.push(format!("IP: {ip}"));
    }
    if dev.metered {
        extra.push(String::from("Metered connection"));
    }
    let extra_block = if extra.is_empty() {
        String::new()
    } else {
        format!("\n{}", extra.join("\n"))
    };

    if dev.ap_started {
        let ssid = dev.ap_ssid.as_deref().unwrap_or("AP");
        let label = marquee_slice(ssid, 7, marquee_tick);
        let band = dev
            .ap_freq_mhz
            .and_then(|mhz| WifiBand::from_freq_mhz(mhz).short_label())
            .unwrap_or("AP");
        let clients = if dev.ap_has_clients {
            "Clients active"
        } else {
            "Idle"
        };
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f1eb}", label),
                MetricLine::new("\u{f012}", band),
            ],
            tooltip: format!(
                "Hotspot ({} · {backend_tag})\nSSID: {ssid}\nStatus: {clients}{extra_block}",
                dev.name
            ),
            inactive: false,
        };
    }

    if !dev.powered {
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f1eb}", "Off"),
                MetricLine::new("\u{f012}", "N/A"),
            ],
            tooltip: format!("Wi-Fi ({} · {backend_tag})\nStatus: off", dev.name),
            inactive: false,
        };
    }

    if let Some(ssid) = dev.connected_ssid {
        let pct = dev.signal_pct.unwrap_or(0);
        let sig_detail = dev
            .signal_dbm
            .map_or_else(|| format!("{pct}%"), |d| format!("{pct}% ({d} dBm)"));
        let label = marquee_slice(&ssid, 7, marquee_tick);
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f1eb}", label),
                MetricLine::new("\u{f012}", format!("{pct}%")),
            ],
            tooltip: format!(
                "Wi-Fi: {ssid}\nInterface: {} ({backend_tag})\nSignal: {sig_detail}{extra_block}",
                dev.name
            ),
            inactive: false,
        };
    }

    ModuleMetric {
        lines: vec![
            MetricLine::new("\u{f1eb}", "on"),
            MetricLine::new("\u{f012}", "N/A"),
        ],
        tooltip: format!("Wi-Fi ({} · {backend_tag})\nStatus: disconnected", dev.name),
        inactive: false,
    }
}
