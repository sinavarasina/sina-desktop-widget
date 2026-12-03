//! Incoming notification right-to-left scrolling bar ticker (transparent background).

use waywi::prelude::*;

use crate::app::notifications::IncomingTicker;
use crate::app::state::Msg;
use crate::theme::{BAR_HEIGHT, NOTIF_ICON_SIZE, SURFACE0, TEXT, font_ui};
use crate::widgets::notification_icon::build_notif_icon;
use crate::widgets::separators::{SepShape, separator};

pub fn build_incoming_ticker(ticker: &IncomingTicker, ticker_width: f32) -> Element<Msg> {
    let text_pos = Position::relative_to_parent(0.percent(), 50.percent())
        .with_offset(ticker.offset_x.logical_px(), 0.logical_px());

    let scrolling_clip = stack()
        .size((ticker_width.logical_px(), BAR_HEIGHT.logical_px()))
        .clip(true)
        .child(
            Text::new(ticker.text.clone())
                .font(font_ui())
                .font_size(11.logical_px())
                .line_height(1.15)
                .color(TEXT)
                .position(text_pos)
                .anchor(ElementAnchor::CenterLeft),
        );

    let body = row()
        .key(("notif-ticker", ticker.id))
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .padding((0.logical_px(), 6.logical_px()))
        .gap(6.logical_px())
        .align(Align::Center)
        .child(build_notif_icon(ticker.icon, false, NOTIF_ICON_SIZE))
        .child(scrolling_clip);

    row()
        .key("notif-ticker-wrap")
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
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
