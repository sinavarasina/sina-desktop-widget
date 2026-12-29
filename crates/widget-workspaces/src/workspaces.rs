//! Unified Hyprland workspace strip with layout-coded active accent, fullscreen dot,
//! special scratchpad indicator, and rich hover tooltips.

use sina_core::palette::ThemePalette;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{HostEnv, SharedSnapshots};
use sina_ui::text::marquee_slice;
use sina_ui::theme::BAR_HEIGHT;
use waywi::prelude::*;

use crate::WorkspacesMsg;

const ACTIVE_TRI_W: f32 = 7.0;
const ACTIVE_TRI_H: f32 = 3.5;
const FULLSCREEN_DOT_SIZE: f32 = 2.5;

/// Maps Hyprland v0.57+ workspace tiling layout to a harmonious semantic palette accent:
/// - `Dwindle` / `Unknown` -> `palette.accent`
/// - `Master` -> `palette.blue`
/// - `Scrolling` -> `palette.teal`
/// - `Monocle` -> `palette.peach`
/// - `Custom(_)` -> `palette.green`
#[must_use]
pub const fn layout_accent_color(layout: &HyprlandLayout, palette: &ThemePalette) -> Color {
    match layout {
        HyprlandLayout::Dwindle | HyprlandLayout::Unknown => palette.accent,
        HyprlandLayout::Master => palette.blue,
        HyprlandLayout::Scrolling => palette.teal,
        HyprlandLayout::Monocle => palette.peach,
        HyprlandLayout::Custom(_) => palette.green,
    }
}

/// Resolves the currently active positive numbered workspace ID from shared snapshots.
#[must_use]
pub fn resolve_active_ws_id(snapshots: &SharedSnapshots) -> i32 {
    let active_ws = snapshots
        .workspaces
        .iter()
        .find(|w| w.focused && !w.is_special() && w.id.get() > 0)
        .or_else(|| {
            snapshots
                .workspaces
                .iter()
                .find(|w| !w.is_special() && w.id.get() == snapshots.active_ws_id)
        });
    active_ws.map_or(snapshots.active_ws_id.max(1), |w| w.id.get())
}

