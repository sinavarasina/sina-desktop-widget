//! Fullscreen native Color Picker overlay (`Layer::Overlay`) with an `11x11` pixel loupe,
//! live `#rrggbb` / `rgb(r, g, b)` readout, and Wayland clipboard copy.

use std::sync::Arc;

use sina_core::palette::ThemePalette;
use sina_core::widget::HostEnv;
use waywi::prelude::*;

use crate::ColorPickerMsg;
use crate::state::{ColorPickerState, straight_pixel_rgba};

const LOUPE_GRID: i32 = 11;
const LOUPE_HALF: i32 = LOUPE_GRID / 2;
const LOUPE_CELL_PX: f32 = 10.0;
const LOUPE_CANVAS_PX: f32 = (LOUPE_GRID as f32) * LOUPE_CELL_PX;
const CARD_W: f32 = 152.0;
const CARD_H: f32 = LOUPE_CANVAS_PX + 66.0;
const CURSOR_OFFSET: f32 = 20.0;

pub(crate) fn build_color_picker_surface(
    state: &ColorPickerState,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<ColorPickerMsg>> {
    let snapshot = state.snapshot?;
    let frame = state.frame.as_ref().map(Arc::clone)?;
    let palette = env.palette;
    let fonts = env.fonts;
    let w = state.viewport_w.max(320.0);
    let h = state.viewport_h.max(240.0);
    let (cx, cy) = state.cursor_pos;
    let sampled = state.sampled_rgba();
    let sample_col = Color::rgba(sampled[0], sampled[1], sampled[2], 255);
    let formatted = state.formatted_current();
    let fmt_label = state.format.label();

    let (pix_x, pix_y) = state.logical_to_pixel(cx, cy).unwrap_or((0, 0));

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

    let loupe = build_loupe_canvas(frame, state.capture_seq, pix_x, pix_y, palette);

    let radii = env.radii();
    let swatch = container()
        .size((px(18.0), px(18.0)))
        .fill(sample_col)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.chip));

    let readout = column()
        .size(Size::auto())
        .gap(px(1.0))
        .align(Align::Start)
        .child(
            text(formatted)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(palette.text),
        )
        .child(
            text(format!("{fmt_label} · {pix_x},{pix_y}"))
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(palette.subtext0),
        );

    let info_row = row()
        .size((px(CARD_W - 16.0), px(22.0)))
        .gap(px(7.0))
        .align(Align::Center)
        .child(swatch)
        .child(readout);

    let hint = text("LMB copy · RMB fmt · Esc")
        .font(fonts.ui.clone())
        .font_size(px(8.0))
        .color(palette.overlay0);

    let loupe_card = column()
        .key("colorpicker-loupe-card")
        .position(Position::absolute(px(card_x), px(card_y)))
        .size((px(CARD_W), px(CARD_H)))
        .padding(px(8.0))
        .gap(px(6.0))
        .align(Align::Center)
        .fill(palette.crust.with_opacity(0.95))
        .border(px(1.0), palette.peach)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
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
        .on_pointer_move(|ev| Some(ColorPickerMsg::PointerMove(ev)))
        .on_pointer_down(|ev| Some(ColorPickerMsg::PointerDown(ev)))
        .on_scroll(|sc| Some(ColorPickerMsg::Scroll(sc)))
        .child(bg_img)
        .child(loupe_card);

    let surface = LayerSurface::floating("screen-colorpicker", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(palette.mantle)
        .on_close(ColorPickerMsg::Close)
        .on_key(|ev| Some(ColorPickerMsg::Key(ev)))
        .child(stage);

    Some(surface)
}

fn build_loupe_canvas(
    frame: Arc<ScreencopyFrame>,
    capture_seq: u64,
    cx: u32,
    cy: u32,
    palette: &ThemePalette,
) -> Element<ColorPickerMsg> {
    let crust = palette.crust;
    let surface0 = palette.surface0;
    let accent = palette.accent;
    let palette_key = palette.cache_key_u8();

    let loupe_canvas = canvas(
        Size::new(px(LOUPE_CANVAS_PX), px(LOUPE_CANVAS_PX)),
        move |p| {
            p.clear(crust);
            let fw = i64::from(frame.width);
            let fh = i64::from(frame.height);
            let max_x = (fw - 1).max(0);
            let max_y = (fh - 1).max(0);
            for dy in -LOUPE_HALF..=LOUPE_HALF {
                for dx in -LOUPE_HALF..=LOUPE_HALF {
                    let sx = (i64::from(cx) + i64::from(dx)).clamp(0, max_x) as u32;
                    let sy = (i64::from(cy) + i64::from(dy)).clamp(0, max_y) as u32;
                    let [r, g, b, _] =
                        straight_pixel_rgba(&frame, sx, sy).unwrap_or([30, 30, 46, 255]);
                    let gx = ((dx + LOUPE_HALF) as f32) * LOUPE_CELL_PX;
                    let gy = ((dy + LOUPE_HALF) as f32) * LOUPE_CELL_PX;
                    p.fill_rect(
                        Bounds::new(px(gx), px(gy), px(LOUPE_CELL_PX), px(LOUPE_CELL_PX)),
                        Color::rgba(r, g, b, 255),
                    );
                }
            }
            // Subtle pixel grid hairlines.
            let grid_col = surface0.with_opacity(0.35);
            for i in 1..LOUPE_GRID {
                let pos = (i as f32) * LOUPE_CELL_PX;
                p.fill_rect(
                    Bounds::new(px(pos), px(0.0), px(0.5), px(LOUPE_CANVAS_PX)),
                    grid_col,
                );
                p.fill_rect(
                    Bounds::new(px(0.0), px(pos), px(LOUPE_CANVAS_PX), px(0.5)),
                    grid_col,
                );
            }
            // Crisp center pixel reticle (dark outer + accent inner).
            let mid = (LOUPE_HALF as f32) * LOUPE_CELL_PX;
            p.stroke_rect(
                Bounds::new(
                    px(mid - 1.0),
                    px(mid - 1.0),
                    px(LOUPE_CELL_PX + 2.0),
                    px(LOUPE_CELL_PX + 2.0),
                ),
                px(1.0),
                crust,
            );
            p.stroke_rect(
                Bounds::new(px(mid), px(mid), px(LOUPE_CELL_PX), px(LOUPE_CELL_PX)),
                px(1.2),
                accent,
            );
        },
    )
    .key("colorpicker-loupe-grid")
    .cache_key(("cp-loupe", capture_seq, cx, cy, palette_key))
    .input_enabled(false);

    let radii = sina_core::palette::current_edge_radii();
    row()
        .size((px(LOUPE_CANVAS_PX + 2.0), px(LOUPE_CANVAS_PX + 2.0)))
        .padding(px(1.0))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.panel))
        .clip(radii.is_rounded())
        .child(loupe_canvas)
        .into()
}
