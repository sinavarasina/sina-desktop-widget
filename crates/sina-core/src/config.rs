//! Zero-dependency deterministic TOML document parser/serializer and core config enums.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use waywi::prelude::*;

use crate::fs_util::write_file_atomic;

pub const CONFIG_FILE_NAME: &str = "config.toml";
/// Hard cap on config file size to guard against malformed inputs (256 KiB).
const MAX_CONFIG_BYTES: usize = 256 * 1024;
/// Hard cap on parsed lines per config file.
const MAX_CONFIG_LINES: usize = 4096;

/// Typed value stored in a [`TomlDoc`] section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TomlValue {
    Bool(bool),
    Int(i64),
    Str(String),
}

impl TomlValue {
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// Pure, deterministic, zero-dependency TOML document keyed by `[section]` and `key`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TomlDoc {
    sections: BTreeMap<String, BTreeMap<String, TomlValue>>,
}

impl TomlDoc {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn default_config_path() -> PathBuf {
        let root = XdgBaseDirs::from_env()
            .config_home
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        root.join("sina-desktop-widget").join(CONFIG_FILE_NAME)
    }

    #[must_use]
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(meta) = fs::metadata(path) else {
            return Self::new();
        };
        if meta.len() as usize > MAX_CONFIG_BYTES {
            return Self::new();
        }
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::new();
        };
        Self::parse(&contents)
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        let content = self.to_toml();
        write_file_atomic(path, content.as_bytes())
    }

    #[must_use]
    pub fn parse(input: &str) -> Self {
        let mut doc = Self::new();
        let mut section = String::new();

        for raw_line in input.lines().take(MAX_CONFIG_LINES) {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_ascii_lowercase();
                continue;
            }
            let Some((raw_k, raw_v)) = line.split_once('=') else {
                continue;
            };
            let key = raw_k.trim().to_ascii_lowercase();
            if key.is_empty() {
                continue;
            }
            let val = raw_v.trim();
            let parsed = if let Some(b) = parse_toml_bool(val) {
                TomlValue::Bool(b)
            } else if let Some(s) = parse_toml_string(val) {
                TomlValue::Str(s)
            } else if let Ok(n) = val.parse::<i64>() {
                TomlValue::Int(n)
            } else {
                continue;
            };
            doc.sections
                .entry(section.clone())
                .or_default()
                .insert(key, parsed);
        }

        doc
    }

    #[must_use]
    pub fn to_toml(&self) -> String {
        let mut out = String::from("# sina-desktop-widget configuration\n");
        for (section, entries) in &self.sections {
            if entries.is_empty() {
                continue;
            }
            out.push('\n');
            if !section.is_empty() {
                out.push('[');
                out.push_str(section);
                out.push_str("]\n");
            }
            for (key, value) in entries {
                out.push_str(key);
                out.push_str(" = ");
                match value {
                    TomlValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                    TomlValue::Int(n) => out.push_str(&n.to_string()),
                    TomlValue::Str(s) => {
                        out.push('"');
                        out.push_str(&escape_toml_string(s));
                        out.push('"');
                    }
                }
                out.push('\n');
            }
        }
        out
    }

    pub fn set_bool(&mut self, section: &str, key: &str, val: bool) {
        self.sections
            .entry(section.to_ascii_lowercase())
            .or_default()
            .insert(key.to_ascii_lowercase(), TomlValue::Bool(val));
    }

    pub fn set_int(&mut self, section: &str, key: &str, val: i64) {
        self.sections
            .entry(section.to_ascii_lowercase())
            .or_default()
            .insert(key.to_ascii_lowercase(), TomlValue::Int(val));
    }

    pub fn set_str(&mut self, section: &str, key: &str, val: impl Into<String>) {
        self.sections
            .entry(section.to_ascii_lowercase())
            .or_default()
            .insert(key.to_ascii_lowercase(), TomlValue::Str(val.into()));
    }

    #[must_use]
    pub fn get(&self, section: &str, key: &str) -> Option<&TomlValue> {
        self.sections.get(section)?.get(key)
    }

    #[must_use]
    pub fn get_bool(&self, section: &str, key: &str) -> Option<bool> {
        self.get(section, key).and_then(TomlValue::as_bool)
    }

    #[must_use]
    pub fn get_i64(&self, section: &str, key: &str) -> Option<i64> {
        self.get(section, key).and_then(TomlValue::as_i64)
    }

    #[must_use]
    pub fn get_u8_clamped(&self, section: &str, key: &str, min: u8, max: u8) -> Option<u8> {
        let n = self.get_i64(section, key)?;
        let clamped = n.clamp(i64::from(min), i64::from(max));
        u8::try_from(clamped).ok()
    }

    #[must_use]
    pub fn get_u16_clamped(&self, section: &str, key: &str, min: u16, max: u16) -> Option<u16> {
        let n = self.get_i64(section, key)?;
        let clamped = n.clamp(i64::from(min), i64::from(max));
        u16::try_from(clamped).ok()
    }

    #[must_use]
    pub fn get_str(&self, section: &str, key: &str) -> Option<&str> {
        self.get(section, key).and_then(TomlValue::as_str)
    }

    /// Reads a boolean from `(section, key)`, falling back to `(fallback_section, fallback_key)`.
    #[must_use]
    pub fn get_bool_or_legacy(
        &self,
        section: &str,
        key: &str,
        fallback_section: &str,
        fallback_key: &str,
    ) -> Option<bool> {
        self.get_bool(section, key)
            .or_else(|| self.get_bool(fallback_section, fallback_key))
    }

    /// Reads an integer from `(section, key)`, falling back to `(fallback_section, fallback_key)`.
    #[must_use]
    pub fn get_i64_or_legacy(
        &self,
        section: &str,
        key: &str,
        fallback_section: &str,
        fallback_key: &str,
    ) -> Option<i64> {
        self.get_i64(section, key)
            .or_else(|| self.get_i64(fallback_section, fallback_key))
    }

    /// Reads a string from `(section, key)`, falling back to `(fallback_section, fallback_key)`.
    #[must_use]
    pub fn get_str_or_legacy(
        &self,
        section: &str,
        key: &str,
        fallback_section: &str,
        fallback_key: &str,
    ) -> Option<&str> {
        self.get_str(section, key)
            .or_else(|| self.get_str(fallback_section, fallback_key))
    }
}

