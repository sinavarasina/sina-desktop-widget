//! Native `drun` application launcher state, async-populated XDG entry matching, and input metrics.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sina_core::anim::RevealAnim;
use sina_core::asset::PathAssetCache;
use sina_core::widget::{HostEnv, RuntimeBridge};
use sina_ui::theme::{BAR_HEIGHT, DRUN_INPUT_MIN_W, POPUP_TOP_MARGIN};
use waywi::desktop::icons::XdgIconLookup;
use waywi::prelude::*;

const DRUN_ANIM_DURATION: Duration = Duration::from_millis(160);
const DRUN_ANIM_SPEC: TransitionSpec = TransitionSpec::tween(DRUN_ANIM_DURATION, Easing::CubicOut);
const DRUN_ICON_PX: u16 = 32;

pub const DRUN_MAX_SLOTS_DEFAULT: u8 = 5;
pub const DRUN_MAX_SLOTS_MIN: u8 = 3;
pub const DRUN_MAX_SLOTS_MAX: u8 = 8;

#[derive(Debug)]
pub struct DrunState {
    pub anim: RevealAnim,
    pub input: TextInputState,
    pub match_indices: Vec<usize>,
    pub selection: ListSelectionState,
    pub scroll_start: usize,
    pub max_slots: u8,
    pub launch_counts: HashMap<String, u32>,
    pub measured_text_w: f32,
    pub cursor_x: f32,
    pub marquee_tick: u32,
    pub hovered_slot: Option<usize>,
    test_entries: Option<Arc<[DesktopEntry]>>,
}

impl Default for DrunState {
    fn default() -> Self {
        Self {
            anim: RevealAnim::new(DRUN_ANIM_SPEC),
            input: TextInputState::default(),
            match_indices: Vec::new(),
            selection: ListSelectionState::new(0).with_wrap(false),
            scroll_start: 0,
            max_slots: DRUN_MAX_SLOTS_DEFAULT,
            launch_counts: HashMap::new(),
            measured_text_w: 0.0,
            cursor_x: 0.0,
            marquee_tick: 0,
            hovered_slot: None,
            test_entries: None,
        }
    }
}

