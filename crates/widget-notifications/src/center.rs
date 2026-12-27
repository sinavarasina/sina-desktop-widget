//! Overlay Notification Center on the left side of the screen.

use sina_core::widget::HostEnv;
use sina_ui::theme::{BAR_HEIGHT, NOTIF_CENTER_TOP_MARGIN, NOTIF_CENTER_WIDTH};
use waywi::prelude::*;

use crate::center_card::{build_notification_card, card_height};
use crate::center_header::{HEADER_HEIGHT, build_header};
use crate::store::{NotificationItem, NotificationStore};
use crate::{NotifCenterHover, NotificationsMsg};

const CARD_GAP: f32 = 4.0;
const LIST_PAD_Y: f32 = 12.0;

#[must_use]
fn max_list_body_height(screen_height: f32) -> f32 {
    let max_total_height = (screen_height - NOTIF_CENTER_TOP_MARGIN - 16.0).max(200.0);
    (max_total_height - HEADER_HEIGHT - 8.0).max(120.0)
}

/// Highest valid `scroll_index`: the start of the last window of variable-height cards that
/// fits in `screen_height` without leaving empty space at the bottom.
#[must_use]
pub fn max_notif_scroll_index(items: &[NotificationItem], screen_height: f32) -> usize {
    if items.is_empty() {
        return 0;
    }
    let avail = (max_list_body_height(screen_height) - LIST_PAD_Y - 2.0).max(1.0);
    let mut used = 0.0_f32;
    let mut start = items.len();
    for (idx, item) in items.iter().enumerate().rev() {
        let h = card_height(item);
        let extra = if idx + 1 < items.len() { CARD_GAP } else { 0.0 };
        if idx < items.len() - 1 && used + h + extra > avail {
            break;
        }
        used += h + extra;
        start = idx;
    }
    start
}

fn collect_visible_cards(
    items: &[NotificationItem],
    start: usize,
    screen_height: f32,
) -> (&[NotificationItem], f32) {
    if items.is_empty() || start >= items.len() {
        return (&[], 60.0);
    }
    let max_body = max_list_body_height(screen_height);
    let avail = (max_body - LIST_PAD_Y - 2.0).max(1.0);
    let mut used = 0.0_f32;
    let mut end = start;
    for (offset, item) in items[start..].iter().enumerate() {
        let h = card_height(item);
        let gap = if offset > 0 { CARD_GAP } else { 0.0 };
        if offset > 0 && used + gap + h > avail {
            break;
        }
        used += gap + h;
        end = start + offset + 1;
    }
    let body_height = (used + LIST_PAD_Y + 2.0).min(max_body);
    (&items[start..end], body_height)
}

pub(crate) fn build_notification_center_surface(
    store: &NotificationStore,
    center_hover: NotifCenterHover,
    env: &HostEnv<'_>,
) -> LayerSurface<NotificationsMsg> {
    let p = env.palette;
    let fonts = env.fonts;
    let screen_height = env.viewport.screen_height;
    let ease = store.center_progress();

    let start = store
        .scroll_index
        .min(max_notif_scroll_index(&store.items, screen_height));
    let (visible_slice, body_height) = collect_visible_cards(&store.items, start, screen_height);

    let list_col = column()
        .size((Length::Fill, px(body_height)))
        .gap(px(CARD_GAP))
        .padding(px(6.0))
        .clip(true)
        .on_scroll(|sc| Some(NotificationsMsg::CenterScroll(sc)))
        .apply(|col| {
            if visible_slice.is_empty() {
                col.child(
                    row()
                        .size((Length::Fill, px(48.0)))
                        .align(Align::Center)
                        .padding((px(0.0), px(10.0)))
                        .child(
                            text("No notifications")
                                .font(fonts.ui.clone())
                                .font_size(px(12.0))
                                .color(p.overlay0),
                        ),
                )
            } else {
                col.children(
                    visible_slice
                        .iter()
                        .map(|item| build_notification_card(store, center_hover, item, p, fonts)),
                )
            }
        });

    let radii = env.radii();
    let full_height = HEADER_HEIGHT + 1.0 + body_height;
    let animated_height = (full_height * (0.28 + 0.72 * ease)).max(1.0);
    let animated_y = (BAR_HEIGHT - 6.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);
    let scale_val = 0.975 + 0.025 * ease;

    let card_inner = column()
        .size((px(NOTIF_CENTER_WIDTH), px(full_height)))
        .fill(p.crust)
        .border(px(1.0), p.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .child(build_header(store, center_hover, p, fonts))
        .child(container().size((Length::Fill, px(1.0))).fill(p.surface1))
        .child(list_col);

    let animated_card = stack()
        .key("notification-center-box")
        .position(Position::absolute(px(8.0), px(animated_y)))
        .size((px(NOTIF_CENTER_WIDTH), px(animated_height)))
        .corner_radius(px(radii.card))
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(card_inner);

    let backdrop = stack()
        .key("notification-center-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(NotificationsMsg::CloseCenter))
        .child(animated_card);

    LayerSurface::floating("bar-notification-center", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(NotificationsMsg::CloseCenter)
        .on_key(|ev| (ev.key == Key::Escape).then_some(NotificationsMsg::CloseCenter))
        .child(backdrop)
}
