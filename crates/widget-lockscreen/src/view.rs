//! Native `ext-session-lock-v1` (`LockSurface`) UI matching the shell's 8 themes and edge style.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::popup_shell::{
    focus_outline_transition, input_inset_shadow, popup_drop_shadow, text_readability_shadow,
};
use sina_ui::text_input::{PannedTextFieldSpec, build_panned_text_field};
use waywi::prelude::*;
use waywi::system::summarize_batteries;

use crate::LockscreenMsg;
use crate::state::{LockMediaInfo, LockscreenConfig, LockscreenHover, LockscreenState};

const AUTH_CARD_W: f32 = 332.0;
const INPUT_BAR_H: f32 = 34.0;

pub(crate) fn build_lock_surface(
    state: &LockscreenState,
    config: &LockscreenConfig,
    hover: LockscreenHover,
    env: &HostEnv<'_>,
) -> LockSurface<LockscreenMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let radii = env.radii();
    let time_fmt = if env.clock_24h {
        TimeFormat::H24
    } else {
        TimeFormat::H12
    };
    let time_str = env.snapshots.now.format_hm(time_fmt);
    let date_str = env.snapshots.now.format_long_date();
    let shadow = text_readability_shadow();

    let clock_block = column()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(
            text(time_str)
                .font(fonts.ui_bold_tabular.clone())
                .font_size(px(52.0))
                .line_height(1.05)
                .color(pal.text)
                .shadow(shadow),
        )
        .child(
            text(date_str)
                .font(fonts.ui_semibold.clone())
                .font_size(px(14.0))
                .color(pal.subtext1)
                .shadow(shadow),
        );

    let auth_card = build_auth_card(state, hover, pal, fonts);

    let battery_badge = (!env.snapshots.batteries.is_empty()).then(|| {
        let sum = summarize_batteries(&env.snapshots.batteries);
        let pct = sum.capacity_percent.unwrap_or(0);
        row()
            .size(Size::auto())
            .padding((px(4.0), px(10.0)))
            .gap(px(5.0))
            .align(Align::Center)
            .fill(pal.crust.with_opacity(0.84))
            .border(px(1.0), pal.surface1)
            .corner_radius(px(radii.chip))
            .shadow(popup_drop_shadow())
            .child(
                text("\u{f240}")
                    .font(fonts.ui.clone())
                    .font_size(px(10.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if pct <= 20 { pal.red } else { pal.green }),
            )
            .child(
                text(format!("{pct}%"))
                    .font(fonts.ui_semibold_tabular.clone())
                    .font_size(px(10.5))
                    .color(pal.text),
            )
    });

    let media_pill = config
        .show_media
        .then_some(state.media.as_ref())
        .flatten()
        .map(|m| build_media_pill(m, hover, pal, fonts));

    let center_col = column()
        .key("lockscreen-center")
        .size(Size::auto())
        .gap(px(22.0))
        .align(Align::Center)
        .position(Position::relative_to_parent(pct(50.0), pct(46.0)))
        .anchor(ElementAnchor::Center)
        .child(clock_block)
        .child(auth_card)
        .maybe_child(media_pill);

    let root = stack()
        .key("lockscreen-root")
        .size(Size::fill())
        .fill(pal.crust)
        .when_some(state.bg_asset, |s, img| {
            s.child(
                image(img)
                    .key("lockscreen-bg")
                    .size(Size::fill())
                    .fit(ImageFit::Cover)
                    .filter(ImageFilter::Bilinear)
                    .tint(config.resolve_wallpaper_tint())
                    .input_enabled(false),
            )
        })
        .child(center_col)
        .when_some(battery_badge, |s, badge| {
            s.child(
                badge
                    .position(
                        Position::relative_to_parent(pct(100.0), pct(0.0))
                            .with_offset(px(-18.0), px(18.0)),
                    )
                    .anchor(ElementAnchor::TopRight),
            )
        });

    LockSurface::new("lockscreen", Output::All)
        .background(pal.crust)
        .on_key(|ev| Some(LockscreenMsg::Key(ev)))
        .on_ime(|ev| Some(LockscreenMsg::Ime(ev)))
        .child(root)
}

