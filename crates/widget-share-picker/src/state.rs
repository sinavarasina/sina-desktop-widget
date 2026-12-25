//! State machine for the Hyprland Share Picker (shared by both the daemon Privacy-pill popup
//! and the standalone fallback window).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use sina_core::types::scroll_direction_y;
use sina_core::widget::WidgetCtx;
use waywi::prelude::*;

use crate::SharePickerMsg;
use crate::preview::{PreviewContent, SchematicWindow, crop_rgba_region, match_window_to_toplevel};
use crate::protocol::{
    PickerMonitor, PickerRegion, PickerWindow, PickerWorkspace, ShareSelection, format_selection,
    parse_output_list, parse_window_list, parse_workspace_list,
};

/// Narrow effect abstraction shared between standalone `EffectCtx<PickerMsg>` and daemon
/// `WidgetCtx<SharePickerMsg>`.
pub trait PickerEffects {
    fn outputs(&self) -> &[OutputInfo];
    fn capabilities(&self) -> &Capabilities;
    fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient>;
    fn load_rgba_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        has_alpha: bool,
        data: &[u8],
    ) -> Result<ImageAsset>;
    fn unload_image(&mut self, asset: ImageAsset) -> bool;
    fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        overlay_cursor: bool,
        map: impl FnOnce(Result<ScreencopyFrame>) -> PickerMsg + 'static,
    );
    fn quit(&mut self);
}

impl PickerEffects for EffectCtx<'_, PickerMsg> {
    fn outputs(&self) -> &[OutputInfo] {
        EffectCtx::outputs(self)
    }

    fn capabilities(&self) -> &Capabilities {
        EffectCtx::capabilities(self)
    }

    fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
        EffectCtx::hyprland(self)
    }

    fn load_rgba_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        has_alpha: bool,
        data: &[u8],
    ) -> Result<ImageAsset> {
        EffectCtx::load_rgba_image(self, width, height, rowstride, has_alpha, data)
    }

    fn unload_image(&mut self, asset: ImageAsset) -> bool {
        EffectCtx::unload_image(self, asset)
    }

    fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        overlay_cursor: bool,
        map: impl FnOnce(Result<ScreencopyFrame>) -> PickerMsg + 'static,
    ) {
        EffectCtx::capture_screen(self, target, overlay_cursor, map);
    }

    fn quit(&mut self) {
        EffectCtx::quit(self);
    }
}

