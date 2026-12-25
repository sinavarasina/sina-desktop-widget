//! Native Hyprland Force-Kill confirmation dialog state (replaces external `wofi --dmenu` prompt).

use std::time::Instant;

use sina_core::anim::RevealAnim;
use waywi::prelude::*;

#[derive(Debug, Clone)]
pub struct ForceKillTarget {
    pub class: String,
    pub title: String,
    pub pid: u32,
    pub icon: Option<ImageAsset>,
}

#[derive(Debug, Default)]
pub struct ForceKillState {
    pub target: Option<ForceKillTarget>,
    /// Keyboard focus selection (`false` = safe default Cancel/No, `true` = Confirm Force Kill).
    pub selected_confirm: bool,
    pub anim: RevealAnim,
}

impl ForceKillState {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.target.is_some()
    }

    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.target.is_some() && self.anim.is_visible()
    }

    #[must_use]
    pub const fn is_animating(&self) -> bool {
        self.anim.is_animating()
    }

    #[must_use]
    pub fn progress(&self) -> f32 {
        self.anim.progress()
    }

    pub fn advance_animation(&mut self, now: Instant) {
        self.anim.advance(now);
    }

    pub fn open(&mut self, target: ForceKillTarget) {
        self.target = Some(target);
        self.selected_confirm = false;
        self.anim.set_open(true);
    }

    pub fn close(&mut self) {
        self.target = None;
        self.selected_confirm = false;
        self.anim.set_open(false);
    }
}
