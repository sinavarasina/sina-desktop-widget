//! Top-bar `drun` overlay launcher matching the main bar's `24px` Powerline aesthetic.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, POPUP_TOP_MARGIN, SEP_WIDTH};
use waywi::prelude::*;

use crate::DrunMsg;
use crate::slots::{COUNT_PILL_W, CountPillSpec, build_hidden_count_pill, build_results_section};
use crate::state::DrunState;

const RUNNER_PILL_W: f32 = 28.0;
const INPUT_PAD_X: f32 = 6.0;

pub(crate) fn build_drun_surface(state: &DrunState, env: &HostEnv<'_>) -> LayerSurface<DrunMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let bar_width = env.viewport.bar_width;
    let ease = state.progress();
    let animated_h = (BAR_HEIGHT * ease).max(1.0);

    let input_w = state.input_box_width(bar_width);
    let left_total_w = RUNNER_PILL_W + COUNT_PILL_W + 4.0 * SEP_WIDTH + input_w;
    let right_total_w = COUNT_PILL_W + SEP_WIDTH;
    let results_w = (bar_width - left_total_w - right_total_w).max(80.0);

    let total_matches = state.match_indices.len();
    let visible_len = state.visible_match_indices().len();
    let left_hidden = state.scroll_start.min(total_matches);
    let right_hidden = total_matches.saturating_sub(left_hidden + visible_len);

    let runner_pill = build_runner_pill(palette, fonts);
    let input_box = build_input_field(state, palette, fonts, input_w);
    let left_count_pill = build_hidden_count_pill(
        CountPillSpec {
            key_prefix: "drun-left-cnt",
            left_sep_key: "sep-drun-lc-l",
            count: left_hidden,
            left_shape: SepShape::CurveL,
            right_sep: Some(("sep-drun-lc-r", SepShape::SlashR)),
        },
        palette,
        fonts,
    );
    let results_section = build_results_section(state, env, results_w);
    let right_count_pill = build_hidden_count_pill(
        CountPillSpec {
            key_prefix: "drun-right-cnt",
            left_sep_key: "sep-drun-rc-l",
            count: right_hidden,
            left_shape: SepShape::SlashLInv,
            right_sep: None,
        },
        palette,
        fonts,
    );

    let strip = row()
        .key("drun-strip-row")
        .size((px(bar_width), px(BAR_HEIGHT)))
        .align(Align::Center)
        .on_scroll(|sc| Some(DrunMsg::Scroll(sc)))
        .child(runner_pill)
        .child(separator(
            "sep-drun-runner-r",
            SepShape::ArrowR,
            palette.crust,
            palette.mantle,
        ))
        .child(input_box)
        .child(separator(
            "sep-drun-in-r",
            SepShape::ArrowR,
            palette.mantle,
            Color::TRANSPARENT,
        ))
        .child(left_count_pill)
        .child(results_section)
        .child(right_count_pill);

    let animated_strip = stack()
        .key("drun-strip-clip")
        .position(Position::absolute(px(0.0), px(POPUP_TOP_MARGIN)))
        .size((px(bar_width), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(strip);

    let backdrop = stack()
        .key("drun-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(DrunMsg::Close))
        .child(animated_strip);

    let ime_cfg = ImeConfig::enabled()
        .from_text_input(&state.input)
        .cursor_rect(state.ime_cursor_rect(bar_width));

    LayerSurface::floating("bar-drun", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .ime(ime_cfg)
        .background(Color::TRANSPARENT)
        .on_close(DrunMsg::Close)
        .on_key(|ev| Some(DrunMsg::Key(ev)))
        .on_ime(|ev| Some(DrunMsg::Ime(ev)))
        .child(backdrop)
}

fn build_runner_pill(palette: &ThemePalette, fonts: &ThemeFonts) -> Element<DrunMsg> {
    stack()
        .key("drun-runner-pill")
        .size((px(RUNNER_PILL_W), px(BAR_HEIGHT)))
        .fill(palette.crust)
        .child(
            text(">_")
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(palette.accent)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_input_field(
    state: &DrunState,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    input_w: f32,
) -> Element<DrunMsg> {
    let inner_w = (input_w - INPUT_PAD_X * 2.0).max(24.0);
    let display = state.input.display_text();
    let has_text = !display.is_empty();
    let pan_x = (state.cursor_x - (inner_w - 4.0)).max(0.0);
    let cursor_draw_x = (state.cursor_x - pan_x).clamp(0.0, inner_w - 2.0);

    let text_el: Element<DrunMsg> = if has_text {
        text(display)
            .font(fonts.ui.clone())
            .font_size(px(11.5))
            .line_height(1.2)
            .color(palette.text)
            .position(
                Position::relative_to_parent(pct(0.0), pct(50.0)).with_offset(px(-pan_x), px(0.0)),
            )
            .anchor(ElementAnchor::CenterLeft)
            .into()
    } else {
        text("Search apps...")
            .font(fonts.ui.clone())
            .font_size(px(11.0))
            .line_height(1.2)
            .color(palette.overlay0)
            .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
            .anchor(ElementAnchor::CenterLeft)
            .into()
    };

    let cursor_el = container()
        .size((px(1.5), px(13.0)))
        .fill(palette.accent)
        .position(
            Position::relative_to_parent(pct(0.0), pct(50.0))
                .with_offset(px(cursor_draw_x), px(0.0)),
        )
        .anchor(ElementAnchor::CenterLeft);

    stack()
        .key("drun-input-field")
        .size((px(input_w), px(BAR_HEIGHT)))
        .fill(palette.mantle)
        .shadow(sina_ui::popup_shell::input_inset_shadow())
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
