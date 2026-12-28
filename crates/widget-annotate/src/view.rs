//! Minimalist full-screen per-workspace annotation overlay (`Layer::Overlay`).
//!
//! Uses a two-layer `Canvas` architecture for optimal CPU & GPU performance:
//! - Layer 1 (committed strokes): cached via `Canvas::cache_key` per `(workspace, revision, clear_epoch)`
//!   so existing drawings are never re-tessellated while drawing new strokes.
//! - Layer 2 (live stroke & eraser ring): only mounted while actively drawing or aiming the eraser.

use std::sync::Arc;

use sina_core::palette::ThemePalette;
use sina_core::types::{ThemeFonts, WorkspaceKey};
use sina_core::widget::HostEnv;
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::prelude::*;

use crate::AnnotateMsg;
use crate::geometry::{draw_stroke, draw_stroke_offset};
use crate::state::{
    ANNOTATE_PALETTE_LEN, AnnotateHover, AnnotateState, AnnotateTool, SIZE_PRESETS, Stroke,
    annotate_palette,
};

const TOOLBAR_HEIGHT: f32 = 34.0;
const BTN_SIZE: f32 = 24.0;
const SWATCH_SIZE: f32 = 16.0;

pub(crate) fn build_annotate_surface(
    state: &AnnotateState,
    hover: AnnotateHover,
    env: &HostEnv<'_>,
) -> LayerSurface<AnnotateMsg> {
    let ws = env.snapshots.active_workspace_key();
    let active = state.is_active();
    let ease = state.progress();
    let w = env.viewport.bar_width.max(320.0);
    let h = env.viewport.screen_height.max(240.0);
    let palette = env.palette;

    // Layer 1: Cached committed strokes for the active workspace.
    let (committed_strokes, revision): (Vec<Arc<Stroke>>, u64) = state
        .board(&ws)
        .map(|b| (b.strokes.clone(), b.revision))
        .unwrap_or_default();

    // Layer 2a: Tightly-bounded, cache-keyed live active stroke (avoids fullscreen redraws).
    // When using `BlendMode::DestinationOut` (Eraser), composite the live cutout directly on
    // Layer 1 so the user sees pixel-exact erasure in real time against committed strokes.
    let raw_live = state.active_stroke.as_ref().map(|(_, s)| s.clone());
    let live_is_cutout = raw_live
        .as_ref()
        .is_some_and(|s| s.blend_mode == BlendMode::DestinationOut);
    let live_cutout_for_layer1 = if live_is_cutout {
        raw_live.clone()
    } else {
        None
    };
    let live_stroke = if live_is_cutout { None } else { raw_live };

    let committed_canvas = canvas(Size::new(px(w), px(h)), move |painter| {
        for stroke in &committed_strokes {
            draw_stroke(painter, stroke);
        }
        if let Some(cutout) = &live_cutout_for_layer1 {
            draw_stroke(painter, cutout);
        }
    })
    .cache_key((
        "annotate-committed",
        ws.clone(),
        revision,
        state.clear_epoch,
        live_is_cutout.then_some(state.live_seq),
    ))
    .key("annotate-committed-canvas")
    .input_enabled(false);

    // Layer 2b: Lightweight Container circle for the eraser cursor ring (zero fullscreen canvas).
    let eraser_ring = if active
        && (state.tool == AnnotateTool::Eraser || state.stylus_barrel_eraser || live_is_cutout)
    {
        state.cursor_pos.map(|(x, y)| {
            let color = if live_is_cutout {
                palette.red.with_opacity(0.9)
            } else {
                palette.subtext1.with_opacity(0.75)
            };
            (x, y, state.eraser_radius(), color)
        })
    } else {
        None
    };

    let track_pointer_move = state.active_stroke.is_some()
        || state.tool == AnnotateTool::Eraser
        || state.stylus_barrel_eraser;

    let stage = stack()
        .key("annotate-stage")
        .size(Size::fill())
        .child(committed_canvas)
        .maybe_child(live_stroke.map(|stroke| {
            let bx = (stroke.bounds.min_x - 2.0)
                .floor()
                .clamp(0.0, (w - 1.0).max(0.0));
            let by = (stroke.bounds.min_y - 2.0)
                .floor()
                .clamp(0.0, (h - 1.0).max(0.0));
            let bx2 = (stroke.bounds.max_x + 2.0).ceil().clamp(bx + 1.0, w);
            let by2 = (stroke.bounds.max_y + 2.0).ceil().clamp(by + 1.0, h);
            let bw = (bx2 - bx).max(1.0);
            let bh = (by2 - by).max(1.0);

            canvas(Size::new(px(bw), px(bh)), move |painter| {
                draw_stroke_offset(painter, &stroke, bx, by);
            })
            .position(Position::absolute(px(bx), px(by)))
            .cache_key(("annotate-live", state.live_seq, bx.to_bits(), by.to_bits()))
            .key("annotate-live-canvas")
            .input_enabled(false)
        }))
        .maybe_child(eraser_ring.map(|(x, y, radius, color)| {
            let d = radius * 2.0;
            container()
                .key("annotate-eraser-ring")
                .position(Position::absolute(px(x - radius), px(y - radius)))
                .size((px(d), px(d)))
                .corner_radius(px(radius))
                .border(px(1.25), color)
                .input_enabled(false)
        }))
        .when(active, |s| {
            s.cursor(CursorShape::Crosshair)
                .on_pointer_down(|ev| Some(AnnotateMsg::PointerDown(ev)))
                .on_pointer_up(|ev| Some(AnnotateMsg::PointerUp(ev)))
                .on_scroll(|sc| Some(AnnotateMsg::Scroll(sc)))
                .on_tablet(|ev| Some(AnnotateMsg::Tablet(Box::new(ev))))
                .on_touch(|ev| Some(AnnotateMsg::Touch(ev)))
                .when(track_pointer_move, |s| {
                    s.on_pointer_move(|ev| Some(AnnotateMsg::PointerMove(ev)))
                })
        });

    let root = stack()
        .key("annotate-root")
        .size(Size::fill())
        .child(stage)
        .child_if(ease > 0.01, || {
            build_floating_toolbar(state, hover, &ws, ease, env.palette, env.fonts)
        });

    LayerSurface::floating("screen-annotate", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .background(Color::TRANSPARENT)
        .on_close(AnnotateMsg::Close)
        .when(active, |s| {
            s.input_mode(InputMode::Full)
                .keyboard_interactivity(KeyboardInteractivity::Exclusive)
                .on_key(|ev| Some(AnnotateMsg::Key(ev)))
                .on_pointer_up(|ev| Some(AnnotateMsg::PointerUp(ev)))
        })
        .when(!active, |s| {
            s.input_mode(InputMode::PassThrough)
                .keyboard_interactivity(KeyboardInteractivity::None)
        })
        .child(root)
}

fn build_floating_toolbar(
    state: &AnnotateState,
    hover: AnnotateHover,
    ws: &WorkspaceKey,
    ease: f32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<AnnotateMsg> {
    let board = state.board(ws);
    let ws_strokes = board.map_or(0, |b| b.strokes.len());
    let can_undo = board.is_some_and(crate::state::AnnotationBoard::can_undo);
    let can_redo = board.is_some_and(crate::state::AnnotationBoard::can_redo);
    let has_ws_data = board.is_some_and(|b| !b.is_empty() || b.can_undo() || b.can_redo())
        || state.active_stroke.is_some();
    let has_any_data = state.has_any_board_data();

    let ws_label = if ws_strokes > 0 {
        format!("{} · {ws_strokes}", ws.short_label())
    } else {
        ws.short_label()
    };

    // 1. Workspace badge
    let ws_badge = text(ws_label)
        .font(fonts.ui_semibold.clone())
        .font_size(px(10.0))
        .color(palette.accent);

    // 2. Tools: Pen, Highlighter, Eraser
    let tools_row = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(tool_btn(
            state.tool,
            hover,
            "annotate-tool-pen",
            "\u{f040}",
            AnnotateTool::Pen,
            palette.accent,
            palette,
            fonts,
        ))
        .child(tool_btn(
            state.tool,
            hover,
            "annotate-tool-hl",
            "\u{f1fc}",
            AnnotateTool::Highlighter,
            palette.peach,
            palette,
            fonts,
        ))
        .child(tool_btn(
            state.tool,
            hover,
            "annotate-tool-eraser",
            "\u{f12d}",
            AnnotateTool::Eraser,
            palette.red,
            palette,
            fonts,
        ));

    // 3. Theme-aware ink color swatches
    let swatches = annotate_palette(palette);
    let colors_row = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .children(
            swatches
                .iter()
                .enumerate()
                .map(|(idx, &(color, _))| color_swatch(state, hover, idx, color, palette)),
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
                .map(|(idx, &preset)| size_btn(state, hover, idx, preset, palette)),
        )
        .child(
            text(format!("{}px", state.brush_size.round() as u16))
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(palette.subtext1),
        );

    // 5. History, Clear, Pin, Exit
    let actions_row = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(action_icon_btn(
            ActionBtnSpec {
                key: "annotate-undo",
                glyph: "\u{f0e2}",
                target: AnnotateHover::Undo,
                enabled: can_undo,
                active: false,
                accent: palette.accent,
                msg: AnnotateMsg::Undo,
            },
            hover,
            palette,
            fonts,
        ))
        .child(action_icon_btn(
            ActionBtnSpec {
                key: "annotate-redo",
                glyph: "\u{f01e}",
                target: AnnotateHover::Redo,
                enabled: can_redo,
                active: false,
                accent: palette.accent,
                msg: AnnotateMsg::Redo,
            },
            hover,
            palette,
            fonts,
        ))
        .child(divider(palette))
        .child(action_icon_btn(
            ActionBtnSpec {
                key: "annotate-clear-ws",
                glyph: "\u{f1f8}",
                target: AnnotateHover::ClearWs,
                enabled: has_ws_data,
                active: false,
                accent: palette.red,
                msg: AnnotateMsg::ClearWorkspace,
            },
            hover,
            palette,
            fonts,
        ))
        .child(clear_all_btn(hover, has_any_data, palette, fonts))
        .child(divider(palette))
        .child(action_icon_btn(
            ActionBtnSpec {
                key: "annotate-pin",
                glyph: "\u{f08d}",
                target: AnnotateHover::Pin,
                enabled: true,
                active: state.pinned_visible,
                accent: palette.blue,
                msg: AnnotateMsg::TogglePin,
            },
            hover,
            palette,
            fonts,
        ))
        .child(action_icon_btn(
            ActionBtnSpec {
                key: "annotate-close",
                glyph: "\u{f00d}",
                target: AnnotateHover::Close,
                enabled: true,
                active: false,
                accent: palette.red,
                msg: AnnotateMsg::Close,
            },
            hover,
            palette,
            fonts,
        ));

    let radii = sina_core::palette::current_edge_radii();
    // Absorb pointer/tablet/touch/scroll on toolbar background so clicks never draw underneath.
    let bar_card = row()
        .key("annotate-toolbar-card")
        .size((Length::Auto, px(TOOLBAR_HEIGHT)))
        .padding((px(0.0), px(8.0)))
        .gap(px(7.0))
        .align(Align::Center)
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .on_pointer_down(|_| None)
        .on_tablet(|_| None)
        .on_touch(|_| None)
        .on_scroll(|_| None)
        .child(ws_badge)
        .child(divider(palette))
        .child(tools_row)
        .child(divider(palette))
        .child(colors_row)
        .child(divider(palette))
        .child(sizes_row)
        .child(divider(palette))
        .child(actions_row);

    let slide_y = POPUP_TOP_MARGIN + (1.0 - ease) * -12.0;
    column()
        .key("annotate-hud")
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .opacity(ease)
        .position(
            Position::relative_to_parent(pct(50.0), pct(0.0)).with_offset(px(0.0), px(slide_y)),
        )
        .anchor(ElementAnchor::TopCenter)
        .child(bar_card)
        .maybe_child(hover_hint_text(state, hover, palette).map(|hint| {
            row()
                .key("annotate-hint-chip")
                .size(Size::auto())
                .padding((px(2.0), px(7.0)))
                .align(Align::Center)
                .fill(palette.crust)
                .border(px(1.0), palette.surface0)
                .corner_radius(px(radii.chip))
                .input_enabled(false)
                .child(
                    text(hint)
                        .font(fonts.ui.clone())
                        .font_size(px(9.5))
                        .color(palette.subtext1),
                )
        }))
        .into()
}

fn divider(palette: &ThemePalette) -> Element<AnnotateMsg> {
    container()
        .size((px(1.0), px(16.0)))
        .fill(palette.surface0)
        .into()
}

fn bind_button_inputs(
    btn: Container<AnnotateMsg>,
    target: AnnotateHover,
    msg: AnnotateMsg,
) -> Container<AnnotateMsg> {
    let tablet_msg = msg.clone();
    let touch_msg = msg.clone();
    btn.cursor(CursorShape::Pointer)
        .on_hover(AnnotateMsg::Hover(target))
        .on_leave(AnnotateMsg::Leave(target))
        .on_click(msg)
        .on_tablet(move |ev| match ev {
            TabletEvent::Tool(t) if t.kind == TabletToolEventKind::Down => Some(tablet_msg.clone()),
            _ => None,
        })
        .on_touch(move |ev| (ev.phase == TouchPhase::Down).then(|| touch_msg.clone()))
}

#[expect(
    clippy::too_many_arguments,
    reason = "toolbar button builder takes explicit state, theme, and glyph parameters"
)]
fn tool_btn(
    active_tool: AnnotateTool,
    hover: AnnotateHover,
    key: &'static str,
    glyph: &'static str,
    tool: AnnotateTool,
    accent: Color,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<AnnotateMsg> {
    let target = AnnotateHover::Tool(tool);
    let active = active_tool == tool;
    let hovered = hover == target;
    let bg = if active {
        palette.surface1
    } else if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if active || hovered {
        accent
    } else {
        palette.surface0
    };
    let fg = if active || hovered {
        accent
    } else {
        palette.subtext1
    };

    let radii = sina_core::palette::current_edge_radii();
    let btn = row()
        .key(key)
        .size((px(BTN_SIZE), px(BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .child(
            text(glyph)
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        );

    bind_button_inputs(btn, target, AnnotateMsg::SetTool(tool)).into()
}

fn color_swatch(
    state: &AnnotateState,
    hover: AnnotateHover,
    idx: usize,
    color: Color,
    palette: &ThemePalette,
) -> Element<AnnotateMsg> {
    let target = AnnotateHover::Color(idx);
    let active = state.color_idx == idx && state.tool != AnnotateTool::Eraser;
    let hovered = hover == target;
    let frame_border = if active {
        palette.text
    } else if hovered {
        palette.subtext1
    } else {
        palette.surface0
    };

    let radii = sina_core::palette::current_edge_radii();
    let btn = row()
        .key(("annotate-color", idx))
        .size((px(SWATCH_SIZE + 4.0), px(SWATCH_SIZE + 4.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(palette.mantle)
        .border(px(1.0), frame_border)
        .corner_radius(px(radii.chip))
        .child(
            container()
                .size((px(SWATCH_SIZE - 2.0), px(SWATCH_SIZE - 2.0)))
                .corner_radius(px((radii.chip - 1.0).max(0.0)))
                .fill(color),
        );

    bind_button_inputs(btn, target, AnnotateMsg::SetColor(idx)).into()
}

fn size_btn(
    state: &AnnotateState,
    hover: AnnotateHover,
    idx: usize,
    preset: f32,
    palette: &ThemePalette,
) -> Element<AnnotateMsg> {
    let target = AnnotateHover::Size(idx);
    let active = (state.brush_size - preset).abs() < 0.75;
    let hovered = hover == target;
    let dot_px = match idx {
        0 => 4.0_f32,
        1 => 7.0_f32,
        _ => 10.0_f32,
    };
    let bg = if active {
        palette.surface1
    } else if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if active || hovered {
        palette.accent
    } else {
        palette.surface0
    };
    let dot_col = if active || hovered {
        palette.accent
    } else {
        palette.subtext1
    };

    let radii = sina_core::palette::current_edge_radii();
    let btn = row()
        .key(("annotate-size", idx))
        .size((px(20.0), px(20.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .child(
            container()
                .size((px(dot_px), px(dot_px)))
                .corner_radius(px(dot_px * 0.5))
                .fill(dot_col),
        );

    bind_button_inputs(btn, target, AnnotateMsg::SetSize(preset)).into()
}

struct ActionBtnSpec {
    key: &'static str,
    glyph: &'static str,
    target: AnnotateHover,
    enabled: bool,
    active: bool,
    accent: Color,
    msg: AnnotateMsg,
}

fn action_icon_btn(
    spec: ActionBtnSpec,
    hover: AnnotateHover,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<AnnotateMsg> {
    let hovered = spec.enabled && hover == spec.target;
    let bg = if spec.active {
        palette.surface1
    } else if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if spec.active || hovered {
        spec.accent
    } else {
        palette.surface0
    };
    let fg = if !spec.enabled {
        palette.overlay0
    } else if spec.active || hovered {
        spec.accent
    } else {
        palette.subtext1
    };

    let radii = sina_core::palette::current_edge_radii();
    let btn = row()
        .key(spec.key)
        .size((px(BTN_SIZE), px(BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .child(
            text(spec.glyph)
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        );

    if spec.enabled {
        bind_button_inputs(btn, spec.target, spec.msg).into()
    } else {
        btn.on_pointer_down(|_| None)
            .on_tablet(|_| None)
            .on_touch(|_| None)
            .into()
    }
}

fn clear_all_btn(
    hover: AnnotateHover,
    enabled: bool,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<AnnotateMsg> {
    let target = AnnotateHover::ClearAll;
    let hovered = enabled && hover == target;
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border = if hovered {
        palette.red
    } else {
        palette.surface0
    };
    let fg = if !enabled {
        palette.overlay0
    } else if hovered {
        palette.red
    } else {
        palette.subtext1
    };

    let radii = sina_core::palette::current_edge_radii();
    let btn = row()
        .key("annotate-clear-all")
        .size((px(34.0), px(BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .child(
            text("All")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(fg),
        );

    if enabled {
        bind_button_inputs(btn, target, AnnotateMsg::ClearAll).into()
    } else {
        btn.on_pointer_down(|_| None)
            .on_tablet(|_| None)
            .on_touch(|_| None)
            .into()
    }
}

#[must_use]
fn hover_hint_text(
    state: &AnnotateState,
    hover: AnnotateHover,
    palette: &ThemePalette,
) -> Option<String> {
    match hover {
        AnnotateHover::Tool(AnnotateTool::Pen) => Some(String::from("Pen (P)")),
        AnnotateHover::Tool(AnnotateTool::Highlighter) => Some(String::from("Highlighter (H)")),
        AnnotateHover::Tool(AnnotateTool::Eraser) => Some(String::from("Eraser (E · Right-Drag)")),
        AnnotateHover::Color(idx) => {
            let swatches = annotate_palette(palette);
            let name = swatches[idx % ANNOTATE_PALETTE_LEN].1;
            Some(format!("{name} ({})", idx + 1))
        }
        AnnotateHover::Size(idx) => {
            let px_val = SIZE_PRESETS[idx % SIZE_PRESETS.len()].round() as u16;
            Some(format!("Size {px_val}px ([ / ] · Scroll)"))
        }
        AnnotateHover::Undo => Some(String::from("Undo (Ctrl+Z)")),
        AnnotateHover::Redo => Some(String::from("Redo (Ctrl+Y)")),
        AnnotateHover::ClearWs => Some(String::from("Clear Workspace (C)")),
        AnnotateHover::ClearAll => {
            let total = state.total_stroke_count();
            Some(format!("Clear All Workspaces · {total} strokes (Shift+C)"))
        }
        AnnotateHover::Pin => Some(if state.pinned_visible {
            String::from("Pinned Visible (K)")
        } else {
            String::from("Keep Visible After Exit (K)")
        }),
        AnnotateHover::Close => Some(String::from("Exit & Keep Saved (Esc)")),
        AnnotateHover::None => None,
    }
}
