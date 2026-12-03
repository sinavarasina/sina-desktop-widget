//! Notification icon element (image or fallback glyph), shared by the bar pill,
//! the incoming ticker, and the notification center cards.

use waywi::prelude::*;

use crate::app::state::Msg;
use crate::theme::{OVERLAY0, RED, font_ui};

pub fn build_notif_icon(asset: Option<ImageAsset>, dnd: bool, size: f32) -> Element<Msg> {
    if let Some(img) = asset {
        // `ImageFit::Cover` scales non-square icons beyond `size` on the longer axis; clip to
        // the exact square slot so wide/tall notification thumbnails never overflow siblings.
        stack()
            .size((size.logical_px(), size.logical_px()))
            .clip(true)
            .child(Image::new(img).size(Size::fill()).fit(ImageFit::Cover))
            .into()
    } else {
        let glyph_px = (size * 0.65).max(12.0);
        stack()
            .size((size.logical_px(), size.logical_px()))
            .child(
                Text::new(if dnd { "\u{f009b}" } else { "\u{f009a}" })
                    .font(font_ui())
                    .font_size(glyph_px.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if dnd { RED } else { OVERLAY0 })
                    .position(Position::relative_to_parent(50.percent(), 50.percent()))
                    .anchor(ElementAnchor::Center),
            )
            .into()
    }
}
