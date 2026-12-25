//! Unified Hyprland workspace strip with layout-coded active accent, fullscreen dot,
//! special scratchpad indicator, and rich hover tooltips.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, BLUE, GREEN, MANTLE, MAUVE, OVERLAY0, PEACH, SUBTEXT0, SURFACE1, TEAL, TEXT,
    font_ui, font_ui_bold,
};
use crate::widgets::text::marquee_slice;

const ACTIVE_TRI_W: f32 = 7.0;
const ACTIVE_TRI_H: f32 = 3.5;
const FULLSCREEN_DOT_SIZE: f32 = 2.5;

/// Maps Hyprland v0.57+ workspace tiling layout to a harmonious Catppuccin Mocha accent:
/// - `Dwindle` / `Unknown` → Mauve
/// - `Master` → Blue
/// - `Scrolling` → Teal
/// - `Monocle` → Peach
/// - `Custom(_)` → Green
#[must_use]
pub const fn layout_accent_color(layout: &HyprlandLayout) -> Color {
    match layout {
        HyprlandLayout::Dwindle | HyprlandLayout::Unknown => MAUVE,
        HyprlandLayout::Master => BLUE,
        HyprlandLayout::Scrolling => TEAL,
        HyprlandLayout::Monocle => PEACH,
        HyprlandLayout::Custom(_) => GREEN,
    }
}

pub fn resolve_active_ws_id(state: &State) -> i32 {
    let active_ws = state
        .workspaces
        .iter()
        .find(|w| w.focused && !w.is_special() && w.id.get() > 0)
        .or_else(|| {
            state
                .workspaces
                .iter()
                .find(|w| !w.is_special() && w.id.get() == state.active_ws_id)
        });
    active_ws.map_or(state.active_ws_id.max(1), |w| w.id.get())
}

