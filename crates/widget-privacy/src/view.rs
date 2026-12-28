//! Right-bar Privacy (+ Share Picker & Active Tool badge) pill view.

use sina_core::types::{ActiveToolBadge, BarHoverTarget};
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::BAR_HEIGHT;
use waywi::prelude::*;

use crate::PrivacyMsg;

/// Builds the standalone Privacy (+ active tool badge) pill on the far left of the right bar
/// cluster (`\ \ [Privacy] <` when MPRIS is visible, or `\ \ [Privacy] >` when MPRIS is hidden).
pub(crate) fn build_privacy_pill(
    privacy: &PrivacySnapshot,
    has_camera_hw: bool,
    env: &HostEnv<'_>,
) -> Element<PrivacyMsg> {
    let p = env.palette;
    let picker_active = env.share_picker_active;
    let picker_open = env.share_picker_popup_open;
    let pill_hovered = env.is_hovered(BarHoverTarget::PrivacyStatus)
        || env.is_hovered(BarHoverTarget::ActiveToolBadge);
    let pill_bg = if pill_hovered || picker_open {
        p.surface0
    } else {
        p.mantle
    };

    let body = row()
        .key("privacy-pill-body")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pill_bg)
        .padding((px(0.0), px(5.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .child(build_privacy_bars(privacy, has_camera_hw, env))
        .child_if(picker_active, || build_share_picker_badge(env, picker_open))
        .maybe_child(build_active_tool_badge(env));

    let right_cap = if env.show_mpris {
        separator(
            "sep-privacy-r",
            SepShape::CurveR,
            pill_bg,
            Color::TRANSPARENT,
        )
    } else {
        separator(
            "sep-privacy-r",
            SepShape::ArrowR,
            pill_bg,
            Color::TRANSPARENT,
        )
    };

    row()
        .key("mod-privacy-pill")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-privacy-l-thin",
            SepShape::SlashLThin,
            p.surface0,
            Color::TRANSPARENT,
        ))
        .child(separator(
            "sep-privacy-l",
            SepShape::SlashL,
            pill_bg,
            Color::TRANSPARENT,
        ))
        .child(body)
        .child(right_cap)
        .into()
}

/// Vertical stack of sharp capability-gated privacy indicator rectangles (`5x3px`, `0px` radius).
fn build_privacy_bars(
    privacy: &PrivacySnapshot,
    has_camera_hw: bool,
    env: &HostEnv<'_>,
) -> Element<PrivacyMsg> {
    let p = env.palette;
    let has_mic_hw = env
        .snapshots
        .audio
        .as_ref()
        .is_none_or(|a| !a.sources.is_empty());

    let mut dots: Vec<Color> = Vec::with_capacity(4);
    if has_camera_hw || privacy.camera_in_use {
        dots.push(if privacy.camera_in_use {
            p.green
        } else {
            p.surface1
        });
    }
    if has_mic_hw || privacy.microphone_in_use || privacy.audio_capture_in_use {
        let col = if privacy.audio_capture_in_use {
            p.red
        } else if privacy.microphone_in_use {
            p.peach
        } else {
            p.surface1
        };
        dots.push(col);
    }
    // Screen share (Wayland screencast portal) is always relevant on Wayland.
    let share_dot = if privacy.screen_share_in_use {
        p.blue
    } else if env.share_picker_active {
        p.peach
    } else {
        p.surface1
    };
    dots.push(share_dot);
    // Location (GeoClue2) only occupies a slot when actively in use on desktop hosts.
    if privacy.location_in_use {
        dots.push(p.accent);
    }

    column()
        .key("status-privacy-bars")
        .size((px(9.0), px(BAR_HEIGHT)))
        .gap(px(2.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .on_hover(PrivacyMsg::BarHover(BarHoverTarget::PrivacyStatus))
        .on_leave(PrivacyMsg::BarLeave(BarHoverTarget::PrivacyStatus))
        .when(env.share_picker_active, |col| {
            col.cursor(CursorShape::Pointer)
                .on_pointer_down(|ev| Some(PrivacyMsg::BarPointerDown(ev)))
        })
        .children(dots.into_iter().map(|color| {
            let dot_r = if env.radii().is_rounded() { 1.5 } else { 0.0 };
            container()
                .size((px(5.0), px(3.0)))
                .corner_radius(px(dot_r))
                .fill(color)
        }))
        .into()
}

fn build_share_picker_badge(env: &HostEnv<'_>, open: bool) -> Element<PrivacyMsg> {
    let p = env.palette;
    let hovered = env.is_hovered(BarHoverTarget::PrivacyStatus);
    let col = if open || hovered { p.accent } else { p.peach };
    stack()
        .key("status-share-picker-badge")
        .size((px(14.0), px(BAR_HEIGHT)))
        .cursor(CursorShape::Pointer)
        .on_hover(PrivacyMsg::BarHover(BarHoverTarget::PrivacyStatus))
        .on_leave(PrivacyMsg::BarLeave(BarHoverTarget::PrivacyStatus))
        .on_pointer_down(|ev| Some(PrivacyMsg::BarPointerDown(ev)))
        .child(
            text("\u{f108}")
                .font(env.fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(col)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_active_tool_badge(env: &HostEnv<'_>) -> Option<Element<PrivacyMsg>> {
    let p = env.palette;
    let hovered = env.is_hovered(BarHoverTarget::ActiveToolBadge);
    match env.active_tool_badge? {
        ActiveToolBadge::LiveZoom { factor } => {
            let label = format!("{factor:.1}x");
            Some(
                row()
                    .key("status-live-zoom-badge")
                    .size((Length::Auto, px(BAR_HEIGHT)))
                    .gap(px(3.0))
                    .align(Align::Center)
                    .cursor(CursorShape::Pointer)
                    .on_hover(PrivacyMsg::BarHover(BarHoverTarget::ActiveToolBadge))
                    .on_leave(PrivacyMsg::BarLeave(BarHoverTarget::ActiveToolBadge))
                    .on_click(PrivacyMsg::ActiveToolBadgeClick)
                    .child(
                        container()
                            .size((px(4.0), px(4.0)))
                            .corner_radius(px(if env.radii().is_rounded() { 2.0 } else { 0.0 }))
                            .fill(p.green),
                    )
                    .child(
                        text(label)
                            .font(env.fonts.ui_semibold.clone())
                            .font_size(px(9.5))
                            .color(if hovered { p.text } else { p.green }),
                    )
                    .into(),
            )
        }
        ActiveToolBadge::PinnedAnnotations => Some(
            stack()
                .key("status-pinned-annotate-badge")
                .size((px(14.0), px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(PrivacyMsg::BarHover(BarHoverTarget::ActiveToolBadge))
                .on_leave(PrivacyMsg::BarLeave(BarHoverTarget::ActiveToolBadge))
                .on_click(PrivacyMsg::ActiveToolBadgeClick)
                .child(
                    text("\u{f040}")
                        .font(env.fonts.ui.clone())
                        .font_size(px(10.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if hovered { p.text } else { p.accent })
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                )
                .into(),
        ),
    }
}
