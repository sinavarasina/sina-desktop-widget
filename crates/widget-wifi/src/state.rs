//! Dual-backend (`iwd` + `NetworkManager`) Wi-Fi UI state, frequency/band classification,
//! multi-interface normalization, and volatile-zeroized credential inputs.

use std::collections::HashMap;
use std::fmt;
use std::time::Instant;

use sina_core::anim::RevealAnim;
use sina_core::secret::zeroize_string;
use sina_core::types::ThemeFonts;
use sina_core::widget::{RuntimeBridge, SharedSnapshots};
use waywi::dbus::{
    IwdAgentRequest, IwdDevice, IwdDeviceMode, IwdNetwork, IwdSecurity, IwdSnapshot,
    IwdStationState, NetworkManagerSnapshot, NmAccessPoint, NmDeviceType, NmMetered,
    NmSecretAgentRequest, NmWifiSecurity, PrimaryWifiBackend,
};
use waywi::prelude::*;
use waywi::system::NetInterfaceKind;

/// Wireless radio frequency band derived from channel center frequency in MHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WifiBand {
    #[default]
    Unknown,
    Band24Ghz,
    Band5Ghz,
    Band6Ghz,
}

impl WifiBand {
    #[must_use]
    pub const fn from_freq_mhz(freq_mhz: u32) -> Self {
        match freq_mhz {
            2400..=2500 => Self::Band24Ghz,
            4900..=5924 => Self::Band5Ghz,
            5925..=7125 => Self::Band6Ghz,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub const fn short_label(self) -> Option<&'static str> {
        match self {
            Self::Band24Ghz => Some("2.4G"),
            Self::Band5Ghz => Some("5G"),
            Self::Band6Ghz => Some("6G"),
            Self::Unknown => None,
        }
    }

    #[must_use]
    pub const fn full_label(self) -> &'static str {
        match self {
            Self::Band24Ghz => "2.4 GHz",
            Self::Band5Ghz => "5 GHz",
            Self::Band6Ghz => "6 GHz",
            Self::Unknown => "Unknown",
        }
    }
}

/// Interactive frequency-band filter chips shown in the Wi-Fi popup when AP frequency metadata exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WifiBandFilter {
    #[default]
    All,
    Band24,
    Band5,
    Band6,
}

impl WifiBandFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Band24, Self::Band5, Self::Band6];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Band24 => "2.4G",
            Self::Band5 => "5G",
            Self::Band6 => "6G",
        }
    }

    #[must_use]
    pub const fn matches(self, band: WifiBand) -> bool {
        match self {
            Self::All => true,
            Self::Band24 => matches!(band, WifiBand::Band24Ghz),
            Self::Band5 => matches!(band, WifiBand::Band5Ghz),
            Self::Band6 => matches!(band, WifiBand::Band6Ghz),
        }
    }
}

/// Converts an IEEE 802.11 center frequency (MHz) to its standard channel number.
#[must_use]
pub const fn freq_to_channel(freq_mhz: u32) -> Option<u16> {
    match freq_mhz {
        2412..=2472 if (freq_mhz - 2407).is_multiple_of(5) => Some(((freq_mhz - 2407) / 5) as u16),
        2484 => Some(14),
        5035..=5885 if (freq_mhz - 5000).is_multiple_of(5) => Some(((freq_mhz - 5000) / 5) as u16),
        5955..=7115 if (freq_mhz - 5950).is_multiple_of(5) => Some(((freq_mhz - 5950) / 5) as u16),
        _ => None,
    }
}

/// Formats a compact band + channel badge (e.g. `"5G · Ch 36"` or `"2.4G · Ch 6"`).
#[must_use]
pub fn format_band_channel(freq_mhz: u32) -> String {
    let band = WifiBand::from_freq_mhz(freq_mhz);
    let Some(band_lbl) = band.short_label() else {
        return format!("{freq_mhz} MHz");
    };
    match freq_to_channel(freq_mhz) {
        Some(ch) => format!("{band_lbl} · Ch {ch}"),
        None => String::from(band_lbl),
    }
}

/// Normalized wireless security classification decoupled from raw D-Bus daemon structs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurityKind {
    Open,
    Owe,
    Wep,
    Psk,
    Wpa3,
    Eap,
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

impl From<NmWifiSecurity> for WifiSecurityKind {
    fn from(sec: NmWifiSecurity) -> Self {
        match sec {
            NmWifiSecurity::Open => Self::Open,
            NmWifiSecurity::Owe => Self::Owe,
            NmWifiSecurity::Wep => Self::Wep,
            NmWifiSecurity::WpaPsk => Self::Psk,
            NmWifiSecurity::Wpa3Sae => Self::Wpa3,
            NmWifiSecurity::WpaEap => Self::Eap,
        }
    }
}

impl WifiSecurityKind {
    #[must_use]
    pub const fn is_secured(self) -> bool {
        !matches!(self, Self::Open | Self::Owe)
    }

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Owe => "OWE",
            Self::Wep => "WEP",
            Self::Psk => "WPA2",
            Self::Wpa3 => "WPA3",
            Self::Eap => "802.1X",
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

/// Normalized summary of a single wireless interface (`iwd` or `NetworkManager`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiDeviceSummary {
    pub backend: PrimaryWifiBackend,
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
    pub freq_mhz: Option<u32>,
    pub bitrate_mbps: Option<u32>,
    pub ipv4: Option<String>,
    pub metered: bool,
    pub ap_supported: bool,
    pub ap_started: bool,
    pub ap_ssid: Option<String>,
    pub ap_freq_mhz: Option<u32>,
    pub ap_has_clients: bool,
    pub ap_active_conn_path: Option<String>,
}

