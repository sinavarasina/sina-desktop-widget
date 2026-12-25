//! Incoming notification right-to-left scrolling bar ticker state and view.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, NOTIF_ICON_SIZE, NOTIF_TICKER_WIDTH};
use waywi::prelude::*;

use crate::icons::build_notif_icon;

const TICKER_SPEED_PX: f32 = 2.6;

#[derive(Debug, Clone)]
pub struct IncomingTicker {
    pub id: u32,
    pub text: String,
    pub icon: Option<ImageAsset>,
    pub offset_x: f32,
    pub min_offset_x: f32,
}

impl IncomingTicker {
    #[must_use]
    pub fn from_notification(summary: &str, body: &str, icon: Option<ImageAsset>, id: u32) -> Self {
        let clean_summary = summary.trim().replace('\n', " ");
        let clean_body = body.trim().replace('\n', " ");
        let text = if clean_body.is_empty() {
            clean_summary
        } else if clean_summary.is_empty() {
            clean_body
        } else {
            format!("{clean_summary} - {clean_body}")
        };
        let approx_px = (text.chars().count() as f32) * 7.2 + 24.0;
        Self {
            id,
            text,
            icon,
            offset_x: NOTIF_TICKER_WIDTH,
            min_offset_x: -approx_px,
        }
    }

    /// Advances the right-to-left scroll by one frame; returns `false` when finished.
    pub fn step(&mut self) -> bool {
        self.offset_x -= TICKER_SPEED_PX;
        self.offset_x > self.min_offset_x
    }
}

pub(crate) fn build_incoming_ticker<M: 'static>(
    ticker: &IncomingTicker,
    ticker_width: f32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<M> {
    let text_pos =
        Position::relative_to_parent(pct(0.0), pct(50.0)).with_offset(px(ticker.offset_x), px(0.0));

    let scrolling_clip = stack()
        .size((px(ticker_width), px(BAR_HEIGHT)))
        .clip(true)
        .child(
            text(ticker.text.clone())
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .line_height(1.15)
                .color(palette.text)
                .position(text_pos)
                .anchor(ElementAnchor::CenterLeft),
        );

    let body = row()
        .key(("notif-ticker", ticker.id))
        .size((Length::Auto, px(BAR_HEIGHT)))
        .padding((px(0.0), px(6.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(build_notif_icon(
            ticker.icon,
            false,
            NOTIF_ICON_SIZE,
            palette,
            fonts,
        ))
        .child(scrolling_clip);

    row()
        .key("notif-ticker-wrap")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(body)
        .child(separator(
            "sep-ticker-r",
            SepShape::SlashRThin,
            palette.surface0,
            Color::TRANSPARENT,
        ))
        .into()
}
