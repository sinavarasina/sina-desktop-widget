//! Right-bar mirror status pill on the left of MPRIS (`\ \ [Privacy | Clipboard | Active] >`).
//!
//! Geometrically mirrors the left-bar Notifications pill (`\ [Notif] / /`) with reversed
//! slant & thin accent border, combining:
//! - Android-style vertical capability-gated Privacy micro-rectangles (Camera / Mic / ScreenShare)
//! - Native Wayland Clipboard history trigger (+ live hex swatch from Color Picker)
//! - Compact active indicators for Caffeine (`idle-inhibit`), Live Zoom, and Pinned Annotations

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, BLUE, GREEN, MANTLE, MAUVE, PEACH, RED, SUBTEXT1, SURFACE0, SURFACE1, TEXT,
    font_ui, font_ui_semibold,
};
use crate::widgets::separators::{SepShape, separator};

/// Builds the standalone Privacy (+ active tool badge) pill on the far left of the right bar
/// cluster (`\ \ [Privacy] <` when MPRIS is visible, or `\ \ [Privacy] >` when MPRIS is hidden so
/// its right edge interlocks seamlessly with Clipboard's inward `>` notch).
pub fn build_privacy_pill(state: &State, adjacent_mpris: bool) -> Element<Msg> {
    let picker_active = state.share_picker.is_active();
    let picker_open = state.share_picker.is_popup_open();
    let pill_hovered = matches!(
        state.hovered,
        HoverTarget::PrivacyStatus | HoverTarget::ActiveToolBadge
    );
    let pill_bg = if pill_hovered || picker_open {
        SURFACE0
    } else {
        MANTLE
    };

    let body = row()
        .key("privacy-pill-body")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pill_bg)
        .padding((px(0.0), px(5.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .child(build_privacy_bars(state))
        .child_if(picker_active, || build_share_picker_badge(state, picker_open))
        .maybe_child(build_active_tool_badge(state));

    let right_cap = if adjacent_mpris {
        separator("sep-privacy-r", SepShape::CurveR, pill_bg, Color::TRANSPARENT)
    } else {
        separator("sep-privacy-r", SepShape::ArrowR, pill_bg, Color::TRANSPARENT)
    };

    row()
        .key("mod-privacy-pill")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-privacy-l-thin",
            SepShape::SlashLThin,
            SURFACE0,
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

/// Builds the standalone Clipboard (+ Caffeine indicator) pill placed immediately to the left of
/// the System Tray: inward diamond left notch (`CurveL`) + slash right edge (`SlashRInv`) with a
/// clean diagonal gap against Tray's `SlashL`.
pub fn build_clipboard_pill(state: &State) -> Element<Msg> {
    let pill_hovered = matches!(
        state.hovered,
        HoverTarget::ClipboardBar | HoverTarget::CaffeineBadge
    );
    let pill_bg = if pill_hovered || state.clipboard.is_popup_open() {
        SURFACE0
    } else {
        MANTLE
    };

    let body = row()
        .key("clipboard-pill-body")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(pill_bg)
        .padding((px(0.0), px(6.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .child(build_clipboard_segment(state))
        .child_if(state.caffeine_active, || build_caffeine_badge(state));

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

/// Vertical stack of sharp capability-gated privacy indicator rectangles (`5x3px`, `0px` radius).
fn build_privacy_bars(state: &State) -> Element<Msg> {
    let p = &state.privacy;
    let has_mic_hw = state
        .audio
        .as_ref()
        .is_none_or(|a| !a.sources.is_empty());

    let mut dots: Vec<Color> = Vec::with_capacity(4);
    if state.has_camera_hw || p.camera_in_use {
        dots.push(if p.camera_in_use { GREEN } else { SURFACE1 });
    }
    if has_mic_hw || p.microphone_in_use || p.audio_capture_in_use {
        let col = if p.audio_capture_in_use {
            RED
        } else if p.microphone_in_use {
            PEACH
        } else {
            SURFACE1
        };
        dots.push(col);
    }
    // Screen share (Wayland screencast portal) is always relevant on Wayland.
    let share_dot = if p.screen_share_in_use {
        BLUE
    } else if state.share_picker.is_active() {
        PEACH
    } else {
        SURFACE1
    };
    dots.push(share_dot);
    // Location (GeoClue2) only occupies a slot when actively in use on desktop hosts.
    if p.location_in_use {
        dots.push(MAUVE);
    }

    column()
        .key("status-privacy-bars")
        .size((px(9.0), px(BAR_HEIGHT)))
        .gap(px(2.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .on_hover(Msg::Hover(HoverTarget::PrivacyStatus))
        .on_leave(Msg::Leave(HoverTarget::PrivacyStatus))
        .when(state.share_picker.is_active(), |col| {
            col.cursor(CursorShape::Pointer)
                .on_pointer_down(|ev| Some(Msg::PrivacyBarPointerDown(ev)))
        })
        .children(
            dots.into_iter()
                .map(|color| container().size((px(5.0), px(3.0))).fill(color)),
        )
        .into()
}

fn build_clipboard_segment(state: &State) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::ClipboardBar || state.clipboard.is_popup_open();
    let count = state.clipboard.entries.len();
    let icon_col = if hovered {
        MAUVE
    } else if count > 0 {
        TEXT
    } else {
        SUBTEXT1
    };

    // Compact icon + superscript count (`pangkat`) so the count stays clean and unobtrusive.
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
                .font(font_ui())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(icon_col)
                .position(Position::absolute(px(0.0), px(BAR_HEIGHT * 0.5)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child_if(count > 0, || {
            text(count.to_string())
                .font(font_ui_semibold())
                .font_size(px(7.5))
                .line_height(1.0)
                .color(if hovered { TEXT } else { MAUVE })
                .position(Position::absolute(px(12.0), px(3.0)))
        });

    row()
        .key("status-clipboard-btn")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::ClipboardBar))
        .on_leave(Msg::Leave(HoverTarget::ClipboardBar))
        .on_pointer_down(|ev| Some(Msg::ClipboardBarPointerDown(ev)))
        .child(icon_badge)
        .when_some(state.clipboard.latest_hex_color(), |seg, swatch_col| {
            seg.child(
                container()
                    .size((px(8.0), px(8.0)))
                    .fill(swatch_col)
                    .border(px(1.0), SURFACE1),
            )
        })
        .into()
}

fn build_caffeine_badge(state: &State) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::CaffeineBadge;
    stack()
        .key("status-caffeine-badge")
        .size((px(14.0), px(BAR_HEIGHT)))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::CaffeineBadge))
        .on_leave(Msg::Leave(HoverTarget::CaffeineBadge))
        .on_click(Msg::ToggleCaffeine)
        .child(
            text("\u{f0f4}")
                .font(font_ui())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered { TEXT } else { PEACH })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_share_picker_badge(state: &State, open: bool) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::PrivacyStatus;
    let col = if open || hovered { MAUVE } else { PEACH };
    stack()
        .key("status-share-picker-badge")
        .size((px(14.0), px(BAR_HEIGHT)))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::PrivacyStatus))
        .on_leave(Msg::Leave(HoverTarget::PrivacyStatus))
        .on_pointer_down(|ev| Some(Msg::PrivacyBarPointerDown(ev)))
        .child(
            text("\u{f108}")
                .font(font_ui())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(col)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_active_tool_badge(state: &State) -> Option<Element<Msg>> {
    let hovered = state.hovered == HoverTarget::ActiveToolBadge;
    if state.zoom.is_live() {
        let label = format!("{:.1}x", state.zoom.zoom);
        return Some(
            row()
                .key("status-live-zoom-badge")
                .size((Length::Auto, px(BAR_HEIGHT)))
                .gap(px(3.0))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::ActiveToolBadge))
                .on_leave(Msg::Leave(HoverTarget::ActiveToolBadge))
                .on_click(Msg::ActiveToolBadgeClick)
                .child(container().size((px(4.0), px(4.0))).fill(GREEN))
                .child(
                    text(label)
                        .font(font_ui_semibold())
                        .font_size(px(9.5))
                        .color(if hovered { TEXT } else { GREEN }),
                )
                .into(),
        );
    }

    let ws = state.active_workspace_key();
    if state.annotate.pinned_visible && state.annotate.has_strokes(&ws) {
        return Some(
            stack()
                .key("status-pinned-annotate-badge")
                .size((px(14.0), px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(HoverTarget::ActiveToolBadge))
                .on_leave(Msg::Leave(HoverTarget::ActiveToolBadge))
                .on_click(Msg::ActiveToolBadgeClick)
                .child(
                    text("\u{f040}")
                        .font(font_ui())
                        .font_size(px(10.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if hovered { TEXT } else { MAUVE })
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                )
                .into(),
        );
    }

    None
}

/// Formats a detailed multi-line hover tooltip for the privacy indicator column.
#[must_use]
pub fn privacy_tooltip(state: &State) -> String {
    let p = &state.privacy;
    let mut lines = Vec::with_capacity(p.active.len() + 2);
    if state.share_picker.is_active() {
        lines.push(String::from("Share Picker · Click to show/hide"));
    }
    if p.active.is_empty() {
        if lines.is_empty() {
            return String::from("Privacy · All sensors idle");
        }
        return lines.join("\n");
    }
    lines.push(String::from("Active Hardware Access"));
    for entry in &p.active {
        let kind = match entry.kind {
            PrivacyAccessKind::Camera => "Cam",
            PrivacyAccessKind::Microphone => "Mic",
            PrivacyAccessKind::AudioCapture => "Audio",
            PrivacyAccessKind::ScreenShare => "Screen",
            PrivacyAccessKind::Location => "Loc",
        };
        let app = if entry.app_name.is_empty() {
            entry.node_name.as_deref().unwrap_or("unknown")
        } else {
            entry.app_name.as_str()
        };
        lines.push(format!("{kind}: {app}"));
    }
    lines.join("\n")
}
