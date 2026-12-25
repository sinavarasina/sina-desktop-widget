//! Minimalist full-screen per-workspace annotation overlay (`Layer::Overlay`).
//!
//! Uses a two-layer `Canvas` architecture for optimal CPU & GPU performance:
//! - Layer 1 (committed strokes): cached via `Canvas::cache_key` per `(workspace, revision, clear_epoch)`
//!   so existing drawings are never re-tessellated while drawing new strokes.
//! - Layer 2 (live stroke & eraser ring): only mounted while actively drawing or aiming the eraser.

use std::sync::Arc;

use waywi::prelude::*;

use crate::app::annotate::geometry::{draw_stroke, draw_stroke_offset};
use crate::app::annotate::{ANNOTATE_PALETTE, AnnotateTool, SIZE_PRESETS, Stroke};
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BLUE, CRUST, MANTLE, MAUVE, OVERLAY0, PEACH, POPUP_TOP_MARGIN, RED, SUBTEXT1, SURFACE0,
    SURFACE1, TEXT, font_ui, font_ui_semibold,
};

const TOOLBAR_HEIGHT: f32 = 34.0;
const BTN_SIZE: f32 = 24.0;
const SWATCH_SIZE: f32 = 16.0;

pub fn build_annotate_surface(state: &State) -> LayerSurface<Msg> {
    let ws = state.active_workspace_key();
    let active = state.annotate.is_active();
    let ease = state.annotate.progress();
    let w = state.bar_width.max(320.0);
    let h = state.screen_height.max(240.0);

    // Layer 1: Cached committed strokes for the active workspace.
    let (committed_strokes, revision): (Vec<Arc<Stroke>>, u64) = state
        .annotate
        .board(&ws)
        .map(|b| (b.strokes.clone(), b.revision))
        .unwrap_or_default();

    let committed_canvas = canvas(Size::new(px(w), px(h)), move |painter| {
        for stroke in &committed_strokes {
            draw_stroke(painter, stroke);
        }
    })
    .cache_key((
        "annotate-committed",
        ws.clone(),
        revision,
        state.annotate.clear_epoch,
    ))
    .key("annotate-committed-canvas")
    .input_enabled(false);

    // Layer 2a: Tightly-bounded, cache-keyed live active stroke (avoids fullscreen redraws).
    let live_stroke = state.annotate.active_stroke.as_ref().map(|(_, s)| s.clone());
    // Layer 2b: Lightweight Container circle for the eraser cursor ring (zero fullscreen canvas).
    let eraser_ring = if active
        && (state.annotate.tool == AnnotateTool::Eraser
            || state.annotate.stylus_barrel_eraser
            || state.annotate.active_eraser.is_some())
    {
        state.annotate.cursor_pos.map(|(x, y)| {
            let color = if state.annotate.active_eraser.is_some() {
                RED.with_opacity(0.9)
            } else {
                SUBTEXT1.with_opacity(0.75)
            };
            (x, y, state.annotate.eraser_radius(), color)
        })
    } else {
        None
    };

    let track_pointer_move = state.annotate.active_stroke.is_some()
        || state.annotate.active_eraser.is_some()
        || state.annotate.tool == AnnotateTool::Eraser
        || state.annotate.stylus_barrel_eraser;

    let stage = stack()
        .key("annotate-stage")
        .size(Size::fill())
        .child(committed_canvas)
        .maybe_child(live_stroke.map(|stroke| {
            let bx = (stroke.bounds.min_x - 2.0).floor().clamp(0.0, (w - 1.0).max(0.0));
            let by = (stroke.bounds.min_y - 2.0).floor().clamp(0.0, (h - 1.0).max(0.0));
            let bx2 = (stroke.bounds.max_x + 2.0).ceil().clamp(bx + 1.0, w);
            let by2 = (stroke.bounds.max_y + 2.0).ceil().clamp(by + 1.0, h);
            let bw = (bx2 - bx).max(1.0);
            let bh = (by2 - by).max(1.0);

            canvas(Size::new(px(bw), px(bh)), move |painter| {
                draw_stroke_offset(painter, &stroke, bx, by);
            })
            .position(Position::absolute(px(bx), px(by)))
            .cache_key(("annotate-live", state.annotate.live_seq, bx.to_bits(), by.to_bits()))
            .key("annotate-live-canvas")
            .input_enabled(false)
        }))
        .maybe_child(eraser_ring.map(|(x, y, radius, color)| {
            let d = radius * 2.0;
            container()
                .key("annotate-eraser-ring")
                .position(Position::absolute(
                    px(x - radius),
                    px(y - radius),
                ))
                .size((px(d), px(d)))
                .corner_radius(px(radius))
                .border(px(1.25), color)
                .input_enabled(false)
        }))
        .when(active, |s| {
            s.cursor(CursorShape::Crosshair)
                .on_pointer_down(|ev| Some(Msg::AnnotatePointerDown(ev)))
                .on_pointer_up(|ev| Some(Msg::AnnotatePointerUp(ev)))
                .on_scroll(|sc| Some(Msg::AnnotateScroll(sc)))
                .on_tablet(|ev| Some(Msg::AnnotateTablet(ev)))
                .on_touch(|ev| Some(Msg::AnnotateTouch(ev)))
                .when(track_pointer_move, |s| {
                    s.on_pointer_move(|ev| Some(Msg::AnnotatePointerMove(ev)))
                })
        });

    let root = stack()
        .key("annotate-root")
        .size(Size::fill())
        .child(stage)
        .child_if(ease > 0.01, || build_floating_toolbar(state, &ws, ease));

    LayerSurface::floating("screen-annotate", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseAnnotate)
        .when(active, |s| {
            s.input_mode(InputMode::Full)
                .keyboard_interactivity(KeyboardInteractivity::Exclusive)
                .on_key(|ev| Some(Msg::AnnotateKey(ev)))
                .on_pointer_up(|ev| Some(Msg::AnnotatePointerUp(ev)))
        })
        .when(!active, |s| {
            s.input_mode(InputMode::PassThrough)
                .keyboard_interactivity(KeyboardInteractivity::None)
        })
        .child(root)
}