impl PickerEffects for WidgetCtx<'_, SharePickerMsg> {
    fn outputs(&self) -> &[OutputInfo] {
        self.bridge().outputs()
    }

    fn capabilities(&self) -> &Capabilities {
        self.bridge().capabilities()
    }

    fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
        self.bridge().hyprland()
    }

    fn load_rgba_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        has_alpha: bool,
        data: &[u8],
    ) -> Result<ImageAsset> {
        self.bridge_mut()
            .load_rgba_image(width, height, rowstride, has_alpha, data)
    }

    fn unload_image(&mut self, asset: ImageAsset) -> bool {
        self.bridge_mut().unload_image(asset)
    }

    fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        overlay_cursor: bool,
        map: impl FnOnce(Result<ScreencopyFrame>) -> PickerMsg + 'static,
    ) {
        WidgetCtx::capture_screen(self, target, overlay_cursor, move |res| {
            SharePickerMsg::Picker(map(res))
        });
    }

    fn quit(&mut self) {
        self.bridge_mut().quit();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickerTab {
    Monitors,
    Windows,
    Workspaces,
    Region,
}

impl PickerTab {
    pub const ALL: [Self; 4] = [
        Self::Monitors,
        Self::Windows,
        Self::Workspaces,
        Self::Region,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Monitors => 0,
            Self::Windows => 1,
            Self::Workspaces => 2,
            Self::Region => 3,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Monitors => "Monitor",
            Self::Windows => "Window",
            Self::Workspaces => "WS",
            Self::Region => "Area",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Monitors => "\u{f108}",
            Self::Windows => "\u{f2d0}",
            Self::Workspaces => "\u{f009}",
            Self::Region => "\u{f125}",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Monitors => Self::Windows,
            Self::Windows => Self::Workspaces,
            Self::Workspaces => Self::Region,
            Self::Region => Self::Monitors,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerHover {
    None,
    Tab(PickerTab),
    Row(usize),
    Remember,
    Refresh,
    SelectRegionBtn,
    ResetRegionBtn,
    Cancel,
    Share,
}

#[derive(Debug, Clone)]
pub enum PickerMsg {
    SelectTab(PickerTab),
    SelectIndex(usize),
    ListScroll(ScrollEvent),
    ToggleRemember,
    RefreshPreview,
    StartRegionSelect,
    ResetRegion,
    RegionSnapshotCaptured(std::result::Result<ScreencopyFrame, String>),
    RegionPointerDown(PointerEvent),
    RegionPointerMove(PointerEvent),
    RegionPointerUp(PointerEvent),
    RegionCancel,
    ToplevelsUpdated(ForeignToplevelSnapshot),
    PreviewCaptured {
        seq: u64,
        cache_key: String,
        source_label: &'static str,
        workspace_schematic: Option<Vec<SchematicWindow>>,
        result: std::result::Result<ScreencopyFrame, String>,
    },
    Hover(PickerHover),
    Leave(PickerHover),
    Key(KeyEvent),
    Hide,
    Confirm,
    Cancel,
}

#[derive(Debug)]
pub struct SharePickerState {
    pub allow_token: bool,
    pub remember_choice: bool,
    pub active_tab: PickerTab,
    pub monitors: Vec<PickerMonitor>,
    pub windows: Vec<PickerWindow>,
    pub workspaces: Vec<PickerWorkspace>,
    pub selected_region: Option<PickerRegion>,
    pub selected_idx: [usize; 4],
    pub scroll_offset: [usize; 4],
    pub toplevels: Vec<ForeignToplevelInfo>,
    pub previews: HashMap<String, PreviewContent>,
    pub preview_seq: u64,
    pub hovered: PickerHover,
    pub marquee_tick: u32,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub selecting_region: bool,
    pub region_bg_asset: Option<ImageAsset>,
    pub region_bg_frame: Option<ScreencopyFrame>,
    pub region_output_name: String,
    pub region_drag_start: Option<(f32, f32)>,
    pub region_drag_cur: Option<(f32, f32)>,
    pub out_slot: Arc<Mutex<Option<String>>>,
}

impl SharePickerState {
    pub fn init_from_env<C: PickerEffects>(
        allow_token: bool,
        out_slot: Arc<Mutex<Option<String>>>,
        ctx: &mut C,
    ) -> Self {
        let env_outputs = std::env::var("XDPH_OUTPUT_SHARING_LIST").unwrap_or_default();
        let env_windows = std::env::var("XDPH_WINDOW_SHARING_LIST").unwrap_or_default();
        let env_workspaces = std::env::var("XDPH_WORKSPACE_SHARING_LIST_V3")
            .or_else(|_| std::env::var("XDPH_WORKSPACE_SHARING_LIST_V2"))
            .or_else(|_| std::env::var("XDPH_WORKSPACE_SHARING_LIST"))
            .unwrap_or_default();

        Self::init_with_raw_lists(
            allow_token,
            &env_outputs,
            &env_windows,
            &env_workspaces,
            out_slot,
            ctx,
        )
    }

    pub fn init_with_raw_lists<C: PickerEffects>(
        allow_token: bool,
        env_outputs: &str,
        env_windows: &str,
        env_workspaces: &str,
        out_slot: Arc<Mutex<Option<String>>>,
        ctx: &mut C,
    ) -> Self {
        let (viewport_w, viewport_h) = ctx
            .outputs()
            .first()
            .map(|o| (o.logical_size.width.get(), o.logical_size.height.get()))
            .filter(|(w, h)| *w >= 320.0 && *h >= 240.0)
            .unwrap_or((1920.0, 1080.0));

        let listed_outputs = parse_output_list(env_outputs);
        let mut monitors: Vec<PickerMonitor> = Vec::new();
        for out in ctx.outputs() {
            let name = out
                .name
                .clone()
                .unwrap_or_else(|| format!("Output-{}", out.id.0));
            if !listed_outputs.is_empty() && !listed_outputs.iter().any(|n| n == &name) {
                continue;
            }
            monitors.push(PickerMonitor {
                name,
                description: out.description.clone().unwrap_or_else(|| out.model.clone()),
                width: out.logical_size.width.get().round() as i32,
                height: out.logical_size.height.get().round() as i32,
                x: out.logical_position.x.get().round() as i32,
                y: out.logical_position.y.get().round() as i32,
            });
        }
        if monitors.is_empty() {
            for name in listed_outputs {
                monitors.push(PickerMonitor {
                    name,
                    description: String::new(),
                    width: viewport_w.round() as i32,
                    height: viewport_h.round() as i32,
                    x: 0,
                    y: 0,
                });
            }
        }
        let region_output_name = monitors
            .first()
            .map(|m| m.name.clone())
            .unwrap_or_else(|| String::from("DP-1"));

        let windows = parse_window_list(env_windows);
        let workspaces = parse_workspace_list(env_workspaces);

        let mut state = Self {
            allow_token,
            remember_choice: false,
            active_tab: PickerTab::Monitors,
            monitors,
            windows,
            workspaces,
            selected_region: None,
            selected_idx: [0; 4],
            scroll_offset: [0; 4],
            toplevels: Vec::new(),
            previews: HashMap::new(),
            preview_seq: 0,
            hovered: PickerHover::None,
            marquee_tick: 0,
            viewport_w,
            viewport_h,
            selecting_region: false,
            region_bg_asset: None,
            region_bg_frame: None,
            region_output_name,
            region_drag_start: None,
            region_drag_cur: None,
            out_slot,
        };
        state.refresh_hyprland_lists(ctx);
        state.active_tab = if !state.monitors.is_empty() {
            PickerTab::Monitors
        } else if !state.windows.is_empty() {
            PickerTab::Windows
        } else if !state.workspaces.is_empty() {
            PickerTab::Workspaces
        } else {
            PickerTab::Region
        };
        state.request_preview_for_current(ctx, false);
        state
    }

    pub fn refresh_hyprland_lists<C: PickerEffects>(&mut self, ctx: &C) {
        let Ok(hc) = ctx.hyprland() else {
            return;
        };
        let hypr_clients = hc.clients().unwrap_or_default();
        let hypr_ws = hc.workspaces().unwrap_or_default();

        if self.windows.is_empty() {
            for c in &hypr_clients {
                if !c.mapped || c.hidden {
                    continue;
                }
                self.windows.push(PickerWindow {
                    id: c.address.clone(),
                    class: c.class.clone(),
                    title: c.title.clone(),
                    handle: Some(c.address.clone()),
                    workspace_id: Some(c.workspace.id),
                    workspace_name: Some(c.workspace.name.clone()),
                    bounds: Some((c.at.0, c.at.1, c.size.0, c.size.1)),
                });
            }
        } else {
            for w in &mut self.windows {
                let matched = hypr_clients
                    .iter()
                    .find(|c| {
                        w.handle.as_deref().is_some_and(|h| {
                            c.address
                                .trim_start_matches("0x")
                                .eq_ignore_ascii_case(h.trim_start_matches("0x"))
                        })
                    })
                    .or_else(|| {
                        hypr_clients
                            .iter()
                            .find(|c| c.class.eq_ignore_ascii_case(&w.class) && c.title == w.title)
                    })
                    .or_else(|| {
                        hypr_clients
                            .iter()
                            .find(|c| !w.class.is_empty() && c.class.eq_ignore_ascii_case(&w.class))
                    });
                if let Some(c) = matched {
                    w.workspace_id = Some(c.workspace.id);
                    w.workspace_name = Some(c.workspace.name.clone());
                    w.bounds = Some((c.at.0, c.at.1, c.size.0, c.size.1));
                }
            }
        }

        if self.workspaces.is_empty() {
            for ws in &hypr_ws {
                if ws.is_special() {
                    continue;
                }
                self.workspaces.push(PickerWorkspace {
                    id: i64::from(ws.id.get()),
                    hypr_id: Some(ws.id.get()),
                    name: ws.name.clone(),
                    monitor: ws.monitor.clone(),
                    windows: ws.windows as usize,
                    active: ws.focused,
                });
            }
        } else {
            for ws in &mut self.workspaces {
                let hw = hypr_ws
                    .iter()
                    .find(|h| h.name == ws.name)
                    .or_else(|| hypr_ws.iter().find(|h| i64::from(h.id.get()) == ws.id));
                if let Some(hw) = hw {
                    ws.hypr_id = Some(hw.id.get());
                    ws.windows = hw.windows as usize;
                    ws.active = hw.focused;
                    if ws.monitor.is_empty() {
                        ws.monitor = hw.monitor.clone();
                    }
                } else {
                    let count = hypr_clients
                        .iter()
                        .filter(|c| c.mapped && !c.hidden && c.workspace.name == ws.name)
                        .count();
                    ws.windows = count;
                }
            }
        }
        self.workspaces.sort_by(|a, b| {
            let a_num = a.name.parse::<i64>().ok();
            let b_num = b.name.parse::<i64>().ok();
            match (a_num, b_num) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)),
            }
        });
    }

    pub fn cleanup_assets<C: PickerEffects>(&mut self, ctx: &mut C) {
        if let Some(asset) = self.region_bg_asset.take() {
            ctx.unload_image(asset);
        }
        self.region_bg_frame = None;
        for (_, content) in self.previews.drain() {
            unload_preview_content(content, ctx);
        }
    }

    #[must_use]
    pub fn current_cache_key(&self) -> Option<String> {
        match self.active_tab {
            PickerTab::Monitors => self
                .monitors
                .get(self.selected_idx[0])
                .map(|m| format!("mon:{}", m.name)),
            PickerTab::Windows => self
                .windows
                .get(self.selected_idx[1])
                .map(|w| format!("win:{}", w.id)),
            PickerTab::Workspaces => self
                .workspaces
                .get(self.selected_idx[2])
                .map(|w| format!("ws:{}", w.id)),
            PickerTab::Region => Some(String::from("region:active")),
        }
    }

    #[must_use]
    pub fn current_preview(&self) -> PreviewContent {
        if self.active_tab == PickerTab::Region && self.selected_region.is_none() {
            return PreviewContent::RegionEmpty;
        }
        self.current_cache_key()
            .and_then(|k| self.previews.get(&k).cloned())
            .unwrap_or(PreviewContent::Loading)
    }

    #[must_use]
    pub fn can_confirm(&self) -> bool {
        self.build_selection().is_some()
    }

    #[must_use]
    pub fn formatted_selection(&self) -> Option<String> {
        self.build_selection()
            .map(|sel| format_selection(&sel, self.allow_token, self.remember_choice))
    }

    #[must_use]
    pub fn build_selection(&self) -> Option<ShareSelection> {
        match self.active_tab {
            PickerTab::Monitors => self
                .monitors
                .get(self.selected_idx[0])
                .map(|m| ShareSelection::Monitor(m.name.clone())),
            PickerTab::Windows => self
                .windows
                .get(self.selected_idx[1])
                .map(|w| ShareSelection::Window(w.id.clone())),
            PickerTab::Workspaces => self
                .workspaces
                .get(self.selected_idx[2])
                .map(|w| ShareSelection::Workspace(w.id)),
            PickerTab::Region => self.selected_region.clone().map(ShareSelection::Region),
        }
    }

    #[must_use]
    pub fn active_region_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let (x0, y0) = self.region_drag_start?;
        let (x1, y1) = self.region_drag_cur?;
        let x = x0.min(x1);
        let y = y0.min(y1);
        let w = (x1 - x0).abs();
        let h = (y1 - y0).abs();
        (w >= 4.0 && h >= 4.0).then_some((x, y, w, h))
    }

    pub fn update<C: PickerEffects>(&mut self, msg: PickerMsg, ctx: &mut C, standalone_quit: bool) {
        match msg {
            PickerMsg::SelectTab(tab) => {
                if self.active_tab != tab {
                    self.active_tab = tab;
                    self.request_preview_for_current(ctx, false);
                }
            }
            PickerMsg::SelectIndex(idx) => {
                let ti = self.active_tab.index();
                let len = self.active_list_len();
                if idx < len {
                    self.selected_idx[ti] = idx;
                    self.request_preview_for_current(ctx, false);
                }
            }
            PickerMsg::ListScroll(sc) => {
                let step = scroll_direction_y(sc);
                let ti = self.active_tab.index();
                let max_off = self.active_list_len().saturating_sub(1);
                if step > 0 {
                    self.scroll_offset[ti] = self.scroll_offset[ti]
                        .saturating_add(step as usize)
                        .min(max_off);
                } else if step < 0 {
                    self.scroll_offset[ti] =
                        self.scroll_offset[ti].saturating_sub(step.unsigned_abs() as usize);
                }
            }
            PickerMsg::ToggleRemember => {
                if self.allow_token {
                    self.remember_choice = !self.remember_choice;
                }
            }
            PickerMsg::RefreshPreview => {
                self.refresh_hyprland_lists(ctx);
                self.request_preview_for_current(ctx, true);
            }
            PickerMsg::StartRegionSelect => {
                self.selecting_region = true;
                self.region_drag_start = None;
                self.region_drag_cur = None;
                let target = ScreencopyTarget::Output(Output::Primary);
                ctx.capture_screen(target, false, move |res| {
                    PickerMsg::RegionSnapshotCaptured(res.map_err(|e| e.to_string()))
                });
            }
            PickerMsg::ResetRegion => {
                self.selected_region = None;
                if let Some(old) = self.previews.remove("region:active") {
                    unload_preview_content(old, ctx);
                }
            }
            PickerMsg::RegionSnapshotCaptured(Ok(frame)) => {
                if let Ok(asset) = ctx.load_rgba_image(
                    frame.width,
                    frame.height,
                    frame.stride as usize,
                    true,
                    &frame.rgba,
                ) {
                    if let Some(old) = self.region_bg_asset.replace(asset) {
                        ctx.unload_image(old);
                    }
                    self.region_bg_frame = Some(frame);
                }
            }
            PickerMsg::RegionSnapshotCaptured(Err(_)) => {
                self.selecting_region = false;
            }
            PickerMsg::RegionPointerDown(ev) => {
                if ev.button == Some(MouseButton::Left) {
                    let pt = (ev.position.x.get(), ev.position.y.get());
                    self.region_drag_start = Some(pt);
                    self.region_drag_cur = Some(pt);
                } else if ev.button == Some(MouseButton::Right) {
                    self.cancel_region_selection(ctx);
                }
            }
            PickerMsg::RegionPointerMove(ev) => {
                if self.region_drag_start.is_some() {
                    self.region_drag_cur = Some((ev.position.x.get(), ev.position.y.get()));
                }
            }
            PickerMsg::RegionPointerUp(ev) => {
                if ev.button == Some(MouseButton::Left)
                    && let Some((rx, ry, rw, rh)) = self.active_region_rect()
                {
                    let region = PickerRegion {
                        output_name: self.region_output_name.clone(),
                        x: rx.round() as i32,
                        y: ry.round() as i32,
                        width: rw.round().max(1.0) as i32,
                        height: rh.round().max(1.0) as i32,
                    };
                    if let Some(frame) = self.region_bg_frame.as_ref()
                        && let Some((rgba, cw, ch)) = crop_rgba_region(
                            frame,
                            self.viewport_w,
                            self.viewport_h,
                            rx,
                            ry,
                            rw,
                            rh,
                        )
                        && let Ok(asset) =
                            ctx.load_rgba_image(cw, ch, (cw as usize) * 4, true, &rgba)
                    {
                        self.store_preview(
                            String::from("region:active"),
                            PreviewContent::LiveImage {
                                asset,
                                width: cw,
                                height: ch,
                                source_label: "Preview",
                            },
                            ctx,
                        );
                    }
                    self.selected_region = Some(region);
                    self.cancel_region_selection(ctx);
                }
            }
            PickerMsg::RegionCancel => self.cancel_region_selection(ctx),
            PickerMsg::ToplevelsUpdated(snap) => {
                let first_arrival = self.toplevels.is_empty() && !snap.toplevels.is_empty();
                self.toplevels = snap.toplevels;
                if first_arrival
                    && matches!(self.active_tab, PickerTab::Windows | PickerTab::Workspaces)
                {
                    self.request_preview_for_current(ctx, true);
                }
            }
            PickerMsg::PreviewCaptured {
                seq,
                cache_key,
                source_label,
                workspace_schematic,
                result,
            } => {
                if seq < self.preview_seq.saturating_sub(4) {
                    return;
                }
                match result {
                    Ok(frame) => {
                        if let Ok(asset) = ctx.load_rgba_image(
                            frame.width,
                            frame.height,
                            frame.stride as usize,
                            true,
                            &frame.rgba,
                        ) {
                            let content = if let Some(windows) = workspace_schematic {
                                PreviewContent::WorkspaceSchematic {
                                    windows,
                                    lead_preview: Some(asset),
                                }
                            } else {
                                PreviewContent::LiveImage {
                                    asset,
                                    width: frame.width,
                                    height: frame.height,
                                    source_label,
                                }
                            };
                            self.store_preview(cache_key, content, ctx);
                        }
                    }
                    Err(_) => {
                        if let Some(windows) = workspace_schematic {
                            self.store_preview(
                                cache_key,
                                PreviewContent::WorkspaceSchematic {
                                    windows,
                                    lead_preview: None,
                                },
                                ctx,
                            );
                        } else if let Some(win_id) = cache_key.strip_prefix("win:")
                            && let Some(win) = self.windows.iter().find(|w| w.id == win_id)
                        {
                            let fb = window_fallback_for(win);
                            self.store_preview(cache_key, fb, ctx);
                        }
                    }
                }
            }
            PickerMsg::Hover(h) => self.hovered = h,
            PickerMsg::Leave(h) => {
                if self.hovered == h {
                    self.hovered = PickerHover::None;
                }
            }
            PickerMsg::Key(ev) => self.handle_key(ev, ctx, standalone_quit),
            PickerMsg::Hide => {
                if standalone_quit {
                    ctx.quit();
                }
            }
            PickerMsg::Confirm => {
                if let Some(line) = self.formatted_selection() {
                    if let Ok(mut guard) = self.out_slot.lock() {
                        *guard = Some(line);
                    }
                    if standalone_quit {
                        ctx.quit();
                    }
                }
            }
            PickerMsg::Cancel => {
                if self.selecting_region {
                    self.cancel_region_selection(ctx);
                } else if standalone_quit {
                    ctx.quit();
                }
            }
        }
    }

    fn handle_key<C: PickerEffects>(&mut self, ev: KeyEvent, ctx: &mut C, standalone_quit: bool) {
        if self.selecting_region {
            if ev.key == Key::Escape {
                self.cancel_region_selection(ctx);
            }
            return;
        }
        match ev.key {
            Key::Escape => {
                if standalone_quit {
                    ctx.quit();
                }
            }
            Key::Enter => self.update(PickerMsg::Confirm, ctx, standalone_quit),
            Key::Tab => self.update(
                PickerMsg::SelectTab(self.active_tab.next()),
                ctx,
                standalone_quit,
            ),
            Key::Up => {
                let ti = self.active_tab.index();
                if self.selected_idx[ti] > 0 {
                    let next = self.selected_idx[ti] - 1;
                    self.update(PickerMsg::SelectIndex(next), ctx, standalone_quit);
                }
            }
            Key::Down => {
                let ti = self.active_tab.index();
                let next = self.selected_idx[ti] + 1;
                if next < self.active_list_len() {
                    self.update(PickerMsg::SelectIndex(next), ctx, standalone_quit);
                }
            }
            _ => match ev.utf8.as_deref() {
                Some("1") => {
                    self.update(
                        PickerMsg::SelectTab(PickerTab::Monitors),
                        ctx,
                        standalone_quit,
                    );
                }
                Some("2") => {
                    self.update(
                        PickerMsg::SelectTab(PickerTab::Windows),
                        ctx,
                        standalone_quit,
                    );
                }
                Some("3") => {
                    self.update(
                        PickerMsg::SelectTab(PickerTab::Workspaces),
                        ctx,
                        standalone_quit,
                    );
                }
                Some("4") => {
                    self.update(
                        PickerMsg::SelectTab(PickerTab::Region),
                        ctx,
                        standalone_quit,
                    );
                }
                _ => {}
            },
        }
    }

    pub fn cancel_region_selection<C: PickerEffects>(&mut self, ctx: &mut C) {
        self.selecting_region = false;
        self.region_drag_start = None;
        self.region_drag_cur = None;
        self.region_bg_frame = None;
        if let Some(asset) = self.region_bg_asset.take() {
            ctx.unload_image(asset);
        }
    }

    #[must_use]
    pub fn active_list_len(&self) -> usize {
        match self.active_tab {
            PickerTab::Monitors => self.monitors.len(),
            PickerTab::Windows => self.windows.len(),
            PickerTab::Workspaces => self.workspaces.len(),
            PickerTab::Region => usize::from(self.selected_region.is_some()),
        }
    }

    fn store_preview<C: PickerEffects>(
        &mut self,
        key: String,
        content: PreviewContent,
        ctx: &mut C,
    ) {
        if let Some(old) = self.previews.insert(key, content) {
            unload_preview_content(old, ctx);
        }
    }

    pub fn request_preview_for_current<C: PickerEffects>(&mut self, ctx: &mut C, force: bool) {
        let Some(cache_key) = self.current_cache_key() else {
            return;
        };
        if !force && self.previews.contains_key(&cache_key) {
            return;
        }
        self.preview_seq = self.preview_seq.wrapping_add(1);
        let seq = self.preview_seq;

        match self.active_tab {
            PickerTab::Monitors => {
                let Some(mon) = self.monitors.get(self.selected_idx[0]) else {
                    return;
                };
                if !ctx.capabilities().has(Capability::Screencopy) {
                    return;
                }
                let target = ScreencopyTarget::Output(Output::Named(mon.name.clone()));
                let key_owned = cache_key;
                ctx.capture_screen(target, false, move |result| PickerMsg::PreviewCaptured {
                    seq,
                    cache_key: key_owned,
                    source_label: "Preview",
                    workspace_schematic: None,
                    result: result.map_err(|e| e.to_string()),
                });
            }
            PickerTab::Windows => {
                let Some(win) = self.windows.get(self.selected_idx[1]).cloned() else {
                    return;
                };
                if ctx.capabilities().has(Capability::ToplevelScreencopy)
                    && let Some(target) = match_window_to_toplevel(&win, &self.toplevels)
                {
                    let key_owned = cache_key;
                    ctx.capture_screen(target, false, move |result| PickerMsg::PreviewCaptured {
                        seq,
                        cache_key: key_owned,
                        source_label: "Preview",
                        workspace_schematic: None,
                        result: result.map_err(|e| e.to_string()),
                    });
                    return;
                }
                let fb = window_fallback_for(&win);
                self.store_preview(cache_key, fb, ctx);
            }
            PickerTab::Workspaces => {
                let Some(ws) = self.workspaces.get(self.selected_idx[2]).cloned() else {
                    return;
                };
                if ws.active && ctx.capabilities().has(Capability::Screencopy) {
                    let out = if ws.monitor.is_empty() {
                        Output::Primary
                    } else {
                        Output::Named(ws.monitor)
                    };
                    let key_owned = cache_key;
                    ctx.capture_screen(ScreencopyTarget::Output(out), false, move |result| {
                        PickerMsg::PreviewCaptured {
                            seq,
                            cache_key: key_owned,
                            source_label: "Preview",
                            workspace_schematic: None,
                            result: result.map_err(|e| e.to_string()),
                        }
                    });
                    return;
                }
                let schematic = self.build_workspace_schematic(&ws);
                if ctx.capabilities().has(Capability::ToplevelScreencopy)
                    && let Some(lead_win) =
                        self.windows.iter().find(|w| window_on_workspace(w, &ws))
                    && let Some(target) = match_window_to_toplevel(lead_win, &self.toplevels)
                {
                    let key_owned = cache_key;
                    let schem_clone = schematic;
                    ctx.capture_screen(target, false, move |result| PickerMsg::PreviewCaptured {
                        seq,
                        cache_key: key_owned,
                        source_label: "Preview",
                        workspace_schematic: Some(schem_clone),
                        result: result.map_err(|e| e.to_string()),
                    });
                    return;
                }
                self.store_preview(
                    cache_key,
                    PreviewContent::WorkspaceSchematic {
                        windows: schematic,
                        lead_preview: None,
                    },
                    ctx,
                );
            }
            PickerTab::Region => {}
        }
    }

    fn build_workspace_schematic(&self, ws: &PickerWorkspace) -> Vec<SchematicWindow> {
        let vw = self.viewport_w.max(1.0);
        let vh = self.viewport_h.max(1.0);
        self.windows
            .iter()
            .filter(|w| window_on_workspace(w, ws))
            .enumerate()
            .map(|(i, w)| {
                let (x, y, rw, rh) = w.bounds.unwrap_or((40 + (i as i32) * 30, 40, 600, 400));
                SchematicWindow {
                    x_norm: (x as f32 / vw).clamp(0.0, 0.95),
                    y_norm: (y as f32 / vh).clamp(0.0, 0.95),
                    w_norm: (rw as f32 / vw).clamp(0.08, 1.0),
                    h_norm: (rh as f32 / vh).clamp(0.08, 1.0),
                    label: if w.class.is_empty() {
                        w.title.clone()
                    } else {
                        w.class.clone()
                    },
                    focused: i == 0,
                }
            })
            .collect()
    }
}

