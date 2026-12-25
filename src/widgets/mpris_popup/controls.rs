//! Minimalist MPRIS control box (album art, track text, and transport icon buttons).

use waywi::prelude::*;

use crate::app::mpris::{MPRIS_MARQUEE_GAP_PX, MPRIS_POPUP_TEXT_INNER_W, MprisControlAction};
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    CRUST, MANTLE, MAUVE, MPRIS_POPUP_WIDTH, OVERLAY0, SUBTEXT1, SURFACE0, SURFACE1, TEXT,
    font_ui, font_ui_bold,
};

const ART_POPUP_SIZE: f32 = 52.0;
const META_TEXT_WIDTH: f32 = MPRIS_POPUP_TEXT_INNER_W;

pub fn build_control_box(state: &State) -> Element<Msg> {
    let player = state.mpris.active_player();
    let title_str = if state.mpris.bar_bot_text.is_empty() {
        "No active track"
    } else {
        state.mpris.bar_bot_text.as_str()
    };
    let sub_str = if state.mpris.bar_top_text.is_empty() {
        "Idle"
    } else {
        state.mpris.bar_top_text.as_str()
    };

    let art_elem: Element<Msg> = if let Some(img) = state.mpris.art_asset {
        // ImageFit::Cover resolves to a rect larger than the box for non-1:1 art (centered
        // overflow, unclipped); `.clip(true)` keeps the spill inside the square frame.
        stack()
            .size((px(ART_POPUP_SIZE), px(ART_POPUP_SIZE)))
            .clip(true)
            .child(
                image(img)
                    .size((px(ART_POPUP_SIZE), px(ART_POPUP_SIZE)))
                    .fit(ImageFit::Cover),
            )
            .into()
    } else {
        stack()
            .size((px(ART_POPUP_SIZE), px(ART_POPUP_SIZE)))
            .fill(MANTLE)
            .border(px(1.0), SURFACE0)
            .child(
                text("\u{f001}")
                    .font(font_ui())
                    .font_size(px(20.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(MAUVE)
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
            .into()
    };

    let is_playing = player.is_some_and(|p| p.status == MprisPlaybackStatus::Playing);
    let shuffle_on = player.is_some_and(|p| p.shuffle);
    let loop_status = player.map_or(MprisLoopStatus::None, |p| p.loop_status);
    let loop_icon = match loop_status {
        MprisLoopStatus::Track => "\u{f0458}",
        _ => "\u{f0456}",
    };

    let controls_row = row()
        .size((Length::Auto, px(22.0)))
        .gap(px(12.0))
        .align(Align::Center)
        .child(icon_btn(
            "mpris-btn-shuffle",
            "\u{f049d}",
            HoverTarget::MprisShuffle,
            state.hovered == HoverTarget::MprisShuffle,
            shuffle_on,
            MprisControlAction::ToggleShuffle,
        ))
        .child(icon_btn(
            "mpris-btn-prev",
            "\u{f04ae}",
            HoverTarget::MprisPrev,
            state.hovered == HoverTarget::MprisPrev,
            false,
            MprisControlAction::Previous,
        ))
        .child(icon_btn(
            "mpris-btn-play",
            if is_playing { "\u{f03e4}" } else { "\u{f040a}" },
            HoverTarget::MprisPlayPause,
            state.hovered == HoverTarget::MprisPlayPause,
            is_playing,
            MprisControlAction::PlayPause,
        ))
        .child(icon_btn(
            "mpris-btn-stop",
            "\u{f04db}",
            HoverTarget::MprisStop,
            state.hovered == HoverTarget::MprisStop,
            false,
            MprisControlAction::Stop,
        ))
        .child(icon_btn(
            "mpris-btn-next",
            "\u{f04ad}",
            HoverTarget::MprisNext,
            state.hovered == HoverTarget::MprisNext,
            false,
            MprisControlAction::Next,
        ))
        .child(icon_btn(
            "mpris-btn-loop",
            loop_icon,
            HoverTarget::MprisLoop,
            state.hovered == HoverTarget::MprisLoop,
            loop_status != MprisLoopStatus::None,
            MprisControlAction::CycleLoop,
        ));

    let title_line = build_popup_marquee_line(
        "mpris-popup-title",
        title_str,
        state.mpris.popup_title_width_px,
        state.mpris.popup_title_scroll_px,
        state.mpris.popup_title_overflows(),
        font_ui_bold(),
        11.5,
        16.0,
        TEXT,
    );
    let sub_line = build_popup_marquee_line(
        "mpris-popup-sub",
        sub_str,
        state.mpris.popup_sub_width_px,
        state.mpris.popup_sub_scroll_px,
        state.mpris.popup_sub_overflows(),
        font_ui(),
        10.5,
        14.0,
        SUBTEXT1,
    );

    let right_col = column()
        .size((px(META_TEXT_WIDTH), Length::Auto))
        .gap(px(4.0))
        .child(title_line)
        .child(sub_line)
        .child(controls_row);

    row()
        .key("mpris-control-box")
        .size((px(MPRIS_POPUP_WIDTH), Length::Auto))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .padding((px(10.0), px(12.0)))
        .gap(px(12.0))
        .align(Align::Center)
        .child(art_elem)
        .child(right_col)
        .into()
}

#[allow(clippy::too_many_arguments)]
fn build_popup_marquee_line(
    key: &'static str,
    content: &str,
    measured_w: f32,
    scroll_px: f32,
    overflows: bool,
    font: Font,
    font_size: f32,
    line_h: f32,
    color: Color,
) -> Element<Msg> {
    // Keep `Text` content constant across frames so `TextEngine::buffer_cache` and GPU
    // `resolve_text_quad` achieve 100% cache hits (eliminating CJK fallback reshapes & stutter).
    let make_text = |s: &str, x: f32| {
        text(s.to_owned())
            .font(font.clone())
            .font_size(px(font_size))
            .color(color)
            .position(Position::absolute(px(x), px(0.0)))
    };

    stack()
        .key(key)
        .size((px(META_TEXT_WIDTH), px(line_h)))
        .clip(true)
        .apply(|line| {
            if !overflows {
                line.child(make_text(content, 0.0))
            } else {
                let cycle = measured_w + MPRIS_MARQUEE_GAP_PX;
                let x1 = -scroll_px;
                let dot_x = measured_w + MPRIS_MARQUEE_GAP_PX * 0.5 - scroll_px;
                let x2 = cycle - scroll_px;
                line.child(make_text(content, x1))
                    .child(
                        text("\u{2022}")
                            .font(font_ui())
                            .font_size(px((font_size - 1.5).max(8.0)))
                            .color(OVERLAY0)
                            .position(Position::absolute(px(dot_x), px(line_h * 0.5)))
                            .anchor(ElementAnchor::Center),
                    )
                    .child(make_text(content, x2))
            }
        })
        .into()
}

fn icon_btn(
    key: &'static str,
    glyph: &'static str,
    target: HoverTarget,
    hovered: bool,
    active: bool,
    action: MprisControlAction,
) -> Element<Msg> {
    let fg = if hovered {
        TEXT
    } else if active {
        MAUVE
    } else {
        SUBTEXT1
    };
    stack()
        .key(key)
        .size((px(18.0), px(18.0)))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(Msg::MprisAction(action))
        .child(
            text(glyph)
                .font(font_ui())
                .font_size(px(13.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}
