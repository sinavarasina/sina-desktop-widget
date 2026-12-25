//! Interactive MPRIS seek bar box (`mm:ss` + progress track + `mm:ss`).

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    CRUST, MAUVE, MPRIS_POPUP_WIDTH, MPRIS_SEEK_TRACK_WIDTH, OVERLAY0, SUBTEXT1, SURFACE0,
    SURFACE1, font_ui_semibold,
};

pub fn build_seek_box(state: &State) -> Element<Msg> {
    let player = state.mpris.active_player();
    let pos_us = player.and_then(|p| p.position_us).unwrap_or(0).max(0);
    let len_us = player.and_then(|p| p.length_us).unwrap_or(0).max(0);
    let ratio = if len_us > 0 {
        ((pos_us as f64) / (len_us as f64)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let fill_w = (MPRIS_SEEK_TRACK_WIDTH * ratio).max(0.0);

    let track = stack()
        .key("mpris-seek-track")
        .size((px(MPRIS_SEEK_TRACK_WIDTH), px(6.0)))
        .fill(SURFACE0)
        .cursor(CursorShape::EwResize)
        .on_hover(Msg::Hover(HoverTarget::MprisSeek))
        .on_leave(Msg::Leave(HoverTarget::MprisSeek))
        .on_pointer_down(|ev| Some(Msg::MprisSeekClick(ev)))
        .on_scroll(|sc| Some(Msg::MprisBarScroll(sc)))
        .child(container().size((px(fill_w), px(6.0))).fill(MAUVE));

    row()
        .key("mpris-seek-box")
        .size((px(MPRIS_POPUP_WIDTH), px(26.0)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .on_scroll(|sc| Some(Msg::MprisBarScroll(sc)))
        .child(
            text(format_mm_ss(pos_us))
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(SUBTEXT1),
        )
        .child(track)
        .child(
            text(format_mm_ss(len_us))
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(OVERLAY0),
        )
        .into()
}

fn format_mm_ss(us: i64) -> String {
    let total_secs = (us.max(0) / 1_000_000) as u64;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