fn window_on_workspace(w: &PickerWindow, ws: &PickerWorkspace) -> bool {
    w.workspace_name.as_deref() == Some(ws.name.as_str())
        || (ws.hypr_id.is_some() && w.workspace_id == ws.hypr_id)
}

fn unload_preview_content<C: PickerEffects>(content: PreviewContent, ctx: &mut C) {
    match content {
        PreviewContent::LiveImage { asset, .. } => {
            // Best-effort asset reclamation when replacing or discarding a preview.
            let _ = ctx.unload_image(asset);
        }
        PreviewContent::WorkspaceSchematic {
            lead_preview: Some(asset),
            ..
        } => {
            // Best-effort asset reclamation for workspace lead preview.
            let _ = ctx.unload_image(asset);
        }
        _ => {}
    }
}

fn window_fallback_for(win: &PickerWindow) -> PreviewContent {
    let workspace_label = win
        .workspace_name
        .as_deref()
        .map(|n| format!("WS {n}"))
        .or_else(|| win.workspace_id.map(|id| format!("WS {id}")))
        .unwrap_or_else(|| String::from("Window"));
    PreviewContent::WindowFallback {
        class: win.class.clone(),
        title: win.title.clone(),
        workspace_label,
        dims: win.bounds.map(|(_, _, w, h)| (w, h)),
    }
}
