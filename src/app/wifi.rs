//! Standalone `iwd` Wi-Fi management UI state and normalized network view-models.

use std::collections::HashMap;
use std::time::Instant;

use waywi::dbus::{
    IwdAgentRequest, IwdDevice, IwdDeviceMode, IwdNetwork, IwdSecurity, IwdSnapshot,
    IwdStationState,
};
use waywi::prelude::*;

use crate::theme::font_ui;

use super::anim::RevealAnim;

/// Normalized wireless security classification decoupled from raw D-Bus daemon structs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurityKind {
    Open,
    Psk,
    Eap,
    Wep,
}

impl From<IwdSecurity> for WifiSecurityKind {
    fn from(sec: IwdSecurity) -> Self {
        match sec {
            IwdSecurity::Open => Self::Open,
            IwdSecurity::Psk => Self::Psk,
            IwdSecurity::Eap => Self::Eap,
            IwdSecurity::Wep => Self::Wep,
        }
    }
}

impl WifiSecurityKind {
    #[must_use]
    pub const fn is_secured(self) -> bool {
        !matches!(self, Self::Open)
    }

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Psk => "WPA",
            Self::Eap => "802.1X",
            Self::Wep => "WEP",
        }
    }
}

/// Inline context menu actions for a single Wi-Fi network row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiMenuAction {
    Connect,
    Disconnect,
    ToggleAutoConnect,
    Forget,
}

/// Normalized summary of the primary wireless interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiDeviceSummary {
    pub device_path: String,
    pub adapter_path: String,
    pub name: String,
    pub powered: bool,
    pub scanning: bool,
    pub mode: IwdDeviceMode,
    pub station_state: IwdStationState,
    pub connected_ssid: Option<String>,
    pub signal_dbm: Option<i16>,
    pub signal_pct: Option<u8>,
    pub ap_supported: bool,
    pub ap_started: bool,
    pub ap_ssid: Option<String>,
    pub ap_freq_mhz: Option<u32>,
    pub ap_has_clients: bool,
}

/// Normalized visible/saved Wi-Fi network row rendered by `wifi_popup.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkRow {
    pub network_path: String,
    pub known_path: Option<String>,
    pub device_path: String,
    pub ssid: String,
    pub security: WifiSecurityKind,
    pub connected: bool,
    pub signal_dbm: Option<i16>,
    pub signal_pct: u8,
    pub auto_connect: bool,
}

/// Active input field inside an interactive 802.1X / passphrase prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiPromptField {
    Username,
    #[default]
    Passphrase,
}

/// Active input field inside the inline SoftAP / Hotspot configuration form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiApField {
    #[default]
    Ssid,
    Passphrase,
}

/// Pending `net.connman.iwd.Agent` credential prompt shown inline in the Wi-Fi popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiAgentPrompt {
    pub request_id: u64,
    pub network_path: String,
    pub ssid: String,
    pub needs_username: bool,
    pub label: String,
}

impl WifiAgentPrompt {
    #[must_use]
    pub fn from_request(req: &IwdAgentRequest, iwd: &IwdSnapshot) -> Option<Self> {
        let lookup_ssid = |path: &str| {
            iwd.networks
                .iter()
                .find(|n| n.path == path)
                .map(|n| n.ssid.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| String::from("Wi-Fi"))
        };
        match req {
            IwdAgentRequest::Passphrase {
                request_id,
                network_path,
            } => {
                let ssid = lookup_ssid(network_path);
                Some(Self {
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("Passphrase for {ssid}"),
                    ssid,
                    needs_username: false,
                })
            }
            IwdAgentRequest::PrivateKeyPassphrase {
                request_id,
                network_path,
            } => {
                let ssid = lookup_ssid(network_path);
                Some(Self {
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("Key passphrase for {ssid}"),
                    ssid,
                    needs_username: false,
                })
            }
            IwdAgentRequest::UserNameAndPassword {
                request_id,
                network_path,
            } => {
                let ssid = lookup_ssid(network_path);
                Some(Self {
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("802.1X login for {ssid}"),
                    ssid,
                    needs_username: true,
                })
            }
            IwdAgentRequest::UserPassword {
                request_id,
                network_path,
                user_name,
            } => {
                let ssid = lookup_ssid(network_path);
                Some(Self {
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("Password for {user_name}@{ssid}"),
                    ssid,
                    needs_username: false,
                })
            }
            _ => None,
        }
    }
}

