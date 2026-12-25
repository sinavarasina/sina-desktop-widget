//! Minimalist `24px` Powerline top-bar Force-Kill confirmation strip matching `drun_bar`.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, CRUST, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, RED, SEP_WIDTH, SUBTEXT1,
    SURFACE0, TEXT, font_ui, font_ui_semibold,
};
use crate::widgets::separators::{SepShape, separator, slanted_join};

const ICON_PILL_W: f32 = 28.0;
const APP_ICON_SIZE: f32 = 16.0;
const BTN_W: f32 = 48.0;

pub fn build_force_kill_dialog_surface(state: &State) -> Option<LayerSurface<Msg>> {
    let target = state.force_kill.target.as_ref()?;
    let ease = state.force_kill.progress().clamp(0.0, 1.0);
    let animated_h = (BAR_HEIGHT * ease).max(1.0);

    // 6 Powerline separators (left cap, 2 arrows, actions left cap, join, right cap)
    let chrome_w = 6.0 * SEP_WIDTH + ICON_PILL_W + 2.0 * BTN_W;
    let info_w = (state.bar_width - chrome_w - 32.0)
        .clamp(160.0, 340.0)
        .floor();
    let total_w = (chrome_w + info_w).floor();
    let origin_x = ((state.bar_width - total_w) * 0.5).max(0.0).floor();

    let confirm_sel = state.force_kill.selected_confirm;
    let cancel_hov = state.hovered == HoverTarget::ForceKillCancel;
    let confirm_hov = state.hovered == HoverTarget::ForceKillConfirm;

    let no_active = !confirm_sel || cancel_hov;
    let yes_active = confirm_sel || confirm_hov;
    let no_bg = if no_active { SURFACE0 } else { CRUST };
    let yes_bg = if yes_active { SURFACE0 } else { CRUST };

    let icon_pill = stack()
        .key("fk-icon-pill")
        .size((px(ICON_PILL_W), px(BAR_HEIGHT)))
        .fill(CRUST)
        .child(
            text("\u{f071}")
                .font(font_ui())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(RED)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        );

    let label = if target.title.eq_ignore_ascii_case(&target.class) || target.title.is_empty() {
        target.class.clone()
    } else {
        format!("{} · {}", target.class, target.title)
    };

    let info_pill = row()
        .key("fk-info-pill")
        .size((px(info_w), px(BAR_HEIGHT)))
        .fill(MANTLE)
        .padding((px(0.0), px(8.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .maybe_child(target.icon.map(|img| {
            image(img)
                .size((px(APP_ICON_SIZE), px(APP_ICON_SIZE)))
                .fit(ImageFit::Contain)
        }))
        .child(
            text(label)
                .font(font_ui_semibold())
                .font_size(px(11.5))
                .line_height(1.2)
                .color(TEXT)
                .ellipsis()
                .max_lines(1)
                .flex(1.0),
        )
        .child(
            text(format!("#{}", target.pid))
                .font(font_ui())
                .font_size(px(10.5))
                .line_height(1.2)
                .color(OVERLAY0),
        );

    let no_slot = build_action_slot(
        "fk-no",
        "No",
        !confirm_sel,
        no_active,
        no_bg,
        if no_active { TEXT } else { SUBTEXT1 },
        MAUVE,
        HoverTarget::ForceKillCancel,
        Msg::ForceKillCancel,
    );

    let yes_slot = build_action_slot(
        "fk-yes",
        "Yes",
        confirm_sel,
        yes_active,
        yes_bg,
        if yes_active { RED } else { SUBTEXT1 },
        RED,
        HoverTarget::ForceKillConfirm,
        Msg::ForceKillConfirm,
    );

    let join_stroke = if confirm_sel { RED } else { MAUVE };

    let strip = row()
        .key("fk-strip-row")
        .size((px(total_w), px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-fk-l",
            SepShape::SlashLInv,
            CRUST,
            Color::TRANSPARENT,
        ))
        .child(icon_pill)
        .child(separator("sep-fk-icon-r", SepShape::ArrowR, CRUST, MANTLE))
        .child(info_pill)
        .child(separator(
            "sep-fk-info-r",
            SepShape::ArrowR,
            MANTLE,
            Color::TRANSPARENT,
        ))
        .child(separator(
            "sep-fk-act-l",
            SepShape::SlashLInv,
            no_bg,
            Color::TRANSPARENT,
        ))
        .child(no_slot)
        .child(slanted_join(("sep-fk-join", 0), no_bg, yes_bg, join_stroke))
        .child(yes_slot)
        .child(separator(
            "sep-fk-r",
            SepShape::SlashR,
            yes_bg,
            Color::TRANSPARENT,
        ));

    let animated_strip = stack()
        .key("fk-strip-clip")
        .position(Position::absolute(
            px(origin_x),
            px(POPUP_TOP_MARGIN),
        ))
        .size((px(total_w), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(strip);

    let backdrop = stack()
        .key("force-kill-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::ForceKillCancel))
        .child(animated_strip);

    Some(
        LayerSurface::floating("screen-force-kill", Output::Primary)
            .layer(Layer::Overlay)
            .ignore_exclusive_zone()
            .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
            .size(state.viewport_size())
            .input_mode(InputMode::Full)
            .keyboard_interactivity(KeyboardInteractivity::Exclusive)
            .background(Color::TRANSPARENT)
            .on_close(Msg::ForceKillCancel)
            .on_key(|ev| Some(Msg::ForceKillKey(ev)))
            .child(backdrop),
    )
}

#[allow(clippy::too_many_arguments)]
fn build_action_slot(
    key: &'static str,
    label: &'static str,
    selected: bool,
    active: bool,
    bg: Color,
    fg: Color,
    accent: Color,
    hover: HoverTarget,
    on_click: Msg,
) -> Element<Msg> {
    stack()
        .key(key)
        .size((px(BTN_W), px(BAR_HEIGHT)))
        .fill(bg)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(hover))
        .on_leave(Msg::Leave(hover))
        .on_click(on_click)
        .child(
            text(label)
                .font(if active {
                    font_ui_semibold()
                } else {
                    font_ui()
                })
                .font_size(px(11.5))
                .line_height(1.2)
                .color(fg)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .when(selected, |s| {
            s.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), accent),
                Border::NONE,
            ))
        })
        .into()
}