fn build_floating_toolbar(
    state: &State,
    ws: &crate::app::annotate::WorkspaceKey,
    ease: f32,
) -> Element<Msg> {
    let board = state.annotate.board(ws);
    let ws_strokes = board.map_or(0, |b| b.strokes.len());
    let can_undo = board.is_some_and(|b| b.can_undo());
    let can_redo = board.is_some_and(|b| b.can_redo());
    let has_ws_data = board.is_some_and(|b| !b.is_empty() || b.can_undo() || b.can_redo())
        || state.annotate.active_stroke.is_some();
    let has_any_data = state.annotate.has_any_board_data();

    let ws_label = if ws_strokes > 0 {
        format!("{} · {ws_strokes}", ws.short_label())
    } else {
        ws.short_label()
    };

    // 1. Workspace badge
    let ws_badge = text(ws_label)
        .font(font_ui_semibold())
        .font_size(px(10.0))
        .color(MAUVE);

    // 2. Tools: Pen, Highlighter, Eraser
    let tools_row = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(tool_btn(
            state,
            "annotate-tool-pen",
            "\u{f040}",
            AnnotateTool::Pen,
            MAUVE,
        ))
        .child(tool_btn(
            state,
            "annotate-tool-hl",
            "\u{f1fc}",
            AnnotateTool::Highlighter,
            PEACH,
        ))
        .child(tool_btn(
            state,
            "annotate-tool-eraser",
            "\u{f12d}",
            AnnotateTool::Eraser,
            RED,
        ));

    // 3. Catppuccin Mocha color swatches
    let colors_row = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .children(
            ANNOTATE_PALETTE
                .iter()
                .enumerate()
                .map(|(idx, &(color, _))| color_swatch(state, idx, color)),
        );

    // 4. Brush size presets + exact px readout
    let sizes_row = row()
        .size(Size::auto())
        .gap(px(3.0))
        .align(Align::Center)
        .children(
            SIZE_PRESETS
                .iter()
                .enumerate()
                .map(|(idx, &preset)| size_btn(state, idx, preset)),
        )
        .child(
            text(format!("{}px", state.annotate.brush_size.round() as u16))
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(SUBTEXT1),
        );

    // 5. History, Clear, Pin, Exit
    let actions_row = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(action_icon_btn(
            state,
            "annotate-undo",
            "\u{f0e2}",
            HoverTarget::AnnotateUndo,
            can_undo,
            false,
            MAUVE,
            Msg::AnnotateUndo,
        ))
        .child(action_icon_btn(
            state,
            "annotate-redo",
            "\u{f01e}",
            HoverTarget::AnnotateRedo,
            can_redo,
            false,
            MAUVE,
            Msg::AnnotateRedo,
        ))
        .child(divider())
        .child(action_icon_btn(
            state,
            "annotate-clear-ws",
            "\u{f1f8}",
            HoverTarget::AnnotateClearWs,
            has_ws_data,
            false,
            RED,
            Msg::AnnotateClearWorkspace,
        ))
        .child(clear_all_btn(state, has_any_data))
        .child(divider())
        .child(action_icon_btn(
            state,
            "annotate-pin",
            "\u{f08d}",
            HoverTarget::AnnotatePin,
            true,
            state.annotate.pinned_visible,
            BLUE,
            Msg::AnnotateTogglePin,
        ))
        .child(action_icon_btn(
            state,
            "annotate-close",
            "\u{f00d}",
            HoverTarget::AnnotateClose,
            true,
            false,
            RED,
            Msg::CloseAnnotate,
        ));

    // Absorb pointer/tablet/touch/scroll on toolbar background so clicks never draw underneath.
    let bar_card = row()
        .key("annotate-toolbar-card")
        .size((Length::Auto, px(TOOLBAR_HEIGHT)))
        .padding((px(0.0), px(8.0)))
        .gap(px(7.0))
        .align(Align::Center)
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .on_pointer_down(|_| None)
        .on_tablet(|_| None)
        .on_touch(|_| None)
        .on_scroll(|_| None)
        .child(ws_badge)
        .child(divider())
        .child(tools_row)
        .child(divider())
        .child(colors_row)
        .child(divider())
        .child(sizes_row)
        .child(divider())
        .child(actions_row);

    let slide_y = POPUP_TOP_MARGIN + (1.0 - ease) * -12.0;
    column()
        .key("annotate-hud")
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .opacity(ease)
        .position(
            Position::relative_to_parent(pct(50.0), pct(0.0))
                .with_offset(px(0.0), px(slide_y)),
        )
        .anchor(ElementAnchor::TopCenter)
        .child(bar_card)
        .maybe_child(hover_hint_text(state).map(|hint| {
            row()
                .key("annotate-hint-chip")
                .size(Size::auto())
                .padding((px(2.0), px(7.0)))
                .align(Align::Center)
                .fill(CRUST)
                .border(px(1.0), SURFACE0)
                .input_enabled(false)
                .child(
                    text(hint)
                        .font(font_ui())
                        .font_size(px(9.5))
                        .color(SUBTEXT1),
                )
        }))
        .into()
}