/// Expands a leading `~/` to `$HOME/` for user-supplied filesystem paths.
#[must_use]
pub fn expand_tilde_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(trimmed)
}

/// Rendering backend preference persisted in `[general] renderer` (applied on startup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RendererMode {
    #[default]
    Software,
    Auto,
    Gpu,
}

impl RendererMode {
    pub const ALL: [Self; 3] = [Self::Software, Self::Auto, Self::Gpu];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Software => "software",
            Self::Auto => "auto",
            Self::Gpu => "gpu",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Software => "CPU (Software)",
            Self::Auto => "Auto (GPU)",
            Self::Gpu => "GPU",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "software" | "cpu" => Some(Self::Software),
            "auto" => Some(Self::Auto),
            "gpu" | "wgpu" | "vulkan" => Some(Self::Gpu),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_preference(self) -> RendererPreference {
        match self {
            Self::Software => RendererPreference::Software,
            Self::Auto => RendererPreference::Auto,
            Self::Gpu => RendererPreference::Gpu,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Software => 0,
            Self::Auto => 1,
            Self::Gpu => 2,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Auto,
            2 => Self::Gpu,
            _ => Self::Software,
        }
    }
}

/// Runtime memory/cache preset persisted in `[general] memory_profile` (applied on startup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MemoryProfile {
    #[default]
    Balanced,
    LowMemory,
    HighThroughput,
}

impl MemoryProfile {
    pub const ALL: [Self; 3] = [Self::Balanced, Self::LowMemory, Self::HighThroughput];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::LowMemory => "low_memory",
            Self::HighThroughput => "high_throughput",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::LowMemory => "Low Memory",
            Self::HighThroughput => "High Throughput",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "balanced" | "default" => Some(Self::Balanced),
            "low_memory" | "low-memory" | "low" | "ultra-low" => Some(Self::LowMemory),
            "high_throughput" | "high-throughput" | "high" => Some(Self::HighThroughput),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_memory_config(self) -> MemoryConfig {
        match self {
            Self::Balanced => MemoryConfig::balanced(),
            Self::LowMemory => MemoryConfig::low_memory(),
            Self::HighThroughput => MemoryConfig::high_throughput(),
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Balanced => 0,
            Self::LowMemory => 1,
            Self::HighThroughput => 2,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::LowMemory,
            2 => Self::HighThroughput,
            _ => Self::Balanced,
        }
    }
}

/// Unified right-side monitoring metrics assignable to Bar, expandable Drawer, or Hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MetricWidgetId {
    Audio,
    Cpu,
    Memory,
    Network,
    Battery,
    Gpu,
    Disk,
    Wifi,
    Bluetooth,
}

