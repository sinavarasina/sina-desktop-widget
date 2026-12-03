//! Slanted solid app result slots and hidden-count pills for `drun`.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, CRUST, MAUVE, OVERLAY0, SEP_WIDTH, SUBTEXT1, SURFACE0, SURFACE1, TEXT, font_ui,
    font_ui_semibold,
};
use crate::widgets::separators::{SepShape, separator, slanted_join};
use crate::widgets::text::marquee_slice;

pub const COUNT_PILL_W: f32 = 28.0;
const DRUN_ICON_SIZE: f32 = 16.0;

#[must_use]
fn slot_bg(is_active: bool) -> Color {
    if is_active { SURFACE0 } else { CRUST }
}

pub fn build_hidden_count_pill(
    key_prefix: &'static str,
    left_sep_key: &'static str,
    count: usize,
    left_shape: SepShape,
    right_sep: Option<(&'static str, SepShape)>,
) -> Container<Msg> {
    let fg = if count > 0 { TEXT } else { OVERLAY0 };
    let font = if count > 0 {
        font_ui_semibold()
    } else {
        font_ui()
    };

    let mut pill = row()
        .key(key_prefix)
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .align(Align::Center)
        .child(separator(
            left_sep_key,
            left_shape,
            CRUST,
            Color::TRANSPARENT,
        ))
        .child(
            stack()
                .key((key_prefix, 0usize))
                .size((COUNT_PILL_W.logical_px(), BAR_HEIGHT.logical_px()))
                .fill(CRUST)
                .child(
                    Text::new(count.to_string())
                        .font(font)
                        .font_size(11.logical_px())
                        .color(fg)
                        .position(Position::relative_to_parent(50.percent(), 50.percent()))
                        .anchor(ElementAnchor::Center),
                ),
        );

    if let Some((right_sep_key, right_shape)) = right_sep {
        pill = pill.child(separator(
            right_sep_key,
            right_shape,
            CRUST,
            Color::TRANSPARENT,
        ));
    }

    pill
}

pub fn build_results_section(state: &State, total_w: f32) -> Element<Msg> {
    let visible = state.drun.visible_match_indices();
    let inner_total = (total_w - 2.0 * SEP_WIDTH).max(40.0);

    if visible.is_empty() {
        return build_empty_results(state, total_w, inner_total);
    }

    let selected_idx = state.drun.selected_index();
    let count = visible.len();
    let joins_w = (count.saturating_sub(1) as f32) * SEP_WIDTH;
    let slots_budget = (inner_total - joins_w).max(count as f32 * 40.0);
    let slot_w = slots_budget / (count as f32);

    let first_match = state.drun.scroll_start;
    let first_bg =
        slot_bg(first_match == selected_idx || state.hovered == HoverTarget::DrunEntry(0));
    let last_slot_idx = count - 1;
    let last_bg = slot_bg(
        (state.drun.scroll_start + last_slot_idx) == selected_idx
            || state.hovered == HoverTarget::DrunEntry(last_slot_idx),
    );

    let mut strip = row()
        .key("drun-results-row")
        .size((total_w.logical_px(), BAR_HEIGHT.logical_px()))
        .align(Align::Center)
        .child(separator(
            "sep-drun-res-l",
            SepShape::SlashLInv,
            first_bg,
            Color::TRANSPARENT,
        ));

    let mut prev_bg = first_bg;
    let mut prev_selected = first_match == selected_idx;

    for (slot_idx, &entry_idx) in visible.iter().enumerate() {
        let match_pos = state.drun.scroll_start + slot_idx;
        let is_selected = match_pos == selected_idx;
        let is_hovered = state.hovered == HoverTarget::DrunEntry(slot_idx);
        let bg = slot_bg(is_selected || is_hovered);

        if slot_idx > 0 {
            let stroke = if prev_selected || is_selected {
                MAUVE
            } else {
                SURFACE1
            };
            strip = strip.child(slanted_join(("drun-join", slot_idx), prev_bg, bg, stroke));
        }

        strip = strip.child(build_app_slot(
            state,
            slot_idx,
            match_pos,
            entry_idx,
            slot_w,
            is_selected,
            is_hovered,
            bg,
        ));

        prev_bg = bg;
        prev_selected = is_selected;
    }

    strip
        .child(separator(
            "sep-drun-res-r",
            SepShape::SlashR,
            last_bg,
            Color::TRANSPARENT,
        ))
        .into()
}

fn build_empty_results(state: &State, total_w: f32, inner_total: f32) -> Element<Msg> {
    let bg = slot_bg(false);
    let query = state.drun.input.display_text();
    let msg = if query.trim().is_empty() {
        String::from("No applications found")
    } else {
        format!("No matches for \"{}\"", query.trim())
    };

    row()
        .key("drun-empty-row")
        .size((total_w.logical_px(), BAR_HEIGHT.logical_px()))
        .align(Align::Center)
        .child(separator(
            "sep-drun-empty-l",
            SepShape::SlashLInv,
            bg,
            Color::TRANSPARENT,
        ))
        .child(
            stack()
                .key("drun-empty-body")
                .size((inner_total.logical_px(), BAR_HEIGHT.logical_px()))
                .fill(bg)
                .child(
                    Text::new(msg)
                        .font(font_ui())
                        .font_size(11.logical_px())
                        .color(OVERLAY0)
                        .position(Position::relative_to_parent(50.percent(), 50.percent()))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .child(separator(
            "sep-drun-empty-r",
            SepShape::SlashR,
            bg,
            Color::TRANSPARENT,
        ))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_app_slot(
    state: &State,
    slot_idx: usize,
    match_pos: usize,
    entry_idx: usize,
    slot_w: f32,
    is_selected: bool,
    is_hovered: bool,
    bg: Color,
) -> Element<Msg> {
    let Some(entry) = state.drun.entries.get(entry_idx) else {
        return Container::new()
            .key(("drun-slot-missing", slot_idx))
            .size((slot_w.logical_px(), BAR_HEIGHT.logical_px()))
            .fill(bg)
            .into();
    };

    let icon_asset = entry
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|name| {
            state
                .path_asset_cache
                .peek(&format!("drun-icon:{name}"))
                .copied()
        });

    let icon_el: Element<Msg> = if let Some(img) = icon_asset {
        Image::new(img)
            .size((DRUN_ICON_SIZE.logical_px(), DRUN_ICON_SIZE.logical_px()))
            .fit(ImageFit::Contain)
            .into()
    } else {
        stack()
            .size((DRUN_ICON_SIZE.logical_px(), DRUN_ICON_SIZE.logical_px()))
            .child(
                Text::new("\u{f135}")
                    .font(font_ui())
                    .font_size(11.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if is_selected { MAUVE } else { OVERLAY0 })
                    .position(Position::relative_to_parent(50.percent(), 50.percent()))
                    .anchor(ElementAnchor::Center),
            )
            .into()
    };

    let text_budget_w = (slot_w - DRUN_ICON_SIZE - 14.0).max(28.0);
    let max_cols = ((text_budget_w / 7.0).floor() as usize).max(6);
    let label = marquee_slice(&entry.name, max_cols, state.drun.marquee_tick);
    let text_color = if is_selected || is_hovered {
        TEXT
    } else {
        SUBTEXT1
    };
    let text_font = if is_selected {
        font_ui_semibold()
    } else {
        font_ui()
    };

    let mut slot = row()
        .key(("drun-slot", slot_idx))
        .size((slot_w.logical_px(), BAR_HEIGHT.logical_px()))
        .fill(bg)
        .padding((0.logical_px(), 4.logical_px()))
        .gap(6.logical_px())
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::DrunEntry(slot_idx)))
        .on_leave(Msg::Leave(HoverTarget::DrunEntry(slot_idx)))
        .on_click(Msg::DrunLaunchIndex(match_pos))
        .child(icon_el)
        .child(
            Text::new(label)
                .font(text_font)
                .font_size(11.5.logical_px())
                .color(text_color),
        );

    if is_selected {
        slot = slot.border_sides(BorderSides::per_side(
            Border::NONE,
            Border::NONE,
            Border::new(1.5.logical_px(), MAUVE),
            Border::NONE,
        ));
    }

    slot.into()
}
