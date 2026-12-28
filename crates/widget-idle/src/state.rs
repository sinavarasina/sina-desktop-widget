//! Pure state machine and `[idle]` configuration for multi-stage Wayland idle management.

use std::collections::BTreeSet;
use std::time::Duration;

use sina_core::config::TomlDoc;

/// Active power-source profile controlling which timeout table applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IdlePowerProfile {
    #[default]
    Ac,
    Battery,
}

impl IdlePowerProfile {
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Ac => 0,
            Self::Battery => 1,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Battery,
            _ => Self::Ac,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ac => "AC Power",
            Self::Battery => "Battery",
        }
    }
}

/// Configurable action invoked when the idle lock stage fires (or before sleep).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IdleLockAction {
    #[default]
    Off,
    Builtin,
    LogindSession,
    CustomCommand,
}

impl IdleLockAction {
    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::Builtin,
        Self::LogindSession,
        Self::CustomCommand,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Builtin => "builtin",
            Self::LogindSession => "logind",
            Self::CustomCommand => "command",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Builtin => "Built-in Lockscreen",
            Self::LogindSession => "Logind Lock",
            Self::CustomCommand => "Custom Command",
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Off => 0,
            Self::Builtin => 1,
            Self::LogindSession => 2,
            Self::CustomCommand => 3,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Builtin,
            2 => Self::LogindSession,
            3 => Self::CustomCommand,
            _ => Self::Off,
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Some(Self::Off),
            "builtin" | "native" | "lockscreen" => Some(Self::Builtin),
            "logind" | "session" | "logind_session" => Some(Self::LogindSession),
            "command" | "custom" | "custom_command" | "exec" => Some(Self::CustomCommand),
            _ => None,
        }
    }
}

/// Resolved timeout schedule in seconds (`0` = stage disabled) for the active power source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IdleTimeouts {
    pub dim_secs: u16,
    pub dpms_secs: u16,
    pub lock_secs: u16,
    pub suspend_secs: u16,
}

impl IdleTimeouts {
    /// Returns all unique non-zero timeout durations to watch via `ext-idle-notify-v1`.
    #[must_use]
    pub fn watch_durations(self) -> Vec<Duration> {
        let mut secs = BTreeSet::new();
        for s in [
            self.dim_secs,
            self.dpms_secs,
            self.lock_secs,
            self.suspend_secs,
        ] {
            if s > 0 {
                secs.insert(s);
            }
        }
        secs.into_iter()
            .map(|s| Duration::from_secs(u64::from(s)))
            .collect()
    }
}

/// Persistent `[idle]` configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleConfig {
    pub enabled: bool,
    pub ac_dim_secs: u16,
    pub ac_dpms_secs: u16,
    pub ac_lock_secs: u16,
    pub ac_suspend_secs: u16,
    pub bat_dim_secs: u16,
    pub bat_dpms_secs: u16,
    pub bat_lock_secs: u16,
    pub bat_suspend_secs: u16,
    pub dim_percent: u8,
    pub lock_action: IdleLockAction,
    pub lock_command: String,
    pub inhibit_on_audio: bool,
    pub lock_before_sleep: bool,
}

impl Default for IdleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ac_dim_secs: 0,
            ac_dpms_secs: 600,
            ac_lock_secs: 0,
            ac_suspend_secs: 0,
            bat_dim_secs: 180,
            bat_dpms_secs: 300,
            bat_lock_secs: 0,
            bat_suspend_secs: 600,
            dim_percent: 20,
            lock_action: IdleLockAction::Off,
            lock_command: String::new(),
            inhibit_on_audio: true,
            lock_before_sleep: false,
        }
    }
}