#[must_use]
pub fn named_workspaces(state: &State) -> Vec<&WorkspaceInfo> {
    let mut list: Vec<&WorkspaceInfo> = state
        .workspaces
        .iter()
        .filter(|w| w.is_named())
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

#[must_use]
pub fn special_workspaces(state: &State) -> Vec<&WorkspaceInfo> {
    let mut list: Vec<&WorkspaceInfo> = state
        .workspaces
        .iter()
        .filter(|w| {
            w.is_special()
                && (w.windows > 0 || state.active_special.as_deref() == Some(w.name.as_str()))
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
        format!("{title} · {}", ws.layout.as_str())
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
pub fn hovered_workspace_tooltip(state: &State) -> Option<String> {
    match state.hovered {
        HoverTarget::Workspace(id) => {
            let ws = state
                .workspaces
                .iter()
                .find(|w| !w.is_special() && !w.is_named() && w.id.get() == id);
            Some(format_workspace_tooltip(ws, id))
        }
        HoverTarget::NamedWs(key) => {
            let ws = named_workspaces(state)
                .into_iter()
                .find(|w| workspace_stable_key(w) == key)?;
            Some(format_workspace_tooltip(Some(ws), 0))
        }
        HoverTarget::SpecialWs(key) => {
            let ws = special_workspaces(state)
                .into_iter()
                .find(|w| workspace_stable_key(w) == key)?;
            Some(format_workspace_tooltip(Some(ws), 0))
        }
        _ => None,
    }
}

pub fn build_workspaces(state: &State) -> Element<Msg> {
    let named_focused = state.workspaces.iter().any(|w| w.is_named() && w.focused);
    let active_id = resolve_active_ws_id(state);
    let mut ids: Vec<i32> = state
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
    if ids.is_empty() && named_workspaces(state).is_empty() {
        ids.push(1);
    }

    let named = named_workspaces(state);
    let specials = special_workspaces(state);

    row()
        .key("ws-strip")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .fill(MANTLE)
        .padding((px(0.0), px(2.0)))
        .align(Align::Center)
        .on_scroll(|sc| Some(Msg::WorkspaceScroll(sc)))
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Middle)).then_some(Msg::SwitchWorkspacePrevious)
        })
        .on_pointer_move(|ev| {
            let left = (ev.position.x.get() - ev.local_position.x.get()).max(8.0);
            Some(Msg::HoverAnchorX(left))
        })
        .children(ids.into_iter().map(|id| {
            let ws = state
                .workspaces
                .iter()
                .find(|w| !w.is_special() && !w.is_named() && w.id.get() == id);
            let is_active = !named_focused && id == active_id;
            let accent = ws.map_or(MAUVE, |w| layout_accent_color(&w.layout));
            let has_fullscreen = ws.is_some_and(|w| w.has_fullscreen);

            let target = HoverTarget::Workspace(id);
            let is_hovered = state.hovered == target;
            let fg = if is_active {
                accent
            } else if is_hovered {
                TEXT
            } else {
                SUBTEXT0
            };
            let font = if is_active {
                font_ui_bold()
            } else {
                font_ui()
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
                .on_hover(Msg::Hover(target))
                .on_leave(Msg::Leave(target))
                .on_pointer_down(move |ev| match ev.button {
                    Some(MouseButton::Left) => Some(Msg::SwitchWorkspace(WorkspaceId::new(id))),
                    Some(MouseButton::Middle) => Some(Msg::SwitchWorkspacePrevious),
                    _ => None,
                })
                .child(label)
                .child_if(has_fullscreen, || {
                    fullscreen_dot(if is_active { accent } else { PEACH })
                })
                .child_if(is_active, || active_triangle(("ws-active-tri", id), accent))
        }))
        .children(named.iter().map(|ws| {
            let ws_key = workspace_stable_key(ws);
            let is_active = ws.focused;
            let accent = layout_accent_color(&ws.layout);
            let target = HoverTarget::NamedWs(ws_key);
            let is_hovered = state.hovered == target;
            let fg = if is_active {
                accent
            } else if is_hovered {
                TEXT
            } else {
                SUBTEXT0
            };
            let font = if is_active {
                font_ui_bold()
            } else {
                font_ui()
            };
            let display = marquee_slice(named_display_label(ws), 8, 0);
            let spec = ws.target_spec();

            stack()
                .key(("ws-named", ws_key))
                .size((Length::Auto, px(BAR_HEIGHT)))
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(target))
                .on_leave(Msg::Leave(target))
                .on_pointer_down(move |ev| match ev.button {
                    Some(MouseButton::Left) => Some(Msg::SwitchWorkspaceNamed(spec.clone())),
                    Some(MouseButton::Middle) => Some(Msg::SwitchWorkspacePrevious),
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
                    fullscreen_dot(if is_active { accent } else { PEACH })
                })
                .child_if(is_active, || {
                    active_triangle(("ws-named-tri", ws_key as i32), accent)
                })
        }))
        .when(!specials.is_empty(), |strip| {
            strip
                .child(container().size((px(1.0), px(10.0))).fill(SURFACE1))
                .children(specials.iter().map(|ws| {
                    let ws_key = workspace_stable_key(ws);
                    let is_shown = state.active_special.as_deref() == Some(ws.name.as_str());
                    let accent = layout_accent_color(&ws.layout);
                    let target = HoverTarget::SpecialWs(ws_key);
                    let is_hovered = state.hovered == target;
                    let fg = if is_shown {
                        accent
                    } else if is_hovered {
                        TEXT
                    } else {
                        OVERLAY0
                    };
                    let special_name = ws.name.clone();

                    stack()
                        .key(("ws-special", ws_key))
                        .size((Length::Auto, px(BAR_HEIGHT)))
                        .cursor(CursorShape::Pointer)
                        .on_hover(Msg::Hover(target))
                        .on_leave(Msg::Leave(target))
                        .on_pointer_down(move |ev| match ev.button {
                            Some(MouseButton::Left) => {
                                Some(Msg::ToggleSpecialWorkspace(special_name.clone()))
                            }
                            Some(MouseButton::Middle) => Some(Msg::SwitchWorkspacePrevious),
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
                                        .font(font_ui())
                                        .font_size(px(10.0))
                                        .bounds_mode(TextBoundsMode::Optical)
                                        .color(fg),
                                ),
                        )
                        .child_if(ws.has_fullscreen, || {
                            fullscreen_dot(if is_shown { accent } else { PEACH })
                        })
                        .child_if(is_shown, || {
                            active_triangle(("ws-special-tri", ws_key as i32), accent)
                        })
                }))
        })
        .into()
}

fn fullscreen_dot(color: Color) -> Element<Msg> {
    container()
        .size((px(FULLSCREEN_DOT_SIZE), px(FULLSCREEN_DOT_SIZE)))
        .corner_radius(px(FULLSCREEN_DOT_SIZE * 0.5))
        .fill(color)
        .position(
            Position::relative_to_parent(pct(100.0), pct(0.0))
                .with_offset(px(-2.5), px(3.5)),
        )
        .anchor(ElementAnchor::TopRight)
        .into()
}

fn active_triangle(key: (&'static str, i32), color: Color) -> Element<Msg> {
    canvas((px(ACTIVE_TRI_W), px(ACTIVE_TRI_H)), move |p| {
        let mut pb = PathBuilder::new();
        pb.move_to(px(0.0), px(ACTIVE_TRI_H))
            .line_to(px(ACTIVE_TRI_W * 0.5), px(0.0))
            .line_to(px(ACTIVE_TRI_W), px(ACTIVE_TRI_H))
            .close();
        p.fill_path(&pb, color);
    })
    .cache_key((key, color))
    .key(key)
    .position(Position::relative_to_parent(pct(50.0), pct(100.0)))
    .anchor(ElementAnchor::BottomCenter)
    .into()
}
