//! StatusNotifierItem tray bar widget with passive dimming, attention blink, and hover fill.

use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::theme::{BAR_HEIGHT, TRAY_ICON_SIZE, TRAY_PAD_H, TRAY_SPACING};
use waywi::dbus::TrayStatus;
use waywi::prelude::*;

use crate::TrayMsg;
use crate::state::TrayEntry;

pub(crate) fn build_tray_bar(
    items: &[TrayEntry],
    blink_phase: bool,
    env: &HostEnv<'_>,
) -> Element<TrayMsg> {
    let pal = env.palette;
    let fonts = env.fonts;

    let items_row = row()
        .size((Length::Auto, px(BAR_HEIGHT)))
        .padding((px(0.0), px(TRAY_PAD_H)))
        .gap(px(TRAY_SPACING))
        .align(Align::Center)
        .children(items.iter().enumerate().map(|(idx, entry)| {
            let opacity = if entry.snapshot.status == TrayStatus::Passive {
                0.6
            } else {
                1.0
            };
            let is_hovered = env.is_hovered(BarHoverTarget::TrayItem(idx));
            let item_bg = if entry.snapshot.status == TrayStatus::NeedsAttention {
                if blink_phase {
                    pal.accent
                } else {
                    pal.surface0
                }
            } else if is_hovered {
                pal.surface0
            } else {
                Color::TRANSPARENT
            };
            let is_symbolic = entry.snapshot.icon_name.ends_with("-symbolic");
            let icon_tint = if is_symbolic {
                Some(if is_hovered {
                    pal.accent
                } else if entry.snapshot.status == TrayStatus::Passive {
                    pal.overlay0
                } else {
                    pal.subtext1
                })
            } else if entry.snapshot.status == TrayStatus::Passive {
                Some(Color::rgba(205, 205, 215, 255))
            } else {
                None
            };
            let icon_el: Element<TrayMsg> = if let Some(asset) = entry.icon {
                image(asset)
                    .size((px(TRAY_ICON_SIZE), px(TRAY_ICON_SIZE)))
                    .fit(ImageFit::Contain)
                    .when_some(icon_tint, Image::tint)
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
                    .font(fonts.ui_bold.clone())
                    .font_size(px(10.0))
                    .color(
                        if entry.snapshot.status == TrayStatus::NeedsAttention && blink_phase {
                            pal.crust
                        } else {
                            pal.text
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
                        Border::new(px(2.0), pal.accent)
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
                .on_hover(TrayMsg::ItemHover(idx, true))
                .on_leave(TrayMsg::ItemHover(idx, false))
                .on_pointer_down(move |ev| Some(TrayMsg::ItemClick { index: idx, ev }))
                .child(icon_el)
        }));

    // Crisp right-edge 2px hairline separator matching `inset -2px 0 0 0 @surface0`.
    row()
        .key("mod-tray")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pal.mantle)
        .align(Align::Center)
        .child(items_row)
        .child(
            container()
                .size((px(2.0), px(BAR_HEIGHT)))
                .fill(pal.surface0),
        )
        .into()
}
