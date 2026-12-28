//! Notification center header bar (count, 3-state mode toggle, Clear All).

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use waywi::prelude::*;

use crate::storage::NotificationMode;
use crate::store::NotificationStore;
use crate::{NotifCenterHover, NotificationsMsg};

pub const HEADER_HEIGHT: f32 = 34.0;

pub(crate) fn build_header(
    store: &NotificationStore,
    center_hover: NotifCenterHover,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<NotificationsMsg> {
    let dnd_bg = if center_hover == NotifCenterHover::DndButton {
        palette.surface0
    } else {
        palette.mantle
    };
    let clear_bg = if center_hover == NotifCenterHover::ClearButton {
        palette.surface0
    } else {
        palette.mantle
    };

    let mode = store.mode;
    let mode_col = match mode {
        NotificationMode::Normal => palette.subtext1,
        NotificationMode::Silent => palette.peach,
        NotificationMode::Dnd => palette.red,
    };

    let dnd_btn = row()
        .key("notif-center-dnd")
        .size(Size::auto())
        .fill(dnd_bg)
        .border(px(1.0), palette.surface0)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(3.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(NotificationsMsg::CenterHover(NotifCenterHover::DndButton))
        .on_leave(NotificationsMsg::CenterLeave(NotifCenterHover::DndButton))
        .on_click(NotificationsMsg::CycleMode)
        .child(
            text(format!("{} {}", mode.icon(), mode.label()))
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .color(mode_col),
        );

    let clear_btn = row()
        .key("notif-center-clear")
        .size(Size::auto())
        .fill(clear_bg)
        .border(px(1.0), palette.surface0)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(3.0), px(8.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(NotificationsMsg::CenterHover(NotifCenterHover::ClearButton))
        .on_leave(NotificationsMsg::CenterLeave(NotifCenterHover::ClearButton))
        .on_click(NotificationsMsg::ClearAll)
        .child(
            text("Clear")
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .color(palette.subtext1),
        );

    row()
        .size((Length::Fill, px(HEADER_HEIGHT)))
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            text(format!("Notifications ({})", store.total_count))
                .font(fonts.ui_bold.clone())
                .font_size(px(12.0))
                .color(palette.accent),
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
