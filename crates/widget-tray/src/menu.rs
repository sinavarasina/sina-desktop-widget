//! Sharp `0px` themed DBusMenu tray popup with click-outside backdrop,
//! `Escape` dismissal, and async nested submenu navigation.

use sina_core::widget::HostEnv;
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::dbus::TrayMenuItem;
use waywi::prelude::*;

use crate::state::TrayMenuPopup;
use crate::{TrayMenuHover, TrayMsg};

fn format_menu_label(item: &TrayMenuItem) -> String {
    let mut base = item.label.replace('_', "");
    if item.toggle_state == 1 {
        let mark = match item.toggle_type.as_deref() {
            Some("radio") => "\u{25cf} ",
            Some("checkmark") => "\u{2713} ",
            _ => "",
        };
        if !mark.is_empty() {
            base = format!("{mark}{base}");
        }
    }
    if !item.children.is_empty() {
        base.push_str("  \u{25b8}");
    }
    base
}

/// Computes the horizontal margin and width so tests can verify anchor alignment deterministically.
#[must_use]
pub fn tray_menu_left_and_width(menu: &TrayMenuPopup, bar_width: f32) -> (f32, f32) {
    let items = menu.active_items();
    let title_chars = menu
        .active_submenu_title()
        .map_or(0, |t| t.chars().count() + 4);
    let max_chars = items
        .iter()
        .filter(|i| i.visible && !i.is_separator)
        .map(|i| format_menu_label(i).chars().count())
        .max()
        .unwrap_or(12)
        .max(title_chars)
        .max(14);
    let w = (max_chars as f32 * 7.4 + 36.0).max(200.0);
    let max_left = (bar_width - w - 8.0).max(8.0);
    let left = (menu.anchor_x - w * 0.5).clamp(8.0, max_left);
    (left, w)
}

pub(crate) fn build_tray_menu_surface(
    menu: &TrayMenuPopup,
    hover: TrayMenuHover,
    env: &HostEnv<'_>,
) -> LayerSurface<TrayMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let (left_margin, w) = tray_menu_left_and_width(menu, env.viewport.bar_width);
    let row_w = w - 2.0;

    let radii = env.radii();
    let card = column()
        .key("tray-menu-card")
        .size((px(w), Length::Auto))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .padding((px(3.0), px(0.0)))
        .gap(px(1.0))
        .when_some(menu.active_submenu_title(), |card, sub_title| {
            let back_hovered = hover == TrayMenuHover::Back;
            card.child(
                row()
                    .key("tray-menu-back")
                    .size((px(row_w), px(24.0)))
                    .fill(if back_hovered {
                        pal.surface0
                    } else {
                        pal.mantle
                    })
                    .border_sides(BorderSides::per_side(
                        Border::NONE,
                        Border::NONE,
                        Border::new(px(1.0), pal.surface1),
                        if back_hovered {
                            Border::new(px(2.0), pal.accent)
                        } else {
                            Border::NONE
                        },
                    ))
                    .padding((px(0.0), px(8.0)))
                    .gap(px(6.0))
                    .align(Align::Center)
                    .cursor(CursorShape::Pointer)
                    .on_hover(TrayMsg::MenuHover(TrayMenuHover::Back))
                    .on_leave(TrayMsg::MenuLeave(TrayMenuHover::Back))
                    .on_click(TrayMsg::MenuBack)
                    .child(
                        text("\u{25c2}")
                            .font(fonts.ui_semibold.clone())
                            .font_size(px(10.0))
                            .color(pal.accent),
                    )
                    .child(
                        text(sub_title.to_owned())
                            .font(fonts.ui_semibold.clone())
                            .font_size(px(10.5))
                            .color(if back_hovered { pal.text } else { pal.subtext1 })
                            .ellipsis()
                            .max_lines(1),
                    ),
            )
        })
        .children(menu.active_items().iter().filter(|i| i.visible).map(
            |item| -> Element<TrayMsg> {
                if item.is_separator {
                    return container()
                        .size((px(row_w), px(1.0)))
                        .fill(pal.surface0)
                        .into();
                }
                let item_id = item.id;
                let label = format_menu_label(item);
                let hovered = item.enabled && hover == TrayMenuHover::Item(item_id);
                let row_bg = if hovered {
                    pal.surface0
                } else {
                    Color::TRANSPARENT
                };
                let fg = if !item.enabled {
                    pal.overlay0
                } else if hovered {
                    pal.accent
                } else {
                    pal.text
                };

                row()
                    .key(("tray-menu-item", item_id))
                    .size((px(row_w), px(24.0)))
                    .fill(row_bg)
                    .border_sides(BorderSides::per_side(
                        Border::NONE,
                        Border::NONE,
                        Border::NONE,
                        if hovered {
                            Border::new(px(2.0), pal.accent)
                        } else {
                            Border::NONE
                        },
                    ))
                    .padding((px(0.0), px(9.0)))
                    .align(Align::Center)
                    .child(
                        text(label)
                            .font(if hovered {
                                fonts.ui_semibold.clone()
                            } else {
                                fonts.ui.clone()
                            })
                            .font_size(px(11.0))
                            .color(fg),
                    )
                    .when(item.enabled, |r| {
                        r.cursor(CursorShape::Pointer)
                            .on_hover(TrayMsg::MenuHover(TrayMenuHover::Item(item_id)))
                            .on_leave(TrayMsg::MenuLeave(TrayMenuHover::Item(item_id)))
                            .on_click(TrayMsg::MenuClick { item_id })
                    })
                    .into()
            },
        ));

    let positioned_card = stack()
        .key("tray-menu-box")
        .position(Position::absolute(px(left_margin), px(POPUP_TOP_MARGIN)))
        .size(Size::auto())
        .on_pointer_down(|_| None)
        .child(card);

    let backdrop = stack()
        .key("tray-menu-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(TrayMsg::CloseMenu))
        .child(positioned_card);

    LayerSurface::floating("bar-tray-menu", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(TrayMsg::CloseMenu)
        .on_key(|ev| (ev.key == Key::Escape).then_some(TrayMsg::CloseMenu))
        .child(backdrop)
}
