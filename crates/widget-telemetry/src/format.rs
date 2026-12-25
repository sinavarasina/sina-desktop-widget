//! CPU, Memory, GPU, and Network bar metric and tooltip formatters.

use sina_core::types::{MetricLine, ModuleMetric};
use sina_core::widget::SharedSnapshots;
use waywi::dbus::{IwdNetwork, IwdSnapshot};
use waywi::system::{FreqUnit, NetInterfaceKind, RateUnit};

/// Converts RSSI in whole dBm (`-90..=-30`) to a clamped `0..=100` percentage.
#[must_use]
pub fn dbm_to_percent(dbm: i16) -> u8 {
    let clamped = i32::from(dbm.clamp(-90, -30));
    (((clamped + 90) * 100) / 60).clamp(0, 100) as u8
}

/// Looks up the active `iwd` SSID and signal percentage for a specific Linux interface name.
#[must_use]
pub fn active_interface_wifi(
    iwd: &IwdSnapshot,
    iface_name: &str,
) -> Option<(String, u8, Option<i16>)> {
    let dev = iwd
        .devices
        .iter()
        .find(|d| d.name == iface_name)
        .or_else(|| iwd.devices.first())?;
    let net: &IwdNetwork = dev
        .connected_network_path
        .as_deref()
        .and_then(|p| iwd.networks.iter().find(|n| n.path == p))
        .or_else(|| {
            iwd.networks
                .iter()
                .find(|n| n.device_path == dev.path && n.connected)
        })?;
    let pct = net.signal_dbm.map_or(0, dbm_to_percent);
    Some((net.ssid.clone(), pct, net.signal_dbm))
}

/// Formats the compact 2-line CPU metric cell and tooltip.
#[must_use]
pub fn cpu_metric(snapshots: &SharedSnapshots, cpu_power_watts: Option<f32>) -> ModuleMetric {
    let usage = snapshots.cpu.as_ref().map_or(0.0, |c| c.total_percent);
    let usage_i = usage.round() as u32;
    let avg_ghz = snapshots
        .cpu
        .as_ref()
        .and_then(|c| c.avg_freq(FreqUnit::Ghz))
        .unwrap_or(0.0);
    let max_ghz = snapshots
        .cpu
        .as_ref()
        .and_then(|c| c.max_freq(FreqUnit::Ghz))
        .unwrap_or(0.0);
    let min_ghz = snapshots
        .cpu
        .as_ref()
        .and_then(|c| c.min_freq(FreqUnit::Ghz))
        .unwrap_or(0.0);
    let load_1m = snapshots.cpu.as_ref().map_or(0.0, |c| c.load_avg.one);
    let mut tip_parts = vec![
        format!("Usage: {usage_i}%"),
        format!("Load: {load_1m:.2}"),
        format!("Avg Freq: {avg_ghz:.2}GHz"),
        format!("Max Freq: {max_ghz:.2}GHz"),
        format!("Min Freq: {min_ghz:.2}GHz"),
    ];
    if let Some(temp) = snapshots.cpu_temp_celsius {
        tip_parts.push(format!("Temp: {temp:.0}°C"));
    }
    if let Some(watts) = cpu_power_watts {
        tip_parts.push(format!("Power: {watts:.1} W"));
    }
    ModuleMetric {
        lines: vec![
            MetricLine::new("\u{f2db}", format!("{usage_i}%")),
            MetricLine::new("\u{f04c5}", format!("{avg_ghz:.2}GHz")),
        ],
        tooltip: tip_parts.join("\n"),
        inactive: false,
    }
}

/// Formats the compact 2-line Memory metric cell and tooltip.
#[must_use]
pub fn memory_metric(snapshots: &SharedSnapshots) -> ModuleMetric {
    let Some(mem) = &snapshots.memory else {
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{efc5}", "0%"),
                MetricLine::new("\u{f0f86}", "0.0G"),
            ],
            tooltip: String::from("RAM: 0.0GB / 0.0GB (0%)\nSwap: 0.0GB / 0.0GB (0%)"),
            inactive: false,
        };
    };
    let total_b = mem.total.as_bytes() as f64;
    let used_b = mem.used.as_bytes() as f64;
    let pct = if total_b > 0.0 {
        ((used_b / total_b) * 100.0).round() as u32
    } else {
        0
    };
    let used_gib = mem.used.as_gib();
    let total_gib = mem.total.as_gib();

    let swap_total_b = mem.swap_total.as_bytes() as f64;
    let swap_used_b = mem.swap_used.as_bytes() as f64;
    let swap_pct = if swap_total_b > 0.0 {
        ((swap_used_b / swap_total_b) * 100.0).round() as u32
    } else {
        0
    };
    ModuleMetric {
        lines: vec![
            MetricLine::new("\u{efc5}", format!("{pct}%")),
            MetricLine::new("\u{f0f86}", format!("{used_gib:.1}G")),
        ],
        tooltip: format!(
            "RAM: {used_gib:.1}GB / {total_gib:.1}GB ({pct}%)\nSwap: {:.1}GB / {:.1}GB ({swap_pct}%)",
            mem.swap_used.as_gib(),
            mem.swap_total.as_gib()
        ),
        inactive: false,
    }
}

