//! Minimalist `24px` Powerline top-bar PolicyKit1 authentication strip matching `drun_bar`.

use waywi::prelude::*;

use crate::app::polkit::PolkitChallenge;
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, BLUE, CRUST, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, RED, SEP_WIDTH, SUBTEXT0,
    SUBTEXT1, SURFACE0, SURFACE1, TEXT, font_ui, font_ui_semibold,
};
use crate::widgets::separators::{SepShape, separator, separator_sized, slanted_join};
use crate::widgets::text::marquee_slice;

const LOCK_PILL_W: f32 = 28.0;
const LOCK_QUEUED_W: f32 = 44.0;
const INPUT_W: f32 = 200.0;
const INPUT_PAD_X: f32 = 7.0;
const EYE_W: f32 = 20.0;
const CANCEL_W: f32 = 30.0;
const OK_W: f32 = 44.0;
const SUB_STRIP_H: f32 = 22.0;
const SUB_STRIP_GAP: f32 = 2.0;

pub fn build_polkit_dialog_surface(state: &State) -> Option<LayerSurface<Msg>> {
    let ch = state.polkit.active.as_ref()?;
    let ease = state.polkit.progress().clamp(0.0, 1.0);
    let queued = state.polkit.queue.len();

    let lock_w = if queued > 0 { LOCK_QUEUED_W } else { LOCK_PILL_W };
    let short_id = ch.short_identity();
    let id_w = ((short_id.chars().count() as f32) * 7.0 + 28.0)
        .clamp(62.0, 124.0)
        .floor();

    // 8 Powerline separators: left cap, lock->input, input->gap, gap->id, id/msg, msg/cancel, cancel/ok, right cap
    let fixed_w = 8.0 * SEP_WIDTH + lock_w + INPUT_W + id_w + CANCEL_W + OK_W;
    let max_total = (state.bar_width - 24.0).min(860.0).floor();
    let msg_w = (max_total - fixed_w).clamp(140.0, 420.0).floor();
    let total_w = (fixed_w + msg_w).floor();
    let origin_x = ((state.bar_width - total_w) * 0.5).max(0.0).floor();

    let sub_info = build_sub_strip_content(ch);
    let full_h = if sub_info.is_some() {
        BAR_HEIGHT + SUB_STRIP_GAP + SUB_STRIP_H
    } else {
        BAR_HEIGHT
    };
    let animated_h = (full_h * ease).max(1.0);

    let multi_id = ch.request.identities.len() > 1;
    let id_hov = multi_id && state.hovered == HoverTarget::PolkitIdentity;
    let det_hov =
        !ch.request.action_id.is_empty() && state.hovered == HoverTarget::PolkitDetailsToggle;
    let cancel_hov = state.hovered == HoverTarget::PolkitCancel;
    let ok_hov = !ch.in_flight && state.hovered == HoverTarget::PolkitSubmit;

    let id_bg = if id_hov { SURFACE0 } else { CRUST };
    let msg_bg = if ch.details_expanded || det_hov {
        SURFACE0
    } else {
        CRUST
    };
    let cancel_bg = if cancel_hov { SURFACE0 } else { CRUST };
    let ok_bg = if ok_hov { SURFACE0 } else { CRUST };

    let lock_pill = build_lock_pill(ch, queued, lock_w);
    let input_pill = build_input_pill(state, ch);
    let id_pill = build_identity_pill(&short_id, id_w, multi_id, id_hov, id_bg);
    let msg_pill = build_message_pill(ch, msg_w, det_hov, msg_bg, state.polkit.marquee_tick);
    let cancel_pill = build_cancel_pill(cancel_hov, cancel_bg);
    let ok_pill = build_ok_pill(ch, ok_hov, ok_bg);

    let main_strip = row()
        .key("pk-strip-row")
        .size((px(total_w), px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-pk-l",
            SepShape::SlashLInv,
            CRUST,
            Color::TRANSPARENT,
        ))
        .child(lock_pill)
        .child(separator("sep-pk-lock-r", SepShape::ArrowR, CRUST, MANTLE))
        .child(input_pill)
        .child(separator(
            "sep-pk-in-r",
            SepShape::ArrowR,
            MANTLE,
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
                MAUVE
            } else {
                SURFACE1
            },
        ))
        .child(msg_pill)
        .child(slanted_join(
            ("sep-pk-msg-cancel", 1),
            msg_bg,
            cancel_bg,
            if cancel_hov { RED } else { SURFACE1 },
        ))
        .child(cancel_pill)
        .child(slanted_join(
            ("sep-pk-cancel-ok", 2),
            cancel_bg,
            ok_bg,
            if ch.in_flight { SURFACE1 } else { MAUVE },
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
        .maybe_child(sub_info.map(|(accent, body)| {
            build_sub_strip(total_w, accent, body, state.polkit.marquee_tick)
        }));

    let animated_strip = stack()
        .key("pk-strip-clip")
        .position(Position::absolute(
            px(origin_x),
            px(POPUP_TOP_MARGIN),
        ))
        .size((px(total_w), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(stack_col);

    let backdrop = stack()
        .key("polkit-dialog-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::PolkitCancel))
        .child(animated_strip);

    let surface = LayerSurface::floating("screen-polkit-dialog", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(Color::TRANSPARENT)
        .on_close(Msg::PolkitCancel)
        .on_key(|ev| Some(Msg::PolkitKey(ev)))
        .on_ime(|ev| Some(Msg::PolkitIme(ev)))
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

fn build_lock_pill(ch: &PolkitChallenge, queued: usize, width: f32) -> Element<Msg> {
    let accent = if ch.error_message.is_some() {
        RED
    } else {
        MAUVE
    };
    let label = if queued > 0 {
        format!("\u{f023} +{queued}")
    } else {
        String::from("\u{f023}")
    };
    stack()
        .key("pk-lock-pill")
        .size((px(width), px(BAR_HEIGHT)))
        .fill(CRUST)
        .child(
            text(label)
                .font(font_ui_semibold())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(accent)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_input_pill(state: &State, ch: &PolkitChallenge) -> Element<Msg> {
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
        text(placeholder)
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
        .fill(if ch.in_flight {
            Color::TRANSPARENT
        } else if ch.error_message.is_some() {
            RED
        } else {
            MAUVE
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
        .fill(MANTLE)
        .padding((px(0.0), px(INPUT_PAD_X)))
        .gap(px(2.0))
        .align(Align::Center)
        .cursor(CursorShape::Text)
        .child(field_clip)
        .child_if(!ch.echo, || {
            let echo_hov = state.hovered == HoverTarget::PolkitToggleEcho;
            stack()
                .key("polkit-toggle-echo")
                .size((px(EYE_W), px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::PolkitToggleEcho))
                .on_leave(Msg::Leave(HoverTarget::PolkitToggleEcho))
                .on_click(Msg::PolkitToggleEcho)
                .child(
                    text(if ch.show_password {
                        "\u{f070}"
                    } else {
                        "\u{f06e}"
                    })
                    .font(font_ui())
                    .font_size(px(10.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if ch.show_password || echo_hov {
                        MAUVE
                    } else {
                        OVERLAY0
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
) -> Element<Msg> {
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
                .font(font_ui())
                .font_size(px(10.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered || multi_id { MAUVE } else { OVERLAY0 }),
        )
        .child(
            text(short_id.to_owned())
                .font(font_ui_semibold())
                .font_size(px(11.0))
                .line_height(1.2)
                .color(TEXT)
                .ellipsis()
                .max_lines(1),
        )
        .when(multi_id, |p| {
            p.cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::PolkitIdentity))
                .on_leave(Msg::Leave(HoverTarget::PolkitIdentity))
                .on_click(Msg::PolkitCycleIdentity)
        })
        .into()
}

fn build_message_pill(
    ch: &PolkitChallenge,
    width: f32,
    hovered: bool,
    bg: Color,
    marquee_tick: u32,
) -> Element<Msg> {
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
                .font(font_ui())
                .font_size(px(11.0))
                .line_height(1.2)
                .color(if hovered || ch.details_expanded {
                    TEXT
                } else {
                    SUBTEXT1
                })
                .max_lines(1),
        )
        .when(has_details, |p| {
            p.cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::PolkitDetailsToggle))
                .on_leave(Msg::Leave(HoverTarget::PolkitDetailsToggle))
                .on_click(Msg::PolkitToggleDetails)
        })
        .when(ch.details_expanded, |p| {
            p.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), MAUVE),
                Border::NONE,
            ))
        })
        .into()
}

fn build_cancel_pill(hovered: bool, bg: Color) -> Element<Msg> {
    stack()
        .key("polkit-cancel-btn")
        .size((px(CANCEL_W), px(BAR_HEIGHT)))
        .fill(bg)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::PolkitCancel))
        .on_leave(Msg::Leave(HoverTarget::PolkitCancel))
        .on_click(Msg::PolkitCancel)
        .child(
            text("\u{f00d}")
                .font(font_ui())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered { RED } else { SUBTEXT0 })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_ok_pill(ch: &PolkitChallenge, hovered: bool, bg: Color) -> Element<Msg> {
    stack()
        .key("polkit-submit-btn")
        .size((px(OK_W), px(BAR_HEIGHT)))
        .fill(bg)
        .cursor(if ch.in_flight {
            CursorShape::Default
        } else {
            CursorShape::Pointer
        })
        .on_hover(Msg::Hover(HoverTarget::PolkitSubmit))
        .on_leave(Msg::Leave(HoverTarget::PolkitSubmit))
        .on_click(Msg::PolkitSubmit)
        .child(
            text(if ch.in_flight { "..." } else { "OK" })
                .font(font_ui_semibold())
                .font_size(px(11.5))
                .line_height(1.2)
                .color(if ch.in_flight {
                    OVERLAY0
                } else if hovered {
                    TEXT
                } else {
                    MAUVE
                })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .when(!ch.in_flight, |s| {
            s.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), MAUVE),
                Border::NONE,
            ))
        })
        .into()
}

fn build_sub_strip_content(ch: &PolkitChallenge) -> Option<(Color, String)> {
    if let Some(ref err) = ch.error_message {
        return Some((RED, err.clone()));
    }
    if let Some(ref info) = ch.info_message {
        return Some((BLUE, info.clone()));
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
        return Some((MAUVE, parts.join(" · ")));
    }
    None
}

fn build_sub_strip(total_w: f32, accent: Color, body: String, marquee_tick: u32) -> Element<Msg> {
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
            CRUST,
            Color::TRANSPARENT,
            SUB_STRIP_H,
        ))
        .child(
            row()
                .size((px(body_w), px(SUB_STRIP_H)))
                .fill(CRUST)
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
                        .font(font_ui())
                        .font_size(px(10.5))
                        .line_height(1.2)
                        .color(if accent == RED {
                            RED
                        } else if accent == BLUE {
                            BLUE
                        } else {
                            SUBTEXT0
                        })
                        .max_lines(1),
                ),
        )
        .child(separator_sized(
            "sep-pk-sub-r",
            SepShape::SlashR,
            CRUST,
            Color::TRANSPARENT,
            SUB_STRIP_H,
        ))
        .into()
}
