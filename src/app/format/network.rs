//! Network interface and NetworkManager formatting.

use waywi::system::{NetInterfaceKind, RateUnit};

use crate::app::state::State;

use super::{MetricLine, ModuleMetric};

impl State {
    #[must_use]
    pub fn network_metric(&self) -> ModuleMetric {
        let disconnected = || ModuleMetric {
            lines: vec![MetricLine::new("\u{f092d}", "0/0").strikethrough()],
            tooltip: String::from("Disconnected"),
            inactive: true,
        };
        let Some(net) = &self.network else {
            return disconnected();
        };
        let Some(iface) = net.active_interface() else {
            return disconnected();
        };

        let up = iface.tx_rate().format(RateUnit::AutoBytes);
        let down = iface.rx_rate().format(RateUnit::AutoBytes);

        let nm_dev = self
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
                let iwd_wifi =
                    crate::app::wifi::WifiUiState::active_interface_wifi(&self.iwd, &iface.name);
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

    /// True when the bar/drawer Wi-Fi metric is currently visible on screen and displaying an
    /// SSID longer than the compact 7-character slot (drives zero-idle marquee ticking).
    #[must_use]
    pub fn wifi_bar_needs_marquee(&self) -> bool {
        let (bar_ids, drawer_ids) = self.effective_right_metrics();
        let wifi_visible = bar_ids.contains(&crate::app::config::RightMetricId::Wifi)
            || (self.drawer_anim.is_visible()
                && drawer_ids.contains(&crate::app::config::RightMetricId::Wifi));
        if !wifi_visible {
            return false;
        }
        if let Some(dev) = crate::app::wifi::WifiUiState::primary_device(&self.iwd) {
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
            return false;
        }
        if let Some(iface) = self
            .network
            .as_ref()
            .and_then(|n| n.interfaces.iter().find(|i| i.kind == NetInterfaceKind::Wifi))
            && let Some(nm_dev) = self
                .nm
                .as_ref()
                .and_then(|nm| nm.devices.iter().find(|d| d.interface == iface.name))
        {
            return nm_dev
                .active_ssid
                .as_deref()
                .is_some_and(|s| s.chars().count() > 7);
        }
        false
    }

    /// Formats the compact 2-line Wi-Fi metric (status/SSID + signal strength / AP band)
    /// rendered in the bar or expandable `exp` drawer next to Bluetooth.
    #[must_use]
    pub fn wifi_metric(&self) -> ModuleMetric {
        let wifi_iface = self
            .network
            .as_ref()
            .and_then(|n| n.interfaces.iter().find(|i| i.kind == NetInterfaceKind::Wifi));
        let ip_line = wifi_iface
            .and_then(|i| i.ipv4.as_deref())
            .map(|ip| format!("\nIP: {ip}"))
            .unwrap_or_default();

        if let Some(dev) = crate::app::wifi::WifiUiState::primary_device(&self.iwd) {
            if dev.ap_started {
                let ssid = dev.ap_ssid.as_deref().unwrap_or("AP");
                let label = crate::widgets::text::marquee_slice(ssid, 7, self.wifi_ui.marquee_tick);
                let band = dev.ap_freq_mhz.map_or_else(
                    || String::from("AP"),
                    |mhz| {
                        if mhz >= 4900 {
                            String::from("5G")
                        } else {
                            String::from("2.4G")
                        }
                    },
                );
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
                        "Hotspot ({})\nSSID: {ssid}\nStatus: {clients}{ip_line}",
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
                    tooltip: format!("Wi-Fi ({})\nStatus: off", dev.name),
                    inactive: false,
                };
            }
            if let Some(ssid) = dev.connected_ssid {
                let pct = dev
                    .signal_pct
                    .or_else(|| {
                        wifi_iface
                            .and_then(|i| i.wireless_signal_dbm)
                            .map(|d| crate::app::wifi::dbm_to_percent(d as i16))
                    })
                    .unwrap_or(0);
                let dbm = dev
                    .signal_dbm
                    .map(i32::from)
                    .or_else(|| wifi_iface.and_then(|i| i.wireless_signal_dbm));
                let sig_detail = dbm.map_or_else(
                    || format!("{pct}%"),
                    |d| format!("{pct}% ({d} dBm)"),
                );
                let label =
                    crate::widgets::text::marquee_slice(&ssid, 7, self.wifi_ui.marquee_tick);
                return ModuleMetric {
                    lines: vec![
                        MetricLine::new("\u{f1eb}", label),
                        MetricLine::new("\u{f012}", format!("{pct}%")),
                    ],
                    tooltip: format!(
                        "Wi-Fi: {ssid}\nInterface: {}\nSignal: {sig_detail}{ip_line}",
                        dev.name
                    ),
                    inactive: false,
                };
            }
            return ModuleMetric {
                lines: vec![
                    MetricLine::new("\u{f1eb}", "on"),
                    MetricLine::new("\u{f012}", "N/A"),
                ],
                tooltip: format!("Wi-Fi ({})\nStatus: disconnected", dev.name),
                inactive: false,
            };
        }

        // Fallback to NetworkManager / kernel sysfs Wi-Fi status when `iwd` is not active.
        if let Some(iface) = wifi_iface {
            let nm_dev = self
                .nm
                .as_ref()
                .and_then(|nm| nm.devices.iter().find(|d| d.interface == iface.name));
            let ssid = nm_dev.and_then(|d| d.active_ssid.as_deref());
            let pct = nm_dev
                .and_then(|d| d.strength)
                .or_else(|| {
                    iface
                        .wireless_signal_dbm
                        .map(|d| crate::app::wifi::dbm_to_percent(d as i16))
                });
            if let Some(name) = ssid {
                let label =
                    crate::widgets::text::marquee_slice(name, 7, self.wifi_ui.marquee_tick);
                let pct_str = pct.map_or_else(|| String::from("N/A"), |p| format!("{p}%"));
                return ModuleMetric {
                    lines: vec![
                        MetricLine::new("\u{f1eb}", label),
                        MetricLine::new("\u{f012}", pct_str.clone()),
                    ],
                    tooltip: format!(
                        "Wi-Fi: {name}\nInterface: {}\nSignal: {pct_str}{ip_line}",
                        iface.name
                    ),
                    inactive: false,
                };
            }
        }

        ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f1eb}", "N/A"),
                MetricLine::new("\u{f012}", "N/A"),
            ],
            tooltip: String::from("Wi-Fi\nStatus: unavailable"),
            inactive: false,
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn network_display(&self) -> (String, String, bool) {
        let m = self.network_metric();
        (m.joined_text(), m.tooltip, m.inactive)
    }
}
