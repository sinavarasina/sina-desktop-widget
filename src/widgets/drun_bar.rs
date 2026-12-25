//! Top-bar `drun` overlay launcher matching the main bar's `24px` Powerline aesthetic.

mod slots;

use waywi::prelude::*;

use crate::app::state::{Msg, State};
use crate::theme::{
    BAR_HEIGHT, CRUST, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, SEP_WIDTH, TEXT, font_ui,
    font_ui_semibold,
};
use crate::widgets::separators::{SepShape, separator};

use slots::{COUNT_PILL_W, build_hidden_count_pill, build_results_section};

const RUNNER_PILL_W: f32 = 28.0;
const INPUT_PAD_X: f32 = 6.0;

pub fn build_drun_surface(state: &State) -> LayerSurface<Msg> {
    let ease = state.drun.progress();
    let animated_h = (BAR_HEIGHT * ease).max(1.0);

    let input_w = state.drun.input_box_width(state.bar_width);
    let left_total_w = RUNNER_PILL_W + COUNT_PILL_W + 4.0 * SEP_WIDTH + input_w;
    let right_total_w = COUNT_PILL_W + SEP_WIDTH;
    let results_w = (state.bar_width - left_total_w - right_total_w).max(80.0);

    let total_matches = state.drun.match_indices.len();
    let visible_len = state.drun.visible_match_indices().len();
    let left_hidden = state.drun.scroll_start.min(total_matches);
    let right_hidden = total_matches.saturating_sub(left_hidden + visible_len);

    let runner_pill = build_runner_pill();
    let input_box = build_input_field(state, input_w);
    let left_count_pill = build_hidden_count_pill(
        "drun-left-cnt",
        "sep-drun-lc-l",
        left_hidden,
        SepShape::CurveL,
        Some(("sep-drun-lc-r", SepShape::SlashR)),
    );
    let results_section = build_results_section(state, results_w);
    let right_count_pill = build_hidden_count_pill(
        "drun-right-cnt",
        "sep-drun-rc-l",
        right_hidden,
        SepShape::SlashLInv,
        None,
    );

    let strip = row()
        .key("drun-strip-row")
        .size((px(state.bar_width), px(BAR_HEIGHT)))
        .align(Align::Center)
        .on_scroll(|sc| Some(Msg::DrunScroll(sc)))
        .child(runner_pill)
        .child(separator(
            "sep-drun-runner-r",
            SepShape::ArrowR,
            CRUST,
            MANTLE,
        ))
        .child(input_box)
        .child(separator(
            "sep-drun-in-r",
            SepShape::ArrowR,
            MANTLE,
            Color::TRANSPARENT,
        ))
        .child(left_count_pill)
        .child(results_section)
        .child(right_count_pill);

    let animated_strip = stack()
        .key("drun-strip-clip")
        .position(Position::absolute(
            px(0.0),
            px(POPUP_TOP_MARGIN),
        ))
        .size((px(state.bar_width), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(strip);

    let backdrop = stack()
        .key("drun-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseDrun))
        .child(animated_strip);

    let ime_cfg = ImeConfig::enabled()
        .from_text_input(&state.drun.input)
        .cursor_rect(state.drun.ime_cursor_rect(state.bar_width));

    LayerSurface::floating("bar-drun", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .ime(ime_cfg)
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseDrun)
        .on_key(|ev| Some(Msg::DrunKey(ev)))
        .on_ime(|ev| Some(Msg::DrunIme(ev)))
        .child(backdrop)
}

fn build_runner_pill() -> Element<Msg> {
    stack()
        .key("drun-runner-pill")
        .size((px(RUNNER_PILL_W), px(BAR_HEIGHT)))
        .fill(CRUST)
        .child(
            text(">_")
                .font(font_ui_semibold())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(MAUVE)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_input_field(state: &State, input_w: f32) -> Element<Msg> {
    let inner_w = (input_w - INPUT_PAD_X * 2.0).max(24.0);
    let display = state.drun.input.display_text();
    let has_text = !display.is_empty();
    let pan_x = (state.drun.cursor_x - (inner_w - 4.0)).max(0.0);
    let cursor_draw_x = (state.drun.cursor_x - pan_x).clamp(0.0, inner_w - 2.0);

    let text_el: Element<Msg> = if has_text {
        text(display)
            .font(font_ui())
            .font_size(px(11.5))
            .line_height(1.2)
            .color(TEXT)
            .position(
                Position::relative_to_parent(pct(0.0), pct(50.0))
                    .with_offset(px(-pan_x), px(0.0)),
            )
            .anchor(ElementAnchor::CenterLeft)
            .into()
    } else {
        text("Search apps...")
            .font(font_ui())
            .font_size(px(11.0))
            .line_height(1.2)
            .color(OVERLAY0)
            .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
            .anchor(ElementAnchor::CenterLeft)
            .into()
    };

    let cursor_el = container()
        .size((px(1.5), px(13.0)))
        .fill(MAUVE)
        .position(
            Position::relative_to_parent(pct(0.0), pct(50.0))
                .with_offset(px(cursor_draw_x), px(0.0)),
        )
        .anchor(ElementAnchor::CenterLeft);

    stack()
        .key("drun-input-field")
        .size((px(input_w), px(BAR_HEIGHT)))
        .fill(MANTLE)
        .cursor(CursorShape::Text)
        .child(
            stack()
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center)
                .size((px(inner_w), px(BAR_HEIGHT)))
                .clip(true)
                .child(text_el)
                .child(cursor_el),
        )
        .into()
}