/// Normalized visible/saved Wi-Fi network row rendered by `popup.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkRow {
    pub backend: PrimaryWifiBackend,
    pub network_path: String,
    pub known_path: Option<String>,
    pub device_path: String,
    pub ssid: String,
    pub security: WifiSecurityKind,
    pub nm_security: Option<NmWifiSecurity>,
    pub connected: bool,
    pub signal_dbm: Option<i16>,
    pub signal_pct: u8,
    pub frequency_mhz: Option<u32>,
    pub max_bitrate_mbps: Option<u32>,
    pub bssid: Option<String>,
    pub auto_connect: bool,
}

impl WifiNetworkRow {
    #[must_use]
    pub const fn band(&self) -> WifiBand {
        match self.frequency_mhz {
            Some(mhz) => WifiBand::from_freq_mhz(mhz),
            None => WifiBand::Unknown,
        }
    }
}

/// Saved or active VPN / WireGuard profile reported by NetworkManager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiVpnRow {
    pub connection_path: String,
    pub active_path: Option<String>,
    pub name: String,
    pub active: bool,
    pub is_wireguard: bool,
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

/// Backend-specific completion metadata for an inline credential prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptBackend {
    Iwd {
        request_id: u64,
        network_path: String,
    },
    NmAgent {
        request_id: u64,
        setting_name: String,
    },
    NmConnect {
        ssid: String,
        device_path: String,
        security: NmWifiSecurity,
        lock_bssid: bool,
        hidden: bool,
    },
}

/// Pending credential prompt shown inline in the Wi-Fi popup (`iwd` agent, NM agent, or NM connect).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiAgentPrompt {
    pub backend: PromptBackend,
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
                    backend: PromptBackend::Iwd {
                        request_id: *request_id,
                        network_path: network_path.clone(),
                    },
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("Password for {ssid}"),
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
                    backend: PromptBackend::Iwd {
                        request_id: *request_id,
                        network_path: network_path.clone(),
                    },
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
                    backend: PromptBackend::Iwd {
                        request_id: *request_id,
                        network_path: network_path.clone(),
                    },
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("Sign in to {ssid}"),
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
                    backend: PromptBackend::Iwd {
                        request_id: *request_id,
                        network_path: network_path.clone(),
                    },
                    request_id: *request_id,
                    network_path: network_path.clone(),
                    label: format!("Password for {user_name} @ {ssid}"),
                    ssid,
                    needs_username: false,
                })
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn from_nm_agent_request(req: &NmSecretAgentRequest) -> Self {
        let name = if req.connection_id.trim().is_empty() {
            String::from("Wi-Fi")
        } else {
            req.connection_id.clone()
        };
        let needs_username = req.setting_name == "802-1x";
        let label = if needs_username {
            format!("802.1X credentials for {name}")
        } else {
            format!("Password for {name}")
        };
        Self {
            backend: PromptBackend::NmAgent {
                request_id: req.request_id,
                setting_name: req.setting_name.clone(),
            },
            request_id: req.request_id,
            network_path: req.connection_path.clone(),
            ssid: name,
            needs_username,
            label,
        }
    }

    #[must_use]
    pub fn for_nm_connect(
        ssid: String,
        device_path: String,
        network_path: String,
        security: NmWifiSecurity,
        lock_bssid: bool,
        hidden: bool,
    ) -> Self {
        let needs_username = security == NmWifiSecurity::WpaEap;
        let label = if hidden {
            format!("Password for hidden {ssid} (blank if open)")
        } else if needs_username {
            format!("802.1X sign-in for {ssid}")
        } else {
            format!("Password for {ssid}")
        };
        Self {
            backend: PromptBackend::NmConnect {
                ssid: ssid.clone(),
                device_path,
                security,
                lock_bssid,
                hidden,
            },
            request_id: 0,
            network_path,
            ssid,
            needs_username,
            label,
        }
    }
}

/// Pending two-step SoftAP activation (`Device.Mode = "ap"` -> `AccessPoint.Start`).
#[derive(Clone, PartialEq, Eq)]
pub struct PendingApStart {
    pub device_path: String,
    pub ssid: String,
    pub passphrase: String,
}

impl fmt::Debug for PendingApStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingApStart")
            .field("device_path", &self.device_path)
            .field("ssid", &self.ssid)
            .field("passphrase", &"<redacted>")
            .finish()
    }
}

impl Drop for PendingApStart {
    fn drop(&mut self) {
        zeroize_string(&mut self.passphrase);
    }
}

/// Maps RSSI dBm (`-90..=-30`) cleanly onto a `0..=100` percentage.
#[must_use]
pub fn dbm_to_percent(dbm: i16) -> u8 {
    (((i32::from(dbm) + 90) * 100) / 60).clamp(0, 100) as u8
}

/// Returns a Nerd Font wireless signal strength icon for a `0..=100` percentage.
#[must_use]
pub const fn signal_icon(pct: u8) -> &'static str {
    match pct {
        75..=100 => "\u{f0928}",
        50..=74 => "\u{f0925}",
        25..=49 => "\u{f0922}",
        1..=24 => "\u{f091f}",
        _ => "\u{f092f}",
    }
}

