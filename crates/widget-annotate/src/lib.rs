//! Modular per-workspace pressure-sensitive screen annotation widget.

pub mod eraser;
pub mod geometry;
pub mod state;
mod view;

use std::time::Instant;

use sina_core::config::TomlDoc;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    SettingControl, SettingEntry, SettingValue, SettingsSection, ToolboxEntry,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{
    ActiveToolBadge, IpcAction, WorkspaceKey, resolve_next, scroll_direction_y,
};
use sina_core::widget::{AppEvent, HostAction, HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{
    ANNOTATE_PALETTE_LEN, ActiveEraserDrag, ActiveInputSource, AnnotateHover, AnnotateState,
    AnnotateTool, AnnotationBoard, DEFAULT_BRUSH_SIZE_U8, ERASER_RADIUS_MULT, HIGHLIGHTER_ALPHA,
    HIGHLIGHTER_WIDTH_MULT, MAX_BRUSH_SIZE, MAX_UNDO_STEPS, MIN_BRUSH_SIZE, SIZE_PRESETS, Stroke,
    StrokeBounds, StrokeInputStart, StrokePoint, annotate_palette,
};

/// Linux input code for primary stylus side/barrel button (`BTN_STYLUS`).
const BTN_STYLUS: u32 = 0x14b;

/// Persistent `[tools]` configuration owned by [`AnnotateWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnnotateConfig {
    pub annotate_default_size: u8,
    pub annotate_pin_by_default: bool,
}

impl Default for AnnotateConfig {
    fn default() -> Self {
        Self {
            annotate_default_size: DEFAULT_BRUSH_SIZE_U8,
            annotate_pin_by_default: false,
        }
    }
}

impl AnnotateConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let def = Self::default();
        Self {
            annotate_default_size: doc
                .get_u8_clamped("tools", "annotate_default_size", 2, 24)
                .unwrap_or(def.annotate_default_size),
            annotate_pin_by_default: doc
                .get_bool("tools", "annotate_pin_by_default")
                .unwrap_or(def.annotate_pin_by_default),
        }
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_int(
            "tools",
            "annotate_default_size",
            i64::from(self.annotate_default_size.clamp(2, 24)),
        );
        doc.set_bool(
            "tools",
            "annotate_pin_by_default",
            self.annotate_pin_by_default,
        );
    }
}

/// Local MVU messages handled by [`AnnotateWidget`].
#[derive(Debug, Clone)]
pub enum AnnotateMsg {
    Toggle,
    Close,
    PointerDown(PointerEvent),
    PointerMove(PointerEvent),
    PointerUp(PointerEvent),
    Scroll(ScrollEvent),
    Tablet(Box<TabletEvent>),
    Touch(TouchEvent),
    Key(KeyEvent),
    SetTool(AnnotateTool),
    SetColor(usize),
    SetSize(f32),
    Undo,
    Redo,
    ClearWorkspace,
    ClearAll,
    TogglePin,
    Hover(AnnotateHover),
    Leave(AnnotateHover),
}

/// Modular screen-annotation widget implementing [`Widget`].
#[derive(Debug)]
pub struct AnnotateWidget {
    pub state: AnnotateState,
    pub config: AnnotateConfig,
    hover: AnnotateHover,
    badge_claimed: bool,
}

impl Default for AnnotateWidget {
    fn default() -> Self {
        Self {
            state: AnnotateState::default(),
            config: AnnotateConfig::default(),
            hover: AnnotateHover::None,
            badge_claimed: false,
        }
    }
}

impl AnnotateWidget {
    #[must_use]
    pub const fn hover(&self) -> AnnotateHover {
        self.hover
    }

    fn sync_active_tool_badge(
        &mut self,
        ws: &WorkspaceKey,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AnnotateMsg>,
    ) {
        let want_badge = self.state.pinned_visible && self.state.has_strokes(ws);
        let live_zoom_active = matches!(
            env.active_tool_badge,
            Some(ActiveToolBadge::LiveZoom { .. })
        );

        if want_badge {
            if !live_zoom_active
                && (!self.badge_claimed
                    || env.active_tool_badge != Some(ActiveToolBadge::PinnedAnnotations))
            {
                self.badge_claimed = true;
                ctx.emit_action(HostAction::UpdateActiveToolBadge(Some(
                    ActiveToolBadge::PinnedAnnotations,
                )));
            }
        } else if self.badge_claimed {
            self.badge_claimed = false;
            if !live_zoom_active {
                ctx.emit_action(HostAction::UpdateActiveToolBadge(None));
            }
        }
    }

