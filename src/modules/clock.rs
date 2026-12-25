//! Right-edge clock pill with hover-revealed Powerline menu button (quick status popup)
//! and middle-click calendar toggle.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, CLOCK_PAD_H, CRUST, MANTLE, MAUVE, SEP_WIDTH, SURFACE0, TEXT, font_ui,
    font_ui_bold,
};
use crate::widgets::separators::{SepShape, separator};

const MENU_BODY_W: f32 = 26.0;
const MENU_FULL_W: f32 = SEP_WIDTH + MENU_BODY_W;

/// Builds the Powerline separator + hover-revealed Clock Menu button + Clock pill.
pub fn build_clock_group(state: &State) -> Element<Msg> {
    let ease = state.clock_menu_anim.progress();
    let reveal_w = MENU_FULL_W * ease;

    let menu_hovered =
        state.hovered == HoverTarget::ClockMenu || state.quick_menu.is_popup_open();
    let menu_bg = if menu_hovered { SURFACE0 } else { MANTLE };
    let menu_icon_col = if state.quick_menu.is_popup_open() {
        MAUVE
    } else {
        TEXT
    };

    row()
        .key("mod-clock-group")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .apply(|group| {
            if reveal_w > 0.5 {
                let menu_body = stack()
                    .key("mod-clock-menu-body")
                    .size((px(MENU_BODY_W), px(BAR_HEIGHT)))
                    .fill(menu_bg)
                    .child(
                        text("\u{f0c9}")
                            .font(font_ui())
                            .font_size(px(11.0))
                            .bounds_mode(TextBoundsMode::Optical)
                            .color(menu_icon_col)
                            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                            .anchor(ElementAnchor::Center),
                    );

                let menu_pill = row()
                    .key("mod-clock-menu")
                    .size((px(MENU_FULL_W), px(BAR_HEIGHT)))
                    .align(Align::Center)
                    .cursor(CursorShape::Pointer)
                    .on_hover(Msg::Hover(HoverTarget::ClockMenu))
                    .on_leave(Msg::Leave(HoverTarget::ClockMenu))
                    .on_click(Msg::ClockMenuClick)
                    .child(separator(
                        "sep-clock-menu-l",
                        SepShape::ArrowL,
                        menu_bg,
                        Color::TRANSPARENT,
                    ))
                    .child(menu_body);

                let clipped_menu = stack()
                    .key("mod-clock-menu-clip")
                    .size((px(reveal_w), px(BAR_HEIGHT)))
                    .clip(true)
                    .child(menu_pill);

                group.child(clipped_menu).child(separator(
                    "sep-r-4",
                    SepShape::ArrowL,
                    CRUST,
                    menu_bg,
                ))
            } else {
                group.child(separator(
                    "sep-r-4",
                    SepShape::ArrowL,
                    CRUST,
                    Color::TRANSPARENT,
                ))
            }
        })
        .child(build_clock(state))
        .into()
}

pub fn build_clock(state: &State) -> Element<Msg> {
    let clock_label = state.clock_display();
    row()
        .key("mod-clock")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(CRUST)
        .padding((px(0.0), px(CLOCK_PAD_H)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::Clock))
        .on_leave(Msg::Leave(HoverTarget::Clock))
        .on_pointer_down(|ev| Some(Msg::ClockPointerDown(ev)))
        .on_scroll(|sc| Some(Msg::ClockScroll(sc)))
        .child(
            text(clock_label)
                .font(font_ui_bold())
                .font_size(px(12.0))
                .line_height(1.15)
                .color(TEXT),
        )
        .into()
}