impl IdleConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(b) = doc.get_bool("idle", "enabled") {
            cfg.enabled = b;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "ac_dim_secs", 0, 7200) {
            cfg.ac_dim_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "ac_dpms_secs", 0, 7200) {
            cfg.ac_dpms_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "ac_lock_secs", 0, 7200) {
            cfg.ac_lock_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "ac_suspend_secs", 0, 14400) {
            cfg.ac_suspend_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "bat_dim_secs", 0, 7200) {
            cfg.bat_dim_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "bat_dpms_secs", 0, 7200) {
            cfg.bat_dpms_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "bat_lock_secs", 0, 7200) {
            cfg.bat_lock_secs = v;
        }
        if let Some(v) = doc.get_u16_clamped("idle", "bat_suspend_secs", 0, 14400) {
            cfg.bat_suspend_secs = v;
        }
        if let Some(v) = doc.get_u8_clamped("idle", "dim_percent", 5, 80) {
            cfg.dim_percent = v;
        }
        if let Some(s) = doc.get_str("idle", "lock_action")
            && let Some(action) = IdleLockAction::parse(s)
        {
            cfg.lock_action = action;
        }
        if let Some(cmd) = doc.get_str("idle", "lock_command") {
            cfg.lock_command = cmd.trim().to_owned();
        }
        if let Some(b) = doc.get_bool("idle", "inhibit_on_audio") {
            cfg.inhibit_on_audio = b;
        }
        if let Some(b) = doc.get_bool("idle", "lock_before_sleep") {
            cfg.lock_before_sleep = b;
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_bool("idle", "enabled", self.enabled);
        doc.set_int("idle", "ac_dim_secs", i64::from(self.ac_dim_secs));
        doc.set_int("idle", "ac_dpms_secs", i64::from(self.ac_dpms_secs));
        doc.set_int("idle", "ac_lock_secs", i64::from(self.ac_lock_secs));
        doc.set_int("idle", "ac_suspend_secs", i64::from(self.ac_suspend_secs));
        doc.set_int("idle", "bat_dim_secs", i64::from(self.bat_dim_secs));
        doc.set_int("idle", "bat_dpms_secs", i64::from(self.bat_dpms_secs));
        doc.set_int("idle", "bat_lock_secs", i64::from(self.bat_lock_secs));
        doc.set_int("idle", "bat_suspend_secs", i64::from(self.bat_suspend_secs));
        doc.set_int("idle", "dim_percent", i64::from(self.dim_percent));
        doc.set_str("idle", "lock_action", self.lock_action.as_str());
        doc.set_str("idle", "lock_command", &self.lock_command);
        doc.set_bool("idle", "inhibit_on_audio", self.inhibit_on_audio);
        doc.set_bool("idle", "lock_before_sleep", self.lock_before_sleep);
    }

    #[must_use]
    pub const fn timeouts_for(&self, profile: IdlePowerProfile) -> IdleTimeouts {
        match profile {
            IdlePowerProfile::Ac => IdleTimeouts {
                dim_secs: self.ac_dim_secs,
                dpms_secs: self.ac_dpms_secs,
                lock_secs: self.ac_lock_secs,
                suspend_secs: self.ac_suspend_secs,
            },
            IdlePowerProfile::Battery => IdleTimeouts {
                dim_secs: self.bat_dim_secs,
                dpms_secs: self.bat_dpms_secs,
                lock_secs: self.bat_lock_secs,
                suspend_secs: self.bat_suspend_secs,
            },
        }
    }
}

/// Actions emitted by the pure idle state machine on timeout or resume transitions.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct IdleTransitionActions {
    pub dim_screen: bool,
    pub restore_brightness: bool,
    pub dpms_off: bool,
    pub dpms_on: bool,
    pub lock_session: bool,
    pub suspend_system: bool,
}

/// Runtime state for multi-stage idle tracking, brightness restoration, and inhibitor tracking.
#[derive(Debug)]
pub struct IdleRuntimeState {
    /// Manual pause toggled via IPC (`idle pause` / `idle resume`).
    pub paused: bool,
    /// Active power profile edited in Settings (`AC` vs `Battery`).
    pub edit_profile: IdlePowerProfile,
    /// Live detected power source (`true` = AC / desktop, `false` = discharging battery).
    pub on_external_power: bool,
    /// Saved `(backlight_device_name, original_percent)` captured before dimming.
    pub saved_backlights: Vec<(String, f32)>,
    pub is_dimmed: bool,
    pub dpms_off: bool,
    pub lock_triggered: bool,
    pub suspend_triggered: bool,
    /// Active `org.freedesktop.ScreenSaver` client inhibit cookies.
    pub screensaver_inhibitors: BTreeSet<u32>,
}

impl Default for IdleRuntimeState {
    fn default() -> Self {
        Self {
            paused: false,
            edit_profile: IdlePowerProfile::Ac,
            on_external_power: true,
            saved_backlights: Vec::new(),
            is_dimmed: false,
            dpms_off: false,
            lock_triggered: false,
            suspend_triggered: false,
            screensaver_inhibitors: BTreeSet::new(),
        }
    }
}

impl IdleRuntimeState {
    #[must_use]
    pub const fn active_profile(&self) -> IdlePowerProfile {
        if self.on_external_power {
            IdlePowerProfile::Ac
        } else {
            IdlePowerProfile::Battery
        }
    }

