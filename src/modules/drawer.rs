//! Dynamic expandable monitoring drawer (`exp` + `\u{e114}`) rendering whichever right-side
//! metrics are assigned to `MetricPlacement::Drawer` in the user's configured order.

use waywi::prelude::*;

use crate::app::config::RightMetricId;
use crate::app::state::{HoverTarget, Msg, State};
use crate::modules::right::build_right_metric;
use crate::theme::{BAR_HEIGHT, EXPAND_SIGN_WIDTH, MANTLE, MODULE_PAD_H, SUBTEXT0, font_ui};

pub fn build_expandable_mon(state: &State, metrics: &[RightMetricId]) -> Element<Msg> {
    let p = state.drawer_anim.progress();
    let sign_w = ((1.0 - p) * EXPAND_SIGN_WIDTH).round();
    let total_revealed_w: f32 = metrics.iter().map(|id| id.drawer_width()).sum();
    let revealed_w = (p * total_revealed_w).round();

    row()
        .key("expandable-mon")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child_if(sign_w >= 1.0, || {
            let sign_inner = row()
                .size((px(EXPAND_SIGN_WIDTH), px(BAR_HEIGHT)))
                .fill(MANTLE)
                .padding((px(0.0), px(MODULE_PAD_H)))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::ExpandSign))
                .on_leave(Msg::Leave(HoverTarget::ExpandSign))
                .child(
                    text("exp\n  \u{e114}")
                        .font(font_ui())
                        .font_size(px(8.0))
                        .line_height(1.2)
                        .color(SUBTEXT0.with_opacity(1.0 - p)),
                );
            stack()
                .key("expand-sign-clip")
                .size((px(sign_w), px(BAR_HEIGHT)))
                .clip(true)
                .child(sign_inner)
        })
        .child_if(revealed_w >= 1.0 && total_revealed_w >= 1.0, || {
            let inner_revealed = row()
                .size((px(total_revealed_w), px(BAR_HEIGHT)))
                .align(Align::Center)
                .children(
                    metrics
                        .iter()
                        .map(|&id| build_right_metric(state, id, Some(id.drawer_width()))),
                );
            stack()
                .key("drawer-reveal-clip")
                .size((px(revealed_w), px(BAR_HEIGHT)))
                .clip(true)
                .child(inner_revealed)
        })
        .into()
}
