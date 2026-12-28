//! Minimalist MPRIS Control + Seek Bar floating overlay popup.

use sina_core::palette::ThemePalette;
use sina_core::types::{BarHoverTarget, ThemeFonts};
use sina_core::widget::HostEnv;
use sina_ui::theme::{
    BAR_HEIGHT, MPRIS_POPUP_WIDTH, MPRIS_SEEK_TRACK_WIDTH, NOTIF_CENTER_TOP_MARGIN,
};
use waywi::prelude::*;

use crate::state::{
    MPRIS_MARQUEE_GAP_PX, MPRIS_POPUP_TEXT_INNER_W, MprisControlAction, MprisState,
};
use crate::{MprisMsg, MprisPopupHover};

const POPUP_FULL_HEIGHT: f32 = 114.0;
const ART_POPUP_SIZE: f32 = 52.0;
const META_TEXT_WIDTH: f32 = MPRIS_POPUP_TEXT_INNER_W;

struct PopupMarqueeSpec<'a> {
    key: &'static str,
    content: &'a str,
    measured_w: f32,
    scroll_px: f32,
    overflows: bool,
    font: &'a Font,
    font_size: f32,
    line_h: f32,
    color: Color,
}

struct IconBtnSpec {
    key: &'static str,
    glyph: &'static str,
    target: MprisPopupHover,
    active: bool,
    action: MprisControlAction,
}

