//! Right-edge clock pill with hover-revealed Powerline menu button (quick status popup)
//! and middle-click calendar toggle.

use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, CLOCK_PAD_H, SEP_WIDTH};
use waywi::prelude::*;

use crate::{ClockMsg, ClockWidget};

const MENU_BODY_W: f32 = 26.0;
const MENU_FULL_W: f32 = SEP_WIDTH + MENU_BODY_W;

/// Builds the Powerline separator + hover-revealed Clock Menu button + Clock pill.
pub(crate) fn build_clock_group(widget: &ClockWidget, env: &HostEnv<'_>) -> Element<ClockMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let ease = if env.clock_slide_pinned {
        1.0
    } else {
        widget.clock_menu_anim.progress()
    };
    let reveal_w = MENU_FULL_W * ease;

    let menu_hovered = env.hovered_bar == BarHoverTarget::ClockMenu || env.clock_slide_pinned;
    let menu_bg = if menu_hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let menu_icon_col = if env.clock_slide_pinned {
        palette.accent
    } else {
        palette.text
    };

    row()
        .key("mod-clock-group")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .apply(|group| {
            if reveal_w > 0.5 {
                let menu_body = stack()
                    .key("mod-clock-menu-body")
                    .size((px(MENU_BODY_W), px(BAR_HEIGHT)))
                    .fill(menu_bg)
                    .child(
                        text("\u{f0c9}")
                            .font(fonts.ui.clone())
                            .font_size(px(11.0))
                            .bounds_mode(TextBoundsMode::Optical)
                            .color(menu_icon_col)
                            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                            .anchor(ElementAnchor::Center),
                    );

                let menu_pill = row()
                    .key("mod-clock-menu")
                    .size((px(MENU_FULL_W), px(BAR_HEIGHT)))
                    .align(Align::Center)
                    .cursor(CursorShape::Pointer)
                    .on_hover(ClockMsg::BarHover(BarHoverTarget::ClockMenu, true))
                    .on_leave(ClockMsg::BarHover(BarHoverTarget::ClockMenu, false))
                    .on_click(ClockMsg::ClockMenuClick)
                    .child(separator(
                        "sep-clock-menu-l",
                        SepShape::ArrowL,
                        menu_bg,
                        Color::TRANSPARENT,
                    ))
                    .child(menu_body);

                let clipped_menu = stack()
                    .key("mod-clock-menu-clip")
                    .size((px(reveal_w), px(BAR_HEIGHT)))
                    .clip(true)
                    .child(menu_pill);

                group.child(clipped_menu).child(separator(
                    "sep-r-4",
                    SepShape::ArrowL,
                    palette.crust,
                    menu_bg,
                ))
            } else {
                group.child(separator(
                    "sep-r-4",
                    SepShape::ArrowL,
                    palette.crust,
                    Color::TRANSPARENT,
                ))
            }
        })
        .child(build_clock(widget, env))
        .into()
}

pub(crate) fn build_clock(widget: &ClockWidget, env: &HostEnv<'_>) -> Element<ClockMsg> {
    let clock_label = widget.clock_display(env);
    row()
        .key("mod-clock")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(env.palette.crust)
        .padding((px(0.0), px(CLOCK_PAD_H)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(ClockMsg::BarHover(BarHoverTarget::Clock, true))
        .on_leave(ClockMsg::BarHover(BarHoverTarget::Clock, false))
        .on_pointer_down(|ev| Some(ClockMsg::ClockPointerDown(ev)))
        .on_scroll(|sc| Some(ClockMsg::ClockScroll(sc)))
        .child(
            text(clock_label)
                .font(env.fonts.ui_bold_tabular.clone())
                .font_size(px(12.0))
                .line_height(1.15)
                .color(env.palette.text),
        )
        .into()
}
