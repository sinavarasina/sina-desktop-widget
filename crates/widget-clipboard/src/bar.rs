//! Right-bar Clipboard (+ hex color swatch + Caffeine keep-awake badge) pill.

use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::BAR_HEIGHT;
use waywi::prelude::*;

use crate::ClipboardMsg;
use crate::state::ClipboardState;

/// Builds the standalone Clipboard (+ Caffeine indicator) pill placed immediately to the left of
/// the System Tray: inward diamond left notch (`CurveL`) + slash right edge (`SlashRInv`).
pub(crate) fn build_clipboard_pill(
    state: &ClipboardState,
    env: &HostEnv<'_>,
) -> Element<ClipboardMsg> {
    let pal = env.palette;
    let pill_hovered = env.is_hovered(BarHoverTarget::ClipboardBar)
        || env.is_hovered(BarHoverTarget::CaffeineBadge);
    let pill_bg = if pill_hovered || state.is_popup_open() {
        pal.surface0
    } else {
        pal.mantle
    };

    let body = row()
        .key("clipboard-pill-body")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pill_bg)
        .padding((px(0.0), px(6.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .child(build_clipboard_segment(state, env))
        .child_if(env.caffeine_active, || build_caffeine_badge(env));

    row()
        .key("mod-clipboard-pill")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-clipboard-l",
            SepShape::CurveL,
            pill_bg,
            Color::TRANSPARENT,
        ))
        .child(body)
        .child(separator(
            "sep-clipboard-r",
            SepShape::SlashRInv,
            pill_bg,
            Color::TRANSPARENT,
        ))
        .into()
}

fn build_clipboard_segment(state: &ClipboardState, env: &HostEnv<'_>) -> Element<ClipboardMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let hovered = env.is_hovered(BarHoverTarget::ClipboardBar) || state.is_popup_open();
    let count = state.entries.len();
    let icon_col = if hovered {
        pal.accent
    } else if count > 0 {
        pal.text
    } else {
        pal.subtext1
    };

    let badge_w = if count == 0 {
        13.0
    } else if count < 10 {
        19.0
    } else {
        24.0
    };
    let icon_badge = stack()
        .size((px(badge_w), px(BAR_HEIGHT)))
        .child(
            text("\u{f0ea}")
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(icon_col)
                .position(Position::absolute(px(0.0), px(BAR_HEIGHT * 0.5)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child_if(count > 0, || {
            text(count.to_string())
                .font(fonts.ui_semibold.clone())
                .font_size(px(7.5))
                .line_height(1.0)
                .color(if hovered { pal.text } else { pal.accent })
                .position(Position::absolute(px(12.0), px(3.0)))
        });

    let swatch = state.latest_hex_color().or(env.last_picked_color);

    row()
        .key("status-clipboard-btn")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(ClipboardMsg::BarHover(BarHoverTarget::ClipboardBar, true))
        .on_leave(ClipboardMsg::BarHover(BarHoverTarget::ClipboardBar, false))
        .on_pointer_down(|ev| Some(ClipboardMsg::BarPointerDown(ev)))
        .child(icon_badge)
        .when_some(swatch, |seg, swatch_col| {
            let swatch_r = env.radii().chip.min(2.5);
            seg.child(
                container()
                    .size((px(8.0), px(8.0)))
                    .fill(swatch_col)
                    .border(px(1.0), pal.surface1)
                    .corner_radius(px(swatch_r)),
            )
        })
        .into()
}

fn build_caffeine_badge(env: &HostEnv<'_>) -> Element<ClipboardMsg> {
    let pal = env.palette;
    let hovered = env.is_hovered(BarHoverTarget::CaffeineBadge);
    stack()
        .key("status-caffeine-badge")
        .size((px(14.0), px(BAR_HEIGHT)))
        .cursor(CursorShape::Pointer)
        .on_hover(ClipboardMsg::BarHover(BarHoverTarget::CaffeineBadge, true))
        .on_leave(ClipboardMsg::BarHover(BarHoverTarget::CaffeineBadge, false))
        .on_click(ClipboardMsg::CaffeineClick)
        .child(
            text("\u{f0f4}")
                .font(env.fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered { pal.text } else { pal.peach })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}
