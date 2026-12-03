//! Active window title scroller module.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{BAR_HEIGHT, CRUST, SUBTEXT1, WINDOW_PAD_H, font_window_scroll};

pub fn build_window_scroll(state: &State) -> Element<Msg> {
    row()
        .key("window-scroll")
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .fill(CRUST)
        .padding((0.logical_px(), WINDOW_PAD_H.logical_px()))
        .align(Align::Center)
        .on_hover(Msg::Hover(HoverTarget::WindowScroll))
        .on_leave(Msg::Leave(HoverTarget::WindowScroll))
        .child(
            Text::new(
                state
                    .scroller
                    .visible_text_limited(state.layout().max_window_chars),
            )
            .font(font_window_scroll())
            .font_size(12.logical_px())
            .line_height(1.15)
            .color(SUBTEXT1),
        )
        .into()
}
