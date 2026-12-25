//! Gentoo launcher logo button on the far left of the bar.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, CRUST, LOGO_MIN_WIDTH, LOGO_PAD_LEFT, LOGO_PAD_RIGHT, MAUVE, font_ui,
};

pub fn build_logo(state: &State) -> Element<Msg> {
    let img: Element<Msg> = if let Some(asset) = state.logo_asset {
        image(asset)
            .size((px(LOGO_MIN_WIDTH), px(18.0)))
            .fit(ImageFit::Contain)
            .into()
    } else {
        text("\u{f30d}")
            .font(font_ui())
            .font_size(px(14.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(MAUVE)
            .into()
    };

    row()
        .key("custom-logo")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(CRUST)
        .padding(Edges::new(
            px(0.0),
            px(LOGO_PAD_RIGHT),
            px(0.0),
            px(LOGO_PAD_LEFT),
        ))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::Logo))
        .on_leave(Msg::Leave(HoverTarget::Logo))
        .on_pointer_down(|ev| (ev.button == Some(MouseButton::Left)).then_some(Msg::ToggleDrun))
        .child(img)
        .into()
}
