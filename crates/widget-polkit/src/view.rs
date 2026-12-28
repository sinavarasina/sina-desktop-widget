//! Minimalist `24px` Powerline top-bar PolicyKit1 authentication strip matching `widget-drun`.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator, separator_sized, slanted_join};
use sina_ui::text::marquee_slice;
use sina_ui::theme::{BAR_HEIGHT, POPUP_TOP_MARGIN, SEP_WIDTH};
use waywi::prelude::*;

use crate::state::{PolkitChallenge, PolkitUiState};
use crate::{PolkitHover, PolkitMsg};

const LOCK_PILL_W: f32 = 28.0;
const LOCK_QUEUED_W: f32 = 44.0;
const INPUT_W: f32 = 200.0;
const INPUT_PAD_X: f32 = 7.0;
const EYE_W: f32 = 20.0;
const CANCEL_W: f32 = 30.0;
const OK_W: f32 = 44.0;
const SUB_STRIP_H: f32 = 22.0;
const SUB_STRIP_GAP: f32 = 2.0;

pub(crate) fn build_polkit_dialog_surface(
    state: &PolkitUiState,
    hovered: PolkitHover,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<PolkitMsg>> {
    let ch = state.active.as_ref()?;
    let palette = env.palette;
    let fonts = env.fonts;
    let bar_width = env.viewport.bar_width;
    let ease = state.progress().clamp(0.0, 1.0);
    let queued = state.queue.len();

    let lock_w = if queued > 0 {
        LOCK_QUEUED_W
    } else {
        LOCK_PILL_W
    };
    let short_id = ch.short_identity();
    let id_w = ((short_id.chars().count() as f32) * 7.0 + 28.0)
        .clamp(62.0, 124.0)
        .floor();

    // 8 Powerline separators: left cap, lock->input, input->gap, gap->id, id/msg, msg/cancel, cancel/ok, right cap
    let fixed_w = 8.0 * SEP_WIDTH + lock_w + INPUT_W + id_w + CANCEL_W + OK_W;
    let max_total = (bar_width - 24.0).min(860.0).floor();
    let msg_w = (max_total - fixed_w).clamp(140.0, 420.0).floor();
    let total_w = (fixed_w + msg_w).floor();
    let origin_x = ((bar_width - total_w) * 0.5).max(0.0).floor();

    let sub_info = build_sub_strip_content(ch, palette);
    let full_h = if sub_info.is_some() {
        BAR_HEIGHT + SUB_STRIP_GAP + SUB_STRIP_H
    } else {
        BAR_HEIGHT
    };
    let animated_h = (full_h * ease).max(1.0);

    let multi_id = ch.request.identities.len() > 1;
    let id_hov = multi_id && hovered == PolkitHover::Identity;
    let det_hov = !ch.request.action_id.is_empty() && hovered == PolkitHover::DetailsToggle;
    let cancel_hov = hovered == PolkitHover::Cancel;
    let ok_hov = !ch.in_flight && hovered == PolkitHover::Submit;

    let id_bg = if id_hov {
        palette.surface0
    } else {
        palette.crust
    };
    let msg_bg = if ch.details_expanded || det_hov {
        palette.surface0
    } else {
        palette.crust
    };
    let cancel_bg = if cancel_hov {
        palette.surface0
    } else {
        palette.crust
    };
    let ok_bg = if ok_hov {
        palette.surface0
    } else {
        palette.crust
    };

    let lock_pill = build_lock_pill(ch, queued, lock_w, palette, fonts);
    let input_pill = build_input_pill(ch, hovered, palette, fonts);
    let id_pill = build_identity_pill(&short_id, id_w, multi_id, id_hov, id_bg, palette, fonts);
    let msg_pill = build_message_pill(
        ch,
        msg_w,
        det_hov,
        msg_bg,
        state.marquee_tick,
        palette,
        fonts,
    );
    let cancel_pill = build_cancel_pill(cancel_hov, cancel_bg, palette, fonts);
    let ok_pill = build_ok_pill(ch, ok_hov, ok_bg, palette, fonts);

    let main_strip = row()
        .key("pk-strip-row")
        .size((px(total_w), px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-pk-l",
            SepShape::SlashLInv,
            palette.crust,
            Color::TRANSPARENT,
        ))
        .child(lock_pill)
        .child(separator(
            "sep-pk-lock-r",
            SepShape::ArrowR,
            palette.crust,
            palette.mantle,
        ))
        .child(input_pill)
        .child(separator(
            "sep-pk-in-r",
            SepShape::ArrowR,
            palette.mantle,
            Color::TRANSPARENT,
        ))
        .child(separator(
            "sep-pk-meta-l",
            SepShape::SlashLInv,
            id_bg,
            Color::TRANSPARENT,
        ))
        .child(id_pill)
        .child(slanted_join(
            ("sep-pk-id-msg", 0),
            id_bg,
            msg_bg,
            if id_hov || ch.details_expanded {
                palette.accent
            } else {
                palette.surface1
            },
        ))
        .child(msg_pill)
        .child(slanted_join(
            ("sep-pk-msg-cancel", 1),
            msg_bg,
            cancel_bg,
            if cancel_hov {
                palette.red
            } else {
                palette.surface1
            },
        ))
        .child(cancel_pill)
        .child(slanted_join(
            ("sep-pk-cancel-ok", 2),
            cancel_bg,
            ok_bg,
            if ch.in_flight {
                palette.surface1
            } else {
                palette.accent
            },
        ))
        .child(ok_pill)
        .child(separator(
            "sep-pk-r",
            SepShape::SlashR,
            ok_bg,
            Color::TRANSPARENT,
        ));

    let stack_col = column()
        .key("pk-stack")
        .size((px(total_w), px(full_h)))
        .gap(px(SUB_STRIP_GAP))
        .child(main_strip)
        .maybe_child(sub_info.map(|(accent, fg, body)| {
            build_sub_strip(
                total_w,
                accent,
                fg,
                body,
                state.marquee_tick,
                palette,
                fonts,
            )
        }));

    let animated_strip = stack()
        .key("pk-strip-clip")
        .position(Position::absolute(px(origin_x), px(POPUP_TOP_MARGIN)))
        .size((px(total_w), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(stack_col);

    let backdrop = stack()
        .key("polkit-dialog-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(PolkitMsg::Cancel))
        .child(animated_strip);

    let surface = LayerSurface::floating("screen-polkit-dialog", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(Color::TRANSPARENT)
        .on_close(PolkitMsg::Cancel)
        .on_key(|ev| Some(PolkitMsg::Key(ev)))
        .on_ime(|ev| Some(PolkitMsg::Ime(ev)))
        .when(!ch.in_flight, |s| {
            let inner_w = input_inner_width(ch);
            let pan_x = (ch.cursor_x - (inner_w - 4.0)).max(0.0);
            let draw_x = (ch.cursor_x - pan_x).clamp(0.0, inner_w - 2.0);
            let cursor_rect = Bounds::new(
                px(origin_x + SEP_WIDTH + lock_w + SEP_WIDTH + INPUT_PAD_X + draw_x),
                px(POPUP_TOP_MARGIN + 4.0),
                px(2.0),
                px(16.0),
            );
            s.ime(
                ImeConfig::enabled()
                    .from_text_input(&ch.input)
                    .cursor_rect(cursor_rect),
            )
        });

    Some(surface.child(backdrop))
}

fn input_inner_width(ch: &PolkitChallenge) -> f32 {
    let eye_reserve = if ch.echo { 0.0 } else { EYE_W + 2.0 };
    (INPUT_W - INPUT_PAD_X * 2.0 - eye_reserve).max(40.0)
}

fn build_lock_pill(
    ch: &PolkitChallenge,
    queued: usize,
    width: f32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    let accent = if ch.error_message.is_some() {
        palette.red
    } else {
        palette.accent
    };
    let label = if queued > 0 {
        format!("\u{f023} +{queued}")
    } else {
        String::from("\u{f023}")
    };
    stack()
        .key("pk-lock-pill")
        .size((px(width), px(BAR_HEIGHT)))
        .fill(palette.crust)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(accent)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_input_pill(
    ch: &PolkitChallenge,
    hovered: PolkitHover,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    let inner_w = input_inner_width(ch);
    let display = ch.visible_text();
    let has_text = !display.is_empty();
    let pan_x = (ch.cursor_x - (inner_w - 4.0)).max(0.0);
    let cursor_draw_x = (ch.cursor_x - pan_x).clamp(0.0, inner_w - 2.0);
    let placeholder = if ch.in_flight {
        String::from("Verifying...")
    } else {
        format!("{}...", ch.prompt_label)
    };

    let text_el: Element<PolkitMsg> = if has_text {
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
        text(placeholder)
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
        .fill(if ch.in_flight {
            Color::TRANSPARENT
        } else if ch.error_message.is_some() {
            palette.red
        } else {
            palette.accent
        })
        .position(
            Position::relative_to_parent(pct(0.0), pct(50.0))
                .with_offset(px(cursor_draw_x), px(0.0)),
        )
        .anchor(ElementAnchor::CenterLeft);

    let field_clip = stack()
        .size((px(inner_w), px(BAR_HEIGHT)))
        .clip(true)
        .child(text_el)
        .child(cursor_el);

    row()
        .key("polkit-password-box")
        .size((px(INPUT_W), px(BAR_HEIGHT)))
        .fill(palette.mantle)
        .shadow(sina_ui::popup_shell::input_inset_shadow())
        .outline(if !ch.in_flight {
            Outline::new(
                px(1.0),
                if ch.error_message.is_some() {
                    palette.red.with_opacity(0.65)
                } else {
                    palette.accent.with_opacity(0.5)
                },
            )
            .offset(px(-1.0))
        } else {
            Outline::NONE
        })
        .transition_outline(sina_ui::popup_shell::focus_outline_transition())
        .padding((px(0.0), px(INPUT_PAD_X)))
        .gap(px(2.0))
        .align(Align::Center)
        .cursor(CursorShape::Text)
        .child(field_clip)
        .child_if(!ch.echo, || {
            let echo_hov = hovered == PolkitHover::ToggleEcho;
            stack()
                .key("polkit-toggle-echo")
                .size((px(EYE_W), px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(PolkitMsg::Hover(PolkitHover::ToggleEcho))
                .on_leave(PolkitMsg::Leave(PolkitHover::ToggleEcho))
                .on_click(PolkitMsg::ToggleEcho)
                .child(
                    text(if ch.show_password {
                        "\u{f070}"
                    } else {
                        "\u{f06e}"
                    })
                    .font(fonts.ui.clone())
                    .font_size(px(10.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if ch.show_password || echo_hov {
                        palette.accent
                    } else {
                        palette.overlay0
                    })
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
                )
        })
        .into()
}

fn build_identity_pill(
    short_id: &str,
    width: f32,
    multi_id: bool,
    hovered: bool,
    bg: Color,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    row()
        .key("polkit-identity-row")
        .size((px(width), px(BAR_HEIGHT)))
        .fill(bg)
        .padding((px(0.0), px(6.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .child(
            text("\u{f007}")
                .font(fonts.ui.clone())
                .font_size(px(10.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered || multi_id {
                    palette.accent
                } else {
                    palette.overlay0
                }),
        )
        .child(
            text(short_id.to_owned())
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .line_height(1.2)
                .color(palette.text)
                .ellipsis()
                .max_lines(1),
        )
        .when(multi_id, |p| {
            p.cursor(CursorShape::Pointer)
                .on_hover(PolkitMsg::Hover(PolkitHover::Identity))
                .on_leave(PolkitMsg::Leave(PolkitHover::Identity))
                .on_click(PolkitMsg::CycleIdentity)
        })
        .into()
}

fn build_message_pill(
    ch: &PolkitChallenge,
    width: f32,
    hovered: bool,
    bg: Color,
    marquee_tick: u32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    let raw_msg = if ch.request.message.trim().is_empty() {
        "Authentication required"
    } else {
        ch.request.message.as_str()
    };
    let text_budget_w = (width - 16.0).max(40.0);
    let max_cols = ((text_budget_w / 6.7).floor() as usize).max(8);
    let msg = marquee_slice(raw_msg, max_cols, marquee_tick);
    let has_details = !ch.request.action_id.is_empty();

    row()
        .key("polkit-details-toggle")
        .size((px(width), px(BAR_HEIGHT)))
        .fill(bg)
        .padding((px(0.0), px(8.0)))
        .align(Align::Center)
        .child(
            text(msg)
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .line_height(1.2)
                .color(if hovered || ch.details_expanded {
                    palette.text
                } else {
                    palette.subtext1
                })
                .max_lines(1),
        )
        .when(has_details, |p| {
            p.cursor(CursorShape::Pointer)
                .on_hover(PolkitMsg::Hover(PolkitHover::DetailsToggle))
                .on_leave(PolkitMsg::Leave(PolkitHover::DetailsToggle))
                .on_click(PolkitMsg::ToggleDetails)
        })
        .when(ch.details_expanded, |p| {
            p.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), palette.accent),
                Border::NONE,
            ))
        })
        .into()
}

fn build_cancel_pill(
    hovered: bool,
    bg: Color,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    stack()
        .key("polkit-cancel-btn")
        .size((px(CANCEL_W), px(BAR_HEIGHT)))
        .fill(bg)
        .cursor(CursorShape::Pointer)
        .on_hover(PolkitMsg::Hover(PolkitHover::Cancel))
        .on_leave(PolkitMsg::Leave(PolkitHover::Cancel))
        .on_click(PolkitMsg::Cancel)
        .child(
            text("\u{f00d}")
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered {
                    palette.red
                } else {
                    palette.subtext0
                })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_ok_pill(
    ch: &PolkitChallenge,
    hovered: bool,
    bg: Color,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    stack()
        .key("polkit-submit-btn")
        .size((px(OK_W), px(BAR_HEIGHT)))
        .fill(bg)
        .cursor(if ch.in_flight {
            CursorShape::Default
        } else {
            CursorShape::Pointer
        })
        .on_hover(PolkitMsg::Hover(PolkitHover::Submit))
        .on_leave(PolkitMsg::Leave(PolkitHover::Submit))
        .on_click(PolkitMsg::Submit)
        .child(
            text(if ch.in_flight { "..." } else { "OK" })
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.5))
                .line_height(1.2)
                .color(if ch.in_flight {
                    palette.overlay0
                } else if hovered {
                    palette.text
                } else {
                    palette.accent
                })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .when(!ch.in_flight, |s| {
            s.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), palette.accent),
                Border::NONE,
            ))
        })
        .into()
}

fn build_sub_strip_content(
    ch: &PolkitChallenge,
    palette: &ThemePalette,
) -> Option<(Color, Color, String)> {
    if let Some(ref err) = ch.error_message {
        return Some((palette.red, palette.red, err.clone()));
    }
    if let Some(ref info) = ch.info_message {
        return Some((palette.blue, palette.blue, info.clone()));
    }
    if ch.details_expanded && !ch.request.action_id.is_empty() {
        let mut parts = vec![ch.request.action_id.clone()];
        let mut keys: Vec<&String> = ch.request.details.keys().collect();
        keys.sort();
        for k in keys.into_iter().take(3) {
            if let Some(v) = ch.request.details.get(k) {
                let short_k = k.strip_prefix("polkit.").unwrap_or(k);
                parts.push(format!("{short_k}: {v}"));
            }
        }
        return Some((palette.accent, palette.subtext0, parts.join(" · ")));
    }
    None
}

fn build_sub_strip(
    total_w: f32,
    accent: Color,
    fg: Color,
    body: String,
    marquee_tick: u32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<PolkitMsg> {
    let body_w = (total_w - 2.0 * SEP_WIDTH).max(80.0);
    let max_cols = (((body_w - 20.0).max(40.0) / 6.4).floor() as usize).max(10);
    let display = marquee_slice(&body, max_cols, marquee_tick);
    row()
        .key("pk-sub-strip")
        .size((px(total_w), px(SUB_STRIP_H)))
        .align(Align::Center)
        .child(separator_sized(
            "sep-pk-sub-l",
            SepShape::SlashLInv,
            palette.crust,
            Color::TRANSPARENT,
            SUB_STRIP_H,
        ))
        .child(
            row()
                .size((px(body_w), px(SUB_STRIP_H)))
                .fill(palette.crust)
                .border_sides(BorderSides::per_side(
                    Border::NONE,
                    Border::NONE,
                    Border::new(px(1.5), accent),
                    Border::NONE,
                ))
                .padding((px(0.0), px(10.0)))
                .align(Align::Center)
                .child(
                    text(display)
                        .font(fonts.ui.clone())
                        .font_size(px(10.5))
                        .line_height(1.2)
                        .color(fg)
                        .max_lines(1),
                ),
        )
        .child(separator_sized(
            "sep-pk-sub-r",
            SepShape::SlashR,
            palette.crust,
            Color::TRANSPARENT,
            SUB_STRIP_H,
        ))
        .into()
}