    fn handle_toggle(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        let ws = env.snapshots.active_workspace_key();
        if self.state.is_active() {
            self.state.close(&ws);
            self.hover = AnnotateHover::None;
            ctx.play_sound(SoundCue::MenuPopdown);
        } else {
            ctx.close_other_screen_tools(Self::ID);
            self.state.open();
            ctx.play_sound(SoundCue::MenuPopup);
        }
        self.sync_active_tool_badge(&ws, env, ctx);
    }

    fn handle_close(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        if self.state.is_active() {
            let ws = env.snapshots.active_workspace_key();
            self.state.close(&ws);
            self.hover = AnnotateHover::None;
            ctx.play_sound(SoundCue::MenuPopdown);
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn handle_set_tool(
        &mut self,
        tool: AnnotateTool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AnnotateMsg>,
    ) {
        if self.state.tool != tool {
            let ws = env.snapshots.active_workspace_key();
            self.state.finish_active_interaction(&ws);
            self.state.tool = tool;
            ctx.play_sound(SoundCue::TabChanged);
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn handle_set_color(&mut self, idx: usize, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        self.state.color_idx = idx % ANNOTATE_PALETTE_LEN;
        if self.state.tool == AnnotateTool::Eraser {
            self.state.tool = AnnotateTool::Pen;
        }
        ctx.play_sound(SoundCue::TabChanged);
    }

    fn handle_undo(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        let ws = env.snapshots.active_workspace_key();
        if self.state.undo(&ws) {
            ctx.play_sound(SoundCue::ToggleOff);
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn handle_redo(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        let ws = env.snapshots.active_workspace_key();
        if self.state.redo(&ws) {
            ctx.play_sound(SoundCue::ToggleOn);
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn handle_clear_workspace(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        let ws = env.snapshots.active_workspace_key();
        if self.state.clear_workspace(&ws) {
            ctx.play_sound(SoundCue::TrashEmpty);
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn handle_clear_all(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        let ws = env.snapshots.active_workspace_key();
        if self.state.clear_all() {
            ctx.play_sound(SoundCue::TrashEmpty);
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn handle_toggle_pin(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, AnnotateMsg>) {
        self.state.pinned_visible = !self.state.pinned_visible;
        let cue = if self.state.pinned_visible {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        };
        ctx.play_sound(cue);
        let ws = env.snapshots.active_workspace_key();
        self.sync_active_tool_badge(&ws, env, ctx);
    }

    fn handle_tablet(
        &mut self,
        ev: TabletEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AnnotateMsg>,
    ) {
        if !self.state.is_active() {
            return;
        }
        let ws = env.snapshots.active_workspace_key();
        match ev {
            TabletEvent::Tool(tool_ev) => {
                let source = ActiveInputSource::Tablet(tool_ev.tool_id);
                let is_physical_eraser = tool_ev.tool_type == TabletToolType::Eraser;
                match tool_ev.kind {
                    TabletToolEventKind::Down => {
                        let p = if tool_ev.axes.pressure > 0.0 {
                            tool_ev.axes.pressure
                        } else {
                            0.5
                        };
                        self.state.begin_input(
                            &ws,
                            env.palette,
                            StrokeInputStart {
                                source,
                                x: tool_ev.position.x.get(),
                                y: tool_ev.position.y.get(),
                                pressure: p,
                                pressure_sensitive: true,
                                force_eraser: is_physical_eraser,
                            },
                        );
                    }
                    TabletToolEventKind::Motion => {
                        let p = if tool_ev.axes.pressure > 0.0 {
                            tool_ev.axes.pressure
                        } else {
                            0.5
                        };
                        if tool_ev.tip_down
                            && self.state.active_stroke.is_none()
                            && self.state.active_eraser.is_none()
                        {
                            self.state.begin_input(
                                &ws,
                                env.palette,
                                StrokeInputStart {
                                    source,
                                    x: tool_ev.position.x.get(),
                                    y: tool_ev.position.y.get(),
                                    pressure: p,
                                    pressure_sensitive: true,
                                    force_eraser: is_physical_eraser,
                                },
                            );
                        } else {
                            self.state.move_input(
                                &ws,
                                source,
                                tool_ev.position.x.get(),
                                tool_ev.position.y.get(),
                                p,
                            );
                        }
                    }
                    TabletToolEventKind::Up | TabletToolEventKind::ProximityOut => {
                        self.state.end_input(&ws, Some(source));
                        self.sync_active_tool_badge(&ws, env, ctx);
                    }
                    TabletToolEventKind::Button { button, pressed } if button == BTN_STYLUS => {
                        self.state.stylus_barrel_eraser = pressed;
                    }
                    TabletToolEventKind::ProximityIn | TabletToolEventKind::Button { .. } => {
                        self.state.cursor_pos =
                            Some((tool_ev.position.x.get(), tool_ev.position.y.get()));
                    }
                }
            }
            TabletEvent::Pad(pad_ev) => match pad_ev.kind {
                TabletPadEventKind::Button {
                    button: 0,
                    pressed: true,
                } => self.handle_undo(env, ctx),
                TabletPadEventKind::Button {
                    button: 1,
                    pressed: true,
                } => self.handle_redo(env, ctx),
                TabletPadEventKind::Dial { delta, .. } if delta.abs() > 0.05 => {
                    self.state
                        .step_brush_size(if delta > 0.0 { 1.0 } else { -1.0 });
                }
                _ => {}
            },
        }
    }

    fn handle_touch(
        &mut self,
        ev: TouchEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AnnotateMsg>,
    ) {
        if !self.state.is_active() {
            return;
        }
        let ws = env.snapshots.active_workspace_key();
        let source = ActiveInputSource::Touch(ev.id);
        match ev.phase {
            TouchPhase::Down => {
                // Ignore secondary fingers while an active stroke/eraser is in progress.
                if self.state.active_stroke.is_some() || self.state.active_eraser.is_some() {
                    return;
                }
                self.state.begin_input(
                    &ws,
                    env.palette,
                    StrokeInputStart {
                        source,
                        x: ev.position.x.get(),
                        y: ev.position.y.get(),
                        pressure: 1.0,
                        pressure_sensitive: false,
                        force_eraser: false,
                    },
                );
            }
            TouchPhase::Move => {
                self.state
                    .move_input(&ws, source, ev.position.x.get(), ev.position.y.get(), 1.0);
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                self.state.end_input(&ws, Some(source));
                self.sync_active_tool_badge(&ws, env, ctx);
            }
        }
    }

    fn handle_key(
        &mut self,
        ev: KeyEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, AnnotateMsg>,
    ) {
        if !self.state.is_active() {
            return;
        }

        if ev.key == Key::Escape {
            self.handle_close(env, ctx);
            return;
        }

        let ctrl = ev.modifiers.contains(Modifiers::CTRL);
        let shift = ev.modifiers.contains(Modifiers::SHIFT);

        let ch = ev
            .utf8
            .as_deref()
            .and_then(|s| s.chars().next())
            .map(|c| c.to_ascii_lowercase());

        if ctrl {
            if ev.key == Key::from_keysym(u32::from(b'z'))
                || ev.key == Key::from_keysym(u32::from(b'Z'))
                || ch == Some('z')
                || ch == Some('\u{1a}')
            {
                if shift {
                    self.handle_redo(env, ctx);
                } else {
                    self.handle_undo(env, ctx);
                }
                return;
            }
            if ev.key == Key::from_keysym(u32::from(b'y'))
                || ev.key == Key::from_keysym(u32::from(b'Y'))
                || ch == Some('y')
                || ch == Some('\u{19}')
            {
                self.handle_redo(env, ctx);
                return;
            }
            if shift && ev.key == Key::Delete {
                self.handle_clear_all(env, ctx);
                return;
            }
            return;
        }

        match ch {
            Some('p') => self.handle_set_tool(AnnotateTool::Pen, env, ctx),
            Some('h') => self.handle_set_tool(AnnotateTool::Highlighter, env, ctx),
            Some('e') => self.handle_set_tool(AnnotateTool::Eraser, env, ctx),
            Some('k') => self.handle_toggle_pin(env, ctx),
            Some('c') if shift => self.handle_clear_all(env, ctx),
            Some('c') => self.handle_clear_workspace(env, ctx),
            Some('[' | '-') => self.state.step_brush_size(-1.0),
            Some(']' | '=' | '+') => self.state.step_brush_size(1.0),
            Some(d @ '1'..='6') => {
                let idx = usize::from(d as u8 - b'1');
                if idx < ANNOTATE_PALETTE_LEN {
                    self.handle_set_color(idx, ctx);
                }
            }
            _ => {}
        }
    }
}

impl Widget for AnnotateWidget {
    type Msg = AnnotateMsg;

    const ID: &'static str = "annotate";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = AnnotateConfig::from_doc(doc);
        let state = AnnotateState {
            brush_size: f32::from(config.annotate_default_size),
            pinned_visible: config.annotate_pin_by_default,
            ..AnnotateState::default()
        };
        Self {
            state,
            config,
            hover: AnnotateHover::None,
            badge_claimed: false,
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            AnnotateMsg::Toggle => self.handle_toggle(env, ctx),
            AnnotateMsg::Close => self.handle_close(env, ctx),
            AnnotateMsg::PointerDown(ev) => {
                if !self.state.is_active() {
                    return;
                }
                let force_eraser = match ev.button {
                    Some(MouseButton::Left) => false,
                    Some(MouseButton::Right) => true,
                    _ => return,
                };
                let ws = env.snapshots.active_workspace_key();
                self.state.begin_input(
                    &ws,
                    env.palette,
                    StrokeInputStart {
                        source: ActiveInputSource::Pointer,
                        x: ev.position.x.get(),
                        y: ev.position.y.get(),
                        pressure: 1.0,
                        pressure_sensitive: false,
                        force_eraser,
                    },
                );
            }
            AnnotateMsg::PointerMove(ev) => {
                if !self.state.is_active() {
                    return;
                }
                let ws = env.snapshots.active_workspace_key();
                self.state.move_input(
                    &ws,
                    ActiveInputSource::Pointer,
                    ev.position.x.get(),
                    ev.position.y.get(),
                    1.0,
                );
            }
            AnnotateMsg::PointerUp(_) => {
                let ws = env.snapshots.active_workspace_key();
                self.state.end_input(&ws, Some(ActiveInputSource::Pointer));
                self.sync_active_tool_badge(&ws, env, ctx);
            }
            AnnotateMsg::Scroll(sc) => {
                if !self.state.is_active() {
                    return;
                }
                let dir = scroll_direction_y(sc);
                if dir != 0 {
                    self.state.step_brush_size(if dir < 0 { 1.0 } else { -1.0 });
                }
            }
            AnnotateMsg::Tablet(ev) => self.handle_tablet(*ev, env, ctx),
            AnnotateMsg::Touch(ev) => self.handle_touch(ev, env, ctx),
            AnnotateMsg::Key(ev) => self.handle_key(ev, env, ctx),
            AnnotateMsg::SetTool(tool) => self.handle_set_tool(tool, env, ctx),
            AnnotateMsg::SetColor(idx) => self.handle_set_color(idx, ctx),
            AnnotateMsg::SetSize(size) => {
                self.state.set_brush_size(size);
                ctx.play_sound(SoundCue::TabChanged);
            }
            AnnotateMsg::Undo => self.handle_undo(env, ctx),
            AnnotateMsg::Redo => self.handle_redo(env, ctx),
            AnnotateMsg::ClearWorkspace => self.handle_clear_workspace(env, ctx),
            AnnotateMsg::ClearAll => self.handle_clear_all(env, ctx),
            AnnotateMsg::TogglePin => self.handle_toggle_pin(env, ctx),
            AnnotateMsg::Hover(target) => self.hover = target,
            AnnotateMsg::Leave(target) => {
                if self.hover == target {
                    self.hover = AnnotateHover::None;
                }
            }
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            AppEvent::WorkspaceChanged { prev, current } => {
                self.state.finish_active_interaction(prev);
                self.sync_active_tool_badge(current, env, ctx);
            }
            AppEvent::ActiveToolBadgeClicked => {
                if matches!(
                    env.active_tool_badge,
                    Some(ActiveToolBadge::LiveZoom { .. })
                ) {
                    return;
                }
                let ws = env.snapshots.active_workspace_key();
                if self.state.pinned_visible && self.state.has_strokes(&ws) {
                    ctx.close_other_screen_tools(Self::ID);
                    self.state.open();
                    ctx.play_sound(SoundCue::MenuPopup);
                }
            }
            _ => {}
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(target, "annotate" | "draw" | "sketch" | "paint") {
            return false;
        }
        let was_open = self.state.is_active();
        let next = resolve_next(was_open, action);
        let ws = env.snapshots.active_workspace_key();
        if next {
            ctx.close_other_screen_tools(Self::ID);
            self.state.open();
        } else {
            self.state.close(&ws);
            self.hover = AnnotateHover::None;
        }
        let now_open = self.state.is_active();
        if was_open != now_open {
            ctx.play_sound(if now_open {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            });
        }
        self.sync_active_tool_badge(&ws, env, ctx);
        true
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        let ws = env.snapshots.active_workspace_key();
        if self.state.should_mount_surface(&ws) {
            Surfaces::one(view::build_annotate_surface(&self.state, self.hover, env))
        } else {
            Surfaces::none()
        }
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.state.is_animating() {
            self.state.advance_animation(now);
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_active()
    }

    fn close_overlay(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.state.is_active() {
            let ws = env.snapshots.active_workspace_key();
            self.state.close(&ws);
            self.hover = AnnotateHover::None;
            self.sync_active_tool_badge(&ws, env, ctx);
        }
    }

    fn close_if_conflicting(
        &mut self,
        requester: Option<&str>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match requester {
            // Screenshot, Color Picker, Polkit, and Force-Kill preserve active annotations.
            Some("screenshot" | "color_picker" | "polkit" | "force_kill") => {}
            _ => self.close_overlay(env, ctx),
        }
    }

    fn close_screen_tool(
        &mut self,
        requester: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match requester {
            // Keep annotations visible so Screenshot captures them and Color Picker can sample them.
            "screenshot" | "color_picker" => {}
            _ => self.close_overlay(env, ctx),
        }
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            AnnotateMsg::PointerDown(_)
                | AnnotateMsg::PointerMove(_)
                | AnnotateMsg::PointerUp(_)
                | AnnotateMsg::Scroll(_)
                | AnnotateMsg::Tablet(_)
                | AnnotateMsg::Touch(_)
                | AnnotateMsg::Hover(_)
                | AnnotateMsg::Leave(_)
        )
    }

    fn toolbox_entry(&self) -> Option<ToolboxEntry> {
        Some(ToolboxEntry {
            id: "annotate",
            ipc_target: "annotate",
            icon: "\u{f040}",
            label: "Annotate",
            accent: PaletteRole::Accent,
        })
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Tools,
                "Annotate",
                "tools.annotate_default_size",
                "Default Brush Size",
                SettingControl::Stepper {
                    value: i64::from(self.config.annotate_default_size),
                    min: 2,
                    max: 24,
                    step: 1,
                    suffix: "px",
                },
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Annotate",
                "tools.annotate_pin_by_default",
                "Pin Drawings by Default",
                SettingControl::Toggle(self.config.annotate_pin_by_default),
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match (key, value) {
            ("tools.annotate_default_size", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.annotate_default_size);
                let next = (cur + *delta).clamp(2, 24) as u8;
                if next != self.config.annotate_default_size {
                    self.config.annotate_default_size = next;
                    self.state.set_brush_size(f32::from(next));
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("tools.annotate_pin_by_default", SettingValue::Toggle) => {
                self.config.annotate_pin_by_default = !self.config.annotate_pin_by_default;
                self.state.pinned_visible = self.config.annotate_pin_by_default;
                let ws = env.snapshots.active_workspace_key();
                self.sync_active_tool_badge(&ws, env, ctx);
                ctx.save_config();
                ctx.play_sound(if self.config.annotate_pin_by_default {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let next = AnnotateConfig::from_doc(doc);
        if next.annotate_default_size != self.config.annotate_default_size {
            self.state
                .set_brush_size(f32::from(next.annotate_default_size));
        }
        if next.annotate_pin_by_default != self.config.annotate_pin_by_default {
            self.state.pinned_visible = next.annotate_pin_by_default;
        }
        self.config = next;
        let ws = env.snapshots.active_workspace_key();
        self.sync_active_tool_badge(&ws, env, ctx);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = AnnotateConfig::default();
        self.state
            .set_brush_size(f32::from(self.config.annotate_default_size));
        self.state.pinned_visible = self.config.annotate_pin_by_default;
        let ws = env.snapshots.active_workspace_key();
        self.sync_active_tool_badge(&ws, env, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sina_core::palette::CATPPUCCIN_MOCHA;

    #[test]
    fn stroke_pressure_eraser_split_undo_redo_and_memory_reclaim() {
        let mut st = AnnotateState::default();
        let ws1 = WorkspaceKey::Numbered(1);
        let ws2 = WorkspaceKey::Numbered(2);

        // 1. Pressure-sensitive tablet stroke from x=100 to x=400 along y=300.
        st.color_idx = 1;
        st.begin_input(
            &ws1,
            &CATPPUCCIN_MOCHA,
            StrokeInputStart {
                source: ActiveInputSource::Tablet(TabletToolId(1)),
                x: 100.0,
                y: 300.0,
                pressure: 0.15,
                pressure_sensitive: true,
                force_eraser: false,
            },
        );
        for step in 1..=10 {
            st.move_input(
                &ws1,
                ActiveInputSource::Tablet(TabletToolId(1)),
                100.0 + (step as f32) * 30.0,
                300.0,
                0.15 + (step as f32) * 0.085,
            );
        }
        st.end_input(&ws1, Some(ActiveInputSource::Tablet(TabletToolId(1))));

        let board = st.board(&ws1).expect("WS 1 board exists");
        assert_eq!(board.strokes.len(), 1);
        assert!(board.strokes[0].pressure_sensitive);
        assert!(board.strokes[0].radius_at(0.95) > board.strokes[0].radius_at(0.15) * 2.0);

        // 2. Physical eraser slices across x=250 -> splits stroke into 2 sub-strokes.
        st.begin_input(
            &ws1,
            &CATPPUCCIN_MOCHA,
            StrokeInputStart {
                source: ActiveInputSource::Tablet(TabletToolId(2)),
                x: 250.0,
                y: 260.0,
                pressure: 0.8,
                pressure_sensitive: true,
                force_eraser: true,
            },
        );
        st.move_input(
            &ws1,
            ActiveInputSource::Tablet(TabletToolId(2)),
            250.0,
            340.0,
            0.8,
        );
        st.end_input(&ws1, Some(ActiveInputSource::Tablet(TabletToolId(2))));
        assert_eq!(st.board(&ws1).unwrap().strokes.len(), 2);

        // 3. Undo restores 1 stroke; Redo restores 2 strokes.
        assert!(st.undo(&ws1));
        assert_eq!(st.board(&ws1).unwrap().strokes.len(), 1);
        assert!(st.redo(&ws1));
        assert_eq!(st.board(&ws1).unwrap().strokes.len(), 2);

        // 4. Separate workspace board + clear_workspace + clear_all frees capacity to 0.
        st.tool = AnnotateTool::Highlighter;
        st.begin_input(
            &ws2,
            &CATPPUCCIN_MOCHA,
            StrokeInputStart {
                source: ActiveInputSource::Pointer,
                x: 120.0,
                y: 200.0,
                pressure: 1.0,
                pressure_sensitive: false,
                force_eraser: false,
            },
        );
        st.move_input(&ws2, ActiveInputSource::Pointer, 240.0, 200.0, 1.0);
        st.end_input(&ws2, Some(ActiveInputSource::Pointer));
        assert_eq!(st.board(&ws2).unwrap().strokes.len(), 1);

        assert!(st.clear_workspace(&ws2));
        assert!(st.board(&ws2).is_none());
        assert_eq!(st.board(&ws1).unwrap().strokes.len(), 2);

        assert!(st.clear_all());
        assert!(st.boards.is_empty());
        assert_eq!(st.boards.capacity(), 0);
    }

    #[test]
    fn config_round_trips_and_clamps_brush_size() {
        let mut doc = TomlDoc::new();
        doc.set_int("tools", "annotate_default_size", 99);
        doc.set_bool("tools", "annotate_pin_by_default", true);
        let cfg = AnnotateConfig::from_doc(&doc);
        assert_eq!(cfg.annotate_default_size, 24);
        assert!(cfg.annotate_pin_by_default);

        let mut out = TomlDoc::new();
        cfg.write_to_doc(&mut out);
        assert_eq!(AnnotateConfig::from_doc(&out), cfg);
    }
}