pub(crate) fn build_mpris_popup_surface(
    state: &MprisState,
    hover: MprisPopupHover,
    dragging_seek: bool,
    env: &HostEnv<'_>,
) -> LayerSurface<MprisMsg> {
    let ease = state.popup_progress();
    let bar_width = env.viewport.bar_width;

    let fallback_left = {
        let right_margin = BarHoverTarget::TrayItem(env.tray_count.saturating_sub(1))
            .right_margin_hint(env.clock_alt, env.tray_count)
            + 210.0;
        (bar_width - right_margin).max(8.0)
    };
    let raw_left = if state.popup_left_x > 0.0 {
        state.popup_left_x
    } else {
        fallback_left
    };
    let left_x = raw_left.clamp(8.0, (bar_width - MPRIS_POPUP_WIDTH - 8.0).max(8.0));
    let radii = env.radii();
    let animated_y = (BAR_HEIGHT - 6.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);
    let animated_h = (POPUP_FULL_HEIGHT * (0.28 + 0.72 * ease)).max(1.0);
    let scale_val = 0.975 + 0.025 * ease;

    let popup_col = column()
        .size((px(MPRIS_POPUP_WIDTH), px(POPUP_FULL_HEIGHT)))
        .gap(px(6.0))
        .child(build_control_box(state, hover, env.palette, env.fonts))
        .child(build_seek_box(state, env.palette, env.fonts));

    let animated_popup = stack()
        .key("mpris-popup-column")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(MPRIS_POPUP_WIDTH), px(animated_h)))
        .corner_radius(px(radii.card))
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(popup_col);

    let backdrop = stack()
        .key("mpris-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(MprisMsg::ClosePopup))
        .child(animated_popup)
        .child_if(dragging_seek, || {
            container()
                .key("mpris-slider-drag-capture")
                .size(Size::fill())
                .cursor(CursorShape::Grabbing)
                .on_pointer_move(|ev| Some(MprisMsg::SeekDragMove(ev)))
                .on_pointer_up(|ev| Some(MprisMsg::SeekDragEnd(ev)))
        });

    LayerSurface::floating("bar-mpris-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(MprisMsg::ClosePopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(MprisMsg::ClosePopup))
        .child(backdrop)
}

fn build_control_box(
    state: &MprisState,
    hover: MprisPopupHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<MprisMsg> {
    let player = state.active_player();
    let title_str = if state.bar_bot_text.is_empty() {
        "No active track"
    } else {
        state.bar_bot_text.as_str()
    };
    let sub_str = if state.bar_top_text.is_empty() {
        "Idle"
    } else {
        state.bar_top_text.as_str()
    };

    let radii = sina_core::palette::current_edge_radii();
    let art_elem: Element<MprisMsg> = if let Some(img) = state.art_asset {
        stack()
            .size((px(ART_POPUP_SIZE), px(ART_POPUP_SIZE)))
            .corner_radius(px(radii.panel))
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
            .fill(pal.mantle)
            .border(px(1.0), pal.surface0)
            .corner_radius(px(radii.panel))
            .child(
                text("\u{f001}")
                    .font(fonts.ui.clone())
                    .font_size(px(20.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(pal.accent)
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
            &IconBtnSpec {
                key: "mpris-btn-shuffle",
                glyph: "\u{f049d}",
                target: MprisPopupHover::Shuffle,
                active: shuffle_on,
                action: MprisControlAction::ToggleShuffle,
            },
            hover,
            pal,
            fonts,
        ))
        .child(icon_btn(
            &IconBtnSpec {
                key: "mpris-btn-prev",
                glyph: "\u{f04ae}",
                target: MprisPopupHover::Prev,
                active: false,
                action: MprisControlAction::Previous,
            },
            hover,
            pal,
            fonts,
        ))
        .child(icon_btn(
            &IconBtnSpec {
                key: "mpris-btn-play",
                glyph: if is_playing { "\u{f03e4}" } else { "\u{f040a}" },
                target: MprisPopupHover::PlayPause,
                active: is_playing,
                action: MprisControlAction::PlayPause,
            },
            hover,
            pal,
            fonts,
        ))
        .child(icon_btn(
            &IconBtnSpec {
                key: "mpris-btn-stop",
                glyph: "\u{f04db}",
                target: MprisPopupHover::Stop,
                active: false,
                action: MprisControlAction::Stop,
            },
            hover,
            pal,
            fonts,
        ))
        .child(icon_btn(
            &IconBtnSpec {
                key: "mpris-btn-next",
                glyph: "\u{f04ad}",
                target: MprisPopupHover::Next,
                active: false,
                action: MprisControlAction::Next,
            },
            hover,
            pal,
            fonts,
        ))
        .child(icon_btn(
            &IconBtnSpec {
                key: "mpris-btn-loop",
                glyph: loop_icon,
                target: MprisPopupHover::Loop,
                active: loop_status != MprisLoopStatus::None,
                action: MprisControlAction::CycleLoop,
            },
            hover,
            pal,
            fonts,
        ));

    let title_line = build_popup_marquee_line(
        &PopupMarqueeSpec {
            key: "mpris-popup-title",
            content: title_str,
            measured_w: state.popup_title_width_px,
            scroll_px: state.popup_title_scroll_px,
            overflows: state.popup_title_overflows(),
            font: &fonts.ui_bold,
            font_size: 11.5,
            line_h: 16.0,
            color: pal.text,
        },
        pal,
        fonts,
    );
    let sub_line = build_popup_marquee_line(
        &PopupMarqueeSpec {
            key: "mpris-popup-sub",
            content: sub_str,
            measured_w: state.popup_sub_width_px,
            scroll_px: state.popup_sub_scroll_px,
            overflows: state.popup_sub_overflows(),
            font: &fonts.ui,
            font_size: 10.5,
            line_h: 14.0,
            color: pal.subtext1,
        },
        pal,
        fonts,
    );

    let right_col = column()
        .size((px(META_TEXT_WIDTH), Length::Auto))
        .gap(px(4.0))
        .child(title_line)
        .child(sub_line)
        .child(controls_row);

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key("mpris-control-box")
        .size((px(MPRIS_POPUP_WIDTH), Length::Auto))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .padding((px(10.0), px(12.0)))
        .gap(px(12.0))
        .align(Align::Center)
        .child(art_elem)
        .child(right_col)
        .into()
}

fn build_popup_marquee_line(
    spec: &PopupMarqueeSpec<'_>,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<MprisMsg> {
    let make_text = |s: &str, x: f32| {
        text(s.to_owned())
            .font(spec.font.clone())
            .font_size(px(spec.font_size))
            .color(spec.color)
            .position(Position::absolute(px(x), px(0.0)))
    };

    stack()
        .key(spec.key)
        .size((px(META_TEXT_WIDTH), px(spec.line_h)))
        .clip(true)
        .apply(|line| {
            if !spec.overflows {
                line.child(make_text(spec.content, 0.0))
            } else {
                let cycle = spec.measured_w + MPRIS_MARQUEE_GAP_PX;
                let x1 = -spec.scroll_px;
                let dot_x = spec.measured_w + MPRIS_MARQUEE_GAP_PX * 0.5 - spec.scroll_px;
                let x2 = cycle - spec.scroll_px;
                line.child(make_text(spec.content, x1))
                    .child(
                        text("\u{2022}")
                            .font(fonts.ui.clone())
                            .font_size(px((spec.font_size - 1.5).max(8.0)))
                            .color(pal.overlay0)
                            .position(Position::absolute(px(dot_x), px(spec.line_h * 0.5)))
                            .anchor(ElementAnchor::Center),
                    )
                    .child(make_text(spec.content, x2))
            }
        })
        .into()
}

fn icon_btn(
    spec: &IconBtnSpec,
    hover: MprisPopupHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<MprisMsg> {
    let hovered = hover == spec.target;
    let fg = if hovered {
        pal.text
    } else if spec.active {
        pal.accent
    } else {
        pal.subtext1
    };
    stack()
        .key(spec.key)
        .size((px(18.0), px(18.0)))
        .cursor(CursorShape::Pointer)
        .on_hover(MprisMsg::PopupHover(spec.target))
        .on_leave(MprisMsg::PopupLeave(spec.target))
        .on_click(MprisMsg::ControlAction(spec.action))
        .child(
            text(spec.glyph)
                .font(fonts.ui.clone())
                .font_size(px(13.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_seek_box(state: &MprisState, pal: &ThemePalette, fonts: &ThemeFonts) -> Element<MprisMsg> {
    let player = state.active_player();
    let pos_us = player.and_then(|p| p.position_us).unwrap_or(0).max(0);
    let len_us = player.and_then(|p| p.length_us).unwrap_or(0).max(0);
    let ratio = if len_us > 0 {
        ((pos_us as f64) / (len_us as f64)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let fill_w = (MPRIS_SEEK_TRACK_WIDTH * ratio).max(0.0);

    let radii = sina_core::palette::current_edge_radii();
    let track = stack()
        .key("mpris-seek-track")
        .size((px(MPRIS_SEEK_TRACK_WIDTH), px(6.0)))
        .fill(pal.surface0)
        .corner_radius(px(radii.chip))
        .clip(radii.is_rounded())
        .cursor(CursorShape::EwResize)
        .on_hover(MprisMsg::PopupHover(MprisPopupHover::Seek))
        .on_leave(MprisMsg::PopupLeave(MprisPopupHover::Seek))
        .on_pointer_down(|ev| Some(MprisMsg::SeekClick(ev)))
        .on_scroll(|sc| Some(MprisMsg::BarScroll(sc)))
        .child(container().size((px(fill_w), px(6.0))).fill(pal.accent));

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key("mpris-seek-box")
        .size((px(MPRIS_POPUP_WIDTH), px(26.0)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .on_scroll(|sc| Some(MprisMsg::BarScroll(sc)))
        .child(
            text(format_mm_ss(pos_us))
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(pal.subtext1),
        )
        .child(track)
        .child(
            text(format_mm_ss(len_us))
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(pal.overlay0),
        )
        .into()
}

fn format_mm_ss(us: i64) -> String {
    let total_secs = (us.max(0) / 1_000_000) as u64;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
