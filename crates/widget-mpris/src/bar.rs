//! Top-bar MPRIS module: spinning circular vinyl album art badge and pixel-exact scrolling track pill.

use sina_core::palette::ThemePalette;
use sina_core::types::{BarHoverTarget, ThemeFonts};
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, MPRIS_ART_SIZE};
use waywi::prelude::*;

use crate::MprisMsg;
use crate::state::{MPRIS_MARQUEE_GAP_PX, MprisState};

const BAR_LINE_H: f32 = 11.0;

struct BarMarqueeSpec<'a> {
    key: &'static str,
    content: &'a str,
    inner_w: f32,
    measured_w: f32,
    scroll_px: f32,
    font: &'a Font,
    font_size: f32,
    color: Color,
}

pub(crate) fn build_mpris_bar(state: &MprisState, env: &HostEnv<'_>) -> Element<MprisMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let hovered = env.is_hovered(BarHoverTarget::MprisBar);
    let badge_bg = if hovered { pal.surface0 } else { pal.crust };
    let playing = state.is_playing();

    let album_inner: Element<MprisMsg> = if let Some(img) = state.art_asset {
        let radius = MPRIS_ART_SIZE * 0.5;
        let rim_col = if playing {
            pal.accent.with_opacity(0.65)
        } else {
            pal.surface1
        };

        let spinning_img = image(img)
            .size((px(MPRIS_ART_SIZE), px(MPRIS_ART_SIZE)))
            .fit(ImageFit::Cover)
            .transform(
                Transform::identity()
                    .pivot(0.5, 0.5)
                    .rotate_rad(state.disc_angle_rad),
            );

        let circular_art = stack()
            .size((px(MPRIS_ART_SIZE), px(MPRIS_ART_SIZE)))
            .corner_radius(px(radius))
            .clip(true)
            .child(spinning_img);

        let rim = container()
            .size(Size::fill())
            .corner_radius(px(radius))
            .border(px(1.0), rim_col);

        let spindle = container()
            .size((px(4.0), px(4.0)))
            .fill(pal.crust)
            .corner_radius(px(2.0))
            .border(px(0.8), pal.surface1)
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center);

        stack()
            .key("mpris-vinyl-disc")
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .size((px(MPRIS_ART_SIZE), px(MPRIS_ART_SIZE)))
            .anchor(ElementAnchor::Center)
            .child(circular_art)
            .child(rim)
            .child(spindle)
            .into()
    } else {
        let icon_col = if state.has_active_session() {
            pal.accent
        } else {
            pal.overlay0
        };
        text("\u{f001}")
            .font(fonts.ui.clone())
            .font_size(px(11.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(icon_col)
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center)
            .into()
    };

    let album_box = stack()
        .key("mpris-art-box")
        .size((px(24.0), px(BAR_HEIGHT)))
        .fill(badge_bg)
        .child(album_inner);

    let layout = env.viewport.layout;

    row()
        .key("mod-mpris")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(MprisMsg::BarHover(true))
        .on_leave(MprisMsg::BarHover(false))
        .on_pointer_down(|ev| Some(MprisMsg::BarPointerDown(ev)))
        .on_scroll(|sc| Some(MprisMsg::BarScroll(sc)))
        .child(separator(
            "sep-mpris-l",
            SepShape::ArrowL,
            badge_bg,
            Color::TRANSPARENT,
        ))
        .child(album_box)
        .child(separator(
            "sep-mpris-mid",
            SepShape::ArrowR,
            badge_bg,
            Color::TRANSPARENT,
        ))
        .when(
            state.has_active_session() && layout.show_mpris_text,
            |strip| {
                let pill_bg = if hovered { pal.surface0 } else { pal.crust };
                let text_w = layout.mpris_bar_text_width;
                let inner_w = layout.mpris_bar_text_inner_w();

                let top_line = build_marquee_line(
                    &BarMarqueeSpec {
                        key: "mpris-bar-top",
                        content: &state.bar_top_text,
                        inner_w,
                        measured_w: state.bar_top_width_px,
                        scroll_px: state.bar_top_scroll_px,
                        font: &fonts.ui,
                        font_size: 9.5,
                        color: pal.accent,
                    },
                    pal,
                    fonts,
                );
                let bot_line = build_marquee_line(
                    &BarMarqueeSpec {
                        key: "mpris-bar-bot",
                        content: &state.bar_bot_text,
                        inner_w,
                        measured_w: state.bar_bot_width_px,
                        scroll_px: state.bar_bot_scroll_px,
                        font: &fonts.ui_semibold,
                        font_size: 10.0,
                        color: if playing { pal.text } else { pal.subtext1 },
                    },
                    pal,
                    fonts,
                );

                let meta_pill = column()
                    .key("mpris-meta-pill")
                    .size((px(text_w), px(BAR_HEIGHT)))
                    .fill(pill_bg)
                    .padding((px(1.0), px(4.0)))
                    .child(top_line)
                    .child(bot_line);

                strip
                    .child(separator(
                        "sep-mpris-notch",
                        SepShape::CurveL,
                        pill_bg,
                        Color::TRANSPARENT,
                    ))
                    .child(meta_pill)
                    .child(separator(
                        "sep-mpris-r",
                        SepShape::ArrowR,
                        pill_bg,
                        Color::TRANSPARENT,
                    ))
            },
        )
        .into()
}

fn build_marquee_line(
    spec: &BarMarqueeSpec<'_>,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<MprisMsg> {
    let overflows = spec.measured_w > spec.inner_w + 0.5;
    let make_text = |s: &str, x: f32| {
        text(s.to_owned())
            .font(spec.font.clone())
            .font_size(px(spec.font_size))
            .line_height(1.05)
            .color(spec.color)
            .position(Position::absolute(px(x), px(0.0)))
    };

    stack()
        .key(spec.key)
        .size((px(spec.inner_w), px(BAR_LINE_H)))
        .clip(true)
        .apply(|line| {
            if !overflows {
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
                            .font_size(px((spec.font_size - 1.0).max(7.5)))
                            .color(pal.overlay0)
                            .position(Position::absolute(px(dot_x), px(BAR_LINE_H * 0.5)))
                            .anchor(ElementAnchor::Center),
                    )
                    .child(make_text(spec.content, x2))
            }
        })
        .into()
}
