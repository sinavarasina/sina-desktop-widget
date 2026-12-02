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

pub fn build_force_kill_dialog_surface(state: &State) -> Option<Surface<Msg>> {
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

    let icon_pill = Group::new()
        .key("fk-icon-pill")
        .size(Size::new(ICON_PILL_W.logical_px(), BAR_HEIGHT.logical_px()))
        .child(Rect::new().size(Size::fill()).fill(CRUST))
        .child(
            Text::new("\u{f071}")
                .font(font_ui())
                .font_size(11.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(RED)
                .position(Position::relative_to_parent(
                    Percent::new(50.0),
                    Percent::new(50.0),
                ))
                .anchor(ElementAnchor::Center),
        );

    let label = if target.title.eq_ignore_ascii_case(&target.class) || target.title.is_empty() {
        target.class.clone()
    } else {
        format!("{} · {}", target.class, target.title)
    };

    let mut info_row = Row::new()
        .size(Size::fill())
        .padding(Edges::symmetric(0.logical_px(), 8.logical_px()))
        .gap(6.logical_px())
        .align(Align::Center);

    if let Some(img) = target.icon {
        info_row = info_row.child(
            Image::new(img)
                .size(Size::new(
                    APP_ICON_SIZE.logical_px(),
                    APP_ICON_SIZE.logical_px(),
                ))
                .fit(ImageFit::Contain),
        );
    }

    info_row = info_row
        .child(
            Text::new(label)
                .font(font_ui_semibold())
                .font_size(11.5.logical_px())
                .line_height(1.2)
                .color(TEXT)
                .ellipsis()
                .max_lines(1)
                .flex(1.0),
        )
        .child(
            Text::new(format!("#{}", target.pid))
                .font(font_ui())
                .font_size(10.5.logical_px())
                .line_height(1.2)
                .color(OVERLAY0),
        );

    let info_pill = Group::new()
        .key("fk-info-pill")
        .size(Size::new(info_w.logical_px(), BAR_HEIGHT.logical_px()))
        .child(Rect::new().size(Size::fill()).fill(MANTLE))
        .child(info_row);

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

    let strip = Row::new()
        .key("fk-strip-row")
        .size(Size::new(total_w.logical_px(), BAR_HEIGHT.logical_px()))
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

    let animated_strip = Clip::new(strip)
        .key("fk-strip-clip")
        .position(Position::absolute(
            origin_x.logical_px(),
            POPUP_TOP_MARGIN.logical_px(),
        ))
        .size(Size::new(total_w.logical_px(), animated_h.logical_px()))
        .on_pointer_down(|_| None);

    let backdrop = Group::new()
        .key("force-kill-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::ForceKillCancel))
        .child(animated_strip);

    Some(
        Surface::floating("screen-force-kill", Output::Primary)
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
    let mut slot = Group::new()
        .key(key)
        .size(Size::new(BTN_W.logical_px(), BAR_HEIGHT.logical_px()))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(hover))
        .on_leave(Msg::Leave(hover))
        .on_click(on_click)
        .child(Rect::new().size(Size::fill()).fill(bg))
        .child(
            Text::new(label)
                .font(if active {
                    font_ui_semibold()
                } else {
                    font_ui()
                })
                .font_size(11.5.logical_px())
                .line_height(1.2)
                .color(fg)
                .position(Position::relative_to_parent(
                    Percent::new(50.0),
                    Percent::new(50.0),
                ))
                .anchor(ElementAnchor::Center),
        );

    if selected {
        slot = slot.child(
            Rect::new()
                .size(Size::new(BTN_W.logical_px(), 1.5.logical_px()))
                .fill(accent)
                .position(Position::relative_to_parent(
                    Percent::new(0.0),
                    Percent::new(100.0),
                ))
                .anchor(ElementAnchor::BottomLeft),
        );
    }

    slot.into()
}
