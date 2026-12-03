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

    let mut group = row()
        .key("mod-clock-group")
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .align(Align::Center);

    if reveal_w > 0.5 {
        let menu_body = stack()
            .key("mod-clock-menu-body")
            .size((MENU_BODY_W.logical_px(), BAR_HEIGHT.logical_px()))
            .fill(menu_bg)
            .child(
                Text::new("\u{f0c9}")
                    .font(font_ui())
                    .font_size(11.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(menu_icon_col)
                    .position(Position::relative_to_parent(50.percent(), 50.percent()))
                    .anchor(ElementAnchor::Center),
            );

        let menu_pill = row()
            .key("mod-clock-menu")
            .size((MENU_FULL_W.logical_px(), BAR_HEIGHT.logical_px()))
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
            .size((reveal_w.logical_px(), BAR_HEIGHT.logical_px()))
            .clip(true)
            .child(menu_pill);

        group = group.child(clipped_menu).child(separator(
            "sep-r-4",
            SepShape::ArrowL,
            CRUST,
            menu_bg,
        ));
    } else {
        group = group.child(separator(
            "sep-r-4",
            SepShape::ArrowL,
            CRUST,
            Color::TRANSPARENT,
        ));
    }

    group.child(build_clock(state)).into()
}

pub fn build_clock(state: &State) -> Element<Msg> {
    let text = state.clock_display();
    row()
        .key("mod-clock")
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .fill(CRUST)
        .padding((0.logical_px(), CLOCK_PAD_H.logical_px()))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::Clock))
        .on_leave(Msg::Leave(HoverTarget::Clock))
        .on_pointer_down(|ev| Some(Msg::ClockPointerDown(ev)))
        .on_scroll(|sc| Some(Msg::ClockScroll(sc)))
        .child(
            Text::new(text)
                .font(font_ui_bold())
                .font_size(12.logical_px())
                .line_height(1.15)
                .color(TEXT),
        )
        .into()
}
