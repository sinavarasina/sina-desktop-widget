//! Fullscreen native Color Picker overlay (`Layer::Overlay`) with an `11x11` pixel loupe,
//! live `#rrggbb` / `rgb(r, g, b)` readout, and Wayland clipboard copy.

use std::sync::Arc;

use waywi::prelude::*;

use crate::app::state::{Msg, State};
use crate::theme::{
    CRUST, MANTLE, MAUVE, OVERLAY0, PEACH, SUBTEXT0, SURFACE0, SURFACE1, TEXT, font_ui,
    font_ui_semibold,
};

const LOUPE_GRID: i32 = 11;
const LOUPE_HALF: i32 = LOUPE_GRID / 2;
const LOUPE_CELL_PX: f32 = 10.0;
const LOUPE_CANVAS_PX: f32 = (LOUPE_GRID as f32) * LOUPE_CELL_PX;
const CARD_W: f32 = 152.0;
const CARD_H: f32 = LOUPE_CANVAS_PX + 66.0;
const CURSOR_OFFSET: f32 = 20.0;

pub fn build_color_picker_surface(state: &State) -> Option<LayerSurface<Msg>> {
    let snapshot = state.color_picker.snapshot?;
    let frame = state.color_picker.frame.clone()?;
    let w = state.color_picker.viewport_w.max(320.0);
    let h = state.color_picker.viewport_h.max(240.0);
    let (cx, cy) = state.color_picker.cursor_pos;
    let sampled = state.color_picker.sampled_rgba();
    let sample_col = Color::rgba(sampled[0], sampled[1], sampled[2], 255);
    let formatted = state.color_picker.formatted_current();
    let fmt_label = state.color_picker.format.label();

    let (pix_x, pix_y) = state.color_picker.logical_to_pixel(cx, cy).unwrap_or((0, 0));

    // Auto-flip loupe card so it never clips off the right or bottom edge.
    let card_x = if cx + CURSOR_OFFSET + CARD_W <= w - 8.0 {
        cx + CURSOR_OFFSET
    } else {
        (cx - CURSOR_OFFSET - CARD_W).max(8.0)
    };
    let card_y = if cy + CURSOR_OFFSET + CARD_H <= h - 8.0 {
        cy + CURSOR_OFFSET
    } else {
        (cy - CURSOR_OFFSET - CARD_H).max(8.0)
    };

    let loupe = build_loupe_canvas(frame, pix_x, pix_y);

    let swatch = container()
        .size((px(18.0), px(18.0)))
        .fill(sample_col)
        .border(px(1.0), SURFACE1);

    let readout = column()
        .size(Size::auto())
        .gap(px(1.0))
        .align(Align::Start)
        .child(
            text(formatted)
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(TEXT),
        )
        .child(
            text(format!("{fmt_label} · {pix_x},{pix_y}"))
                .font(font_ui())
                .font_size(px(8.5))
                .color(SUBTEXT0),
        );

    let info_row = row()
        .size((px(CARD_W - 16.0), px(22.0)))
        .gap(px(7.0))
        .align(Align::Center)
        .child(swatch)
        .child(readout);

    let hint = text("LMB copy · RMB fmt · Esc")
        .font(font_ui())
        .font_size(px(8.0))
        .color(OVERLAY0);

    let loupe_card = column()
        .key("colorpicker-loupe-card")
        .position(Position::absolute(px(card_x), px(card_y)))
        .size((px(CARD_W), px(CARD_H)))
        .padding(px(8.0))
        .gap(px(6.0))
        .align(Align::Center)
        .fill(CRUST.with_opacity(0.95))
        .border(px(1.0), PEACH)
        .input_enabled(false)
        .child(loupe)
        .child(info_row)
        .child(hint);

    let bg_img = image(snapshot)
        .key("colorpicker-bg")
        .size((px(w), px(h)))
        .fit(ImageFit::Fill)
        .filter(ImageFilter::Nearest)
        .input_enabled(false);

    let stage = stack()
        .key("colorpicker-stage")
        .size(Size::fill())
        .cursor(CursorShape::Crosshair)
        .on_pointer_move(|ev| Some(Msg::ColorPickerPointerMove(ev)))
        .on_pointer_down(|ev| Some(Msg::ColorPickerPointerDown(ev)))
        .on_scroll(|sc| Some(Msg::ColorPickerScroll(sc)))
        .child(bg_img)
        .child(loupe_card);

    let surface = LayerSurface::floating("screen-colorpicker", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(MANTLE)
        .on_close(Msg::CloseColorPicker)
        .on_key(|ev| Some(Msg::ColorPickerKey(ev)))
        .child(stage);

    Some(surface)
}

fn build_loupe_canvas(frame: Arc<ScreencopyFrame>, cx: u32, cy: u32) -> Element<Msg> {
    let canvas = canvas(
        Size::new(px(LOUPE_CANVAS_PX), px(LOUPE_CANVAS_PX)),
        move |p| {
            p.clear(CRUST);
            let fw = frame.width as i64;
            let fh = frame.height as i64;
            for dy in -LOUPE_HALF..=LOUPE_HALF {
                for dx in -LOUPE_HALF..=LOUPE_HALF {
                    let sx = (cx as i64 + dx as i64).clamp(0, (fw - 1).max(0)) as u32;
                    let sy = (cy as i64 + dy as i64).clamp(0, (fh - 1).max(0)) as u32;
                    let [r, g, b, _] = frame.pixel_rgba(sx, sy).unwrap_or([30, 30, 46, 255]);
                    let gx = ((dx + LOUPE_HALF) as f32) * LOUPE_CELL_PX;
                    let gy = ((dy + LOUPE_HALF) as f32) * LOUPE_CELL_PX;
                    p.fill_rect(
                        Bounds::new(
                            px(gx),
                            px(gy),
                            px(LOUPE_CELL_PX),
                            px(LOUPE_CELL_PX),
                        ),
                        Color::rgba(r, g, b, 255),
                    );
                }
            }
            // Subtle pixel grid hairlines.
            let grid_col = SURFACE0.with_opacity(0.35);
            for i in 1..LOUPE_GRID {
                let pos = (i as f32) * LOUPE_CELL_PX;
                p.fill_rect(
                    Bounds::new(
                        px(pos),
                        px(0.0),
                        px(0.5),
                        px(LOUPE_CANVAS_PX),
                    ),
                    grid_col,
                );
                p.fill_rect(
                    Bounds::new(
                        px(0.0),
                        px(pos),
                        px(LOUPE_CANVAS_PX),
                        px(0.5),
                    ),
                    grid_col,
                );
            }
            // Crisp center pixel reticle (dark outer + mauve inner).
            let mid = (LOUPE_HALF as f32) * LOUPE_CELL_PX;
            p.stroke_rect(
                Bounds::new(
                    px(mid - 1.0),
                    px(mid - 1.0),
                    px(LOUPE_CELL_PX + 2.0),
                    px(LOUPE_CELL_PX + 2.0),
                ),
                px(1.0),
                CRUST,
            );
            p.stroke_rect(
                Bounds::new(
                    px(mid),
                    px(mid),
                    px(LOUPE_CELL_PX),
                    px(LOUPE_CELL_PX),
                ),
                px(1.2),
                MAUVE,
            );
        },
    )
    .key("colorpicker-loupe-grid")
    .cache_key(("cp-loupe", cx, cy))
    .input_enabled(false);

    row()
        .size((
            px(LOUPE_CANVAS_PX + 2.0),
            px(LOUPE_CANVAS_PX + 2.0),
        ))
        .padding(px(1.0))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .child(canvas)
        .into()
}
