//! Left-bar notification pill (circular icons + X+ count + DND) and incoming ticker.

mod ticker;

use waywi::prelude::*;

use crate::app::notifications::NotificationMode;
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, MANTLE, MAUVE, NOTIF_ICON_SIZE, PEACH, RED, SUBTEXT1, SURFACE0, font_ui,
    font_ui_semibold,
};
use crate::widgets::notification_icon::build_notif_icon;
use crate::widgets::separators::{SepShape, separator};

use ticker::build_incoming_ticker;

pub fn build_notification_segment(state: &State) -> Element<Msg> {
    let layout = state.layout();
    let pill_bg = if state.hovered == HoverTarget::Notifications {
        SURFACE0
    } else {
        MANTLE
    };

    let mut pill = row()
        .key("notifications-pill")
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .fill(pill_bg)
        .padding((0.logical_px(), 6.logical_px()))
        .gap(4.logical_px())
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::Notifications))
        .on_leave(Msg::Leave(HoverTarget::Notifications))
        .on_pointer_down(|ev| Some(Msg::NotifBarPointerDown(ev)));

    if state.notifications.items.is_empty() {
        let mode = state.notifications.mode;
        if mode == NotificationMode::Silent {
            let glyph_px = (NOTIF_ICON_SIZE * 0.65).max(12.0);
            pill = pill.child(
                stack()
                    .size((NOTIF_ICON_SIZE.logical_px(), NOTIF_ICON_SIZE.logical_px()))
                    .child(
                        Text::new(mode.icon())
                            .font(font_ui())
                            .font_size(glyph_px.logical_px())
                            .bounds_mode(TextBoundsMode::Optical)
                            .color(PEACH)
                            .position(Position::relative_to_parent(50.percent(), 50.percent()))
                            .anchor(ElementAnchor::Center),
                    ),
            );
        } else {
            pill = pill.child(build_notif_icon(
                None,
                state.notifications.dnd,
                NOTIF_ICON_SIZE,
            ));
        }
    } else {
        for (idx, item) in state
            .notifications
            .items
            .iter()
            .take(layout.max_notif_icons)
            .enumerate()
        {
            pill = pill.child(
                stack()
                    .key(("notif-bar-icon", idx))
                    .size((NOTIF_ICON_SIZE.logical_px(), NOTIF_ICON_SIZE.logical_px()))
                    .child(build_notif_icon(item.icon, false, NOTIF_ICON_SIZE)),
            );
        }
    }

    let count_label = format!("{}+", state.notifications.total_count);
    pill = pill.child(
        Text::new(count_label)
            .font(font_ui_semibold())
            .font_size(11.logical_px())
            .line_height(1.1)
            .color(if state.notifications.total_count > 0 {
                MAUVE
            } else {
                SUBTEXT1
            }),
    );

    if state.notifications.mode != NotificationMode::Normal && !state.notifications.items.is_empty() {
        let mode = state.notifications.mode;
        let col = if mode == NotificationMode::Dnd {
            RED
        } else {
            PEACH
        };
        pill = pill.child(
            Text::new(mode.icon())
                .font(font_ui())
                .font_size(12.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(col),
        );
    }

    let mut seg = row()
        .key("notifications-segment")
        .size((Length::Auto, BAR_HEIGHT.logical_px()))
        .align(Align::Center)
        .child(separator(
            "sep-notif-l",
            SepShape::SlashLInv,
            pill_bg,
            Color::TRANSPARENT,
        ))
        .child(pill)
        .child(separator(
            "sep-notif-r1",
            SepShape::SlashR,
            pill_bg,
            Color::TRANSPARENT,
        ))
        .child(separator(
            "sep-notif-r2",
            SepShape::SlashRThin,
            SURFACE0,
            Color::TRANSPARENT,
        ));

    if let Some(ticker) = &state.notifications.active_ticker {
        seg = seg.child(build_incoming_ticker(ticker, layout.notif_ticker_width));
    }

    seg.into()
}
