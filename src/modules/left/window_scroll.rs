//! Active window title scroller module.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{BAR_HEIGHT, CRUST, SUBTEXT1, WINDOW_PAD_H, font_window_scroll};

pub fn build_window_scroll(state: &State) -> Element<Msg> {
    row()
        .key("window-scroll")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(CRUST)
        .padding((px(0.0), px(WINDOW_PAD_H)))
        .align(Align::Center)
        .on_hover(Msg::Hover(HoverTarget::WindowScroll))
        .on_leave(Msg::Leave(HoverTarget::WindowScroll))
        .child(
            text(
                state
                    .scroller
                    .visible_text_limited(state.layout().max_window_chars),
            )
            .font(font_window_scroll())
            .font_size(px(12.0))
            .line_height(1.15)
            .color(SUBTEXT1),
        )
        .into()
}
