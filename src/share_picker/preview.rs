//! Pluggable preview layer for Share Picker supporting:
//! - Native per-window live screencopy (`ScreencopyTarget::ToplevelIdentifier` / `Toplevel`)
//! - Live output / region screencopy (`ScreencopyTarget::Output` / `Region`)
//! - Workspace tiled-layout schematic + lead-window live thumbnail for off-screen workspaces
//! - Graceful XDG icon + metadata fallback when compositor lacks `Capability::ToplevelScreencopy`

use waywi::prelude::*;

use super::protocol::PickerWindow;

/// Normalized window box inside a workspace schematic mini-map (`0.0..=1.0` coordinates).
#[derive(Debug, Clone, PartialEq)]
pub struct SchematicWindow {
    pub x_norm: f32,
    pub y_norm: f32,
    pub w_norm: f32,
    pub h_norm: f32,
    pub label: String,
    pub focused: bool,
}

/// Pluggable preview payload rendered in the right-hand Share Picker preview panel.
#[derive(Debug, Clone)]
pub enum PreviewContent {
    Loading,
    LiveImage {
        asset: ImageAsset,
        width: u32,
        height: u32,
        source_label: &'static str,
    },
    WindowFallback {
        class: String,
        title: String,
        workspace_label: String,
        dims: Option<(i32, i32)>,
    },
    WorkspaceSchematic {
        windows: Vec<SchematicWindow>,
        lead_preview: Option<ImageAsset>,
    },
    RegionEmpty,
}

/// Matches a [`PickerWindow`] against `waywi`'s live [`ForeignToplevelInfo`] snapshot to produce
/// the most direct per-window [`ScreencopyTarget`] (`ToplevelIdentifier` preferred for O(1) exact
/// lookup, falling back to `Toplevel(ForeignToplevelId)`).
#[must_use]
pub fn match_window_to_toplevel(
    win: &PickerWindow,
    toplevels: &[ForeignToplevelInfo],
) -> Option<ScreencopyTarget> {
    // 1. Exact compositor identifier match (`ext_foreign_toplevel_list_v1::identifier` / `stableId`).
    if let Some(ref handle) = win.handle {
        let trimmed = handle.trim().trim_start_matches("0x");
        if let Some(info) = toplevels.iter().find(|t| {
            t.identifier.as_deref().is_some_and(|id| {
                id == handle.as_str()
                    || id.trim_start_matches("0x").eq_ignore_ascii_case(trimmed)
            })
        }) {
            return Some(toplevel_target_for(info));
        }
    }

    // 2. Exact `(app_id, title)` pair match.
    if let Some(info) = toplevels.iter().find(|t| {
        !win.class.is_empty()
            && t.app_id.eq_ignore_ascii_case(&win.class)
            && t.title == win.title
    }) {
        return Some(toplevel_target_for(info));
    }

    // 3. Unique `app_id` match when title changed slightly between XDPH launch and snapshot.
    if !win.class.is_empty() {
        let mut matches = toplevels
            .iter()
            .filter(|t| t.app_id.eq_ignore_ascii_case(&win.class));
        if let Some(first) = matches.next()
            && matches.next().is_none()
        {
            return Some(toplevel_target_for(first));
        }
    }

    // 4. Exact title match fallback (e.g. XWayland apps with differing WM_CLASS).
    if !win.title.is_empty()
        && let Some(info) = toplevels.iter().find(|t| t.title == win.title)
    {
        return Some(toplevel_target_for(info));
    }

    None
}

#[must_use]
fn toplevel_target_for(info: &ForeignToplevelInfo) -> ScreencopyTarget {
    if let Some(ref ident) = info.identifier
        && !ident.is_empty()
    {
        ScreencopyTarget::ToplevelIdentifier(ident.clone())
    } else {
        ScreencopyTarget::Toplevel(info.id)
    }
}

/// Crops a rectangular sub-region (in logical output coordinates) from a captured RGBA8 frame.
#[must_use]
pub fn crop_rgba_region(
    frame: &ScreencopyFrame,
    logical_out_w: f32,
    logical_out_h: f32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
) -> Option<(Vec<u8>, u32, u32)> {
    if frame.width == 0 || frame.height == 0 || logical_out_w <= 0.0 || logical_out_h <= 0.0 {
        return None;
    }
    let sx = frame.width as f32 / logical_out_w;
    let sy = frame.height as f32 / logical_out_h;
    let px = ((rx * sx).round().max(0.0) as u32).min(frame.width.saturating_sub(1));
    let py = ((ry * sy).round().max(0.0) as u32).min(frame.height.saturating_sub(1));
    let pw = ((rw * sx).round().max(1.0) as u32).min(frame.width - px);
    let ph = ((rh * sy).round().max(1.0) as u32).min(frame.height - py);
    if pw == 0 || ph == 0 {
        return None;
    }
    let mut out = vec![0u8; (pw as usize) * (ph as usize) * 4];
    let src_stride = frame.stride as usize;
    let dst_stride = (pw as usize) * 4;
    for row in 0..ph as usize {
        let src_off = (py as usize + row) * src_stride + (px as usize) * 4;
        let dst_off = row * dst_stride;
        if let Some(slice) = frame.rgba.get(src_off..src_off + dst_stride) {
            out[dst_off..dst_off + dst_stride].copy_from_slice(slice);
        }
    }
    Some((out, pw, ph))
}

#[cfg(test)]
mod tests {
    use waywi::wayland_ext::{ForeignToplevelId, ForeignToplevelInfo, ForeignToplevelState};

    use super::*;

    #[test]
    fn matches_window_by_identifier_first_then_app_id_and_title() {
        let toplevels = vec![
            ForeignToplevelInfo {
                id: ForeignToplevelId(10),
                identifier: Some(String::from("18000006")),
                title: String::from("foot"),
                app_id: String::from("footclient"),
                state: ForeignToplevelState::empty(),
                outputs: Vec::new(),
                parent: None,
                can_control: true,
            },
            ForeignToplevelInfo {
                id: ForeignToplevelId(11),
                identifier: None,
                title: String::from("Docs — Firefox"),
                app_id: String::from("firefox"),
                state: ForeignToplevelState::empty(),
                outputs: Vec::new(),
                parent: None,
                can_control: true,
            },
        ];

        let w1 = PickerWindow {
            id: String::from("100"),
            class: String::from("footclient"),
            title: String::from("foot"),
            handle: Some(String::from("18000006")),
            workspace_id: Some(2),
            workspace_name: Some(String::from("2")),
            bounds: None,
        };
        assert_eq!(
            match_window_to_toplevel(&w1, &toplevels),
            Some(ScreencopyTarget::ToplevelIdentifier(String::from("18000006")))
        );

        let w2 = PickerWindow {
            id: String::from("101"),
            class: String::from("firefox"),
            title: String::from("Docs — Firefox"),
            handle: None,
            workspace_id: Some(1),
            workspace_name: Some(String::from("1")),
            bounds: None,
        };
        assert_eq!(
            match_window_to_toplevel(&w2, &toplevels),
            Some(ScreencopyTarget::Toplevel(ForeignToplevelId(11)))
        );
    }
}