/// Converts RSSI in whole dBm (`-90..=-30`) to a clamped `0..=100` percentage.
#[must_use]
pub fn dbm_to_percent(dbm: i16) -> u8 {
    let clamped = i32::from(dbm.clamp(-90, -30));
    (((clamped + 90) * 100) / 60).clamp(0, 100) as u8
}

/// Returns the verified FontAwesome Wi-Fi glyph used across the bar and Wi-Fi popup.
#[must_use]
pub const fn signal_icon(_pct: u8) -> &'static str {
    "\u{f1eb}"
}

#[derive(Default)]
pub struct WifiUiState {
    pub popup_anim: RevealAnim,
    pub popup_left_x: f32,
    pub scroll_index: usize,
    /// Object path of the network whose inline context menu is expanded.
    pub menu_path: Option<String>,
    /// Active async IWD actions keyed by object path (`"connecting"`, `"scanning"`, etc.).
    pub pending_ops: HashMap<String, &'static str>,
    /// Active `iwd.Agent` passphrase / 802.1X prompt, if any.
    pub pending_prompt: Option<WifiAgentPrompt>,
    pub username_input: TextInputState,
    pub passphrase_input: TextInputState,
    pub active_field: WifiPromptField,
    pub show_passphrase: bool,
    pub input_cursor_x: f32,
    /// Inline hidden-SSID connection bar state.
    pub hidden_ssid_mode: bool,
    pub hidden_ssid_input: TextInputState,
    pub hidden_cursor_x: f32,
    /// Inline SoftAP / Hotspot tethering form & multi-step `iwd` mode transition state.
    pub ap_config_mode: bool,
    pub ap_ssid_input: TextInputState,
    pub ap_pass_input: TextInputState,
    pub ap_active_field: WifiApField,
    pub ap_show_pass: bool,
    pub ap_cursor_x: f32,
    /// Queued `(device_path, ssid, passphrase)` awaiting `Device.Mode` -> `ap`.
    pub pending_ap_start: Option<(String, String, String)>,
    /// Queued `device_path` awaiting `AccessPoint.Stop` before switching back to `station`.
    pub pending_ap_stop_to_station: Option<String>,
    pub anim_tick: u32,
    pub marquee_tick: u32,
    pub last_error: Option<String>,
}

impl WifiUiState {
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

    #[must_use]
    pub fn has_pending_ops(&self) -> bool {
        !self.pending_ops.is_empty()
    }

    #[must_use]
    pub fn needs_exclusive_keyboard(&self) -> bool {
        self.pending_prompt.is_some() || self.hidden_ssid_mode || self.ap_config_mode
    }

    pub fn advance_pending_tick(&mut self) {
        self.anim_tick = self.anim_tick.wrapping_add(1);
    }

