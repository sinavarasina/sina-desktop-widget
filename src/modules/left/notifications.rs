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
    let count_label = format!("{}+", state.notifications.total_count);

    let pill = row()
        .key("notifications-pill")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pill_bg)
        .padding((px(0.0), px(6.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::Notifications))
        .on_leave(Msg::Leave(HoverTarget::Notifications))
        .on_pointer_down(|ev| Some(Msg::NotifBarPointerDown(ev)))
        .apply(|p| {
            if state.notifications.items.is_empty() {
                let mode = state.notifications.mode;
                if mode == NotificationMode::Silent {
                    let glyph_px = (NOTIF_ICON_SIZE * 0.65).max(12.0);
                    p.child(
                        stack()
                            .size((px(NOTIF_ICON_SIZE), px(NOTIF_ICON_SIZE)))
                            .child(
                                text(mode.icon())
                                    .font(font_ui())
                                    .font_size(px(glyph_px))
                                    .bounds_mode(TextBoundsMode::Optical)
                                    .color(PEACH)
                                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                                    .anchor(ElementAnchor::Center),
                            ),
                    )
                } else {
                    p.child(build_notif_icon(
                        None,
                        state.notifications.dnd,
                        NOTIF_ICON_SIZE,
                    ))
                }
            } else {
                p.children(
                    state
                        .notifications
                        .items
                        .iter()
                        .take(layout.max_notif_icons)
                        .enumerate()
                        .map(|(idx, item)| {
                            stack()
                                .key(("notif-bar-icon", idx))
                                .size((px(NOTIF_ICON_SIZE), px(NOTIF_ICON_SIZE)))
                                .child(build_notif_icon(item.icon, false, NOTIF_ICON_SIZE))
                        }),
                )
            }
        })
        .child(
            text(count_label)
                .font(font_ui_semibold())
                .font_size(px(11.0))
                .line_height(1.1)
                .color(if state.notifications.total_count > 0 {
                    MAUVE
                } else {
                    SUBTEXT1
                }),
        )
        .child_if(
            state.notifications.mode != NotificationMode::Normal
                && !state.notifications.items.is_empty(),
            || {
                let mode = state.notifications.mode;
                let col = if mode == NotificationMode::Dnd {
                    RED
                } else {
                    PEACH
                };
                text(mode.icon())
                    .font(font_ui())
                    .font_size(px(12.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(col)
            },
        );

    row()
        .key("notifications-segment")
        .size((Length::Auto, px(BAR_HEIGHT)))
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
        ))
        .when_some(state.notifications.active_ticker.as_ref(), |seg, ticker| {
            seg.child(build_incoming_ticker(ticker, layout.notif_ticker_width))
        })
        .into()
}