impl DrunState {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.anim.is_open()
    }

    #[must_use]
    pub fn progress(&self) -> f32 {
        self.anim.progress()
    }

    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.anim.is_visible()
    }

    #[must_use]
    pub const fn is_animating(&self) -> bool {
        self.anim.is_animating()
    }

    pub fn advance_animation(&mut self, now: Instant) {
        self.anim.advance(now);
    }

    pub fn set_max_slots(&mut self, slots: u8) {
        self.max_slots = slots.clamp(DRUN_MAX_SLOTS_MIN, DRUN_MAX_SLOTS_MAX);
        self.clamp_scroll_window();
    }

    #[must_use]
    pub fn visible_slot_cap(&self) -> usize {
        usize::from(self.max_slots)
    }

    pub fn set_test_entries(&mut self, entries: Vec<DesktopEntry>) {
        let arc: Arc<[DesktopEntry]> = Arc::from(entries);
        self.test_entries = Some(Arc::clone(&arc));
        self.refresh_matches(&arc);
    }

    #[must_use]
    pub const fn has_test_entries(&self) -> bool {
        self.test_entries.is_some()
    }

    #[must_use]
    pub fn active_entries<'a>(&'a self, env: &'a HostEnv<'_>) -> &'a [DesktopEntry] {
        self.test_entries
            .as_deref()
            .unwrap_or(&env.snapshots.desktop_entries)
    }

    #[must_use]
    pub fn active_entries_arc(&self, env: &HostEnv<'_>) -> Arc<[DesktopEntry]> {
        self.test_entries
            .as_ref()
            .map_or_else(|| Arc::clone(&env.snapshots.desktop_entries), Arc::clone)
    }

    pub fn open(
        &mut self,
        entries: &[DesktopEntry],
        ui_font: &Font,
        bridge: &mut dyn RuntimeBridge,
    ) {
        self.anim.set_open(true);
        self.input.clear();
        self.selection.select_first();
        self.scroll_start = 0;
        self.marquee_tick = 0;
        self.hovered_slot = None;
        self.refresh_matches(entries);
        self.remeasure_input(ui_font, bridge);
    }

    pub fn close(&mut self) {
        self.anim.set_open(false);
        self.hovered_slot = None;
    }

    #[must_use]
    pub const fn selected_index(&self) -> usize {
        match self.selection.selected() {
            Some(idx) => idx,
            None => 0,
        }
    }

    pub fn refresh_matches(&mut self, entries: &[DesktopEntry]) {
        let query = self.input.display_text();
        let matches =
            search_desktop_entries_with_weights(entries, &query, Some(&self.launch_counts));
        self.match_indices = matches
            .into_iter()
            .filter_map(|m| entries.iter().position(|e| std::ptr::eq(e, m.entry)))
            .collect();
        self.selection.set_len(self.match_indices.len());
        self.selection.select_first();
        self.scroll_start = 0;
    }

    pub fn remeasure_input(&mut self, ui_font: &Font, bridge: &mut dyn RuntimeBridge) {
        let display = self.input.display_text();
        let cursor_byte = self.input.display_cursor_bytes();
        let metrics = bridge.measure_text_cursor(&display, ui_font, px(11.5), cursor_byte);
        self.measured_text_w = metrics.size.width.get();
        self.cursor_x = metrics.cursor_x.get();
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.match_indices.is_empty() {
            self.selection.set_len(0);
            self.scroll_start = 0;
            return;
        }
        // Return value indicates whether selection changed; scroll window is clamped unconditionally below.
        let _ = self.selection.move_by(delta);
        self.clamp_scroll_window();
    }

    fn clamp_scroll_window(&mut self) {
        if self.match_indices.is_empty() {
            self.scroll_start = 0;
            return;
        }
        let slots = self.visible_slot_cap();
        let sel = self.selected_index();
        if sel < self.scroll_start {
            self.scroll_start = sel;
        } else if sel >= self.scroll_start + slots {
            self.scroll_start = sel.saturating_sub(slots - 1);
        }
    }

    #[must_use]
    pub fn visible_match_indices(&self) -> &[usize] {
        let len = self.match_indices.len();
        if len == 0 {
            return &[];
        }
        let start = self.scroll_start.min(len.saturating_sub(1));
        let end = (start + self.visible_slot_cap()).min(len);
        &self.match_indices[start..end]
    }

    #[must_use]
    pub fn selected_entry<'a>(&self, entries: &'a [DesktopEntry]) -> Option<&'a DesktopEntry> {
        let idx = self.selection.selected()?;
        let entry_idx = *self.match_indices.get(idx)?;
        entries.get(entry_idx)
    }

    #[must_use]
    pub fn input_box_width(&self, bar_width: f32) -> f32 {
        let max_w = (bar_width * 0.40).max(220.0);
        (self.measured_text_w + 26.0).clamp(DRUN_INPUT_MIN_W, max_w)
    }

    #[must_use]
    pub fn ime_cursor_rect(&self, bar_width: f32) -> Bounds {
        let input_w = self.input_box_width(bar_width);
        let max_inner = (input_w - 12.0).max(16.0);
        let rel_x = self.cursor_x.min(max_inner);
        // Offset: runner pill (28) + ArrowR(crust->mantle) (11) + inner padding (6) = 45px.
        Bounds::new(
            px(39.0 + 6.0 + rel_x),
            px(POPUP_TOP_MARGIN + 3.0),
            px(2.0),
            px(BAR_HEIGHT - 6.0),
        )
    }

    pub fn resolve_entry_icon(
        entry: &DesktopEntry,
        icon_lookup: &mut XdgIconLookup,
        path_cache: &mut PathAssetCache,
        bridge: &mut dyn RuntimeBridge,
    ) -> Option<ImageAsset> {
        let icon_name = entry
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let sig = format!("drun-icon:{icon_name}");
        if let Some(&cached) = path_cache.get(&sig) {
            return Some(cached);
        }
        let path = if Path::new(icon_name).is_absolute() {
            PathBuf::from(icon_name)
        } else {
            icon_lookup.resolve(icon_name, DRUN_ICON_PX)?
        };
        if let Ok(asset) = bridge.load_image_sized(&path, u32::from(DRUN_ICON_PX)) {
            path_cache.insert(sig, asset);
            return Some(asset);
        }
        None
    }
}
