//! Mixer popup state (open/animation, per-row scrolling, per-app icon cache) and
//! helper extensions over [`AudioSnapshot`].

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use sina_core::anim::RevealAnim;
use waywi::prelude::*;

/// Active master audio control target (default output sink vs default input source).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AudioControlTarget {
    #[default]
    Sink,
    Source,
}

/// Popup-internal hover targets owned by the Audio Mixer popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MixerPopupHover {
    #[default]
    None,
    Output,
    Input,
    Master,
    RoutingToggle,
    BalanceBar,
    Device(u32),
    Port(usize),
    ProfileToggle,
    Profile(usize),
    StreamRouteToggle(u32),
    StreamRouteDevice(u32, u32),
}

/// Active pointer-drag session for mixer volume and balance sliders.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MixerSliderDrag {
    Master { track_left_x: f32 },
    Stream { id: u32, track_left_x: f32 },
    Capture { id: u32, track_left_x: f32 },
    Balance { track_left_x: f32 },
}

/// Transient UI state for the Mixer popup surface.
#[derive(Debug, Default)]
pub struct AudioUiState {
    pub popup_anim: RevealAnim,
    pub popup_left_x: f32,
    /// Expandable Routing & Balance card visibility (device/port/profile + L/R balance).
    pub routing_open: bool,
    /// Inline card profile dropdown inside the Routing card.
    pub profiles_open: bool,
    /// Vertical scroll offset inside the Routing card viewport.
    pub routing_scroll_y: f32,
    /// Inline per-app output/input device routing picker (`(direction, stream_id)`).
    pub expanded_stream_route: Option<(AudioDirection, u32)>,
    /// First visible per-app row (scroll window over `streams`/`captures`).
    pub scroll_index: usize,
    pub marquee_tick: u32,
    /// Resolved app icons keyed by stream id; `None` means glyph fallback.
    pub stream_icons: HashMap<u32, Option<ImageAsset>>,
    /// Resolved app icons keyed by capture id; `None` means glyph fallback.
    pub capture_icons: HashMap<u32, Option<ImageAsset>>,
    /// Parent application display names resolved via process/cgroup lineage for wrapper streams.
    pub stream_resolved_names: HashMap<u32, String>,
    /// Stream IDs already queued or resolved via async lineage probing.
    pub stream_lineage_checked: HashSet<u32>,
}

impl AudioUiState {
    #[must_use]
    pub const fn is_popup_open(&self) -> bool {
        self.popup_anim.is_open()
    }

    #[must_use]
    pub fn popup_progress(&self) -> f32 {
        self.popup_anim.progress()
    }

    #[must_use]
    pub fn is_popup_visible(&self) -> bool {
        self.popup_anim.is_visible()
    }

    #[must_use]
    pub fn is_animating_popup(&self) -> bool {
        self.popup_anim.is_animating()
    }

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    pub fn open_popup(&mut self) {
        self.popup_anim.set_open(true);
    }

    pub fn close_popup(&mut self) {
        self.popup_anim.set_open(false);
        self.reset_panel_state();
    }

    fn reset_panel_state(&mut self) {
        self.scroll_index = 0;
        self.routing_open = false;
        self.profiles_open = false;
        self.routing_scroll_y = 0.0;
        self.expanded_stream_route = None;
    }

    pub fn advance_marquee(&mut self) {
        self.marquee_tick = self.marquee_tick.wrapping_add(1);
    }
}

/// The currently selected port/route on a device, resolved for its description.
#[must_use]
pub fn active_port_of(dev: &AudioDevice) -> Option<&AudioPort> {
    let name = dev.active_port.as_deref()?;
    dev.ports.iter().find(|p| p.name == name)
}

/// Helper extensions over [`AudioSnapshot`] for default sink/source access.
pub(crate) trait AudioSnapshotExt {
    fn target_device(&self, is_source: bool) -> Option<&AudioDevice>;
    fn target_volume(&self, is_source: bool) -> Option<&AudioVolume>;
    fn default_device_mut(&mut self, is_source: bool) -> Option<&mut AudioDevice>;
    fn target_balance(&self, is_source: bool) -> f32;
    fn target_card(&self, is_source: bool) -> Option<&AudioCard>;
}

impl AudioSnapshotExt for AudioSnapshot {
    fn target_device(&self, is_source: bool) -> Option<&AudioDevice> {
        if is_source {
            self.default_source()
        } else {
            self.default_sink()
        }
    }

    fn target_volume(&self, is_source: bool) -> Option<&AudioVolume> {
        self.target_device(is_source).map(|d| &d.volume)
    }

    fn default_device_mut(&mut self, is_source: bool) -> Option<&mut AudioDevice> {
        let default_id = if is_source {
            self.default_source_id
        } else {
            self.default_sink_id
        };
        let devices = if is_source {
            &mut self.sources
        } else {
            &mut self.sinks
        };
        let idx = default_id
            .and_then(|id| devices.iter().position(|d| d.id == id))
            .or_else(|| devices.iter().position(|d| d.is_default))?;
        devices.get_mut(idx)
    }

    fn target_balance(&self, is_source: bool) -> f32 {
        self.target_volume(is_source)
            .and_then(AudioVolume::balance)
            .unwrap_or(0.0)
    }

    fn target_card(&self, is_source: bool) -> Option<&AudioCard> {
        let device = if is_source {
            self.default_source()?
        } else {
            self.default_sink()?
        };
        if self.cards.is_empty() {
            return None;
        }
        let uid = card_uid(
            &device.name,
            &["alsa_output.", "alsa_input.", "bluez_output."],
        )?;
        self.cards
            .iter()
            .find(|c| card_uid(&c.name, &["alsa_card.", "bluez_card."]).is_some_and(|u| u == uid))
            .or_else(|| (self.cards.len() == 1).then(|| &self.cards[0]))
    }
}

/// Strips the well-known direction prefix of a PulseAudio-style name, if present.
fn card_uid<'a>(name: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .filter(|uid| !uid.is_empty())
}
