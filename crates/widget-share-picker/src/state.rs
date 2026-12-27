//! State machine for the Hyprland Share Picker (shared by both the daemon Privacy-pill popup
//! and the standalone fallback window).

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sina_core::types::scroll_direction_y;
use sina_core::widget::WidgetCtx;
use waywi::prelude::*;

use crate::SharePickerMsg;
use crate::preview::{PreviewContent, SchematicWindow, match_window_to_toplevel};
use crate::protocol::{
    PickerMonitor, PickerRegion, PickerWindow, PickerWorkspace, ShareSelection, format_selection,
    parse_output_list, parse_window_list, parse_workspace_list,
};

/// Aspect-preserving max preview resolution (2x the ~280x180 logical stage for HiDPI clarity).
const LIVE_PREVIEW_MAX_W: u32 = 560;
const LIVE_PREVIEW_MAX_H: u32 = 360;
/// Cap live preview capture rate (~30 FPS max; 0 FPS when target has no compositor damage).
const LIVE_PREVIEW_MIN_INTERVAL: Duration = Duration::from_millis(33);

/// Narrow effect abstraction shared between standalone `EffectCtx<PickerMsg>` and daemon
/// `WidgetCtx<SharePickerMsg>`.
pub trait PickerEffects {
    fn outputs(&self) -> &[OutputInfo];
    fn capabilities(&self) -> &Capabilities;
    fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient>;
    fn load_raw_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset>;
    fn unload_image(&mut self, asset: ImageAsset) -> bool;
    fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        options: ScreencopyOptions,
        map: impl FnOnce(Result<ScreencopyFrame>) -> PickerMsg + 'static,
    );
    fn spawn_blocking<T, F, G>(&mut self, task: F, map: G)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        G: FnOnce(T) -> PickerMsg + 'static;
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

    fn load_raw_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset> {
        EffectCtx::load_raw_image(self, width, height, rowstride, format, data)
    }

    fn unload_image(&mut self, asset: ImageAsset) -> bool {
        EffectCtx::unload_image(self, asset)
    }

    fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        options: ScreencopyOptions,
        map: impl FnOnce(Result<ScreencopyFrame>) -> PickerMsg + 'static,
    ) {
        EffectCtx::capture_screen(self, target, options, map);
    }

    fn spawn_blocking<T, F, G>(&mut self, task: F, map: G)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        G: FnOnce(T) -> PickerMsg + 'static,
    {
        EffectCtx::spawn_blocking(self, task, map);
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

    fn load_raw_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset> {
        self.bridge_mut()
            .load_raw_image(width, height, rowstride, format, data)
    }

    fn unload_image(&mut self, asset: ImageAsset) -> bool {
        self.bridge_mut().unload_image(asset)
    }

    fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        options: ScreencopyOptions,
        map: impl FnOnce(Result<ScreencopyFrame>) -> PickerMsg + 'static,
    ) {
        WidgetCtx::capture_screen(self, target, options, move |res| {
            SharePickerMsg::Picker(map(res))
        });
    }

    fn spawn_blocking<T, F, G>(&mut self, task: F, map: G)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        G: FnOnce(T) -> PickerMsg + 'static,
    {
        WidgetCtx::spawn_blocking(self, task, move |val| SharePickerMsg::Picker(map(val)));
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
    AutoRefreshTick,
    HyprlandRefreshDone {
        clients: Vec<ClientInfo>,
        workspaces: Vec<WorkspaceInfo>,
    },
    StartRegionSelect,
    ResetRegion,
    RegionSnapshotCaptured(std::result::Result<ScreencopyFrame, String>),
    RegionPointerDown(PointerEvent),
    RegionPointerMove(PointerEvent),
    RegionPointerUp(PointerEvent),
    RegionCancel,
    ToplevelsUpdated(ForeignToplevelSnapshot),
    StreamEvent {
        cache_key: String,
        generation: u64,
        event: CaptureStreamEvent,
    },
    Hover(PickerHover),
    Leave(PickerHover),
    Key(KeyEvent),
    Hide,
    Confirm,
    Cancel,
}