/// Complete Wi-Fi popup UI state (popup reveal, multi-interface, band filter, prompts, SoftAP).
pub struct WifiUiState {
    pub popup_open: bool,
    pub popup_anim: RevealAnim,
    pub popup_left_x: f32,
    pub scroll_index: usize,
    pub selected_interface: Option<String>,
    pub band_filter: WifiBandFilter,
    pub menu_path: Option<String>,
    pub pending_ops: HashMap<String, &'static str>,
    pub pending_prompt: Option<WifiAgentPrompt>,
    pub username_input: TextInputState,
    pub passphrase_input: TextInputState,
    pub active_field: WifiPromptField,
    pub show_passphrase: bool,
    pub prompt_cursor_x: f32,
    pub hidden_ssid_mode: bool,
    pub hidden_ssid_input: TextInputState,
    pub hidden_cursor_x: f32,
    pub ap_config_mode: bool,
    pub ap_ssid_input: TextInputState,
    pub ap_pass_input: TextInputState,
    pub ap_active_field: WifiApField,
    pub ap_show_pass: bool,
    pub ap_band_5ghz: bool,
    pub ap_cursor_x: f32,
    pub pending_ap_start: Option<PendingApStart>,
    pub pending_ap_stop_to_station: Option<String>,
    pub last_error: Option<String>,
    pub pending_tick: u8,
    pub marquee_tick: u32,
}

impl fmt::Debug for WifiUiState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WifiUiState")
            .field("popup_open", &self.popup_open)
            .field("scroll_index", &self.scroll_index)
            .field("selected_interface", &self.selected_interface)
            .field("band_filter", &self.band_filter)
            .field("menu_path", &self.menu_path)
            .field("pending_ops", &self.pending_ops)
            .field("has_prompt", &self.pending_prompt.is_some())
            .field("active_field", &self.active_field)
            .field("show_passphrase", &self.show_passphrase)
            .field("hidden_ssid_mode", &self.hidden_ssid_mode)
            .field("ap_config_mode", &self.ap_config_mode)
            .field("ap_band_5ghz", &self.ap_band_5ghz)
            .field("has_pending_ap_start", &self.pending_ap_start.is_some())
            .field("last_error", &self.last_error)
            .finish()
    }
}

impl Default for WifiUiState {
    fn default() -> Self {
        Self {
            popup_open: false,
            popup_anim: RevealAnim::popup(),
            popup_left_x: 1500.0,
            scroll_index: 0,
            selected_interface: None,
            band_filter: WifiBandFilter::All,
            menu_path: None,
            pending_ops: HashMap::new(),
            pending_prompt: None,
            username_input: TextInputState::new(),
            passphrase_input: TextInputState::new(),
            active_field: WifiPromptField::Passphrase,
            show_passphrase: false,
            prompt_cursor_x: 0.0,
            hidden_ssid_mode: false,
            hidden_ssid_input: TextInputState::new(),
            hidden_cursor_x: 0.0,
            ap_config_mode: false,
            ap_ssid_input: TextInputState::new(),
            ap_pass_input: TextInputState::new(),
            ap_active_field: WifiApField::Ssid,
            ap_show_pass: false,
            ap_band_5ghz: false,
            ap_cursor_x: 0.0,
            pending_ap_start: None,
            pending_ap_stop_to_station: None,
            last_error: None,
            pending_tick: 0,
            marquee_tick: 0,
        }
    }
}

impl Drop for WifiUiState {
    fn drop(&mut self) {
        self.clear_prompt_secrets();
        self.clear_ap_secrets();
        self.clear_pending_ap_start();
    }
}

impl WifiUiState {
    #[must_use]
    pub const fn is_popup_open(&self) -> bool {
        self.popup_open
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
        !self.pending_ops.is_empty() || self.pending_ap_start.is_some()
    }

    #[must_use]
    pub const fn needs_exclusive_keyboard(&self) -> bool {
        self.pending_prompt.is_some() || self.hidden_ssid_mode || self.ap_config_mode
    }

    pub fn advance_pending_tick(&mut self) {
        self.pending_tick = self.pending_tick.wrapping_add(1);
    }

    pub fn advance_marquee(&mut self) {
        self.marquee_tick = self.marquee_tick.wrapping_add(1);
    }

