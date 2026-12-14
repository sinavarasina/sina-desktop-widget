//! Sharp `0px` Catppuccin Mocha DBusMenu tray popup with click-outside backdrop,
//! `Escape` dismissal, and async nested submenu navigation.

use waywi::dbus::TrayMenuItem;
use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State, TrayMenuPopup};
use crate::theme::{
    CRUST, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, SUBTEXT1, SURFACE0, SURFACE1, TEXT, font_ui,
    font_ui_semibold,
};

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

pub fn build_tray_menu_surface(state: &State, menu: &TrayMenuPopup) -> Surface<Msg> {
    let visible_items: Vec<&TrayMenuItem> = menu
        .active_items()
        .iter()
        .filter(|i| i.visible)
        .collect();
    let (left_margin, w) = tray_menu_left_and_width(menu, state.bar_width);
    let row_w = w - 2.0;

    let mut card = column()
        .key("tray-menu-card")
        .size((w.logical_px(), Length::Auto))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .padding((3.logical_px(), 0.logical_px()))
        .gap(1.logical_px());

    if let Some(sub_title) = menu.active_submenu_title() {
        let back_hovered = state.hovered == HoverTarget::TrayMenuBack;
        card = card
            .child(
                row()
                    .key("tray-menu-back")
                    .size((row_w.logical_px(), 24.logical_px()))
                    .fill(if back_hovered { SURFACE0 } else { MANTLE })
                    .border_sides(BorderSides::per_side(
                        Border::NONE,
                        Border::NONE,
                        Border::new(1.logical_px(), SURFACE1),
                        if back_hovered {
                            Border::new(2.logical_px(), MAUVE)
                        } else {
                            Border::NONE
                        },
                    ))
                    .padding((0.logical_px(), 8.logical_px()))
                    .gap(6.logical_px())
                    .align(Align::Center)
                    .cursor(CursorShape::Pointer)
                    .on_hover(Msg::Hover(HoverTarget::TrayMenuBack))
                    .on_leave(Msg::Leave(HoverTarget::TrayMenuBack))
                    .on_click(Msg::TrayMenuBack)
                    .child(
                        Text::new("\u{25c2}")
                            .font(font_ui_semibold())
                            .font_size(10.logical_px())
                            .color(MAUVE),
                    )
                    .child(
                        Text::new(sub_title.to_owned())
                            .font(font_ui_semibold())
                            .font_size(10.5.logical_px())
                            .color(if back_hovered { TEXT } else { SUBTEXT1 })
                            .ellipsis()
                            .max_lines(1),
                    ),
            );
    }

    for item in visible_items {
        if item.is_separator {
            card = card.child(
                Container::new()
                    .size((row_w.logical_px(), 1.logical_px()))
                    .fill(SURFACE0),
            );
            continue;
        }
        let item_id = item.id;
        let label = format_menu_label(item);
        let hovered = item.enabled && state.hovered == HoverTarget::TrayMenuItem(item_id);
        let row_bg = if hovered {
            SURFACE0
        } else {
            Color::TRANSPARENT
        };
        let fg = if !item.enabled {
            OVERLAY0
        } else if hovered {
            MAUVE
        } else {
            TEXT
        };

        let mut item_row = row()
            .key(("tray-menu-item", item_id))
            .size((row_w.logical_px(), 24.logical_px()))
            .fill(row_bg)
            .border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::NONE,
                if hovered {
                    Border::new(2.logical_px(), MAUVE)
                } else {
                    Border::NONE
                },
            ))
            .padding((0.logical_px(), 9.logical_px()))
            .align(Align::Center)
            .child(
                Text::new(label)
                    .font(if hovered {
                        font_ui_semibold()
                    } else {
                        font_ui()
                    })
                    .font_size(11.logical_px())
                    .color(fg),
            );

        if item.enabled {
            item_row = item_row
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::TrayMenuItem(item_id)))
                .on_leave(Msg::Leave(HoverTarget::TrayMenuItem(item_id)))
                .on_click(Msg::TrayMenuClick { item_id });
        }

        card = card.child(item_row);
    }

    let positioned_card = stack()
        .key("tray-menu-box")
        .position(Position::absolute(
            left_margin.logical_px(),
            POPUP_TOP_MARGIN.logical_px(),
        ))
        .size(Size::auto())
        .on_pointer_down(|_| None)
        .child(card);

    let backdrop = stack()
        .key("tray-menu-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseTrayMenu))
        .child(positioned_card);

    Surface::floating("bar-tray-menu", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseTrayMenu)
        .on_key(|ev| (ev.key == Key::Escape).then_some(Msg::CloseTrayMenu))
        .child(backdrop)
}
