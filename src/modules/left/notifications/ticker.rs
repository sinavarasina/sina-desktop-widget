//! Incoming notification right-to-left scrolling bar ticker (transparent background).

use waywi::prelude::*;

use crate::app::notifications::IncomingTicker;
use crate::app::state::Msg;
use crate::theme::{BAR_HEIGHT, NOTIF_ICON_SIZE, SURFACE0, TEXT, font_ui};
use crate::widgets::notification_icon::build_notif_icon;
use crate::widgets::separators::{SepShape, separator};

pub fn build_incoming_ticker(ticker: &IncomingTicker, ticker_width: f32) -> Element<Msg> {
    let text_pos = Position::relative_to_parent(pct(0.0), pct(50.0))
        .with_offset(px(ticker.offset_x), px(0.0));

    let scrolling_clip = stack()
        .size((px(ticker_width), px(BAR_HEIGHT)))
        .clip(true)
        .child(
            text(ticker.text.clone())
                .font(font_ui())
                .font_size(px(11.0))
                .line_height(1.15)
                .color(TEXT)
                .position(text_pos)
                .anchor(ElementAnchor::CenterLeft),
        );

    let body = row()
        .key(("notif-ticker", ticker.id))
        .size((Length::Auto, px(BAR_HEIGHT)))
        .padding((px(0.0), px(6.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(build_notif_icon(ticker.icon, false, NOTIF_ICON_SIZE))
        .child(scrolling_clip);

    row()
        .key("notif-ticker-wrap")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(body)
        .child(separator(
            "sep-ticker-r",
            SepShape::SlashRThin,
            SURFACE0,
            Color::TRANSPARENT,
        ))
        .into()
}