    #[must_use]
    pub const fn pending_dots(&self) -> &'static str {
        match self.pending_tick % 3 {
            0 => ".",
            1 => "..",
            _ => "...",
        }
    }

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    pub fn set_pending(&mut self, path: String, label: &'static str) {
        self.pending_ops.insert(path, label);
    }

    pub fn clear_pending_ap_start(&mut self) {
        if let Some(mut p) = self.pending_ap_start.take() {
            zeroize_string(&mut p.passphrase);
        }
    }

    pub fn clear_settled_pending(&mut self, snap: &IwdSnapshot) {
        self.pending_ops.retain(|path, &mut label| {
            if let Some(dev) = snap.devices.iter().find(|d| d.path == *path) {
                match label {
                    "Scanning" => dev.scanning,
                    "Powering" | "Disconnecting" | "Starting AP" | "Stopping AP" => false,
                    _ => false,
                }
            } else if let Some(net) = snap.networks.iter().find(|n| n.path == *path) {
                match label {
                    "Connecting" => !net.connected,
                    "Disconnecting" => net.connected,
                    _ => false,
                }
            } else {
                false
            }
        });
    }

    pub fn clear_settled_nm_pending(&mut self, snap: &NetworkManagerSnapshot) {
        self.pending_ops.retain(|path, &mut label| {
            if let Some(ap) = snap.access_points.iter().find(|a| a.object_path == *path) {
                match label {
                    "Connecting" => !ap.active,
                    "Disconnecting" => ap.active,
                    _ => false,
                }
            } else {
                false
            }
        });
    }

    pub fn open_popup(&mut self) {
        self.popup_open = true;
        self.popup_anim.set_open(true);
        self.last_error = None;
    }

    pub fn close_popup(&mut self) {
        self.popup_open = false;
        self.popup_anim.set_open(false);
        self.menu_path = None;
        self.close_hidden_ssid();
        self.close_ap_config();
    }

    pub fn open_agent_prompt(&mut self, prompt: WifiAgentPrompt) {
        self.clear_prompt_secrets();
        self.close_hidden_ssid();
        self.close_ap_config();
        self.active_field = if prompt.needs_username {
            WifiPromptField::Username
        } else {
            WifiPromptField::Passphrase
        };
        self.show_passphrase = false;
        self.prompt_cursor_x = 0.0;
        self.pending_prompt = Some(prompt);
        self.last_error = None;
    }

    pub fn clear_agent_prompt(&mut self) -> Option<WifiAgentPrompt> {
        self.clear_prompt_secrets();
        self.show_passphrase = false;
        self.prompt_cursor_x = 0.0;
        self.pending_prompt.take()
    }

    pub fn toggle_hidden_ssid(&mut self) {
        self.hidden_ssid_mode = !self.hidden_ssid_mode;
        self.hidden_ssid_input.clear();
        self.hidden_cursor_x = 0.0;
        if self.hidden_ssid_mode {
            self.close_ap_config();
            self.last_error = None;
        }
    }

    pub fn close_hidden_ssid(&mut self) {
        self.hidden_ssid_mode = false;
        self.hidden_ssid_input.clear();
        self.hidden_cursor_x = 0.0;
    }

    pub fn toggle_ap_config(&mut self, default_ssid: &str) {
        self.ap_config_mode = !self.ap_config_mode;
        self.clear_ap_secrets();
        self.ap_ssid_input.clear();
        self.ap_active_field = WifiApField::Ssid;
        self.ap_show_pass = false;
        self.ap_cursor_x = 0.0;
        if self.ap_config_mode {
            self.close_hidden_ssid();
            self.ap_ssid_input.set_text(default_ssid);
            self.last_error = None;
        }
    }

    pub fn close_ap_config(&mut self) {
        self.ap_config_mode = false;
        self.clear_ap_secrets();
        self.ap_ssid_input.clear();
        self.ap_show_pass = false;
        self.ap_cursor_x = 0.0;
    }

    #[must_use]
    pub fn display_passphrase(&self) -> String {
        if self.show_passphrase {
            self.passphrase_input.display_text()
        } else {
            let mut raw = self.passphrase_input.display_text();
            let count = raw.chars().count();
            zeroize_string(&mut raw);
            "•".repeat(count)
        }
    }

    #[must_use]
    pub fn display_ap_passphrase(&self) -> String {
        if self.ap_show_pass {
            self.ap_pass_input.display_text()
        } else {
            let mut raw = self.ap_pass_input.display_text();
            let count = raw.chars().count();
            zeroize_string(&mut raw);
            "•".repeat(count)
        }
    }

    pub fn remeasure_active_input(&mut self, fonts: &ThemeFonts, bridge: &mut dyn RuntimeBridge) {
        if self.pending_prompt.is_some() {
            match self.active_field {
                WifiPromptField::Username => {
                    let display = self.username_input.display_text();
                    let metrics = bridge.measure_text_cursor(
                        &display,
                        &fonts.ui,
                        px(10.5),
                        self.username_input.display_cursor_bytes(),
                    );
                    self.prompt_cursor_x = metrics.cursor_x.get();
                }
                WifiPromptField::Passphrase => {
                    let mut display = self.display_passphrase();
                    let cursor_bytes = if self.show_passphrase {
                        self.passphrase_input.display_cursor_bytes()
                    } else {
                        let mut raw = self.passphrase_input.display_text();
                        let chars = raw
                            .get(..self.passphrase_input.display_cursor_bytes())
                            .map_or(0, |s| s.chars().count());
                        zeroize_string(&mut raw);
                        "•".len() * chars
                    };
                    let metrics =
                        bridge.measure_text_cursor(&display, &fonts.ui, px(10.5), cursor_bytes);
                    zeroize_string(&mut display);
                    self.prompt_cursor_x = metrics.cursor_x.get();
                }
            }
        } else if self.hidden_ssid_mode {
            let display = self.hidden_ssid_input.display_text();
            let metrics = bridge.measure_text_cursor(
                &display,
                &fonts.ui,
                px(10.5),
                self.hidden_ssid_input.display_cursor_bytes(),
            );
            self.hidden_cursor_x = metrics.cursor_x.get();
        } else if self.ap_config_mode {
            match self.ap_active_field {
                WifiApField::Ssid => {
                    let display = self.ap_ssid_input.display_text();
                    let metrics = bridge.measure_text_cursor(
                        &display,
                        &fonts.ui,
                        px(10.5),
                        self.ap_ssid_input.display_cursor_bytes(),
                    );
                    self.ap_cursor_x = metrics.cursor_x.get();
                }
                WifiApField::Passphrase => {
                    let mut display = self.display_ap_passphrase();
                    let cursor_bytes = if self.ap_show_pass {
                        self.ap_pass_input.display_cursor_bytes()
                    } else {
                        let mut raw = self.ap_pass_input.display_text();
                        let chars = raw
                            .get(..self.ap_pass_input.display_cursor_bytes())
                            .map_or(0, |s| s.chars().count());
                        zeroize_string(&mut raw);
                        "•".len() * chars
                    };
                    let metrics =
                        bridge.measure_text_cursor(&display, &fonts.ui, px(10.5), cursor_bytes);
                    zeroize_string(&mut display);
                    self.ap_cursor_x = metrics.cursor_x.get();
                }
            }
        }
    }

    fn clear_prompt_secrets(&mut self) {
        let mut pw = self.passphrase_input.text().to_owned();
        zeroize_string(&mut pw);
        self.passphrase_input.clear();
        let mut user = self.username_input.text().to_owned();
        zeroize_string(&mut user);
        self.username_input.clear();
    }

    fn clear_ap_secrets(&mut self) {
        let mut pw = self.ap_pass_input.text().to_owned();
        zeroize_string(&mut pw);
        self.ap_pass_input.clear();
    }

    /// Resolves the active backend honoring compiled features, `[wifi] backend` preference,
    /// live D-Bus owners, and any already-populated snapshot data.
    #[must_use]
    pub fn resolved_backend(snapshots: &SharedSnapshots, iwd: &IwdSnapshot) -> PrimaryWifiBackend {
        let from_stack = snapshots.effective_wifi_backend();
        if from_stack != PrimaryWifiBackend::None {
            return from_stack;
        }
        // Fallback for unit/headless tests that populate snapshots directly without watch_name.
        let has_iwd =
            cfg!(feature = "wifi-iwd") && (!iwd.devices.is_empty() || !iwd.adapters.is_empty());
        let has_nm = cfg!(feature = "wifi-nm")
            && snapshots.nm.as_ref().is_some_and(|nm| {
                nm.devices
                    .iter()
                    .any(|d| d.device_type == NmDeviceType::Wifi)
            });
        snapshots.wifi_backend_pref.resolve(has_iwd, has_nm)
    }

    /// Enumerates all wireless interfaces available from the active backend (`iwd` or `NetworkManager`).
    #[must_use]
    pub fn all_devices(snapshots: &SharedSnapshots, iwd: &IwdSnapshot) -> Vec<WifiDeviceSummary> {
        match Self::resolved_backend(snapshots, iwd) {
            PrimaryWifiBackend::Iwd => Self::iwd_devices(snapshots, iwd),
            PrimaryWifiBackend::NetworkManager => snapshots
                .nm
                .as_ref()
                .map_or_else(Vec::new, |nm| Self::nm_devices(snapshots, nm)),
            PrimaryWifiBackend::None => Vec::new(),
        }
    }

    /// Resolves the currently selected (or primary) wireless device across `iwd` or `NetworkManager`.
    #[must_use]
    pub fn active_device(
        snapshots: &SharedSnapshots,
        iwd: &IwdSnapshot,
        selected_interface: Option<&str>,
    ) -> Option<WifiDeviceSummary> {
        let devs = Self::all_devices(snapshots, iwd);
        if let Some(sel) = selected_interface
            && let Some(found) = devs.iter().find(|d| d.name == sel)
        {
            return Some(found.clone());
        }
        devs.iter()
            .find(|d| d.ap_started)
            .or_else(|| devs.iter().find(|d| d.connected_ssid.is_some()))
            .or_else(|| devs.iter().find(|d| d.powered))
            .or_else(|| devs.first())
            .cloned()
    }

    /// Resolves the primary `iwd` wireless interface summary (preserved for backwards compatibility).
    #[must_use]
    pub fn primary_device(iwd: &IwdSnapshot) -> Option<WifiDeviceSummary> {
        let empty = SharedSnapshots::default();
        let devs = Self::iwd_devices(&empty, iwd);
        devs.iter()
            .find(|d| d.ap_started)
            .or_else(|| devs.iter().find(|d| d.connected_ssid.is_some()))
            .or_else(|| devs.iter().find(|d| d.powered))
            .or_else(|| devs.first())
            .cloned()
    }

    fn iwd_devices(snapshots: &SharedSnapshots, iwd: &IwdSnapshot) -> Vec<WifiDeviceSummary> {
        iwd.devices
            .iter()
            .map(|dev: &IwdDevice| {
                let adapter = iwd.adapters.iter().find(|a| a.path == dev.adapter_path);
                let ap_supported = adapter.is_some_and(|a| {
                    a.supported_modes
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case("ap"))
                }) || dev.mode == IwdDeviceMode::Ap
                    || dev.access_point.is_some();
                let connected_net = dev
                    .connected_network_path
                    .as_deref()
                    .and_then(|p| iwd.networks.iter().find(|n| n.path == p))
                    .or_else(|| {
                        iwd.networks
                            .iter()
                            .find(|n| n.device_path == dev.path && n.connected)
                    });
                let sys_iface = snapshots.network.as_ref().and_then(|net| {
                    net.interfaces
                        .iter()
                        .find(|i| i.name == dev.name && i.kind == NetInterfaceKind::Wifi)
                });
                let signal_dbm = connected_net.and_then(|n| n.signal_dbm).or_else(|| {
                    sys_iface
                        .and_then(|i| i.wireless_signal_dbm)
                        .map(|d| d.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
                });
                let signal_pct = signal_dbm.map(dbm_to_percent);
                let ap = dev.access_point.as_ref();
                WifiDeviceSummary {
                    backend: PrimaryWifiBackend::Iwd,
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
                    freq_mhz: ap
                        .and_then(|a| a.frequency_mhz)
                        .or_else(|| sys_iface.and_then(|i| i.wireless_freq_mhz)),
                    bitrate_mbps: sys_iface.and_then(|i| i.link_speed_mbps),
                    ipv4: sys_iface.and_then(|i| i.ipv4.clone()),
                    metered: false,
                    ap_supported,
                    ap_started: ap.is_some_and(|a| a.started),
                    ap_ssid: ap.and_then(|a| a.name.clone()),
                    ap_freq_mhz: ap.and_then(|a| a.frequency_mhz),
                    ap_has_clients: ap.is_some_and(|a| a.has_clients),
                    ap_active_conn_path: None,
                }
            })
            .collect()
    }

    fn nm_devices(
        snapshots: &SharedSnapshots,
        nm: &NetworkManagerSnapshot,
    ) -> Vec<WifiDeviceSummary> {
        let metered = matches!(nm.metered, NmMetered::Yes | NmMetered::GuessYes);
        nm.devices
            .iter()
            .filter(|d| d.device_type == NmDeviceType::Wifi)
            .map(|dev| {
                let sys_iface = snapshots.network.as_ref().and_then(|net| {
                    net.interfaces
                        .iter()
                        .find(|i| i.name == dev.interface && i.kind == NetInterfaceKind::Wifi)
                });
                let active_ap = nm
                    .access_points
                    .iter()
                    .find(|ap| ap.active && ap.device_path == dev.object_path)
                    .or_else(|| {
                        dev.active_ssid.as_deref().and_then(|ssid| {
                            nm.access_points
                                .iter()
                                .find(|ap| ap.device_path == dev.object_path && ap.ssid == ssid)
                        })
                    });
                let active_conn = nm
                    .active_connections
                    .iter()
                    .find(|c| c.devices.iter().any(|p| p == &dev.object_path));
                let ap_started = active_conn.is_some_and(|c| {
                    c.id.to_ascii_lowercase().contains("hotspot") && active_ap.is_none()
                });
                let freq_mhz = active_ap
                    .map(|a| a.frequency_mhz)
                    .filter(|&f| f > 0)
                    .or_else(|| sys_iface.and_then(|i| i.wireless_freq_mhz));
                let bitrate_mbps = dev
                    .bitrate_kbps
                    .filter(|&b| b > 0)
                    .map(|kbps| kbps / 1000)
                    .or_else(|| sys_iface.and_then(|i| i.link_speed_mbps));
                let signal_dbm = sys_iface
                    .and_then(|i| i.wireless_signal_dbm)
                    .map(|d| d.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
                let signal_pct = dev
                    .strength
                    .or_else(|| active_ap.map(|a| a.strength))
                    .or_else(|| signal_dbm.map(dbm_to_percent));
                let station_state = if dev.active_ssid.is_some() {
                    IwdStationState::Connected
                } else {
                    IwdStationState::Disconnected
                };
                WifiDeviceSummary {
                    backend: PrimaryWifiBackend::NetworkManager,
                    device_path: dev.object_path.clone(),
                    adapter_path: String::new(),
                    name: dev.interface.clone(),
                    powered: nm.wireless_enabled && nm.wireless_hardware_enabled,
                    scanning: false,
                    mode: if ap_started {
                        IwdDeviceMode::Ap
                    } else {
                        IwdDeviceMode::Station
                    },
                    station_state,
                    connected_ssid: if ap_started {
                        None
                    } else {
                        dev.active_ssid.clone()
                    },
                    signal_dbm,
                    signal_pct,
                    freq_mhz,
                    bitrate_mbps,
                    ipv4: dev
                        .ip4_address
                        .clone()
                        .or_else(|| sys_iface.and_then(|i| i.ipv4.clone())),
                    metered,
                    ap_supported: true,
                    ap_started,
                    ap_ssid: ap_started
                        .then(|| active_conn.map(|c| c.id.clone()))
                        .flatten(),
                    ap_freq_mhz: ap_started.then_some(freq_mhz).flatten(),
                    ap_has_clients: false,
                    ap_active_conn_path: ap_started
                        .then(|| active_conn.map(|c| c.object_path.clone()))
                        .flatten(),
                }
            })
            .collect()
    }

    /// Builds sorted unified network rows across either `iwd` or `NetworkManager`, filtered by
    /// selected device and band filter.
    #[must_use]
    pub fn unified_network_rows(
        snapshots: &SharedSnapshots,
        iwd: &IwdSnapshot,
        selected_device: Option<&WifiDeviceSummary>,
        band_filter: WifiBandFilter,
    ) -> Vec<WifiNetworkRow> {
        let backend = selected_device
            .map(|d| d.backend)
            .unwrap_or_else(|| Self::resolved_backend(snapshots, iwd));
        match backend {
            PrimaryWifiBackend::Iwd => {
                let dev_path = selected_device.map(|d| d.device_path.as_str());
                let sys_freq = selected_device.and_then(|d| d.freq_mhz);
                let mut rows: Vec<WifiNetworkRow> = iwd
                    .networks
                    .iter()
                    .filter(|n| !n.ssid.trim().is_empty())
                    .filter(|n| dev_path.is_none_or(|p| n.device_path == p))
                    .map(|n| {
                        let known = n
                            .known_network_path
                            .as_deref()
                            .and_then(|kp| iwd.known_networks.iter().find(|k| k.path == kp));
                        WifiNetworkRow {
                            backend: PrimaryWifiBackend::Iwd,
                            network_path: n.path.clone(),
                            known_path: n.known_network_path.clone(),
                            device_path: n.device_path.clone(),
                            ssid: n.ssid.clone(),
                            security: WifiSecurityKind::from(n.security),
                            nm_security: None,
                            connected: n.connected,
                            signal_dbm: n.signal_dbm,
                            signal_pct: n.signal_dbm.map_or(0, dbm_to_percent),
                            frequency_mhz: if n.connected { sys_freq } else { None },
                            max_bitrate_mbps: if n.connected {
                                selected_device.and_then(|d| d.bitrate_mbps)
                            } else {
                                None
                            },
                            bssid: None,
                            auto_connect: known.is_some_and(|k| k.auto_connect),
                        }
                    })
                    .filter(|r| band_filter == WifiBandFilter::All || band_filter.matches(r.band()))
                    .collect();
                sort_network_rows(&mut rows);
                rows
            }
            PrimaryWifiBackend::NetworkManager => {
                let Some(nm) = snapshots.nm.as_ref() else {
                    return Vec::new();
                };
                let dev_path = selected_device.map(|d| d.device_path.as_str());
                // Deduplicate APs by `(ssid, band)` keeping the active or strongest BSSID per band
                // so routers broadcasting both 2.4 GHz and 5 GHz let users choose their band!
                let mut best_by_key: HashMap<(String, WifiBand), &NmAccessPoint> = HashMap::new();
                for ap in &nm.access_points {
                    if ap.ssid.trim().is_empty() {
                        continue;
                    }
                    if let Some(dp) = dev_path
                        && !ap.device_path.is_empty()
                        && ap.device_path != dp
                    {
                        continue;
                    }
                    let band = WifiBand::from_freq_mhz(ap.frequency_mhz);
                    let key = (ap.ssid.clone(), band);
                    match best_by_key.get(&key) {
                        Some(existing)
                            if (existing.active && !ap.active)
                                || (existing.active == ap.active
                                    && existing.strength >= ap.strength) => {}
                        _ => {
                            best_by_key.insert(key, ap);
                        }
                    }
                }
                let mut rows: Vec<WifiNetworkRow> = best_by_key
                    .into_values()
                    .map(|ap| {
                        let saved = ap
                            .saved_connection_path
                            .as_deref()
                            .and_then(|p| nm.saved_connections.iter().find(|s| s.object_path == p))
                            .or_else(|| {
                                nm.saved_connections
                                    .iter()
                                    .find(|s| s.ssid.as_deref() == Some(ap.ssid.as_str()))
                            });
                        WifiNetworkRow {
                            backend: PrimaryWifiBackend::NetworkManager,
                            network_path: ap.object_path.clone(),
                            known_path: ap
                                .saved_connection_path
                                .clone()
                                .or_else(|| saved.map(|s| s.object_path.clone())),
                            device_path: ap.device_path.clone(),
                            ssid: ap.ssid.clone(),
                            security: WifiSecurityKind::from(ap.security),
                            nm_security: Some(ap.security),
                            connected: ap.active,
                            signal_dbm: None,
                            signal_pct: ap.strength,
                            frequency_mhz: (ap.frequency_mhz > 0).then_some(ap.frequency_mhz),
                            max_bitrate_mbps: (ap.max_bitrate_kbps > 0)
                                .then_some(ap.max_bitrate_kbps / 1000),
                            bssid: (!ap.hw_address.is_empty()).then(|| ap.hw_address.clone()),
                            auto_connect: saved.is_some_and(|s| s.autoconnect),
                        }
                    })
                    .filter(|r| band_filter.matches(r.band()))
                    .collect();
                sort_network_rows(&mut rows);
                rows
            }
            PrimaryWifiBackend::None => Vec::new(),
        }
    }

    /// Returns true if the current backend/device exposes AP frequency bands (enables filter chips).
    #[must_use]
    pub fn has_band_metadata(
        snapshots: &SharedSnapshots,
        iwd: &IwdSnapshot,
        selected_device: Option<&WifiDeviceSummary>,
    ) -> bool {
        let all = Self::unified_network_rows(snapshots, iwd, selected_device, WifiBandFilter::All);
        all.iter().any(|r| r.band() != WifiBand::Unknown)
    }

    /// Enumerates saved NetworkManager VPN / WireGuard profiles when NM is active.
    #[must_use]
    pub fn vpn_rows(snapshots: &SharedSnapshots) -> Vec<WifiVpnRow> {
        let Some(nm) = snapshots.nm.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<WifiVpnRow> = nm
            .saved_vpns()
            .map(|saved| {
                let active = nm.active_vpns().find(|a| {
                    a.connection_path.as_deref() == Some(saved.object_path.as_str())
                        || a.uuid == saved.uuid
                });
                WifiVpnRow {
                    connection_path: saved.object_path.clone(),
                    active_path: active.map(|a| a.object_path.clone()),
                    name: saved.id.clone(),
                    active: active.is_some(),
                    is_wireguard: saved.conn_type == "wireguard",
                }
            })
            .collect();
        out.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.name.cmp(&b.name)));
        out
    }

    /// Backwards-compatible `iwd`-only network list builder (used by unit tests).
    #[must_use]
    pub fn network_rows(iwd: &IwdSnapshot) -> Vec<WifiNetworkRow> {
        let empty = SharedSnapshots::default();
        let dev = Self::primary_device(iwd);
        Self::unified_network_rows(&empty, iwd, dev.as_ref(), WifiBandFilter::All)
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
}