/// Descriptor for the currently active persistent [`Screencopy::stream`] subscription.
#[derive(Debug, Clone)]
pub struct ActiveStreamSpec {
    pub cache_key: String,
    pub generation: u64,
    pub target: ScreencopyTarget,
}

/// Latest live frame delivered by `waywi`'s `Screencopy::stream` (asset lifecycle is managed by
/// `waywi` and automatically torn down on unsubscribe).
#[derive(Debug, Clone)]
pub struct LivePreviewFrame {
    pub cache_key: String,
    pub asset: ImageAsset,
    pub width: u32,
    pub height: u32,
    pub transport: CaptureTransport,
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
    /// Live Hyprland client mirror kept fresh asynchronously for accurate workspace previews.
    pub hypr_clients: Vec<ClientInfo>,
    pub can_screencopy: bool,
    pub can_toplevel_screencopy: bool,
    pub stream_gen: u64,
    pub live_preview: Option<LivePreviewFrame>,
    pub failed_stream_keys: HashSet<String>,
    pub refresh_in_flight: bool,
    pub hovered: PickerHover,
    pub marquee_tick: u32,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub selecting_region: bool,
    pub region_bg_asset: Option<ImageAsset>,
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
        let caps = ctx.capabilities();
        let can_screencopy = caps.has(Capability::Screencopy);
        let can_toplevel_screencopy = caps.has(Capability::ToplevelScreencopy);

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
            hypr_clients: Vec::new(),
            can_screencopy,
            can_toplevel_screencopy,
            stream_gen: 0,
            live_preview: None,
            failed_stream_keys: HashSet::new(),
            refresh_in_flight: false,
            hovered: PickerHover::None,
            marquee_tick: 0,
            viewport_w,
            viewport_h,
            selecting_region: false,
            region_bg_asset: None,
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
        state
    }

    /// Requests a non-blocking off-thread refresh of Hyprland client/workspace geometry so the
    /// UI loop never stalls while the picker is open.
    pub fn request_async_hyprland_refresh<C: PickerEffects>(&mut self, ctx: &mut C) {
        if self.refresh_in_flight {
            return;
        }
        let Ok(hc) = ctx.hyprland() else {
            return;
        };
        let hc = hc.clone();
        self.refresh_in_flight = true;
        ctx.spawn_blocking(
            move || {
                let clients = hc.clients().unwrap_or_default();
                let workspaces = hc.workspaces().unwrap_or_default();
                (clients, workspaces)
            },
            |(clients, workspaces)| PickerMsg::HyprlandRefreshDone {
                clients,
                workspaces,
            },
        );
    }

    pub fn refresh_hyprland_lists<C: PickerEffects>(&mut self, ctx: &C) {
        let Ok(hc) = ctx.hyprland() else {
            return;
        };
        let hypr_clients = hc.clients().unwrap_or_default();
        let hypr_ws = hc.workspaces().unwrap_or_default();
        self.apply_hyprland_snapshot(hypr_clients, hypr_ws);
    }

    /// Merges fresh Hyprland client and workspace snapshots into picker state cleanly.
    pub fn apply_hyprland_snapshot(
        &mut self,
        hypr_clients: Vec<ClientInfo>,
        hypr_ws: Vec<WorkspaceInfo>,
    ) {
        self.hypr_clients = hypr_clients
            .iter()
            .filter(|c| c.mapped && !c.hidden)
            .cloned()
            .collect();

        if self.windows.is_empty() {
            for c in &self.hypr_clients {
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
                let matched = self
                    .hypr_clients
                    .iter()
                    .find(|c| {
                        w.handle.as_deref().is_some_and(|h| {
                            c.address
                                .trim_start_matches("0x")
                                .eq_ignore_ascii_case(h.trim_start_matches("0x"))
                        })
                    })
                    .or_else(|| {
                        self.hypr_clients
                            .iter()
                            .find(|c| c.class.eq_ignore_ascii_case(&w.class) && c.title == w.title)
                    })
                    .or_else(|| {
                        self.hypr_clients
                            .iter()
                            .find(|c| !w.class.is_empty() && c.class.eq_ignore_ascii_case(&w.class))
                    });
                if let Some(c) = matched {
                    w.workspace_id = Some(c.workspace.id);
                    w.workspace_name = Some(c.workspace.name.clone());
                    w.bounds = Some((c.at.0, c.at.1, c.size.0, c.size.1));
                    if !c.title.is_empty() {
                        w.title = c.title.clone();
                    }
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
                    let count = self
                        .hypr_clients
                        .iter()
                        .filter(|c| c.workspace.name == ws.name)
                        .count();
                    ws.windows = count;
                    ws.active = false;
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
        if self.live_preview.is_none() {
            self.failed_stream_keys.clear();
        }
    }

    pub fn cleanup_assets<C: PickerEffects>(&mut self, ctx: &mut C) {
        if let Some(asset) = self.region_bg_asset.take() {
            ctx.unload_image(asset);
        }
        // Stream-owned live assets are torn down automatically by `waywi` on unsubscribe.
        self.live_preview = None;
        self.failed_stream_keys.clear();
        self.refresh_in_flight = false;
    }

    /// Drops the cached reference to the live stream handle when hiding or restarting a stream.
    pub fn reset_live_preview(&mut self) {
        self.live_preview = None;
        self.failed_stream_keys.clear();
    }

    /// Returns all candidate windows belonging to `ws` sorted by largest area first so off-screen
    /// workspace previews pick the primary visible window and can fall back cleanly across siblings.
    fn workspace_capture_candidates(
        &self,
        ws: &PickerWorkspace,
    ) -> Vec<(String, ScreencopyTarget)> {
        let mut ranked: Vec<(i64, String, ScreencopyTarget)> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();

        for w in self.windows.iter().filter(|w| window_on_workspace(w, ws)) {
            if let Some(target) = match_window_to_toplevel(w, &self.toplevels) {
                let area = w.bounds.map_or(0, |(_, _, bw, bh)| {
                    i64::from(bw.max(0)) * i64::from(bh.max(0))
                });
                if seen_ids.insert(w.id.clone()) {
                    ranked.push((area, format!("ws:{}:lead:{}", ws.id, w.id), target));
                }
            }
        }

        for c in self.hypr_clients.iter().filter(|c| {
            c.workspace.name == ws.name || ws.hypr_id.is_some_and(|hid| c.workspace.id == hid)
        }) {
            let synthetic = PickerWindow {
                id: c.address.clone(),
                class: c.class.clone(),
                title: c.title.clone(),
                handle: Some(c.address.clone()),
                workspace_id: Some(c.workspace.id),
                workspace_name: Some(c.workspace.name.clone()),
                bounds: Some((c.at.0, c.at.1, c.size.0, c.size.1)),
            };
            if let Some(target) = match_window_to_toplevel(&synthetic, &self.toplevels) {
                let area = i64::from(c.size.0.max(0)) * i64::from(c.size.1.max(0));
                if seen_ids.insert(c.address.clone()) {
                    ranked.push((area, format!("ws:{}:lead:{}", ws.id, c.address), target));
                }
            }
        }

        ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
        ranked
            .into_iter()
            .map(|(_, key, target)| (key, target))
            .collect()
    }

    /// Resolves the active persistent capture target for the currently selected item.
    #[must_use]
    pub fn active_stream_spec(&self) -> Option<ActiveStreamSpec> {
        if self.selecting_region {
            return None;
        }
        let generation = self.stream_gen;
        match self.active_tab {
            PickerTab::Monitors => {
                if !self.can_screencopy {
                    return None;
                }
                let mon = self.monitors.get(self.selected_idx[0])?;
                Some(ActiveStreamSpec {
                    cache_key: format!("mon:{}", mon.name),
                    generation,
                    target: ScreencopyTarget::Output(Output::Named(mon.name.clone())),
                })
            }
            PickerTab::Windows => {
                if !self.can_toplevel_screencopy {
                    return None;
                }
                let win = self.windows.get(self.selected_idx[1])?;
                let target = match_window_to_toplevel(win, &self.toplevels)?;
                Some(ActiveStreamSpec {
                    cache_key: format!("win:{}", win.id),
                    generation,
                    target,
                })
            }
            PickerTab::Workspaces => {
                let ws = self.workspaces.get(self.selected_idx[2])?;
                if ws.active && self.can_screencopy {
                    let out = if ws.monitor.is_empty() {
                        Output::Primary
                    } else {
                        Output::Named(ws.monitor.clone())
                    };
                    return Some(ActiveStreamSpec {
                        cache_key: format!("ws:{}", ws.id),
                        generation,
                        target: ScreencopyTarget::Output(out),
                    });
                }
                if self.can_toplevel_screencopy {
                    for (cache_key, target) in self.workspace_capture_candidates(ws) {
                        if !self.failed_stream_keys.contains(&cache_key) {
                            return Some(ActiveStreamSpec {
                                cache_key,
                                generation,
                                target,
                            });
                        }
                    }
                }
                None
            }
            PickerTab::Region => {
                if !self.can_screencopy {
                    return None;
                }
                let reg = self.selected_region.as_ref()?;
                let out = if reg.output_name.is_empty() {
                    Output::Primary
                } else {
                    Output::Named(reg.output_name.clone())
                };
                Some(ActiveStreamSpec {
                    cache_key: format!(
                        "region:{}:{},{},{}x{}",
                        reg.output_name, reg.x, reg.y, reg.width, reg.height
                    ),
                    generation,
                    target: ScreencopyTarget::Region {
                        output: out,
                        bounds: Bounds::new(
                            px(reg.x as f32),
                            px(reg.y as f32),
                            px(reg.width.max(1) as f32),
                            px(reg.height.max(1) as f32),
                        ),
                    },
                })
            }
        }
    }

    /// Builds the declarative `Screencopy::stream` subscription for the current selection.
    #[must_use]
    pub fn stream_subscription(&self) -> Option<Subscription<PickerMsg>> {
        let spec = self.active_stream_spec()?;
        let cache_key = spec.cache_key.clone();
        let generation = spec.generation;
        let config = CaptureStreamConfig::new()
            .max_size(LIVE_PREVIEW_MAX_W, LIVE_PREVIEW_MAX_H)
            .min_frame_interval(LIVE_PREVIEW_MIN_INTERVAL);
        Some(Screencopy::stream(
            ("share-picker-live", spec.cache_key, generation),
            spec.target,
            config,
            move |event| PickerMsg::StreamEvent {
                cache_key: cache_key.clone(),
                generation,
                event,
            },
        ))
    }

    #[must_use]
    pub fn current_preview(&self) -> PreviewContent {
        if self.active_tab == PickerTab::Region && self.selected_region.is_none() {
            return PreviewContent::RegionEmpty;
        }
        let active_key = self.active_stream_spec().map(|s| s.cache_key);
        let live_match = active_key.as_deref().and_then(|key| {
            self.live_preview
                .as_ref()
                .filter(|frame| frame.cache_key == key)
        });
        let failed = active_key
            .as_deref()
            .is_some_and(|key| self.failed_stream_keys.contains(key));

        match self.active_tab {
            PickerTab::Monitors | PickerTab::Region => match live_match {
                Some(frame) => PreviewContent::LiveImage {
                    asset: frame.asset,
                    width: frame.width,
                    height: frame.height,
                    transport: frame.transport,
                },
                None => PreviewContent::Loading,
            },
            PickerTab::Windows => {
                if let Some(frame) = live_match {
                    return PreviewContent::LiveImage {
                        asset: frame.asset,
                        width: frame.width,
                        height: frame.height,
                        transport: frame.transport,
                    };
                }
                if (active_key.is_none() || failed)
                    && let Some(win) = self.windows.get(self.selected_idx[1])
                {
                    return window_fallback_for(win);
                }
                PreviewContent::Loading
            }
            PickerTab::Workspaces => {
                let Some(ws) = self.workspaces.get(self.selected_idx[2]) else {
                    return PreviewContent::Loading;
                };
                if ws.active {
                    return match live_match {
                        Some(frame) => PreviewContent::LiveImage {
                            asset: frame.asset,
                            width: frame.width,
                            height: frame.height,
                            transport: frame.transport,
                        },
                        None if failed || active_key.is_none() => {
                            PreviewContent::WorkspaceSchematic {
                                windows: self.build_workspace_schematic(ws),
                                lead_preview: None,
                                transport: None,
                            }
                        }
                        None => PreviewContent::Loading,
                    };
                }
                let windows = self.build_workspace_schematic(ws);
                PreviewContent::WorkspaceSchematic {
                    windows,
                    lead_preview: live_match.map(|f| f.asset),
                    transport: live_match.map(|f| f.transport),
                }
            }
        }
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
                    self.reset_live_preview();
                }
            }
            PickerMsg::SelectIndex(idx) => {
                let ti = self.active_tab.index();
                let len = self.active_list_len();
                if idx < len && self.selected_idx[ti] != idx {
                    self.selected_idx[ti] = idx;
                    self.reset_live_preview();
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
                self.request_async_hyprland_refresh(ctx);
                self.reset_live_preview();
                self.stream_gen = self.stream_gen.wrapping_add(1);
            }
            PickerMsg::AutoRefreshTick => {
                self.request_async_hyprland_refresh(ctx);
            }
            PickerMsg::HyprlandRefreshDone {
                clients,
                workspaces,
            } => {
                self.refresh_in_flight = false;
                self.apply_hyprland_snapshot(clients, workspaces);
            }
            PickerMsg::StartRegionSelect => {
                self.selecting_region = true;
                self.region_drag_start = None;
                self.region_drag_cur = None;
                self.reset_live_preview();
                let target = ScreencopyTarget::Output(Output::Primary);
                ctx.capture_screen(target, ScreencopyOptions::new(), move |res| {
                    PickerMsg::RegionSnapshotCaptured(res.map_err(|e| e.to_string()))
                });
            }
            PickerMsg::ResetRegion => {
                self.selected_region = None;
                self.reset_live_preview();
            }
            PickerMsg::RegionSnapshotCaptured(Ok(frame)) => {
                if self.selecting_region
                    && let Ok(asset) = ctx.load_raw_image(
                        frame.width,
                        frame.height,
                        frame.stride as usize,
                        frame.raw_pixel_format(),
                        &frame.rgba,
                    )
                    && let Some(old) = self.region_bg_asset.replace(asset)
                {
                    ctx.unload_image(old);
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
                    self.selected_region = Some(PickerRegion {
                        output_name: self.region_output_name.clone(),
                        x: rx.round() as i32,
                        y: ry.round() as i32,
                        width: rw.round().max(1.0) as i32,
                        height: rh.round().max(1.0) as i32,
                    });
                    self.reset_live_preview();
                    self.cancel_region_selection(ctx);
                }
            }
            PickerMsg::RegionCancel => self.cancel_region_selection(ctx),
            PickerMsg::ToplevelsUpdated(snap) => {
                self.toplevels = snap.toplevels;
                let current_key = self.active_stream_spec().map(|s| s.cache_key);
                if self
                    .live_preview
                    .as_ref()
                    .is_some_and(|f| current_key.as_deref() != Some(f.cache_key.as_str()))
                {
                    self.live_preview = None;
                }
                if self.live_preview.is_none() {
                    self.failed_stream_keys.clear();
                }
            }
            PickerMsg::StreamEvent {
                cache_key,
                generation,
                event,
            } => {
                let Some(spec) = self.active_stream_spec() else {
                    return;
                };
                if spec.cache_key != cache_key || spec.generation != generation {
                    return;
                }
                match event {
                    CaptureStreamEvent::Frame(frame) => {
                        if let Some(asset) = frame.asset {
                            self.failed_stream_keys.remove(&cache_key);
                            self.live_preview = Some(LivePreviewFrame {
                                cache_key,
                                asset,
                                width: frame.meta.width,
                                height: frame.meta.height,
                                transport: frame.meta.transport,
                            });
                        }
                    }
                    CaptureStreamEvent::Stopped | CaptureStreamEvent::Error(_) => {
                        self.live_preview = None;
                        self.failed_stream_keys.insert(cache_key);
                    }
                    _ => {}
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