impl MetricWidgetId {
    pub const ALL: [Self; 9] = [
        Self::Audio,
        Self::Cpu,
        Self::Memory,
        Self::Network,
        Self::Battery,
        Self::Gpu,
        Self::Disk,
        Self::Wifi,
        Self::Bluetooth,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Network => "network",
            Self::Battery => "battery",
            Self::Gpu => "gpu",
            Self::Disk => "disk",
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "audio" | "volume" | "wireplumber" => Some(Self::Audio),
            "cpu" => Some(Self::Cpu),
            "memory" | "mem" => Some(Self::Memory),
            "network" | "net" => Some(Self::Network),
            "battery" | "bat" | "power" => Some(Self::Battery),
            "gpu" => Some(Self::Gpu),
            "disk" | "storage" => Some(Self::Disk),
            "wifi" | "wlan" | "wireless" => Some(Self::Wifi),
            "bluetooth" | "bt" => Some(Self::Bluetooth),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Audio => "Audio",
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Network => "Network",
            Self::Battery => "Battery",
            Self::Gpu => "GPU",
            Self::Disk => "Disk",
            Self::Wifi => "Wi-Fi",
            Self::Bluetooth => "Bluetooth",
        }
    }

    #[must_use]
    pub const fn default_placement(self) -> MetricPlacement {
        match self {
            Self::Audio | Self::Cpu | Self::Memory | Self::Network | Self::Battery => {
                MetricPlacement::Bar
            }
            Self::Gpu | Self::Disk | Self::Wifi | Self::Bluetooth => MetricPlacement::Drawer,
        }
    }

    /// Fixed logical width used inside the animated expandable drawer.
    #[must_use]
    pub const fn drawer_width(self) -> f32 {
        match self {
            Self::Audio | Self::Cpu | Self::Gpu | Self::Bluetooth => 56.0,
            Self::Memory | Self::Battery => 58.0,
            Self::Wifi => 64.0,
            Self::Network => 68.0,
            Self::Disk => 72.0,
        }
    }
}

/// Preferred Wi-Fi system D-Bus backend configurable via `[wifi] backend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WifiBackendPref {
    /// Prefer `iwd` when running; automatically fall back to `NetworkManager` when `iwd` is off.
    #[default]
    Auto,
    /// Force standalone `net.connman.iwd`.
    Iwd,
    /// Force `org.freedesktop.NetworkManager`.
    NetworkManager,
}

impl WifiBackendPref {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Iwd, Self::NetworkManager];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Iwd => "iwd",
            Self::NetworkManager => "networkmanager",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (iwd / NM)",
            Self::Iwd => "iwd only",
            Self::NetworkManager => "NetworkManager",
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Iwd => 1,
            Self::NetworkManager => 2,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Iwd,
            2 => Self::NetworkManager,
            _ => Self::Auto,
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" => Some(Self::Auto),
            "iwd" => Some(Self::Iwd),
            "nm" | "networkmanager" | "network_manager" | "network-manager" => {
                Some(Self::NetworkManager)
            }
            _ => None,
        }
    }

    /// Resolves the effective Wi-Fi backend from live & compiled backend availability.
    #[must_use]
    pub const fn resolve(
        self,
        iwd_available: bool,
        nm_available: bool,
    ) -> waywi::dbus::PrimaryWifiBackend {
        match self {
            Self::Auto => {
                if iwd_available {
                    waywi::dbus::PrimaryWifiBackend::Iwd
                } else if nm_available {
                    waywi::dbus::PrimaryWifiBackend::NetworkManager
                } else {
                    waywi::dbus::PrimaryWifiBackend::None
                }
            }
            Self::Iwd => {
                if iwd_available {
                    waywi::dbus::PrimaryWifiBackend::Iwd
                } else {
                    waywi::dbus::PrimaryWifiBackend::None
                }
            }
            Self::NetworkManager => {
                if nm_available {
                    waywi::dbus::PrimaryWifiBackend::NetworkManager
                } else {
                    waywi::dbus::PrimaryWifiBackend::None
                }
            }
        }
    }
}

/// Where a right-side monitoring metric appears on the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MetricPlacement {
    Bar,
    Drawer,
    Hidden,
}