fn sort_network_rows(rows: &mut [WifiNetworkRow]) {
    rows.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal_pct.cmp(&a.signal_pct))
            .then_with(|| b.known_path.is_some().cmp(&a.known_path.is_some()))
            .then_with(|| a.ssid.cmp(&b.ssid))
            .then_with(|| b.frequency_mhz.cmp(&a.frequency_mhz))
    });
}

#[cfg(test)]
mod tests {
    use sina_core::config::WifiBackendPref;
    use sina_core::widget::SharedSnapshots;
    use waywi::dbus::{
        IwdDevice, IwdKnownNetwork, IwdNetwork, IwdSecurity, IwdSnapshot, IwdStationState,
        NetworkManagerSnapshot, NmAccessPoint, NmDeviceInfo, NmDeviceType, NmWifiSecurity,
        PrimaryWifiBackend,
    };

    use super::{
        WifiBand, WifiBandFilter, WifiUiState, dbm_to_percent, format_band_channel, freq_to_channel,
    };

    #[test]
    fn classifies_24g_5g_6g_bands_and_ieee_channels() {
        assert_eq!(WifiBand::from_freq_mhz(2437), WifiBand::Band24Ghz);
        assert_eq!(freq_to_channel(2437), Some(6));
        assert_eq!(format_band_channel(2437), "2.4G · Ch 6");

        assert_eq!(WifiBand::from_freq_mhz(5180), WifiBand::Band5Ghz);
        assert_eq!(freq_to_channel(5180), Some(36));
        assert_eq!(format_band_channel(5180), "5G · Ch 36");

        assert_eq!(WifiBand::from_freq_mhz(6135), WifiBand::Band6Ghz);
        assert_eq!(freq_to_channel(6135), Some(37));
        assert_eq!(format_band_channel(6135), "6G · Ch 37");
    }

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
    }

    #[test]
    fn nm_fallback_deduplicates_per_band_and_filters_5ghz_vs_24ghz() {
        let mut snaps = SharedSnapshots::default();
        snaps.net_stack.iwd_running = false;
        snaps.net_stack.nm_running = true;
        snaps.wifi_backend_pref = WifiBackendPref::Auto;
        snaps.nm = Some(NetworkManagerSnapshot {
            wireless_enabled: true,
            wireless_hardware_enabled: true,
            devices: vec![NmDeviceInfo {
                object_path: String::from("/org/freedesktop/NetworkManager/Devices/2"),
                interface: String::from("wlan0"),
                device_type: NmDeviceType::Wifi,
                state: 100,
                ip4_address: Some(String::from("192.168.1.50")),
                active_ssid: Some(String::from("HomeMesh")),
                strength: Some(82),
                bitrate_kbps: Some(866_000),
            }],
            access_points: vec![
                NmAccessPoint {
                    ssid: String::from("HomeMesh"),
                    strength: 82,
                    frequency_mhz: 5180,
                    max_bitrate_kbps: 866_000,
                    secured: true,
                    security: NmWifiSecurity::Wpa3Sae,
                    active: true,
                    known: true,
                    device_path: String::from("/org/freedesktop/NetworkManager/Devices/2"),
                    object_path: String::from("/ap/1"),
                    ..NmAccessPoint::default()
                },
                NmAccessPoint {
                    ssid: String::from("HomeMesh"),
                    strength: 75,
                    frequency_mhz: 2437,
                    max_bitrate_kbps: 300_000,
                    secured: true,
                    security: NmWifiSecurity::WpaPsk,
                    active: false,
                    known: true,
                    device_path: String::from("/org/freedesktop/NetworkManager/Devices/2"),
                    object_path: String::from("/ap/2"),
                    ..NmAccessPoint::default()
                },
            ],
            ..NetworkManagerSnapshot::default()
        });

        let iwd = IwdSnapshot::default();
        assert_eq!(
            WifiUiState::resolved_backend(&snaps, &iwd),
            PrimaryWifiBackend::NetworkManager
        );
        let dev = WifiUiState::active_device(&snaps, &iwd, None).expect("NM device resolved");
        assert_eq!(dev.freq_mhz, Some(5180));
        assert_eq!(dev.bitrate_mbps, Some(866));

        let all = WifiUiState::unified_network_rows(&snaps, &iwd, Some(&dev), WifiBandFilter::All);
        assert_eq!(all.len(), 2);

        let only_5g =
            WifiUiState::unified_network_rows(&snaps, &iwd, Some(&dev), WifiBandFilter::Band5);
        assert_eq!(only_5g.len(), 1);
        assert_eq!(only_5g[0].band(), WifiBand::Band5Ghz);

        let only_24g =
            WifiUiState::unified_network_rows(&snaps, &iwd, Some(&dev), WifiBandFilter::Band24);
        assert_eq!(only_24g.len(), 1);
        assert_eq!(only_24g[0].band(), WifiBand::Band24Ghz);
    }
}