fn divider() -> Element<Msg> {
    container()
        .size((px(1.0), px(16.0)))
        .fill(SURFACE0)
        .into()
}

fn bind_button_inputs(btn: Container<Msg>, target: HoverTarget, msg: Msg) -> Container<Msg> {
    let tablet_msg = msg.clone();
    let touch_msg = msg.clone();
    btn.cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(msg)
        .on_tablet(move |ev| match ev {
            TabletEvent::Tool(t) if t.kind == TabletToolEventKind::Down => Some(tablet_msg.clone()),
            _ => None,
        })
        .on_touch(move |ev| (ev.phase == TouchPhase::Down).then(|| touch_msg.clone()))
}

fn tool_btn(
    state: &State,
    key: &'static str,
    glyph: &'static str,
    tool: AnnotateTool,
    accent: Color,
) -> Element<Msg> {
    let target = HoverTarget::AnnotateTool(tool);
    let active = state.annotate.tool == tool;
    let hovered = state.hovered == target;
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border = if active || hovered { accent } else { SURFACE0 };
    let fg = if active || hovered { accent } else { SUBTEXT1 };

    let btn = row()
        .key(key)
        .size((px(BTN_SIZE), px(BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .child(
            text(glyph)
                .font(font_ui())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        );

    bind_button_inputs(btn, target, Msg::AnnotateSetTool(tool)).into()
}

fn color_swatch(state: &State, idx: usize, color: Color) -> Element<Msg> {
    let target = HoverTarget::AnnotateColor(idx);
    let active = state.annotate.color_idx == idx && state.annotate.tool != AnnotateTool::Eraser;
    let hovered = state.hovered == target;
    let frame_border = if active {
        TEXT
    } else if hovered {
        SUBTEXT1
    } else {
        SURFACE0
    };

    let btn = row()
        .key(("annotate-color", idx))
        .size((px(SWATCH_SIZE + 4.0), px(SWATCH_SIZE + 4.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(MANTLE)
        .border(px(1.0), frame_border)
        .child(
            container()
                .size((px(SWATCH_SIZE - 2.0), px(SWATCH_SIZE - 2.0)))
                .fill(color),
        );

    bind_button_inputs(btn, target, Msg::AnnotateSetColor(idx)).into()
}

fn size_btn(state: &State, idx: usize, preset: f32) -> Element<Msg> {
    let target = HoverTarget::AnnotateSize(idx);
    let active = (state.annotate.brush_size - preset).abs() < 0.75;
    let hovered = state.hovered == target;
    let dot_px = match idx {
        0 => 4.0_f32,
        1 => 7.0_f32,
        _ => 10.0_f32,
    };
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border = if active || hovered { MAUVE } else { SURFACE0 };
    let dot_col = if active || hovered { MAUVE } else { SUBTEXT1 };

    let btn = row()
        .key(("annotate-size", idx))
        .size((px(20.0), px(20.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .child(
            container()
                .size((px(dot_px), px(dot_px)))
                .corner_radius(px(dot_px * 0.5))
                .fill(dot_col),
        );

    bind_button_inputs(btn, target, Msg::AnnotateSetSize(preset)).into()
}

#[allow(clippy::too_many_arguments)]
fn action_icon_btn(
    state: &State,
    key: &'static str,
    glyph: &'static str,
    target: HoverTarget,
    enabled: bool,
    active: bool,
    accent: Color,
    msg: Msg,
) -> Element<Msg> {
    let hovered = enabled && state.hovered == target;
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border = if active || hovered { accent } else { SURFACE0 };
    let fg = if !enabled {
        OVERLAY0
    } else if active || hovered {
        accent
    } else {
        SUBTEXT1
    };

    let btn = row()
        .key(key)
        .size((px(BTN_SIZE), px(BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .child(
            text(glyph)
                .font(font_ui())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        );

    if enabled {
        bind_button_inputs(btn, target, msg).into()
    } else {
        btn.on_pointer_down(|_| None)
            .on_tablet(|_| None)
            .on_touch(|_| None)
            .into()
    }
}

fn clear_all_btn(state: &State, enabled: bool) -> Element<Msg> {
    let target = HoverTarget::AnnotateClearAll;
    let hovered = enabled && state.hovered == target;
    let bg = if hovered { SURFACE0 } else { MANTLE };
    let border = if hovered { RED } else { SURFACE0 };
    let fg = if !enabled {
        OVERLAY0
    } else if hovered {
        RED
    } else {
        SUBTEXT1
    };

    let btn = row()
        .key("annotate-clear-all")
        .size((px(34.0), px(BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .child(
            text("All")
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(fg),
        );

    if enabled {
        bind_button_inputs(btn, target, Msg::AnnotateClearAll).into()
    } else {
        btn.on_pointer_down(|_| None)
            .on_tablet(|_| None)
            .on_touch(|_| None)
            .into()
    }
}

#[must_use]
fn hover_hint_text(state: &State) -> Option<String> {
    match state.hovered {
        HoverTarget::AnnotateTool(AnnotateTool::Pen) => Some(String::from("Pen (P)")),
        HoverTarget::AnnotateTool(AnnotateTool::Highlighter) => {
            Some(String::from("Highlighter (H)"))
        }
        HoverTarget::AnnotateTool(AnnotateTool::Eraser) => {
            Some(String::from("Eraser (E · Right-Drag)"))
        }
        HoverTarget::AnnotateColor(idx) => {
            let name = ANNOTATE_PALETTE[idx % ANNOTATE_PALETTE.len()].1;
            Some(format!("{name} ({})", idx + 1))
        }
        HoverTarget::AnnotateSize(idx) => {
            let px = SIZE_PRESETS[idx % SIZE_PRESETS.len()].round() as u16;
            Some(format!("Size {px}px ([ / ] · Scroll)"))
        }
        HoverTarget::AnnotateUndo => Some(String::from("Undo (Ctrl+Z)")),
        HoverTarget::AnnotateRedo => Some(String::from("Redo (Ctrl+Y)")),
        HoverTarget::AnnotateClearWs => Some(String::from("Clear Workspace (C)")),
        HoverTarget::AnnotateClearAll => {
            let total = state.annotate.total_stroke_count();
            Some(format!("Clear All Workspaces · {total} strokes (Shift+C)"))
        }
        HoverTarget::AnnotatePin => Some(if state.annotate.pinned_visible {
            String::from("Pinned Visible (K)")
        } else {
            String::from("Keep Visible After Exit (K)")
        }),
        HoverTarget::AnnotateClose => Some(String::from("Exit & Keep Saved (Esc)")),
        _ => None,
    }
}
