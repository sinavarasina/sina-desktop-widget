//! StatusNotifierItem tray bar widget with passive dimming, attention blink, and hover fill.

use waywi::dbus::TrayStatus;
use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, CRUST, MANTLE, MAUVE, SURFACE0, TEXT, TRAY_ICON_SIZE, TRAY_PAD_H, TRAY_SPACING,
    font_ui_bold,
};

pub fn build_tray(state: &State) -> Element<Msg> {
    if state.tray_items.is_empty() {
        return container()
            .key("mod-tray")
            .size((px(0.0), px(BAR_HEIGHT)))
            .into();
    }

    let items_row = row()
        .size((Length::Auto, px(BAR_HEIGHT)))
        .padding((px(0.0), px(TRAY_PAD_H)))
        .gap(px(TRAY_SPACING))
        .align(Align::Center)
        .children(state.tray_items.iter().enumerate().map(|(idx, entry)| {
            let opacity = if entry.snapshot.status == TrayStatus::Passive {
                0.6
            } else {
                1.0
            };
            let is_hovered = state.hovered == HoverTarget::TrayItem(idx);
            let item_bg = if entry.snapshot.status == TrayStatus::NeedsAttention {
                if state.blink_phase { MAUVE } else { SURFACE0 }
            } else if is_hovered {
                SURFACE0
            } else {
                Color::TRANSPARENT
            };
            let icon_el: Element<Msg> = if let Some(asset) = entry.icon {
                image(asset)
                    .size((px(TRAY_ICON_SIZE), px(TRAY_ICON_SIZE)))
                    .fit(ImageFit::Contain)
                    .into()
            } else {
                let letter = entry
                    .snapshot
                    .title
                    .chars()
                    .next()
                    .or_else(|| entry.snapshot.id.chars().next())
                    .unwrap_or('?');
                text(letter.to_uppercase().to_string())
                    .font(font_ui_bold())
                    .font_size(px(10.0))
                    .color(
                        if entry.snapshot.status == TrayStatus::NeedsAttention && state.blink_phase
                        {
                            CRUST
                        } else {
                            TEXT
                        },
                    )
                    .into()
            };

            row()
                .key(("tray-item", idx))
                .size((px(18.0), px(18.0)))
                .fill(item_bg)
                .border_sides(BorderSides::per_side(
                    Border::NONE,
                    Border::NONE,
                    if is_hovered {
                        Border::new(px(2.0), MAUVE)
                    } else {
                        Border::NONE
                    },
                    Border::NONE,
                ))
                .padding((px(0.0), px(1.0)))
                .align(Align::Center)
                .justify(Justify::Center)
                .opacity(opacity)
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::TrayItem(idx)))
                .on_leave(Msg::Leave(HoverTarget::TrayItem(idx)))
                .on_pointer_down(move |ev| Some(Msg::TrayClick { index: idx, ev }))
                .child(icon_el)
        }));

    // `box-shadow: inset -2px 0 0 0 @surface0` rendered as a crisp right-edge 2px hairline.
    row()
        .key("mod-tray")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(MANTLE)
        .align(Align::Center)
        .child(items_row)
        .child(container().size((px(2.0), px(BAR_HEIGHT))).fill(SURFACE0))
        .into()
}
