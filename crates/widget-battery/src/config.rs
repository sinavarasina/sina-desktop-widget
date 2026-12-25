//! Persistent `[battery]` configuration loaded from and saved to `TomlDoc`.

use sina_core::config::TomlDoc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryConfig {
    pub enabled: bool,
    pub auto_hide_when_absent: bool,
    pub poll_interval_secs: u16,
    pub low_threshold_pct: u8,
    pub critical_threshold_pct: u8,
}

impl Default for BatteryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_hide_when_absent: true,
            poll_interval_secs: 2,
            low_threshold_pct: 20,
            critical_threshold_pct: 10,
        }
    }
}

impl BatteryConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(b) = doc.get_bool("battery", "enabled") {
            cfg.enabled = b;
        }
        if let Some(b) = doc.get_bool("battery", "auto_hide_when_absent") {
            cfg.auto_hide_when_absent = b;
        }
        if let Some(secs) = doc.get_u16_clamped("battery", "poll_interval_secs", 1, 30) {
            cfg.poll_interval_secs = secs;
        }
        if let Some(low) = doc.get_u16_clamped("battery", "low_threshold_pct", 5, 45) {
            cfg.low_threshold_pct = low as u8;
        }
        if let Some(crit) = doc.get_u16_clamped("battery", "critical_threshold_pct", 3, 30) {
            cfg.critical_threshold_pct = crit as u8;
        }
        if cfg.critical_threshold_pct >= cfg.low_threshold_pct {
            cfg.critical_threshold_pct = cfg.low_threshold_pct.saturating_sub(5).max(3);
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_bool("battery", "enabled", self.enabled);
        doc.set_bool(
            "battery",
            "auto_hide_when_absent",
            self.auto_hide_when_absent,
        );
        doc.set_int(
            "battery",
            "poll_interval_secs",
            i64::from(self.poll_interval_secs),
        );
        doc.set_int(
            "battery",
            "low_threshold_pct",
            i64::from(self.low_threshold_pct),
        );
        doc.set_int(
            "battery",
            "critical_threshold_pct",
            i64::from(self.critical_threshold_pct),
        );
    }
}