    pub fn advance_marquee(&mut self) {
        self.marquee_tick = self.marquee_tick.wrapping_add(1);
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

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    pub fn set_pending(&mut self, path: String, label: &'static str) {
        self.pending_ops.insert(path, label);
    }

    pub fn clear_settled_pending(&mut self, snap: &IwdSnapshot) {
        self.pending_ops.retain(|path, op| {
            if let Some(net) = snap.networks.iter().find(|n| n.path == *path) {
                match *op {
                    "connecting" => !net.connected,
                    "disconnecting" => net.connected,
                    _ => true,
                }
            } else if let Some(dev) = snap.devices.iter().find(|d| d.path == *path) {
                match *op {
                    "scanning" => dev.scanning,
                    "disconnecting" => dev.connected_network_path.is_some(),
                    "starting ap" => !dev.access_point.as_ref().is_some_and(|a| a.started),
                    "stopping ap" => dev.mode == IwdDeviceMode::Ap,
                    _ => false,
                }
            } else {
                false
            }
        });
    }

    pub fn open_popup(&mut self) {
        self.popup_anim.set_open(true);
        self.last_error = None;
        self.marquee_tick = 0;
    }

    pub fn close_popup(&mut self) {
        self.popup_anim.set_open(false);
        self.menu_path = None;
        self.close_hidden_ssid();
        self.close_ap_config();
    }

    pub fn open_agent_prompt(&mut self, prompt: WifiAgentPrompt) {
        self.active_field = if prompt.needs_username {
            WifiPromptField::Username
        } else {
            WifiPromptField::Passphrase
        };
        self.username_input.clear();
        self.passphrase_input.clear();
        self.show_passphrase = false;
        self.input_cursor_x = 0.0;
        self.hidden_ssid_mode = false;
        self.ap_config_mode = false;
        self.last_error = None;
        self.pending_prompt = Some(prompt);
    }

    pub fn clear_agent_prompt(&mut self) -> Option<WifiAgentPrompt> {
        self.username_input.clear();
        self.passphrase_input.clear();
        self.show_passphrase = false;
        self.input_cursor_x = 0.0;
        self.pending_prompt.take()
    }

    pub fn toggle_hidden_ssid(&mut self) {
        self.hidden_ssid_mode = !self.hidden_ssid_mode;
        self.hidden_ssid_input.clear();
        self.hidden_cursor_x = 0.0;
        self.ap_config_mode = false;
        self.menu_path = None;
        self.last_error = None;
    }

    pub fn close_hidden_ssid(&mut self) {
        self.hidden_ssid_mode = false;
        self.hidden_ssid_input.clear();
        self.hidden_cursor_x = 0.0;
    }

    pub fn toggle_ap_config(&mut self, default_ssid: &str) {
        if self.ap_config_mode {
            self.close_ap_config();
        } else {
            self.ap_config_mode = true;
            self.hidden_ssid_mode = false;
            self.menu_path = None;
            self.last_error = None;
            if self.ap_ssid_input.text().trim().is_empty() && !default_ssid.trim().is_empty() {
                self.ap_ssid_input.set_text(default_ssid.trim());
            }
            self.ap_active_field = if self.ap_ssid_input.text().trim().is_empty() {
                WifiApField::Ssid
            } else {
                WifiApField::Passphrase
            };
            self.ap_cursor_x = 0.0;
        }
    }

    pub fn close_ap_config(&mut self) {
        self.ap_config_mode = false;
        self.ap_show_pass = false;
        self.ap_cursor_x = 0.0;
    }

    #[must_use]
    pub fn display_passphrase(&self) -> String {
        if self.show_passphrase {
            self.passphrase_input.display_text().to_owned()
        } else {
            "•".repeat(self.passphrase_input.display_text().chars().count())
        }
    }

    #[must_use]
    pub fn display_ap_passphrase(&self) -> String {
        if self.ap_show_pass {
            self.ap_pass_input.display_text().to_owned()
        } else {
            "•".repeat(self.ap_pass_input.display_text().chars().count())
        }
    }

    pub fn remeasure_active_input(&mut self, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) {
        if self.pending_prompt.is_some() {
            match self.active_field {
                WifiPromptField::Username => {
                    let display = self.username_input.display_text().to_owned();
                    let metrics = ctx.measure_text_cursor(
                        &display,
                        &font_ui(),
                        10.5.logical_px(),
                        self.username_input.display_cursor_bytes(),
                    );
                    self.input_cursor_x = metrics.cursor_x.get();
                }
                WifiPromptField::Passphrase => {
                    let display = self.display_passphrase();
                    let cursor_bytes = if self.show_passphrase {
                        self.passphrase_input.display_cursor_bytes()
                    } else {
                        let chars = self
                            .passphrase_input
                            .display_text()
                            .get(..self.passphrase_input.display_cursor_bytes())
                            .map_or(0, |s| s.chars().count());
                        "•".len() * chars
                    };
                    let metrics = ctx.measure_text_cursor(
                        &display,
                        &font_ui(),
                        10.5.logical_px(),
                        cursor_bytes,
                    );
                    self.input_cursor_x = metrics.cursor_x.get();
                }
            }
        } else if self.hidden_ssid_mode {
            let display = self.hidden_ssid_input.display_text().to_owned();
            let metrics = ctx.measure_text_cursor(
                &display,
                &font_ui(),
                10.5.logical_px(),
                self.hidden_ssid_input.display_cursor_bytes(),
            );
            self.hidden_cursor_x = metrics.cursor_x.get();
        } else if self.ap_config_mode {
            match self.ap_active_field {
                WifiApField::Ssid => {
                    let display = self.ap_ssid_input.display_text().to_owned();
                    let metrics = ctx.measure_text_cursor(
                        &display,
                        &font_ui(),
                        10.5.logical_px(),
                        self.ap_ssid_input.display_cursor_bytes(),
                    );
                    self.ap_cursor_x = metrics.cursor_x.get();
                }
                WifiApField::Passphrase => {
                    let display = self.display_ap_passphrase();
                    let cursor_bytes = if self.ap_show_pass {
                        self.ap_pass_input.display_cursor_bytes()
                    } else {
                        let chars = self
                            .ap_pass_input
                            .display_text()
                            .get(..self.ap_pass_input.display_cursor_bytes())
                            .map_or(0, |s| s.chars().count());
                        "•".len() * chars
                    };
                    let metrics = ctx.measure_text_cursor(
                        &display,
                        &font_ui(),
                        10.5.logical_px(),
                        cursor_bytes,
                    );
                    self.ap_cursor_x = metrics.cursor_x.get();
                }
            }
        }
    }

    /// Resolves the primary `iwd` wireless interface summary (preferring active AP / connected / powered).
    #[must_use]
    pub fn primary_device(iwd: &IwdSnapshot) -> Option<WifiDeviceSummary> {
        let dev: &IwdDevice = iwd
            .devices
            .iter()
            .find(|d| d.access_point.as_ref().is_some_and(|a| a.started))
            .or_else(|| {
                iwd.devices
                    .iter()
                    .find(|d| d.connected_network_path.is_some())
            })
            .or_else(|| iwd.devices.iter().find(|d| d.powered))
            .or_else(|| iwd.devices.first())?;
        let adapter = iwd.adapters.iter().find(|a| a.path == dev.adapter_path);
        let ap_supported = adapter
            .is_some_and(|a| a.supported_modes.iter().any(|m| m.eq_ignore_ascii_case("ap")))
            || dev.mode == IwdDeviceMode::Ap
            || dev.access_point.is_some();
        let connected_net = dev
            .connected_network_path
            .as_deref()
            .and_then(|p| iwd.networks.iter().find(|n| n.path == p))
            .or_else(|| iwd.networks.iter().find(|n| n.device_path == dev.path && n.connected));
        let signal_dbm = connected_net.and_then(|n| n.signal_dbm);
        let signal_pct = signal_dbm.map(dbm_to_percent);
        let ap = dev.access_point.as_ref();
        Some(WifiDeviceSummary {
            device_path: dev.path.clone(),
            adapter_path: dev.adapter_path.clone(),
            name: dev.name.clone(),
            powered: dev.powered,
            scanning: dev.scanning,
            mode: dev.mode,
            station_state: dev.station_state.unwrap_or_default(),
            connected_ssid: connected_net.map(|n| n.ssid.clone()),
            signal_dbm,
            signal_pct,
            ap_supported,
            ap_started: ap.is_some_and(|a| a.started),
            ap_ssid: ap.and_then(|a| a.name.clone()),
            ap_freq_mhz: ap.and_then(|a| a.frequency_mhz),
            ap_has_clients: ap.is_some_and(|a| a.has_clients),
        })
    }

    /// Looks up the active `iwd` SSID and signal percentage for a specific Linux interface name
    /// (e.g. `"wlan0"`), used by bar tooltips and telemetry details when NetworkManager is absent.
    #[must_use]
    pub fn active_interface_wifi(iwd: &IwdSnapshot, iface_name: &str) -> Option<(String, u8, Option<i16>)> {
        let dev = iwd
            .devices
            .iter()
            .find(|d| d.name == iface_name)
            .or_else(|| iwd.devices.first())?;
        let net: &IwdNetwork = dev
            .connected_network_path
            .as_deref()
            .and_then(|p| iwd.networks.iter().find(|n| n.path == p))
            .or_else(|| iwd.networks.iter().find(|n| n.device_path == dev.path && n.connected))?;
        let pct = net.signal_dbm.map_or(0, dbm_to_percent);
        Some((net.ssid.clone(), pct, net.signal_dbm))
    }

    /// Builds the sorted normalized Wi-Fi network list (connected first, then strongest signal).
    #[must_use]
    pub fn network_rows(iwd: &IwdSnapshot) -> Vec<WifiNetworkRow> {
        let mut rows: Vec<WifiNetworkRow> = iwd
            .networks
            .iter()
            .filter(|n| !n.ssid.trim().is_empty())
            .map(|n| {
                let known = n
                    .known_network_path
                    .as_deref()
                    .and_then(|kp| iwd.known_networks.iter().find(|k| k.path == kp));
                WifiNetworkRow {
                    network_path: n.path.clone(),
                    known_path: n.known_network_path.clone(),
                    device_path: n.device_path.clone(),
                    ssid: n.ssid.clone(),
                    security: WifiSecurityKind::from(n.security),
                    connected: n.connected,
                    signal_dbm: n.signal_dbm,
                    signal_pct: n.signal_dbm.map_or(0, dbm_to_percent),
                    auto_connect: known.is_some_and(|k| k.auto_connect),
                }
            })
            .collect();

        rows.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.signal_pct.cmp(&a.signal_pct))
                .then_with(|| b.known_path.is_some().cmp(&a.known_path.is_some()))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use waywi::dbus::{
        IwdDevice, IwdKnownNetwork, IwdNetwork, IwdSecurity, IwdSnapshot, IwdStationState,
    };

    use super::{WifiUiState, dbm_to_percent};

    #[test]
    fn converts_dbm_and_sorts_iwd_networks_connected_then_strongest() {
        assert_eq!(dbm_to_percent(-30), 100);
        assert_eq!(dbm_to_percent(-60), 50);
        assert_eq!(dbm_to_percent(-90), 0);

        let snap = IwdSnapshot {
            adapters: Vec::new(),
            devices: vec![IwdDevice {
                path: String::from("/net/connman/iwd/0/3"),
                adapter_path: String::from("/net/connman/iwd/0"),
                name: String::from("wlan0"),
                powered: true,
                station_state: Some(IwdStationState::Connected),
                connected_network_path: Some(String::from("/net/connman/iwd/0/3/net_home")),
                ..IwdDevice::default()
            }],
            networks: vec![
                IwdNetwork {
                    path: String::from("/net/connman/iwd/0/3/net_cafe"),
                    device_path: String::from("/net/connman/iwd/0/3"),
                    ssid: String::from("CafeStrong"),
                    security: IwdSecurity::Open,
                    connected: false,
                    signal_dbm: Some(-42),
                    known_network_path: None,
                },
                IwdNetwork {
                    path: String::from("/net/connman/iwd/0/3/net_home"),
                    device_path: String::from("/net/connman/iwd/0/3"),
                    ssid: String::from("HomeWiFi"),
                    security: IwdSecurity::Psk,
                    connected: true,
                    signal_dbm: Some(-62),
                    known_network_path: Some(String::from("/net/connman/iwd/known/home")),
                },
            ],
            known_networks: vec![IwdKnownNetwork {
                path: String::from("/net/connman/iwd/known/home"),
                ssid: String::from("HomeWiFi"),
                security: IwdSecurity::Psk,
                auto_connect: true,
                ..IwdKnownNetwork::default()
            }],
        };

        let rows = WifiUiState::network_rows(&snap);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].ssid, "HomeWiFi");
        assert!(rows[0].connected);
        assert!(rows[0].auto_connect);
        assert_eq!(rows[1].ssid, "CafeStrong");
        assert!(rows[1].signal_pct > rows[0].signal_pct);

        let active = WifiUiState::active_interface_wifi(&snap, "wlan0").expect("active wifi");
        assert_eq!(active.0, "HomeWiFi");
        assert_eq!(active.2, Some(-62));
    }
}
