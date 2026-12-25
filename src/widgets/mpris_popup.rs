//! Minimalist MPRIS Control + Seek Bar floating overlay popup.

mod controls;
mod seek;

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{BAR_HEIGHT, MPRIS_POPUP_WIDTH, NOTIF_CENTER_TOP_MARGIN};

use controls::build_control_box;
use seek::build_seek_box;

const POPUP_FULL_HEIGHT: f32 = 114.0;

pub fn build_mpris_popup_surface(state: &State) -> LayerSurface<Msg> {
    let ease = state.mpris.popup_progress();

    let fallback_left = {
        let right_margin = HoverTarget::TrayItem(state.tray_items.len().saturating_sub(1))
            .right_margin_hint(state.clock_alt, state.tray_items.len())
            + 210.0;
        (state.bar_width - right_margin).max(8.0)
    };
    let raw_left = if state.mpris.popup_left_x > 0.0 {
        state.mpris.popup_left_x
    } else {
        fallback_left
    };
    let left_x = raw_left.clamp(8.0, (state.bar_width - MPRIS_POPUP_WIDTH - 8.0).max(8.0));
    let animated_y = (BAR_HEIGHT - 8.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);
    let animated_h = (POPUP_FULL_HEIGHT * ease).max(1.0);

    let popup_col = column()
        .size((px(MPRIS_POPUP_WIDTH), px(POPUP_FULL_HEIGHT)))
        .gap(px(6.0))
        .child(build_control_box(state))
        .child(build_seek_box(state));

    let animated_popup = stack()
        .key("mpris-popup-column")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(MPRIS_POPUP_WIDTH), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(popup_col);

    let backdrop = stack()
        .key("mpris-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseMprisPopup))
        .child(animated_popup)
        .child_if(state.active_drag.is_some(), || {
            container()
                .key("mpris-slider-drag-capture")
                .size(Size::fill())
                .cursor(CursorShape::Grabbing)
                .on_pointer_move(|ev| Some(Msg::SliderDragMove(ev)))
                .on_pointer_up(|ev| Some(Msg::SliderDragEnd(ev)))
        });

    LayerSurface::floating("bar-mpris-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseMprisPopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(Msg::CloseMprisPopup))
        .child(backdrop)
}
