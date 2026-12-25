//! Persistent `[sprite]` configuration for the desktop companion sprite.

use sina_core::config::TomlDoc;

/// Exact horizontal center between the rightmost pixel of the `"gentoo linux"` logo (`1811 / 3840`)
/// and the right edge of `gentoo-wallpaper-base-dark.png` (`3840`): `(0.4716 + 1.0) / 2.0`.
pub const DESKTOP_SPRITE_CENTER_X_RATIO: f32 = 0.7358;

/// Default horizontal anchor percentage (`74` maps to [`DESKTOP_SPRITE_CENTER_X_RATIO`]).
pub const DEFAULT_DESKTOP_POS_X_PCT: u8 = 74;

/// Desktop Yuki pose mode: automatic rotation or pinned to one of the 6 embedded poses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DesktopPoseMode {
    #[default]
    Auto,
    Pinned(usize),
}

impl DesktopPoseMode {
    pub const LABELS: [&'static str; 7] = [
        "Auto Rotate",
        "Standing",
        "Glasses",
        "Side Look",
        "Reading Book",
        "Gloom",
        "Gloom Glasses",
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Pinned(i) => (i % 6) + 1,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Auto,
            n => Self::Pinned((n - 1) % 6),
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        Self::LABELS[self.index()]
    }

    #[must_use]
    pub const fn as_toml_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Pinned(0) => "standing",
            Self::Pinned(1) => "glasses",
            Self::Pinned(2) => "side_look",
            Self::Pinned(3) => "reading_book",
            Self::Pinned(4) => "gloom",
            Self::Pinned(_) => "gloom_glasses",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "standing" | "0" => Some(Self::Pinned(0)),
            "glasses" | "1" => Some(Self::Pinned(1)),
            "side_look" | "2" => Some(Self::Pinned(2)),
            "reading_book" | "3" => Some(Self::Pinned(3)),
            "gloom" | "4" => Some(Self::Pinned(4)),
            "gloom_glasses" | "5" => Some(Self::Pinned(5)),
            _ => None,
        }
    }
}

/// Persistent desktop sprite settings stored under `[sprite]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopSpriteConfig {
    pub desktop_enabled: bool,
    pub rotate_on_workspace: bool,
    pub mouth_on_notification: bool,
    pub desktop_pose: DesktopPoseMode,
    /// Desktop sprite scale multiplier percentage (`70..=115`, step `5`).
    pub desktop_scale_pct: u16,
    /// Idle rotation interval in seconds (`30..=600`, step `30`).
    pub rotate_interval_secs: u16,
    /// Horizontal screen center percentage (`10..=90`, step `2`, default `74`).
    pub desktop_pos_x_pct: u8,
}

impl Default for DesktopSpriteConfig {
    fn default() -> Self {
        Self {
            desktop_enabled: true,
            rotate_on_workspace: true,
            mouth_on_notification: true,
            desktop_pose: DesktopPoseMode::Auto,
            desktop_scale_pct: 100,
            rotate_interval_secs: 180,
            desktop_pos_x_pct: DEFAULT_DESKTOP_POS_X_PCT,
        }
    }
}

impl DesktopSpriteConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(v) = doc.get_bool("sprite", "desktop_enabled") {
            cfg.desktop_enabled = v;
        }
        if let Some(v) = doc.get_bool("sprite", "rotate_on_workspace") {
            cfg.rotate_on_workspace = v;
        }
        if let Some(v) = doc.get_bool("sprite", "mouth_on_notification") {
            cfg.mouth_on_notification = v;
        }
        if let Some(s) = doc.get_str("sprite", "desktop_pose")
            && let Some(mode) = DesktopPoseMode::parse(s)
        {
            cfg.desktop_pose = mode;
        }
        if let Some(v) = doc.get_u16_clamped("sprite", "desktop_scale_pct", 70, 115) {
            cfg.desktop_scale_pct = v;
        }
        if let Some(v) = doc.get_u16_clamped("sprite", "rotate_interval_secs", 30, 600) {
            cfg.rotate_interval_secs = v;
        }
        if let Some(v) = doc.get_u8_clamped("sprite", "desktop_pos_x_pct", 10, 90) {
            cfg.desktop_pos_x_pct = v;
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_bool("sprite", "desktop_enabled", self.desktop_enabled);
        doc.set_bool("sprite", "rotate_on_workspace", self.rotate_on_workspace);
        doc.set_bool(
            "sprite",
            "mouth_on_notification",
            self.mouth_on_notification,
        );
        doc.set_str("sprite", "desktop_pose", self.desktop_pose.as_toml_value());
        doc.set_int(
            "sprite",
            "desktop_scale_pct",
            i64::from(self.desktop_scale_pct.clamp(70, 115)),
        );
        doc.set_int(
            "sprite",
            "rotate_interval_secs",
            i64::from(self.rotate_interval_secs.clamp(30, 600)),
        );
        doc.set_int(
            "sprite",
            "desktop_pos_x_pct",
            i64::from(self.desktop_pos_x_pct.clamp(10, 90)),
        );
    }

    /// Resolves the normalized horizontal center ratio (`0.10..=0.90`).
    /// Preserves exact `0.7358` Gentoo wallpaper alignment at the default `74%` setting.
    #[must_use]
    pub fn desktop_pos_x_ratio(&self) -> f32 {
        if self.desktop_pos_x_pct == DEFAULT_DESKTOP_POS_X_PCT {
            DESKTOP_SPRITE_CENTER_X_RATIO
        } else {
            (f32::from(self.desktop_pos_x_pct.clamp(10, 90)) / 100.0).clamp(0.10, 0.90)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_pose_mode_round_trips_labels_and_toml() {
        for idx in 0..DesktopPoseMode::LABELS.len() {
            let mode = DesktopPoseMode::from_index(idx);
            assert_eq!(mode.index(), idx);
            assert_eq!(DesktopPoseMode::parse(mode.as_toml_value()), Some(mode));
        }
        assert_eq!(DesktopPoseMode::parse("invalid"), None);
    }

    #[test]
    fn desktop_sprite_config_round_trips_and_clamps() {
        let cfg = DesktopSpriteConfig {
            desktop_enabled: false,
            rotate_on_workspace: false,
            mouth_on_notification: false,
            desktop_pose: DesktopPoseMode::Pinned(3),
            desktop_scale_pct: 85,
            rotate_interval_secs: 300,
            desktop_pos_x_pct: 62,
        };
        let mut doc = TomlDoc::new();
        cfg.write_to_doc(&mut doc);
        let parsed = TomlDoc::parse(&doc.to_toml());
        assert_eq!(DesktopSpriteConfig::from_doc(&parsed), cfg);

        let clamped_doc = TomlDoc::parse(
            "[sprite]\ndesktop_scale_pct = 10\nrotate_interval_secs = 9999\ndesktop_pos_x_pct = 99\n",
        );
        let clamped = DesktopSpriteConfig::from_doc(&clamped_doc);
        assert_eq!(clamped.desktop_scale_pct, 70);
        assert_eq!(clamped.rotate_interval_secs, 600);
        assert_eq!(clamped.desktop_pos_x_pct, 90);

        let def = DesktopSpriteConfig::default();
        assert!((def.desktop_pos_x_ratio() - DESKTOP_SPRITE_CENTER_X_RATIO).abs() < 1e-6);
        assert!((cfg.desktop_pos_x_ratio() - 0.62).abs() < 1e-6);
    }
}
