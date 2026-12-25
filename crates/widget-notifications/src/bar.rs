//! Left-bar notification pill (icons + count + mode indicator) and incoming ticker.

use sina_core::layout::LayoutTier;
use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, NOTIF_ICON_SIZE};
use waywi::prelude::*;

use crate::NotificationsMsg;
use crate::icons::build_notif_icon;
use crate::storage::NotificationMode;
use crate::store::NotificationStore;
use crate::ticker::build_incoming_ticker;

pub(crate) fn build_notification_segment(
    store: &NotificationStore,
    max_bar_icons: u8,
    env: &HostEnv<'_>,
) -> Element<NotificationsMsg> {
    let layout = env.viewport.layout;
    let p = env.palette;
    let fonts = env.fonts;
    let hovered = env.is_hovered(BarHoverTarget::Notifications);

    let pill_bg = if hovered { p.surface0 } else { p.mantle };
    let count_label = format!("{}+", store.total_count);

    let icon_cap = if layout.tier == LayoutTier::Full {
        usize::from(max_bar_icons)
    } else {
        usize::from(max_bar_icons).min(layout.max_notif_icons)
    };

    let pill = row()
        .key("notifications-pill")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pill_bg)
        .padding((px(0.0), px(6.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(NotificationsMsg::BarHover)
        .on_leave(NotificationsMsg::BarLeave)
        .on_pointer_down(|ev| Some(NotificationsMsg::BarPointerDown(ev)))
        .apply(|pill_row| {
            if store.items.is_empty() {
                let mode = store.mode;
                if mode == NotificationMode::Silent {
                    let glyph_px = (NOTIF_ICON_SIZE * 0.65).max(12.0);
                    pill_row.child(
                        stack()
                            .size((px(NOTIF_ICON_SIZE), px(NOTIF_ICON_SIZE)))
                            .child(
                                text(mode.icon())
                                    .font(fonts.ui.clone())
                                    .font_size(px(glyph_px))
                                    .bounds_mode(TextBoundsMode::Optical)
                                    .color(p.peach)
                                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                                    .anchor(ElementAnchor::Center),
                            ),
                    )
                } else {
                    pill_row.child(build_notif_icon(None, store.dnd, NOTIF_ICON_SIZE, p, fonts))
                }
            } else {
                pill_row.children(store.items.iter().take(icon_cap).enumerate().map(
                    |(idx, item)| {
                        stack()
                            .key(("notif-bar-icon", idx))
                            .size((px(NOTIF_ICON_SIZE), px(NOTIF_ICON_SIZE)))
                            .child(build_notif_icon(
                                item.icon,
                                false,
                                NOTIF_ICON_SIZE,
                                p,
                                fonts,
                            ))
                    },
                ))
            }
        })
        .child(
            text(count_label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.0))
                .line_height(1.1)
                .color(if store.total_count > 0 {
                    p.accent
                } else {
                    p.subtext1
                }),
        )
        .child_if(
            store.mode != NotificationMode::Normal && !store.items.is_empty(),
            || {
                let mode = store.mode;
                let col = if mode == NotificationMode::Dnd {
                    p.red
                } else {
                    p.peach
                };
                text(mode.icon())
                    .font(fonts.ui.clone())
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
            p.surface0,
            Color::TRANSPARENT,
        ))
        .when_some(store.active_ticker.as_ref(), |seg, ticker| {
            seg.child(build_incoming_ticker(
                ticker,
                layout.notif_ticker_width,
                p,
                fonts,
            ))
        })
        .into()
}
