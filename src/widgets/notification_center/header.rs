//! Notification center header bar (count, DND toggle, Clear All).

use waywi::prelude::*;

use crate::app::notifications::NotificationMode;
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{MANTLE, MAUVE, PEACH, RED, SUBTEXT1, SURFACE0, font_ui_bold, font_ui_semibold};

pub const HEADER_HEIGHT: f32 = 34.0;

pub fn build_header(state: &State) -> Element<Msg> {
    let dnd_bg = if state.hovered == HoverTarget::NotifCenterDnd {
        SURFACE0
    } else {
        MANTLE
    };
    let clear_bg = if state.hovered == HoverTarget::NotifCenterClear {
        SURFACE0
    } else {
        MANTLE
    };

    let mode = state.notifications.mode;
    let mode_col = match mode {
        NotificationMode::Normal => SUBTEXT1,
        NotificationMode::Silent => PEACH,
        NotificationMode::Dnd => RED,
    };

    let dnd_btn = row()
        .key("notif-center-dnd")
        .size(Size::auto())
        .fill(dnd_bg)
        .border(px(1.0), SURFACE0)
        .padding((px(3.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::NotifCenterDnd))
        .on_leave(Msg::Leave(HoverTarget::NotifCenterDnd))
        .on_click(Msg::NotifCycleMode)
        .child(
            text(format!("{} {}", mode.icon(), mode.label()))
                .font(font_ui_semibold())
                .font_size(px(11.0))
                .color(mode_col),
        );

    let clear_btn = row()
        .key("notif-center-clear")
        .size(Size::auto())
        .fill(clear_bg)
        .border(px(1.0), SURFACE0)
        .padding((px(3.0), px(8.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::NotifCenterClear))
        .on_leave(Msg::Leave(HoverTarget::NotifCenterClear))
        .on_click(Msg::NotifCenterClearAll)
        .child(
            text("Clear")
                .font(font_ui_semibold())
                .font_size(px(11.0))
                .color(SUBTEXT1),
        );

    row()
        .size((Length::Fill, px(HEADER_HEIGHT)))
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            text(format!(
                "Notifications ({})",
                state.notifications.total_count
            ))
            .font(font_ui_bold())
            .font_size(px(12.0))
            .color(MAUVE),
        )
        .child(
            row()
                .size(Size::auto())
                .gap(px(6.0))
                .align(Align::Center)
                .child(dnd_btn)
                .child(clear_btn),
        )
        .into()
}