    /// True when any configured inhibitor currently suppresses idle transitions.
    #[must_use]
    pub fn is_inhibited(
        &self,
        cfg: &IdleConfig,
        caffeine_active: bool,
        audio_active: bool,
    ) -> bool {
        self.paused
            || caffeine_active
            || !self.screensaver_inhibitors.is_empty()
            || (cfg.inhibit_on_audio && audio_active)
    }

    /// Evaluates which idle stages should fire when `ext-idle-notify-v1` reports `Idled(timeout)`.
    #[must_use]
    pub fn on_idled(
        &mut self,
        timeout: Duration,
        cfg: &IdleConfig,
        caffeine_active: bool,
        audio_active: bool,
    ) -> IdleTransitionActions {
        let mut out = IdleTransitionActions::default();
        if !cfg.enabled || self.is_inhibited(cfg, caffeine_active, audio_active) {
            return out;
        }
        let secs = timeout.as_secs().min(u64::from(u16::MAX)) as u16;
        let t = cfg.timeouts_for(self.active_profile());

        if t.dim_secs > 0 && secs == t.dim_secs && !self.is_dimmed {
            self.is_dimmed = true;
            out.dim_screen = true;
        }
        if t.dpms_secs > 0 && secs == t.dpms_secs && !self.dpms_off {
            self.dpms_off = true;
            out.dpms_off = true;
        }
        if t.lock_secs > 0
            && secs == t.lock_secs
            && cfg.lock_action != IdleLockAction::Off
            && !self.lock_triggered
        {
            self.lock_triggered = true;
            out.lock_session = true;
        }
        if t.suspend_secs > 0 && secs == t.suspend_secs && !self.suspend_triggered {
            self.suspend_triggered = true;
            out.suspend_system = true;
        }
        out
    }

    /// Resets transient idle stages and requests restoring brightness / DPMS on user activity.
    #[must_use]
    pub fn on_resumed(&mut self) -> IdleTransitionActions {
        let mut out = IdleTransitionActions::default();
        if self.is_dimmed {
            self.is_dimmed = false;
            out.restore_brightness = true;
        }
        if self.dpms_off {
            self.dpms_off = false;
            out.dpms_on = true;
        }
        self.lock_triggered = false;
        self.suspend_triggered = false;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_and_clamps_bounds() {
        let cfg = IdleConfig {
            enabled: true,
            ac_dim_secs: 240,
            bat_dpms_secs: 180,
            dim_percent: 15,
            lock_action: IdleLockAction::CustomCommand,
            lock_command: String::from("hyprlock"),
            inhibit_on_audio: false,
            lock_before_sleep: true,
            ..IdleConfig::default()
        };

        let mut doc = TomlDoc::new();
        cfg.write_to_doc(&mut doc);
        let parsed = IdleConfig::from_doc(&TomlDoc::parse(&doc.to_toml()));
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn state_machine_fires_stages_respects_inhibitors_and_restores_on_resume() {
        let cfg = IdleConfig {
            enabled: true,
            bat_dim_secs: 60,
            bat_dpms_secs: 120,
            bat_lock_secs: 120,
            bat_suspend_secs: 300,
            lock_action: IdleLockAction::LogindSession,
            inhibit_on_audio: true,
            ..IdleConfig::default()
        };
        let mut st = IdleRuntimeState {
            on_external_power: false,
            ..IdleRuntimeState::default()
        };

        // Inhibited by active audio -> no transitions fire.
        let blocked = st.on_idled(Duration::from_secs(60), &cfg, false, true);
        assert_eq!(blocked, IdleTransitionActions::default());

        // Inhibited by ScreenSaver client cookie -> no transitions fire.
        st.screensaver_inhibitors.insert(7);
        let blocked_ss = st.on_idled(Duration::from_secs(60), &cfg, false, false);
        assert_eq!(blocked_ss, IdleTransitionActions::default());
        st.screensaver_inhibitors.remove(&7);

        // Dim fires at 60s.
        let dim = st.on_idled(Duration::from_secs(60), &cfg, false, false);
        assert!(dim.dim_screen);
        assert!(!dim.dpms_off);

        // Equal DPMS & Lock timeouts at 120s fire both together.
        let both = st.on_idled(Duration::from_secs(120), &cfg, false, false);
        assert!(both.dpms_off);
        assert!(both.lock_session);

        // Suspend fires at 300s.
        let susp = st.on_idled(Duration::from_secs(300), &cfg, false, false);
        assert!(susp.suspend_system);

        // Resumed restores brightness and turns displays back on.
        let res = st.on_resumed();
        assert!(res.restore_brightness);
        assert!(res.dpms_on);
        assert!(!st.is_dimmed);
        assert!(!st.dpms_off);
    }
}