fn build_auth_card(
    state: &LockscreenState,
    hover: LockscreenHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<LockscreenMsg> {
    let radii = sina_core::palette::current_edge_radii();
    let display = state.visible_text();
    let placeholder = state.prompt_placeholder();
    let has_err = state.error_message.is_some();

    let eye_hovered = hover == LockscreenHover::ToggleEcho;
    let eye_btn = stack()
        .key("lock-eye-btn")
        .size((px(24.0), px(24.0)))
        .corner_radius(px(radii.control))
        .fill(if eye_hovered {
            pal.surface0
        } else {
            Color::TRANSPARENT
        })
        .cursor(CursorShape::Pointer)
        .on_hover(LockscreenMsg::Hover(LockscreenHover::ToggleEcho))
        .on_leave(LockscreenMsg::Leave(LockscreenHover::ToggleEcho))
        .on_click(LockscreenMsg::ToggleEcho)
        .child(
            text(if state.show_password {
                "\u{f070}"
            } else {
                "\u{f06e}"
            })
            .font(fonts.ui.clone())
            .font_size(px(11.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if eye_hovered {
                pal.accent
            } else {
                pal.overlay0
            })
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center),
        );

    let submit_hovered = hover == LockscreenHover::Submit;
    let submit_btn = stack()
        .key("lock-submit-btn")
        .size((px(26.0), px(24.0)))
        .fill(if state.pam_in_flight {
            pal.surface0
        } else if submit_hovered {
            pal.accent
        } else {
            pal.surface1
        })
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(LockscreenMsg::Hover(LockscreenHover::Submit))
        .on_leave(LockscreenMsg::Leave(LockscreenHover::Submit))
        .on_click(LockscreenMsg::Submit)
        .child(
            text("\u{f061}")
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if submit_hovered && !state.pam_in_flight {
                    pal.crust
                } else {
                    pal.text
                })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        );

    let input_border = if has_err {
        pal.red
    } else if state.pam_in_flight {
        pal.surface1
    } else {
        pal.accent
    };

    let input_row = row()
        .key("lock-password-input")
        .size((Length::Fill, px(INPUT_BAR_H)))
        .fill(pal.mantle)
        .border(px(1.0), input_border)
        .corner_radius(px(radii.control))
        .shadow(input_inset_shadow())
        .outline(if !state.pam_in_flight {
            Outline::new(px(1.5), input_border.with_opacity(0.45)).offset(px(1.5))
        } else {
            Outline::NONE
        })
        .transition_outline(focus_outline_transition())
        .padding((px(0.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(build_panned_text_field(PannedTextFieldSpec {
            display_text: &display,
            placeholder,
            font: fonts.ui.clone(),
            font_size: 12.0,
            text_color: pal.text,
            placeholder_color: pal.overlay0,
            caret_color: if has_err { pal.red } else { pal.accent },
            inner_width: AUTH_CARD_W - 28.0 - 74.0,
            height: 22.0,
            cursor_x: state.cursor_x,
            focused: !state.pam_in_flight || state.pam_prompt.is_some(),
        }))
        .child(eye_btn)
        .child(submit_btn);

    let feedback: Option<(String, Color)> = if let Some(ref err) = state.error_message {
        Some((err.clone(), pal.red))
    } else if let Some(ref status) = state.status_message {
        Some((status.clone(), pal.accent))
    } else {
        state.fprint_status.as_ref().map(|fp| {
            (
                format!("\u{f577} {fp}"),
                if state.fprint_finger_present {
                    pal.green
                } else {
                    pal.subtext1
                },
            )
        })
    };

    column()
        .key("lock-auth-card")
        .size((px(AUTH_CARD_W), Length::Auto))
        .fill(pal.crust.with_opacity(0.92))
        .border_sides(BorderSides::per_side(
            Border::new(px(2.0), pal.accent),
            Border::new(px(1.0), pal.surface1),
            Border::new(px(1.0), pal.surface1),
            Border::new(px(1.0), pal.surface1),
        ))
        .corner_radius(px(radii.card))
        .shadow(popup_drop_shadow())
        .padding(px(14.0))
        .gap(px(10.0))
        .align(Align::Center)
        .child(
            row()
                .size((Length::Fill, Length::Auto))
                .gap(px(6.0))
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(
                    row()
                        .size(Size::auto())
                        .gap(px(6.0))
                        .align(Align::Center)
                        .child(
                            text("\u{f023}")
                                .font(fonts.ui.clone())
                                .font_size(px(11.5))
                                .bounds_mode(TextBoundsMode::Optical)
                                .color(pal.accent),
                        )
                        .child(
                            text(state.username.clone())
                                .font(fonts.ui_semibold.clone())
                                .font_size(px(12.0))
                                .color(pal.text),
                        ),
                )
                .child_if(state.fprint_ready, || {
                    text("\u{f577}")
                        .font(fonts.ui.clone())
                        .font_size(px(12.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if state.fprint_finger_present {
                            pal.green
                        } else {
                            pal.teal
                        })
                }),
        )
        .child(input_row)
        .when_some(feedback, |col, (msg, color)| {
            col.child(
                text(msg)
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(10.0))
                    .color(color)
                    .ellipsis()
                    .max_lines(1),
            )
        })
        .into()
}

fn build_media_pill(
    media: &LockMediaInfo,
    hover: LockscreenHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<LockscreenMsg> {
    let radii = sina_core::palette::current_edge_radii();
    let label = if media.artist.is_empty() {
        media.title.clone()
    } else {
        format!("{} · {}", media.title, media.artist)
    };
    let ctrl_btn =
        |key: &'static str, glyph: &'static str, target: LockscreenHover, msg: LockscreenMsg| {
            let hov = hover == target;
            stack()
                .key(key)
                .size((px(20.0), px(20.0)))
                .corner_radius(px(radii.chip))
                .fill(if hov {
                    pal.surface0
                } else {
                    Color::TRANSPARENT
                })
                .cursor(CursorShape::Pointer)
                .on_hover(LockscreenMsg::Hover(target))
                .on_leave(LockscreenMsg::Leave(target))
                .on_click(msg)
                .child(
                    text(glyph)
                        .font(fonts.ui.clone())
                        .font_size(px(10.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if hov { pal.accent } else { pal.subtext1 })
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                )
        };

    row()
        .key("lock-media-pill")
        .size((px(AUTH_CARD_W), px(30.0)))
        .fill(pal.crust.with_opacity(0.86))
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .shadow(popup_drop_shadow())
        .padding((px(0.0), px(10.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text("\u{f001}")
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(pal.accent),
        )
        .child(
            text(label)
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .color(pal.subtext1)
                .ellipsis()
                .max_lines(1)
                .flex(1.0),
        )
        .child(ctrl_btn(
            "lock-media-prev",
            "\u{f04ae}",
            LockscreenHover::MediaPrev,
            LockscreenMsg::MediaPrev,
        ))
        .child(ctrl_btn(
            "lock-media-play",
            if media.playing {
                "\u{f03e4}"
            } else {
                "\u{f040a}"
            },
            LockscreenHover::MediaPlayPause,
            LockscreenMsg::MediaPlayPause,
        ))
        .child(ctrl_btn(
            "lock-media-next",
            "\u{f04ad}",
            LockscreenHover::MediaNext,
            LockscreenMsg::MediaNext,
        ))
        .into()
}
