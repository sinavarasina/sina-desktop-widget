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

    row()
        .key(key_prefix)
        .size((Length::Auto, px(BAR_HEIGHT)))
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
                .size((px(COUNT_PILL_W), px(BAR_HEIGHT)))
                .fill(CRUST)
                .child(
                    text(count.to_string())
                        .font(font)
                        .font_size(px(11.0))
                        .color(fg)
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .maybe_child(right_sep.map(|(right_sep_key, right_shape)| {
            separator(right_sep_key, right_shape, CRUST, Color::TRANSPARENT)
        }))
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

    // Per-slot (selected, hovered, bg), so each join can look at its left neighbour.
    let slot_states: Vec<(bool, bool, Color)> = (0..count)
        .map(|slot_idx| {
            let is_selected = state.drun.scroll_start + slot_idx == selected_idx;
            let is_hovered = state.hovered == HoverTarget::DrunEntry(slot_idx);
            (is_selected, is_hovered, slot_bg(is_selected || is_hovered))
        })
        .collect();

    row()
        .key("drun-results-row")
        .size((px(total_w), px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-drun-res-l",
            SepShape::SlashLInv,
            first_bg,
            Color::TRANSPARENT,
        ))
        .children(visible.iter().enumerate().flat_map(|(slot_idx, &entry_idx)| {
            let match_pos = state.drun.scroll_start + slot_idx;
            let (is_selected, is_hovered, bg) = slot_states[slot_idx];
            let join: Option<Element<Msg>> = slot_idx.checked_sub(1).map(|prev_idx| {
                let (prev_selected, _, prev_bg) = slot_states[prev_idx];
                let stroke = if prev_selected || is_selected {
                    MAUVE
                } else {
                    SURFACE1
                };
                slanted_join(("drun-join", slot_idx), prev_bg, bg, stroke)
            });
            join.into_iter().chain(std::iter::once(build_app_slot(
                state,
                slot_idx,
                match_pos,
                entry_idx,
                slot_w,
                is_selected,
                is_hovered,
                bg,
            )))
        }))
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
        .size((px(total_w), px(BAR_HEIGHT)))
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
                .size((px(inner_total), px(BAR_HEIGHT)))
                .fill(bg)
                .child(
                    text(msg)
                        .font(font_ui())
                        .font_size(px(11.0))
                        .color(OVERLAY0)
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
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
        return container()
            .key(("drun-slot-missing", slot_idx))
            .size((px(slot_w), px(BAR_HEIGHT)))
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
        image(img)
            .size((px(DRUN_ICON_SIZE), px(DRUN_ICON_SIZE)))
            .fit(ImageFit::Contain)
            .into()
    } else {
        stack()
            .size((px(DRUN_ICON_SIZE), px(DRUN_ICON_SIZE)))
            .child(
                text("\u{f135}")
                    .font(font_ui())
                    .font_size(px(11.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if is_selected { MAUVE } else { OVERLAY0 })
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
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

    row()
        .key(("drun-slot", slot_idx))
        .size((px(slot_w), px(BAR_HEIGHT)))
        .fill(bg)
        .padding((px(0.0), px(4.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::DrunEntry(slot_idx)))
        .on_leave(Msg::Leave(HoverTarget::DrunEntry(slot_idx)))
        .on_click(Msg::DrunLaunchIndex(match_pos))
        .child(icon_el)
        .child(
            text(label)
                .font(text_font)
                .font_size(px(11.5))
                .color(text_color),
        )
        .when(is_selected, |s| {
            s.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), MAUVE),
                Border::NONE,
            ))
        })
        .into()
}