impl MetricPlacement {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Drawer => "drawer",
            Self::Hidden => "off",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bar" => Some(Self::Bar),
            "drawer" => Some(Self::Drawer),
            "off" | "hidden" | "none" => Some(Self::Hidden),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Drawer => "Drawer",
            Self::Hidden => "Off",
        }
    }

    #[must_use]
    pub const fn cycle_next(self) -> Self {
        match self {
            Self::Bar => Self::Drawer,
            Self::Drawer => Self::Hidden,
            Self::Hidden => Self::Bar,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricSlot {
    pub id: MetricWidgetId,
    pub placement: MetricPlacement,
}

/// Parses a comma-separated `id:placement` list and normalizes so every [`MetricWidgetId`]
/// appears exactly once. Legacy configs omitting `battery` automatically insert it immediately
/// after `network`.
#[must_use]
pub fn parse_and_normalize_metric_slots(spec: &str) -> [MetricSlot; 9] {
    let mut seen = [false; 9];
    let mut parsed: Vec<MetricSlot> = Vec::with_capacity(9);

    for token in spec.split(',') {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (raw_id, raw_place) = trimmed
            .split_once(':')
            .map_or((trimmed, None), |(a, b)| (a, Some(b)));
        let Some(id) = MetricWidgetId::parse(raw_id) else {
            continue;
        };
        let idx = id as usize;
        if !seen[idx] {
            seen[idx] = true;
            let placement = raw_place
                .and_then(MetricPlacement::parse)
                .unwrap_or_else(|| id.default_placement());
            parsed.push(MetricSlot { id, placement });
        }
    }

    // If migrating an older 8-slot config that didn't list `battery`, place it right after `network`.
    if !seen[MetricWidgetId::Battery as usize] {
        seen[MetricWidgetId::Battery as usize] = true;
        let slot = MetricSlot {
            id: MetricWidgetId::Battery,
            placement: MetricWidgetId::Battery.default_placement(),
        };
        if let Some(net_pos) = parsed.iter().position(|s| s.id == MetricWidgetId::Network) {
            parsed.insert(net_pos + 1, slot);
        } else {
            parsed.push(slot);
        }
    }

    for id in MetricWidgetId::ALL {
        let idx = id as usize;
        if !seen[idx] {
            seen[idx] = true;
            parsed.push(MetricSlot {
                id,
                placement: id.default_placement(),
            });
        }
    }

    let mut out = default_metric_slots();
    for (dst, src) in out.iter_mut().zip(parsed) {
        *dst = src;
    }
    out
}

/// Default ordered right-side monitoring slots.
#[must_use]
pub fn default_metric_slots() -> [MetricSlot; 9] {
    let mut out = [MetricSlot {
        id: MetricWidgetId::Audio,
        placement: MetricPlacement::Bar,
    }; 9];
    for (i, id) in MetricWidgetId::ALL.into_iter().enumerate() {
        out[i] = MetricSlot {
            id,
            placement: id.default_placement(),
        };
    }
    out
}

/// Serializes right-side monitoring slots to the compact `id:placement,...` TOML string.
#[must_use]
pub fn format_metric_slots(slots: &[MetricSlot]) -> String {
    slots
        .iter()
        .map(|s| format!("{}:{}", s.id.as_str(), s.placement.as_str()))
        .collect::<Vec<_>>()
        .join(",")
}

/// Structured configuration error preserving causal source chains.
#[non_exhaustive]
#[derive(Debug)]
pub struct ConfigError {
    context: &'static str,
    source: std::io::Error,
}

impl ConfigError {
    #[must_use]
    pub const fn new(context: &'static str, source: std::io::Error) -> Self {
        Self { context, source }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.context, self.source)
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_bool(val: &str) -> Option<bool> {
    match val.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn escape_toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn parse_toml_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        return Some(trimmed[1..trimmed.len() - 1].to_owned());
    }
    if trimmed.len() < 2 || !trimmed.starts_with('"') || !trimmed.ends_with('"') {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next()? {
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_doc_round_trips_comments_escapes_and_types() {
        let mut doc = TomlDoc::new();
        doc.set_bool("general", "clock_24h", false);
        doc.set_int("general", "power_countdown_secs", 5);
        doc.set_str(
            "wallpaper",
            "path",
            r#"/home/sina/Pictures/yuki "night" #1\wall.png"#,
        );
        let serialized = doc.to_toml();
        let parsed = TomlDoc::parse(&serialized);
        assert_eq!(parsed, doc);
    }

    #[test]
    fn metric_slots_normalize_duplicates_and_unknowns() {
        let slots = parse_and_normalize_metric_slots(
            "bluetooth:bar,unknown:drawer,audio:drawer,bluetooth:off",
        );
        assert_eq!(slots[0].id, MetricWidgetId::Bluetooth);
        assert_eq!(slots[0].placement, MetricPlacement::Bar);
        assert_eq!(slots[1].id, MetricWidgetId::Audio);
        assert_eq!(slots[1].placement, MetricPlacement::Drawer);
        assert_eq!(slots.len(), MetricWidgetId::ALL.len());
    }
}
