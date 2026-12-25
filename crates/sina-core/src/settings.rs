//! Declarative descriptors for Quick Menu Settings, Quick Settings tiles, and Toolbox entries.

use crate::config::{MetricPlacement, MetricWidgetId};
use crate::palette::PaletteRole;

/// Vertical section tabs inside the Quick Menu Settings drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsSection {
    #[default]
    General,
    Bar,
    Audio,
    Tools,
    System,
    Desktop,
}

impl SettingsSection {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Bar,
        Self::Audio,
        Self::Tools,
        Self::System,
        Self::Desktop,
    ];

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::General => "Gen",
            Self::Bar => "Bar",
            Self::Audio => "Audio",
            Self::Tools => "Tools",
            Self::System => "Sys",
            Self::Desktop => "Desk",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Bar => "Bar & Theme",
            Self::Audio => "Audio & Media",
            Self::Tools => "Tools & Clipboard",
            Self::System => "System & Alerts",
            Self::Desktop => "Desktop & Sprite",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::General => "\u{f013}",
            Self::Bar => "\u{f2d0}",
            Self::Audio => "\u{f028}",
            Self::Tools => "\u{f0ad}",
            Self::System => "\u{f2db}",
            Self::Desktop => "\u{f108}",
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Bar => 1,
            Self::Audio => 2,
            Self::Tools => 3,
            Self::System => 4,
            Self::Desktop => 5,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Bar,
            2 => Self::Audio,
            3 => Self::Tools,
            4 => Self::System,
            5 => Self::Desktop,
            _ => Self::General,
        }
    }
}

/// Interactive control kind rendered for one settings row.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingControl {
    Toggle(bool),
    Stepper {
        value: i64,
        min: i64,
        max: i64,
        step: i64,
        suffix: &'static str,
    },
    Dropdown {
        selected: usize,
        options: Vec<String>,
    },
    TextInput {
        value: String,
        placeholder: &'static str,
        error: Option<String>,
    },
    Action {
        button_label: &'static str,
    },
    MetricSlot {
        id: MetricWidgetId,
        placement: MetricPlacement,
        can_move_up: bool,
        can_move_down: bool,
    },
}

/// Declarative settings row contributed by the shell or any registered widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingEntry {
    pub section: SettingsSection,
    pub subsection: &'static str,
    pub key: &'static str,
    pub label: String,
    pub control: SettingControl,
}

impl SettingEntry {
    #[must_use]
    pub fn new(
        section: SettingsSection,
        subsection: &'static str,
        key: &'static str,
        label: impl Into<String>,
        control: SettingControl,
    ) -> Self {
        Self {
            section,
            subsection,
            key,
            label: label.into(),
            control,
        }
    }
}

/// Mutation value sent from Quick Menu Settings back to the owning widget or shell.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Toggle,
    Step(i32),
    SelectIndex(usize),
    ApplyText(String),
    ClearText,
    TriggerAction,
    CycleMetric(MetricWidgetId),
    MoveMetric { id: MetricWidgetId, delta: i32 },
}

/// Declarative Quick Settings tile contributed by a widget or the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSettingTile {
    pub id: &'static str,
    pub icon: &'static str,
    pub title: &'static str,
    pub status: String,
    pub active: bool,
    pub accent: PaletteRole,
    pub has_secondary_action: bool,
}

/// Declarative Toolbox tool button contributed by screen-tool widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolboxEntry {
    pub id: &'static str,
    pub ipc_target: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub accent: PaletteRole,
}