/// Returns named workspaces sorted lexicographically by name.
#[must_use]
pub fn named_workspaces(snapshots: &SharedSnapshots) -> Vec<&WorkspaceInfo> {
    let mut list: Vec<&WorkspaceInfo> = snapshots
        .workspaces
        .iter()
        .filter(|w| w.is_named())
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

/// Returns visible special scratchpad workspaces (populated or currently active), sorted by name.
#[must_use]
pub fn special_workspaces(snapshots: &SharedSnapshots) -> Vec<&WorkspaceInfo> {
    let mut list: Vec<&WorkspaceInfo> = snapshots
        .workspaces
        .iter()
        .filter(|w| {
            w.is_special()
                && (w.windows > 0 || snapshots.active_special.as_deref() == Some(w.name.as_str()))
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

#[must_use]
fn named_display_label(ws: &WorkspaceInfo) -> &str {
    ws.name
        .strip_prefix("name:")
        .unwrap_or(ws.name.as_str())
        .trim()
}

/// Formats a concise multi-line tooltip for a normal, renamed, named, or special workspace.
#[must_use]
pub fn format_workspace_tooltip(ws: Option<&WorkspaceInfo>, fallback_id: i32) -> String {
    let Some(ws) = ws else {
        return format!("Workspace {fallback_id}");
    };

    let title = if let Some(sp) = ws.special_name() {
        if sp.is_empty() {
            String::from("Special")
        } else {
            format!("Special: {sp}")
        }
    } else if ws.is_named() {
        let label = named_display_label(ws);
        if label.is_empty() {
            String::from("Workspace")
        } else {
            format!("Workspace {label}")
        }
    } else {
        let id = ws.id.get();
        let trimmed_name = ws.name.trim();
        if !trimmed_name.is_empty() && trimmed_name != id.to_string() {
            format!("Workspace {id} ({trimmed_name})")
        } else {
            format!("Workspace {id}")
        }
    };

    let header = if ws.layout.is_known() {
        format!("{title} \u{00b7} {}", ws.layout.as_str())
    } else {
        title
    };

    let mut flags = Vec::new();
    if ws.has_fullscreen {
        flags.push("fullscreen");
    }
    if ws.is_persistent {
        flags.push("persistent");
    }
    let flags_suffix = if flags.is_empty() {
        String::new()
    } else {
        format!(" ({})", flags.join(", "))
    };

    let mut lines = vec![header, format!("Windows: {}{flags_suffix}", ws.windows)];
    let last = ws.last_window_title.trim();
    if !last.is_empty() {
        lines.push(format!("Last: {}", marquee_slice(last, 42, 0)));
    }
    lines.join("\n")
}

/// Stable 64-bit identity key for named and special workspaces (immune to list index shifts
/// and Hyprland v0.57+ workspaces sharing `id == 0`).
#[must_use]
pub fn workspace_stable_key(ws: &WorkspaceInfo) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in ws.name.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Resolves the tooltip text for whichever workspace target is currently hovered.
#[must_use]
pub fn hovered_workspace_tooltip(
    target: BarHoverTarget,
    snapshots: &SharedSnapshots,
) -> Option<String> {
    match target {
        BarHoverTarget::Workspace(id) => {
            let ws = snapshots
                .workspaces
                .iter()
                .find(|w| !w.is_special() && !w.is_named() && w.id.get() == id);
            Some(format_workspace_tooltip(ws, id))
        }
        BarHoverTarget::NamedWs(key) => {
            let ws = named_workspaces(snapshots)
                .into_iter()
                .find(|w| workspace_stable_key(w) == key)?;
            Some(format_workspace_tooltip(Some(ws), 0))
        }
        BarHoverTarget::SpecialWs(key) => {
            let ws = special_workspaces(snapshots)
                .into_iter()
                .find(|w| workspace_stable_key(w) == key)?;
            Some(format_workspace_tooltip(Some(ws), 0))
        }
        _ => None,
    }
}

pub(crate) fn build_workspaces(env: &HostEnv<'_>) -> Element<WorkspacesMsg> {
    let snapshots = env.snapshots;
    let palette = env.palette;

    let named_focused = snapshots
        .workspaces
        .iter()
        .any(|w| w.is_named() && w.focused);
    let active_id = resolve_active_ws_id(snapshots);
    let mut ids: Vec<i32> = snapshots
        .workspaces
        .iter()
        .filter(|w| !w.is_special() && !w.is_named())
        .map(|w| w.id.get())
        .filter(|&id| id > 0)
        .collect();
    if !named_focused && active_id > 0 && !ids.contains(&active_id) {
        ids.push(active_id);
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() && named_workspaces(snapshots).is_empty() {
        ids.push(1);
    }

    let named = named_workspaces(snapshots);
    let specials = special_workspaces(snapshots);

    row()
        .key("ws-strip")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(palette.mantle)
        .padding((px(0.0), px(2.0)))
        .align(Align::Center)
        .on_scroll(|sc| Some(WorkspacesMsg::WorkspaceScroll(sc)))
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Middle))
                .then_some(WorkspacesMsg::SwitchWorkspacePrevious)
        })
        .on_pointer_move(|ev| {
            let left = (ev.position.x.get() - ev.local_position.x.get()).max(8.0);
            Some(WorkspacesMsg::HoverAnchorX(left))
        })
        .children(ids.into_iter().map(|id| {
            let ws = snapshots
                .workspaces
                .iter()
                .find(|w| !w.is_special() && !w.is_named() && w.id.get() == id);
            let is_active = !named_focused && id == active_id;
            let accent = ws.map_or(palette.accent, |w| layout_accent_color(&w.layout, palette));
            let has_fullscreen = ws.is_some_and(|w| w.has_fullscreen);

            let target = BarHoverTarget::Workspace(id);
            let is_hovered = env.is_hovered(target);
            let fg = if is_active {
                accent
            } else if is_hovered {
                palette.text
            } else {
                palette.subtext0
            };
            let font = if is_active {
                env.fonts.ui_bold.clone()
            } else {
                env.fonts.ui.clone()
            };

            let label = row()
                .size((Length::Auto, px(BAR_HEIGHT)))
                .padding(Edges::new(
                    px(0.0),
                    px(5.0),
                    px(if is_active { 1.5 } else { 0.0 }),
                    px(5.0),
                ))
                .align(Align::Center)
                .child(
                    text(format!("{id}"))
                        .font(font)
                        .font_size(px(12.0))
                        .line_height(1.15)
                        .color(fg),
                );

            stack()
                .key(("ws-item", id))
                .size((Length::Auto, px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(WorkspacesMsg::Hover(target))
                .on_leave(WorkspacesMsg::Leave(target))
                .on_pointer_down(move |ev| match ev.button {
                    Some(MouseButton::Left) => {
                        Some(WorkspacesMsg::SwitchWorkspace(WorkspaceId::new(id)))
                    }
                    Some(MouseButton::Middle) => Some(WorkspacesMsg::SwitchWorkspacePrevious),
                    _ => None,
                })
                .child(label)
                .child_if(has_fullscreen, || {
                    fullscreen_dot(if is_active { accent } else { palette.peach })
                })
                .child_if(is_active, || {
                    active_triangle(
                        ("ws-active-tri", u64::from(id.unsigned_abs())),
                        palette.cache_key_u8(),
                        accent,
                    )
                })
        }))
        .children(named.iter().map(|ws| {
            let ws_key = workspace_stable_key(ws);
            let is_active = ws.focused;
            let accent = layout_accent_color(&ws.layout, palette);
            let target = BarHoverTarget::NamedWs(ws_key);
            let is_hovered = env.is_hovered(target);
            let fg = if is_active {
                accent
            } else if is_hovered {
                palette.text
            } else {
                palette.subtext0
            };
            let font = if is_active {
                env.fonts.ui_bold.clone()
            } else {
                env.fonts.ui.clone()
            };
            let display = marquee_slice(named_display_label(ws), 8, 0);
            let spec = ws.target_spec();

            stack()
                .key(("ws-named", ws_key))
                .size((Length::Auto, px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(WorkspacesMsg::Hover(target))
                .on_leave(WorkspacesMsg::Leave(target))
                .on_pointer_down(move |ev| match ev.button {
                    Some(MouseButton::Left) => {
                        Some(WorkspacesMsg::SwitchWorkspaceNamed(spec.clone()))
                    }
                    Some(MouseButton::Middle) => Some(WorkspacesMsg::SwitchWorkspacePrevious),
                    _ => None,
                })
                .child(
                    row()
                        .size((Length::Auto, px(BAR_HEIGHT)))
                        .padding(Edges::new(
                            px(0.0),
                            px(5.0),
                            px(if is_active { 1.5 } else { 0.0 }),
                            px(5.0),
                        ))
                        .align(Align::Center)
                        .child(
                            text(display)
                                .font(font)
                                .font_size(px(11.0))
                                .line_height(1.15)
                                .color(fg),
                        ),
                )
                .child_if(ws.has_fullscreen, || {
                    fullscreen_dot(if is_active { accent } else { palette.peach })
                })
                .child_if(is_active, || {
                    active_triangle(("ws-named-tri", ws_key), palette.cache_key_u8(), accent)
                })
        }))
        .when(!specials.is_empty(), |strip| {
            strip
                .child(container().size((px(1.0), px(10.0))).fill(palette.surface1))
                .children(specials.iter().map(|ws| {
                    let ws_key = workspace_stable_key(ws);
                    let is_shown = snapshots.active_special.as_deref() == Some(ws.name.as_str());
                    let accent = layout_accent_color(&ws.layout, palette);
                    let target = BarHoverTarget::SpecialWs(ws_key);
                    let is_hovered = env.is_hovered(target);
                    let fg = if is_shown {
                        accent
                    } else if is_hovered {
                        palette.text
                    } else {
                        palette.overlay0
                    };
                    let special_name = ws.name.clone();

                    stack()
                        .key(("ws-special", ws_key))
                        .size((Length::Auto, px(BAR_HEIGHT)))
                        .cursor(CursorShape::Pointer)
                        .on_hover(WorkspacesMsg::Hover(target))
                        .on_leave(WorkspacesMsg::Leave(target))
                        .on_pointer_down(move |ev| match ev.button {
                            Some(MouseButton::Left) => {
                                Some(WorkspacesMsg::ToggleSpecialWorkspace(special_name.clone()))
                            }
                            Some(MouseButton::Middle) => {
                                Some(WorkspacesMsg::SwitchWorkspacePrevious)
                            }
                            _ => None,
                        })
                        .child(
                            row()
                                .size((Length::Auto, px(BAR_HEIGHT)))
                                .padding(Edges::new(
                                    px(0.0),
                                    px(5.0),
                                    px(if is_shown { 1.5 } else { 0.0 }),
                                    px(5.0),
                                ))
                                .align(Align::Center)
                                .child(
                                    text("\u{f005}")
                                        .font(env.fonts.ui.clone())
                                        .font_size(px(10.0))
                                        .bounds_mode(TextBoundsMode::Optical)
                                        .color(fg),
                                ),
                        )
                        .child_if(ws.has_fullscreen, || {
                            fullscreen_dot(if is_shown { accent } else { palette.peach })
                        })
                        .child_if(is_shown, || {
                            active_triangle(
                                ("ws-special-tri", ws_key),
                                palette.cache_key_u8(),
                                accent,
                            )
                        })
                }))
        })
        .into()
}

fn fullscreen_dot(color: Color) -> Element<WorkspacesMsg> {
    container()
        .size((px(FULLSCREEN_DOT_SIZE), px(FULLSCREEN_DOT_SIZE)))
        .corner_radius(px(FULLSCREEN_DOT_SIZE * 0.5))
        .fill(color)
        .position(Position::relative_to_parent(pct(100.0), pct(0.0)).with_offset(px(-2.5), px(3.5)))
        .anchor(ElementAnchor::TopRight)
        .into()
}

fn active_triangle(
    key: (&'static str, u64),
    palette_key: u8,
    color: Color,
) -> Element<WorkspacesMsg> {
    let fillet = sina_core::palette::current_edge_radii().sep_fillet;
    canvas((px(ACTIVE_TRI_W), px(ACTIVE_TRI_H)), move |p| {
        let mut pb = PathBuilder::new();
        if fillet > 0.05 {
            let tip_r = (fillet * 0.28).clamp(0.4, 2.2);
            pb.move_to(px(0.0), px(ACTIVE_TRI_H))
                .line_to(px(ACTIVE_TRI_W * 0.5 - tip_r), px(tip_r))
                .quad_to(
                    px(ACTIVE_TRI_W * 0.5),
                    px(0.0),
                    px(ACTIVE_TRI_W * 0.5 + tip_r),
                    px(tip_r),
                )
                .line_to(px(ACTIVE_TRI_W), px(ACTIVE_TRI_H))
                .close();
        } else {
            pb.move_to(px(0.0), px(ACTIVE_TRI_H))
                .line_to(px(ACTIVE_TRI_W * 0.5), px(0.0))
                .line_to(px(ACTIVE_TRI_W), px(ACTIVE_TRI_H))
                .close();
        }
        p.fill_path(&pb, color);
    })
    .cache_key((key, palette_key, color, fillet.to_bits()))
    .key(key)
    .position(Position::relative_to_parent(pct(50.0), pct(100.0)))
    .anchor(ElementAnchor::BottomCenter)
    .into()
}

#[cfg(test)]
mod tests {
    use sina_core::palette::{CATPPUCCIN_MOCHA, MONOTONE};
    use sina_core::types::BarHoverTarget;
    use sina_core::widget::SharedSnapshots;
    use waywi::prelude::*;

    use super::{
        format_workspace_tooltip, hovered_workspace_tooltip, layout_accent_color, named_workspaces,
        resolve_active_ws_id, special_workspaces, workspace_stable_key,
    };

    #[test]
    fn layout_accent_color_maps_all_variants_to_active_palette() {
        for pal in [&CATPPUCCIN_MOCHA, &MONOTONE] {
            assert_eq!(
                layout_accent_color(&HyprlandLayout::Dwindle, pal),
                pal.accent
            );
            assert_eq!(
                layout_accent_color(&HyprlandLayout::Unknown, pal),
                pal.accent
            );
            assert_eq!(layout_accent_color(&HyprlandLayout::Master, pal), pal.blue);
            assert_eq!(
                layout_accent_color(&HyprlandLayout::Scrolling, pal),
                pal.teal
            );
            assert_eq!(
                layout_accent_color(&HyprlandLayout::Monocle, pal),
                pal.peach
            );
            assert_eq!(
                layout_accent_color(&HyprlandLayout::Custom(String::from("hy3")), pal),
                pal.green
            );
        }
    }

    #[test]
    fn formats_tooltips_and_resolves_stable_keys_for_numbered_named_and_special_workspaces() {
        let renamed = WorkspaceInfo {
            id: WorkspaceId::new(2),
            name: String::from("dev"),
            monitor: String::from("eDP-1"),
            windows: 2,
            has_fullscreen: true,
            last_window_title: String::from("Firefox"),
            layout: HyprlandLayout::Master,
            focused: false,
            ..WorkspaceInfo::default()
        };
        let named = WorkspaceInfo {
            id: WorkspaceId::new(0),
            address: String::from("name:code"),
            workspace_type: WorkspaceType::Named,
            name: String::from("code"),
            monitor: String::from("eDP-1"),
            windows: 1,
            last_window_title: String::from("nvim"),
            layout: HyprlandLayout::Scrolling,
            ..WorkspaceInfo::default()
        };
        let special = WorkspaceInfo {
            id: WorkspaceId::new(0),
            address: String::from("special:magic"),
            workspace_type: WorkspaceType::Special,
            name: String::from("special:magic"),
            monitor: String::from("eDP-1"),
            windows: 1,
            last_window_title: String::from("foot"),
            layout: HyprlandLayout::Dwindle,
            ..WorkspaceInfo::default()
        };

        let named_key = workspace_stable_key(&named);
        let special_key = workspace_stable_key(&special);
        assert_ne!(named_key, special_key);

        let snapshots = SharedSnapshots {
            workspaces: vec![
                WorkspaceInfo {
                    id: WorkspaceId::new(1),
                    name: String::from("1"),
                    focused: true,
                    ..WorkspaceInfo::default()
                },
                renamed,
                named,
                special,
            ],
            active_ws_id: 1,
            ..SharedSnapshots::default()
        };

        assert_eq!(resolve_active_ws_id(&snapshots), 1);
        assert_eq!(named_workspaces(&snapshots).len(), 1);
        assert_eq!(special_workspaces(&snapshots).len(), 1);

        let ws2_tip = hovered_workspace_tooltip(BarHoverTarget::Workspace(2), &snapshots)
            .expect("workspace 2 tooltip");
        assert!(ws2_tip.contains("Workspace 2 (dev) \u{00b7} master"));
        assert!(ws2_tip.contains("Windows: 2 (fullscreen)"));
        assert!(ws2_tip.contains("Last: Firefox"));

        let named_tip = hovered_workspace_tooltip(BarHoverTarget::NamedWs(named_key), &snapshots)
            .expect("named workspace tooltip");
        assert!(named_tip.contains("Workspace code \u{00b7} scrolling"));
        assert!(named_tip.contains("Last: nvim"));

        let special_tip =
            hovered_workspace_tooltip(BarHoverTarget::SpecialWs(special_key), &snapshots)
                .expect("special workspace tooltip");
        assert!(special_tip.contains("Special: magic \u{00b7} dwindle"));
        assert!(special_tip.contains("Last: foot"));

        assert_eq!(format_workspace_tooltip(None, 9), "Workspace 9");
        assert_eq!(
            hovered_workspace_tooltip(BarHoverTarget::Logo, &snapshots),
            None
        );
    }
}
