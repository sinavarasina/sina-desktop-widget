//! Sharp `0px` Catppuccin Mocha floating hover tooltip surface (`Size::auto()`, zero truncation).

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::modules::left::workspaces::hovered_workspace_tooltip;
use crate::modules::status_pill::privacy_tooltip;
use crate::theme::{
    CRUST, MAUVE, POPUP_TOP_MARGIN, SUBTEXT1, SURFACE1, TEXT, font_ui, font_ui_semibold,
};

/// Builds the floating hover tooltip surface for the currently hovered bar target.
/// Suppressed automatically while any modal popup or overlay menu is open.
pub fn build_tooltip_surface(state: &State) -> Option<Surface<Msg>> {
    if state.has_open_bar_popup() {
        return None;
    }

    let (body, left_anchor_margin) = match state.hovered {
        HoverTarget::SysInfo => (
            state
                .sysinfo
                .tooltip(state.cpu.as_ref(), state.memory.as_ref()),
            Some(
                state
                    .hover_anchor_x
                    .unwrap_or(38.0)
                    .clamp(8.0, (state.bar_width - 120.0).max(8.0)),
            ),
        ),
        HoverTarget::Workspace(_) | HoverTarget::NamedWs(_) | HoverTarget::SpecialWs(_) => (
            hovered_workspace_tooltip(state)?,
            Some(
                state
                    .hover_anchor_x
                    .unwrap_or(140.0)
                    .clamp(8.0, (state.bar_width - 140.0).max(8.0)),
            ),
        ),
        HoverTarget::WindowInfo => (
            state.window_info.tooltip(
                state
                    .booster
                    .tooltip_line(state.window_info.cgroup.as_ref()),
            ),
            Some(
                state
                    .hover_anchor_x
                    .unwrap_or(340.0)
                    .clamp(8.0, (state.bar_width - 160.0).max(8.0)),
            ),
        ),
        HoverTarget::Wireplumber => (state.wireplumber_metric().tooltip, None),
        HoverTarget::Cpu => (state.cpu_metric().tooltip, None),
        HoverTarget::Memory => (state.memory_metric().tooltip, None),
        HoverTarget::Network => (state.network_metric().tooltip, None),
        HoverTarget::Gpu => (state.gpu_metric().tooltip, None),
        HoverTarget::Disk => (state.disk_metric().tooltip, None),
        HoverTarget::Wifi => (state.wifi_metric().tooltip, None),
        HoverTarget::Bluetooth => (state.bluetooth_metric().tooltip, None),
        HoverTarget::PrivacyStatus => (privacy_tooltip(state), None),
        HoverTarget::VisualizerBar => (
            format!(
                "Audio Visualizer · {}\nLeft / Right-click: switch mode\nMiddle-click: disable",
                state.visualizer.mode.label()
            ),
            None,
        ),
        HoverTarget::ClipboardBar => {
            let n = state.clipboard.entries.len();
            let mode = state.clipboard.privacy_mode.label();
            let caff = if state.caffeine_active { "ON" } else { "OFF" };
            (
                format!(
                    "Clipboard ({n}) · {mode}\nLeft-click: history · Right-click: Awake ({caff})"
                ),
                None,
            )
        }
        HoverTarget::CaffeineBadge => (
            String::from("Keep-Awake active (idle-inhibit)\nClick to disable"),
            None,
        ),
        HoverTarget::ActiveToolBadge => {
            if state.zoom.is_live() {
                (
                    format!(
                        "Live Zoom active ({:.1}x)\nClick to exit",
                        state.zoom.zoom
                    ),
                    None,
                )
            } else {
                (
                    String::from("Pinned annotations visible\nClick to edit"),
                    None,
                )
            }
        }
        HoverTarget::TrayItem(idx) => {
            let entry = state.tray_items.get(idx)?;
            let text = if let Some(tip) = &entry.snapshot.tooltip
                && (!tip.title.is_empty() || !tip.description.is_empty())
            {
                if tip.description.is_empty() {
                    tip.title.clone()
                } else {
                    format!("{}\n{}", tip.title, tip.description)
                }
            } else if !entry.snapshot.title.is_empty() {
                entry.snapshot.title.clone()
            } else {
                entry.snapshot.id.clone()
            };
            (text, None)
        }
        _ => return None,
    };

    let (anchor, margin) = if let Some(left_margin) = left_anchor_margin {
        (
            Anchor::TOP | Anchor::LEFT,
            Edges::new(
                POPUP_TOP_MARGIN.logical_px(),
                0.logical_px(),
                0.logical_px(),
                left_margin.logical_px(),
            ),
        )
    } else {
        let right_margin = state
            .hovered
            .right_margin_hint(state.clock_alt, state.tray_items.len());
        (
            Anchor::TOP | Anchor::RIGHT,
            Edges::top_right(POPUP_TOP_MARGIN.logical_px(), right_margin.logical_px()),
        )
    };

    let mut card = column()
        .size(Size::auto())
        .fill(CRUST)
        .border_sides(BorderSides::per_side(
            Border::new(1.logical_px(), SURFACE1),
            Border::new(1.logical_px(), SURFACE1),
            Border::new(1.logical_px(), SURFACE1),
            Border::new(2.logical_px(), MAUVE),
        ))
        .padding((7.logical_px(), 10.logical_px()))
        .gap(2.logical_px());

    for (line_idx, line) in body.lines().enumerate() {
        let display_line = if line.is_empty() { " " } else { line };
        let is_title = line_idx == 0;
        card = card.child(
            Text::new(display_line.to_owned())
                .font(if is_title {
                    font_ui_semibold()
                } else {
                    font_ui()
                })
                .font_size(11.logical_px())
                .line_height(1.2)
                .color(if is_title { TEXT } else { SUBTEXT1 }),
        );
    }

    Some(
        Surface::floating("bar-tooltip", Output::Primary)
            .layer(Layer::Overlay)
            .ignore_exclusive_zone()
            .anchor(anchor)
            .margin(margin)
            .size(Size::auto())
            .input_mode(InputMode::PassThrough)
            .keyboard_interactivity(KeyboardInteractivity::None)
            .background(Color::TRANSPARENT)
            .child(card),
    )
}
