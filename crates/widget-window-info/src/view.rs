//! Active window title scroller and slanted window category/metadata top-bar views.

use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::reel::{ReelAlign, ReelDirection, ReelSlotSpec, ReelState, build_reel_slot};
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, WINDOW_PAD_H};
use waywi::prelude::*;

use crate::WindowInfoMsg;
use crate::booster::ForegroundBooster;
use crate::scroller::WindowScroller;
use crate::window_info::WindowInfoState;

const ROW_HEIGHT: f32 = 11.0;
const CHAR_WIDTH_PX: f32 = 5.1;
const MAX_CHARS: usize = 12;
/// Top row indent matching the `/` left slant (`11x24` diagonal shifts ~5.5px between row centers).
const TOP_SLANT_INDENT: f32 = 5.0;
const RIGHT_PAD: f32 = 2.0;

pub(crate) fn build_window_scroll(
    scroller: &WindowScroller,
    env: &HostEnv<'_>,
) -> Element<WindowInfoMsg> {
    row()
        .key("window-scroll")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(env.palette.crust)
        .padding((px(0.0), px(WINDOW_PAD_H)))
        .align(Align::Center)
        .on_hover(WindowInfoMsg::Hover(BarHoverTarget::WindowScroll))
        .on_leave(WindowInfoMsg::Leave(BarHoverTarget::WindowScroll))
        .child(
            text(scroller.visible_text_limited(env.viewport.layout.max_window_chars))
                .font(env.fonts.mono.clone())
                .font_size(px(12.0))
                .line_height(1.15)
                .color(env.palette.subtext1),
        )
        .into()
}

pub(crate) fn build_window_info(
    window_info: &WindowInfoState,
    booster: &ForegroundBooster,
    env: &HostEnv<'_>,
) -> Element<WindowInfoMsg> {
    let palette = env.palette;
    let bg = if env.is_hovered(BarHoverTarget::WindowInfo) {
        palette.surface0
    } else {
        palette.mantle
    };

    let info_items = window_info.info_items(booster.short_badge());
    let cat_chars = window_info.category.chars().count().min(MAX_CHARS);

    let cat_w = ((cat_chars as f32) * CHAR_WIDTH_PX + 2.0).max(20.0);
    let info_w = animated_info_width(&info_items, &window_info.reel);
    let body_w = (TOP_SLANT_INDENT + cat_w).max(info_w).max(32.0) + RIGHT_PAD;

    let cat_color = if window_info.client.is_some() {
        palette.accent
    } else {
        palette.overlay0
    };
    let cat_line = stack()
        .size((px(cat_w), px(ROW_HEIGHT)))
        .position(Position::absolute(px(TOP_SLANT_INDENT), px(1.0)))
        .clip(true)
        .child(
            text(window_info.category.clone())
                .font(env.fonts.ui_semibold.clone())
                .font_size(px(8.0))
                .line_height(1.0)
                .color(cat_color)
                .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
                .anchor(ElementAnchor::CenterLeft),
        );

    let info_line = stack()
        .size((px(info_w), px(ROW_HEIGHT)))
        .position(Position::absolute(px(0.0), px(12.0)))
        .child(build_reel_slot(
            &ReelSlotSpec {
                key: "win-info-reel",
                width: info_w,
                height: ROW_HEIGHT,
                font: env.fonts.ui.clone(),
                font_size: 8.0,
                color: palette.subtext1,
                first_char_palette: None,
                max_chars: MAX_CHARS,
                align: ReelAlign::Left,
                direction: ReelDirection::SlideLeft,
            },
            &info_items,
            &window_info.reel,
        ));

    let body = stack()
        .key("mod-window-info-body")
        .size((px(body_w), px(BAR_HEIGHT)))
        .fill(bg)
        .child(cat_line)
        .child(info_line);

    row()
        .key("mod-window-info")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .on_hover(WindowInfoMsg::Hover(BarHoverTarget::WindowInfo))
        .on_leave(WindowInfoMsg::Leave(BarHoverTarget::WindowInfo))
        .on_pointer_move(|ev| {
            let left = (ev.position.x.get() - ev.local_position.x.get()).max(8.0);
            Some(WindowInfoMsg::HoverAnchorX(left))
        })
        .child(separator(
            "sep-l-win-meta",
            SepShape::SlashR,
            palette.crust,
            bg,
        ))
        .child(body)
        .child(separator(
            "sep-l-7",
            SepShape::SlashR,
            bg,
            Color::TRANSPARENT,
        ))
        .into()
}

fn animated_info_width(items: &[String], reel: &ReelState) -> f32 {
    if items.is_empty() {
        return 20.0;
    }
    let idx = reel.index % items.len();
    let cur_w =
        ((items[idx].chars().count().min(MAX_CHARS) as f32) * CHAR_WIDTH_PX + 2.0).max(20.0);
    if reel.is_animating() && items.len() > 1 {
        let next_idx = (idx + 1) % items.len();
        let next_w = ((items[next_idx].chars().count().min(MAX_CHARS) as f32) * CHAR_WIDTH_PX
            + 2.0)
            .max(20.0);
        cur_w.lerp(&next_w, reel.progress())
    } else {
        cur_w
    }
}
