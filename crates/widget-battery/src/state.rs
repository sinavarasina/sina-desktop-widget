//! Ring-buffer battery power history (Watts over time) and popup reveal state.

use std::time::Instant;

use sina_core::anim::RevealAnim;
use waywi::system::hardware::{BatteryInfo, PowerStatus, summarize_batteries};

pub const BATTERY_HISTORY_CAP: usize = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BatteryPopupHover {
    #[default]
    None,
    ProfileBtn(usize),
}

/// Fixed-capacity ring buffer recording instantaneous battery power (Watts) over time.
#[derive(Debug, Clone)]
pub struct BatteryPowerHistory {
    watts: [f32; BATTERY_HISTORY_CAP],
    charging: [bool; BATTERY_HISTORY_CAP],
    head: usize,
    len: usize,
    pub revision: u64,
}

impl Default for BatteryPowerHistory {
    fn default() -> Self {
        Self {
            watts: [0.0; BATTERY_HISTORY_CAP],
            charging: [false; BATTERY_HISTORY_CAP],
            head: 0,
            len: 0,
            revision: 0,
        }
    }
}

impl BatteryPowerHistory {
    pub fn record(&mut self, batteries: &[BatteryInfo]) {
        if batteries.is_empty() {
            return;
        }
        let summary = summarize_batteries(batteries);
        let watts = summary
            .total_power_now_uw
            .map_or(0.0, |uw| (uw as f64 / 1_000_000.0) as f32)
            .max(0.0);
        let is_charging = summary.status == PowerStatus::Charging;
        self.push_sample(watts, is_charging);
    }

    pub fn push_sample(&mut self, watts: f32, is_charging: bool) {
        self.watts[self.head] = watts.max(0.0);
        self.charging[self.head] = is_charging;
        self.head = (self.head + 1) % BATTERY_HISTORY_CAP;
        if self.len < BATTERY_HISTORY_CAP {
            self.len += 1;
        }
        self.revision = self.revision.wrapping_add(1);
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Copies recorded power samples in chronological order (oldest -> newest) into `out`
    /// without heap allocation and returns the sample count.
    pub fn copy_chronological_watts(&self, out: &mut [f32; BATTERY_HISTORY_CAP]) -> usize {
        if self.len == 0 {
            return 0;
        }
        let start = if self.len == BATTERY_HISTORY_CAP {
            self.head
        } else {
            0
        };
        for (i, slot) in out.iter_mut().take(self.len).enumerate() {
            *slot = self.watts[(start + i) % BATTERY_HISTORY_CAP];
        }
        self.len
    }

    /// Returns recorded power samples in chronological order (oldest -> newest).
    #[must_use]
    pub fn chronological_watts(&self) -> Vec<f32> {
        let mut buf = [0.0_f32; BATTERY_HISTORY_CAP];
        let n = self.copy_chronological_watts(&mut buf);
        buf[..n].to_vec()
    }

    #[must_use]
    pub fn latest_watts(&self) -> Option<f32> {
        if self.len == 0 {
            return None;
        }
        let last = (self.head + BATTERY_HISTORY_CAP - 1) % BATTERY_HISTORY_CAP;
        Some(self.watts[last])
    }

    #[must_use]
    pub fn stats(&self) -> (f32, f32, f32) {
        if self.len == 0 {
            return (0.0, 0.0, 0.0);
        }
        let mut sum = 0.0_f64;
        let mut peak = 0.0_f32;
        let start = if self.len == BATTERY_HISTORY_CAP {
            self.head
        } else {
            0
        };
        for i in 0..self.len {
            let v = self.watts[(start + i) % BATTERY_HISTORY_CAP];
            sum += f64::from(v);
            if v > peak {
                peak = v;
            }
        }
        let now = self.latest_watts().unwrap_or(0.0);
        let avg = (sum / self.len as f64) as f32;
        (now, avg, peak)
    }
}

#[derive(Debug)]
pub struct BatteryUiState {
    pub popup_open: bool,
    pub popup_anim: RevealAnim,
    pub anchor_x: f32,
    pub hovered: BatteryPopupHover,
    pub history: BatteryPowerHistory,
}

impl Default for BatteryUiState {
    fn default() -> Self {
        Self {
            popup_open: false,
            popup_anim: RevealAnim::popup(),
            anchor_x: 1600.0,
            hovered: BatteryPopupHover::None,
            history: BatteryPowerHistory::default(),
        }
    }
}

impl BatteryUiState {
    #[must_use]
    pub fn is_popup_visible(&self) -> bool {
        self.popup_anim.is_visible()
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.popup_anim.is_animating()
    }

    pub fn open_popup(&mut self, anchor_x: f32) {
        self.popup_open = true;
        self.anchor_x = anchor_x;
        self.popup_anim.set_open(true);
    }

    pub fn close_popup(&mut self) {
        self.popup_open = false;
        self.hovered = BatteryPopupHover::None;
        self.popup_anim.set_open(false);
    }

    pub fn advance_animation(&mut self, now: Instant) {
        if self.popup_anim.is_animating() {
            self.popup_anim.advance(now);
        }
    }
}
