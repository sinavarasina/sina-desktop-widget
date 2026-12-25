//! Slanted solid app result slots and hidden-count pills for `drun`.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator, slanted_join};
use sina_ui::text::marquee_slice;
use sina_ui::theme::{BAR_HEIGHT, SEP_WIDTH};
use waywi::prelude::*;

use crate::DrunMsg;
use crate::state::DrunState;

pub(crate) const COUNT_PILL_W: f32 = 28.0;
const DRUN_ICON_SIZE: f32 = 16.0;

#[must_use]
const fn slot_bg(palette: &ThemePalette, is_active: bool) -> Color {
    if is_active {
        palette.surface0
    } else {
        palette.crust
    }
}

pub(crate) struct CountPillSpec {
    pub key_prefix: &'static str,
    pub left_sep_key: &'static str,
    pub count: usize,
    pub left_shape: SepShape,
    pub right_sep: Option<(&'static str, SepShape)>,
}

pub(crate) fn build_hidden_count_pill(
    spec: CountPillSpec,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Container<DrunMsg> {
    let fg = if spec.count > 0 {
        palette.text
    } else {
        palette.overlay0
    };
    let font = if spec.count > 0 {
        fonts.ui_semibold.clone()
    } else {
        fonts.ui.clone()
    };

    row()
        .key(spec.key_prefix)
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            spec.left_sep_key,
            spec.left_shape,
            palette.crust,
            Color::TRANSPARENT,
        ))
        .child(
            stack()
                .key((spec.key_prefix, 0usize))
                .size((px(COUNT_PILL_W), px(BAR_HEIGHT)))
                .fill(palette.crust)
                .child(
                    text(spec.count.to_string())
                        .font(font)
                        .font_size(px(11.0))
                        .color(fg)
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .maybe_child(spec.right_sep.map(|(right_sep_key, right_shape)| {
            separator(
                right_sep_key,
                right_shape,
                palette.crust,
                Color::TRANSPARENT,
            )
        }))
}

pub(crate) fn build_results_section(
    state: &DrunState,
    env: &HostEnv<'_>,
    total_w: f32,
) -> Element<DrunMsg> {
    let palette = env.palette;
    let visible = state.visible_match_indices();
    let inner_total = (total_w - 2.0 * SEP_WIDTH).max(40.0);

    if visible.is_empty() {
        return build_empty_results(state, palette, env.fonts, total_w, inner_total);
    }

    let entries = state.active_entries(env);
    let selected_idx = state.selected_index();
    let count = visible.len();
    let joins_w = (count.saturating_sub(1) as f32) * SEP_WIDTH;
    let slots_budget = (inner_total - joins_w).max(count as f32 * 40.0);
    let slot_w = slots_budget / (count as f32);

    let first_match = state.scroll_start;
    let first_bg = slot_bg(
        palette,
        first_match == selected_idx || state.hovered_slot == Some(0),
    );
    let last_slot_idx = count - 1;
    let last_bg = slot_bg(
        palette,
        (state.scroll_start + last_slot_idx) == selected_idx
            || state.hovered_slot == Some(last_slot_idx),
    );

    let slot_states: Vec<(bool, bool, Color)> = (0..count)
        .map(|slot_idx| {
            let is_selected = state.scroll_start + slot_idx == selected_idx;
            let is_hovered = state.hovered_slot == Some(slot_idx);
            (
                is_selected,
                is_hovered,
                slot_bg(palette, is_selected || is_hovered),
            )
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
        .children(
            visible
                .iter()
                .enumerate()
                .flat_map(|(slot_idx, &entry_idx)| {
                    let match_pos = state.scroll_start + slot_idx;
                    let (is_selected, is_hovered, bg) = slot_states[slot_idx];
                    let join: Option<Element<DrunMsg>> = slot_idx.checked_sub(1).map(|prev_idx| {
                        let (prev_selected, _, prev_bg) = slot_states[prev_idx];
                        let stroke = if prev_selected || is_selected {
                            palette.accent
                        } else {
                            palette.surface1
                        };
                        slanted_join(("drun-join", slot_idx), prev_bg, bg, stroke)
                    });
                    let slot = build_app_slot(
                        entries.get(entry_idx),
                        env,
                        SlotProps {
                            slot_idx,
                            match_pos,
                            slot_w,
                            is_selected,
                            is_hovered,
                            bg,
                            marquee_tick: state.marquee_tick,
                        },
                    );
                    join.into_iter().chain(std::iter::once(slot))
                }),
        )
        .child(separator(
            "sep-drun-res-r",
            SepShape::SlashR,
            last_bg,
            Color::TRANSPARENT,
        ))
        .into()
}

fn build_empty_results(
    state: &DrunState,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    total_w: f32,
    inner_total: f32,
) -> Element<DrunMsg> {
    let bg = slot_bg(palette, false);
    let query = state.input.display_text();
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
                        .font(fonts.ui.clone())
                        .font_size(px(11.0))
                        .color(palette.overlay0)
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

struct SlotProps {
    slot_idx: usize,
    match_pos: usize,
    slot_w: f32,
    is_selected: bool,
    is_hovered: bool,
    bg: Color,
    marquee_tick: u32,
}

fn build_app_slot(
    entry: Option<&DesktopEntry>,
    env: &HostEnv<'_>,
    props: SlotProps,
) -> Element<DrunMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let Some(entry) = entry else {
        return container()
            .key(("drun-slot-missing", props.slot_idx))
            .size((px(props.slot_w), px(BAR_HEIGHT)))
            .fill(props.bg)
            .into();
    };

    let icon_asset = entry
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|name| env.asset_cache.peek(&format!("drun-icon:{name}")).copied());

    let icon_el: Element<DrunMsg> = if let Some(img) = icon_asset {
        image(img)
            .size((px(DRUN_ICON_SIZE), px(DRUN_ICON_SIZE)))
            .fit(ImageFit::Contain)
            .into()
    } else {
        stack()
            .size((px(DRUN_ICON_SIZE), px(DRUN_ICON_SIZE)))
            .child(
                text("\u{f135}")
                    .font(fonts.ui.clone())
                    .font_size(px(11.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if props.is_selected {
                        palette.accent
                    } else {
                        palette.overlay0
                    })
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
            .into()
    };

    let text_budget_w = (props.slot_w - DRUN_ICON_SIZE - 14.0).max(28.0);
    let max_cols = ((text_budget_w / 7.0).floor() as usize).max(6);
    let label = marquee_slice(&entry.name, max_cols, props.marquee_tick);
    let text_color = if props.is_selected || props.is_hovered {
        palette.text
    } else {
        palette.subtext1
    };
    let text_font = if props.is_selected {
        fonts.ui_semibold.clone()
    } else {
        fonts.ui.clone()
    };

    row()
        .key(("drun-slot", props.slot_idx))
        .size((px(props.slot_w), px(BAR_HEIGHT)))
        .fill(props.bg)
        .padding((px(0.0), px(4.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(DrunMsg::HoverSlot(props.slot_idx))
        .on_leave(DrunMsg::LeaveSlot(props.slot_idx))
        .on_click(DrunMsg::LaunchIndex(props.match_pos))
        .child(icon_el)
        .child(
            text(label)
                .font(text_font)
                .font_size(px(11.5))
                .color(text_color),
        )
        .when(props.is_selected, |s| {
            s.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), palette.accent),
                Border::NONE,
            ))
        })
        .into()
}