/// Formats the compact 2-line GPU metric cell and tooltip.
#[must_use]
pub fn gpu_metric(snapshots: &SharedSnapshots) -> ModuleMetric {
    let Some(gpu) = snapshots.gpu.as_ref().and_then(|g| g.gpus.first()) else {
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f08ae}", "0MHz"),
                MetricLine::new("\u{f06a5}", "0W"),
            ],
            tooltip: String::from("GPU: Unavailable"),
            inactive: false,
        };
    };

    let sclk = gpu.core_clock_mhz.unwrap_or(0);
    let line1 = MetricLine::new("\u{f08ae}", format!("{sclk}MHz"));
    let line2 = if let Some(watts) = gpu.power_watts {
        MetricLine::new("\u{f06a5}", format!("{watts:.0}W"))
    } else {
        let mclk = gpu.memory_clock_mhz.unwrap_or(0);
        MetricLine::new("\u{f061a}", format!("{mclk}MHz"))
    };

    let gpu_label = gpu.model_name.as_deref().unwrap_or(&gpu.card_name);
    let mut tip_parts = vec![format!("GPU: {gpu_label}")];
    tip_parts.push(format!("Core Clock: {sclk} MHz"));
    if let Some(mclk) = gpu.memory_clock_mhz {
        tip_parts.push(format!("Mem Clock: {mclk} MHz"));
    }
    if let Some(watts) = gpu.power_watts {
        tip_parts.push(format!("Power: {watts:.1} W"));
    }
    if let Some(util) = gpu.utilization_percent {
        tip_parts.push(format!("Usage: {util:.0}%"));
    }
    if let Some(temp) = gpu.temperature_celsius {
        tip_parts.push(format!("Temp: {temp:.0}°C"));
    }

    ModuleMetric {
        lines: vec![line1, line2],
        tooltip: tip_parts.join("\n"),
        inactive: false,
    }
}

/// Formats the compact 2-line Network throughput metric cell and tooltip.
#[must_use]
pub fn network_metric(snapshots: &SharedSnapshots) -> ModuleMetric {
    let disconnected = || ModuleMetric {
        lines: vec![MetricLine::new("\u{f092d}", "0/0").strikethrough()],
        tooltip: String::from("Disconnected"),
        inactive: true,
    };
    let Some(net) = &snapshots.network else {
        return disconnected();
    };
    let Some(iface) = net.active_interface() else {
        return disconnected();
    };

    let up = iface.tx_rate().format(RateUnit::AutoBytes);
    let down = iface.rx_rate().format(RateUnit::AutoBytes);

    let nm_dev = snapshots
        .nm
        .as_ref()
        .and_then(|nm| nm.devices.iter().find(|d| d.interface == iface.name));
    let ip = nm_dev
        .and_then(|d| d.ip4_address.as_deref())
        .or(iface.ipv4.as_deref())
        .unwrap_or("0.0.0.0");
    let gw = iface.gateway.as_deref().unwrap_or("0.0.0.0");

    let tooltip = match iface.kind {
        NetInterfaceKind::Wifi => {
            let iwd_wifi = active_interface_wifi(&snapshots.iwd, &iface.name);
            let essid = nm_dev
                .and_then(|d| d.active_ssid.as_deref())
                .or_else(|| iwd_wifi.as_ref().map(|(ssid, _, _)| ssid.as_str()))
                .unwrap_or("Wi-Fi");
            let strength = nm_dev
                .and_then(|d| d.strength)
                .or_else(|| iwd_wifi.as_ref().map(|(_, pct, _)| *pct))
                .unwrap_or(0);
            let dbm = iface
                .wireless_signal_dbm
                .or_else(|| iwd_wifi.as_ref().and_then(|(_, _, d)| d.map(i32::from)))
                .unwrap_or(0);
            let freq = iface
                .wireless_freq_ghz()
                .map_or_else(|| String::from("0.0"), |g| format!("{g:.1}"));
            format!(
                "{} via {essid}\nSignal: {strength}% ({dbm} dBm)\nIP: {ip}\nGateway: {gw}\nUp: {up}\nDown: {down}\nFrequency: {freq} GHz\nRight-click: Wi-Fi",
                iface.name
            )
        }
        NetInterfaceKind::Modem => format!(
            "{} (Modem)\nIP: {ip}\nGateway: {gw}\nUp: {up}\nDown: {down}",
            iface.name
        ),
        _ => format!(
            "{} (Ethernet)\nIP: {ip}\nGateway: {gw}\nUp: {up}\nDown: {down}",
            iface.name
        ),
    };

    ModuleMetric {
        lines: vec![
            MetricLine::new("\u{f062}", up),
            MetricLine::new("\u{f063}", down),
        ],
        tooltip,
        inactive: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_fallback_metrics_cleanly_when_empty() {
        let snaps = SharedSnapshots::default();
        assert_eq!(cpu_metric(&snaps, None).lines[0].text, "0%");
        assert_eq!(memory_metric(&snaps).lines[0].text, "0%");
        assert_eq!(gpu_metric(&snaps).tooltip, "GPU: Unavailable");
        let net = network_metric(&snaps);
        assert!(net.inactive);
        assert_eq!(net.tooltip, "Disconnected");
    }

    #[test]
    fn converts_dbm_to_percent_bounds() {
        assert_eq!(dbm_to_percent(-30), 100);
        assert_eq!(dbm_to_percent(-60), 50);
        assert_eq!(dbm_to_percent(-90), 0);
    }
}
