//! Fullscreen native Screenshot overlay (`Layer::Overlay`) supporting Area drag selection,
//! Hyprland Window snapping, and Full-screen capture with Copy (`image/png`) & Save toggles.

use waywi::prelude::*;

use crate::app::screenshot::ScreenshotMode;
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BLUE, CRUST, GREEN, MANTLE, MAUVE, POPUP_TOP_MARGIN, RED, SUBTEXT1, SURFACE0, SURFACE1, TEXT,
    font_ui, font_ui_semibold,
};

const TOOLBAR_H: f32 = 34.0;
const BTN_H: f32 = 24.0;

pub fn build_screenshot_surface(state: &State) -> Option<LayerSurface<Msg>> {
    let snapshot = state.screenshot.snapshot?;
    let w = state.screenshot.viewport_w.max(320.0);
    let h = state.screenshot.viewport_h.max(240.0);
    let selection = state.screenshot.active_selection_rect();
    let mode = state.screenshot.mode;

    let bg_img = image(snapshot)
        .key("screenshot-bg")
        .size((px(w), px(h)))
        .fit(ImageFit::Fill)
        .filter(ImageFilter::Nearest)
        .input_enabled(false);

    let dim = CRUST.with_opacity(0.46);
    let stage = stack()
        .key("screenshot-stage")
        .size(Size::fill())
        .cursor(if mode == ScreenshotMode::Window {
            CursorShape::Pointer
        } else {
            CursorShape::Crosshair
        })
        .on_pointer_down(|ev| Some(Msg::ScreenshotPointerDown(ev)))
        .on_pointer_up(|ev| Some(Msg::ScreenshotPointerUp(ev)))
        // Only subscribe to pointer motion when dragging an Area selection or snapping Windows,
        // avoiding unnecessary full view syncs while hovering the crosshair before drag starts.
        .when(
            mode == ScreenshotMode::Window || state.screenshot.drag_start.is_some(),
            |s| s.on_pointer_move(|ev| Some(Msg::ScreenshotPointerMove(ev))),
        )
        .child(bg_img)
        // Dim everything outside the active selection rect using axis-aligned Container bands so
        // WayWi uses partial dirty rects and fast-path fills instead of re-rasterizing a fullscreen Canvas.
        .apply(|s| match selection {
            Some((rx, ry, rw, rh)) => {
                let rx = rx.clamp(0.0, w);
                let ry = ry.clamp(0.0, h);
                let rw = rw.clamp(0.0, (w - rx).max(0.0));
                let rh = rh.clamp(0.0, (h - ry).max(0.0));
                let bottom_y = ry + rh;
                let right_x = rx + rw;
                let accent = match mode {
                    ScreenshotMode::Area => MAUVE,
                    ScreenshotMode::Window => BLUE,
                    ScreenshotMode::Full => GREEN,
                };
                s.child_if(ry > 0.0, || {
                    container()
                        .key("screenshot-scrim-top")
                        .position(Position::absolute(px(0.0), px(0.0)))
                        .size((px(w), px(ry)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child_if(bottom_y < h, || {
                    container()
                        .key("screenshot-scrim-bottom")
                        .position(Position::absolute(px(0.0), px(bottom_y)))
                        .size((px(w), px(h - bottom_y)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child_if(rx > 0.0 && rh > 0.0, || {
                    container()
                        .key("screenshot-scrim-left")
                        .position(Position::absolute(px(0.0), px(ry)))
                        .size((px(rx), px(rh)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child_if(right_x < w && rh > 0.0, || {
                    container()
                        .key("screenshot-scrim-right")
                        .position(Position::absolute(px(right_x), px(ry)))
                        .size((px(w - right_x), px(rh)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child(
                    container()
                        .key("screenshot-sel-outline")
                        .position(Position::absolute(px(rx), px(ry)))
                        .size((px(rw), px(rh)))
                        .border(px(1.5), accent)
                        .input_enabled(false),
                )
            }
            None => s.child(
                container()
                    .key("screenshot-scrim-full")
                    .size(Size::fill())
                    .fill(dim)
                    .input_enabled(false),
            ),
        })
        // Live dimension / window badge anchored near the selection rectangle.
        .when_some(selection, |s, (rx, ry, rw, rh)| {
            let badge_text = if mode == ScreenshotMode::Window
                && let Some(win) = state.screenshot.hovered_window()
            {
                let name = if !win.class.is_empty() {
                    win.class.as_str()
                } else {
                    win.title.as_str()
                };
                format!("{name} · {}×{}", rw.round() as u32, rh.round() as u32)
            } else {
                format!("{}×{}", rw.round() as u32, rh.round() as u32)
            };
            let badge_y = if ry >= 26.0 {
                ry - 22.0
            } else {
                (ry + 6.0).min(h - 24.0)
            };
            let badge_x = rx.clamp(6.0, (w - 160.0).max(6.0));
            s.child(
                row()
                    .key("screenshot-sel-badge")
                    .position(Position::absolute(px(badge_x), px(badge_y)))
                    .size(Size::auto())
                    .padding((px(2.0), px(6.0)))
                    .align(Align::Center)
                    .fill(CRUST.with_opacity(0.92))
                    .border(px(1.0), SURFACE1)
                    .input_enabled(false)
                    .child(
                        text(badge_text)
                            .font(font_ui_semibold())
                            .font_size(px(9.5))
                            .color(MAUVE),
                    ),
            )
        });

    let root = stack()
        .key("screenshot-root")
        .size(Size::fill())
        .child(stage)
        .child(build_screenshot_toolbar(state, w));

    let surface = LayerSurface::floating("screen-screenshot", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(CRUST)
        .on_close(Msg::CloseScreenshot)
        .on_key(|ev| Some(Msg::ScreenshotKey(ev)))
        .child(root);

    Some(surface)
}

fn build_screenshot_toolbar(state: &State, viewport_w: f32) -> Element<Msg> {
    let mode = state.screenshot.mode;
    row()
        .key("screenshot-toolbar")
        .position(Position::absolute(
            px(viewport_w * 0.5),
            px(POPUP_TOP_MARGIN),
        ))
        .anchor(ElementAnchor::TopCenter)
        .size((Length::Auto, px(TOOLBAR_H)))
        .padding((px(0.0), px(8.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .fill(CRUST.with_opacity(0.95))
        .border(px(1.0), SURFACE1)
        .on_pointer_down(|_| None)
        .child(mode_pill(
            ScreenshotMode::Area,
            mode == ScreenshotMode::Area,
            state.hovered == HoverTarget::ScreenshotModeBtn(ScreenshotMode::Area),
        ))
        .child(mode_pill(
            ScreenshotMode::Window,
            mode == ScreenshotMode::Window,
            state.hovered == HoverTarget::ScreenshotModeBtn(ScreenshotMode::Window),
        ))
        .child(mode_pill(
            ScreenshotMode::Full,
            mode == ScreenshotMode::Full,
            state.hovered == HoverTarget::ScreenshotModeBtn(ScreenshotMode::Full),
        ))
        .child(divider())
        .child(toggle_pill(
            "ss-copy",
            "\u{f0c5}",
            "Copy",
            state.screenshot.copy_to_clipboard,
            state.hovered == HoverTarget::ScreenshotCopyToggle,
            GREEN,
            HoverTarget::ScreenshotCopyToggle,
            Msg::ScreenshotToggleCopy,
        ))
        .child(toggle_pill(
            "ss-save",
            "\u{f0c7}",
            "Save",
            state.screenshot.save_to_file,
            state.hovered == HoverTarget::ScreenshotSaveToggle,
            BLUE,
            HoverTarget::ScreenshotSaveToggle,
            Msg::ScreenshotToggleSave,
        ))
        .child(divider())
        .child(close_btn(state.hovered == HoverTarget::ScreenshotClose))
        .into()
}

fn mode_pill(mode: ScreenshotMode, active: bool, hovered: bool) -> Element<Msg> {
    let target = HoverTarget::ScreenshotModeBtn(mode);
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border = if active || hovered { MAUVE } else { SURFACE1 };
    let fg = if active || hovered { MAUVE } else { TEXT };

    row()
        .key(("ss-mode", mode as u8))
        .size((Length::Auto, px(BTN_H)))
        .padding((px(0.0), px(7.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .fill(bg)
        .border(px(1.0), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(Msg::ScreenshotSetMode(mode))
        .child(
            text(mode.icon())
                .font(font_ui())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .child(
            text(mode.label())
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(fg),
        )
        .into()
}

#[allow(clippy::too_many_arguments)]
fn toggle_pill(
    key: &'static str,
    icon: &'static str,
    label: &'static str,
    active: bool,
    hovered: bool,
    accent: Color,
    target: HoverTarget,
    on_click: Msg,
) -> Element<Msg> {
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border = if active || hovered { accent } else { SURFACE1 };
    let fg = if active {
        accent
    } else if hovered {
        TEXT
    } else {
        SUBTEXT1
    };

    row()
        .key(key)
        .size((Length::Auto, px(BTN_H)))
        .padding((px(0.0), px(7.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .fill(bg)
        .border(px(1.0), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click)
        .child(
            text(icon)
                .font(font_ui())
                .font_size(px(10.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .child(
            text(label)
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(fg),
        )
        .into()
}

fn close_btn(hovered: bool) -> Element<Msg> {
    row()
        .key("ss-close")
        .size((px(BTN_H), px(BTN_H)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if hovered { SURFACE0 } else { MANTLE })
        .border(px(1.0), if hovered { RED } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::ScreenshotClose))
        .on_leave(Msg::Leave(HoverTarget::ScreenshotClose))
        .on_click(Msg::CloseScreenshot)
        .child(
            text("\u{f00d}")
                .font(font_ui())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered { RED } else { SUBTEXT1 }),
        )
        .into()
}

fn divider() -> Element<Msg> {
    container()
        .size((px(1.0), px(14.0)))
        .fill(SURFACE1)
        .into()
}

// ============================================================================
// Android-style floating post-capture preview card
// ============================================================================

const PREVIEW_W: f32 = 196.0;
const PREVIEW_THUMB_W: f32 = 180.0;
const PREVIEW_THUMB_H: f32 = 102.0;
const PREVIEW_ACTION_H: f32 = 24.0;
const PREVIEW_FULL_H: f32 = 152.0;

/// Builds the transient bottom-left Android-style screenshot preview toast with Open, Copy,
/// Folder, Delete, and Dismiss actions (non-focus-stealing, click-through outside the card).
pub fn build_screenshot_preview_surface(state: &State) -> Option<LayerSurface<Msg>> {
    let preview = state.screenshot.preview.as_ref()?;
    let ease = preview.anim.progress();
    if ease <= 0.01 {
        return None;
    }

    let slide_y = (1.0 - ease) * 18.0;
    let has_file = preview.saved_path.is_some();

    let thumb_box = stack()
        .key("ss-preview-thumb")
        .size((px(PREVIEW_THUMB_W), px(PREVIEW_THUMB_H)))
        .fill(MANTLE)
        .border(px(1.0), SURFACE0)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_click(Msg::ScreenshotPreviewOpen)
        .child(
            image(preview.thumb)
                .size(Size::fill())
                .fit(ImageFit::Contain),
        )
        .child(
            row()
                .position(Position::absolute(px(4.0), px(4.0)))
                .size(Size::auto())
                .padding((px(1.0), px(5.0)))
                .gap(px(4.0))
                .align(Align::Center)
                .fill(CRUST.with_opacity(0.88))
                .border(px(1.0), SURFACE1)
                .input_enabled(false)
                .child(
                    text(format!("{}×{}", preview.width_px, preview.height_px))
                        .font(font_ui_semibold())
                        .font_size(px(8.5))
                        .color(MAUVE),
                )
                .child(
                    text(if preview.copied && has_file {
                        "saved · copied"
                    } else if has_file {
                        "saved"
                    } else {
                        "copied"
                    })
                    .font(font_ui())
                    .font_size(px(8.0))
                    .color(GREEN),
                ),
        );

    let actions = row()
        .size((px(PREVIEW_THUMB_W), px(PREVIEW_ACTION_H)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(preview_action_btn(
            "ss-prev-open",
            "\u{f08e}",
            Some("Open"),
            state.hovered == HoverTarget::ScreenshotPreviewOpen,
            MAUVE,
            HoverTarget::ScreenshotPreviewOpen,
            Msg::ScreenshotPreviewOpen,
        ))
        .child(preview_action_btn(
            "ss-prev-copy",
            "\u{f0c5}",
            None,
            state.hovered == HoverTarget::ScreenshotPreviewCopy,
            GREEN,
            HoverTarget::ScreenshotPreviewCopy,
            Msg::ScreenshotPreviewCopy,
        ))
        .when(has_file, |r| {
            r.child(preview_action_btn(
                "ss-prev-folder",
                "\u{f07b}",
                None,
                state.hovered == HoverTarget::ScreenshotPreviewFolder,
                BLUE,
                HoverTarget::ScreenshotPreviewFolder,
                Msg::ScreenshotPreviewFolder,
            ))
            .child(preview_action_btn(
                "ss-prev-del",
                "\u{f1f8}",
                None,
                state.hovered == HoverTarget::ScreenshotPreviewDelete,
                RED,
                HoverTarget::ScreenshotPreviewDelete,
                Msg::ScreenshotPreviewDelete,
            ))
        })
        .child(preview_action_btn(
            "ss-prev-close",
            "\u{f00d}",
            None,
            state.hovered == HoverTarget::ScreenshotPreviewClose,
            RED,
            HoverTarget::ScreenshotPreviewClose,
            Msg::ScreenshotPreviewDismiss,
        ));

    let card = column()
        .key("ss-preview-card")
        .position(Position::absolute(px(0.0), px(slide_y)))
        .size((px(PREVIEW_W), px(PREVIEW_FULL_H)))
        .padding(px(8.0))
        .gap(px(8.0))
        .align(Align::Center)
        .fill(CRUST.with_opacity(0.96))
        .border(px(1.0), SURFACE1)
        .opacity(ease)
        .on_hover(Msg::ScreenshotPreviewHover(true))
        .on_leave(Msg::ScreenshotPreviewHover(false))
        .child(thumb_box)
        .child(actions);

    let surface = LayerSurface::floating("screen-screenshot-preview", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::BOTTOM | Anchor::LEFT)
        .margin(Edges::new(
            px(0.0),
            px(0.0),
            px(16.0),
            px(16.0),
        ))
        .size((px(PREVIEW_W), px(PREVIEW_FULL_H + 18.0)))
        .input_mode(InputMode::Selective)
        .keyboard_interactivity(KeyboardInteractivity::None)
        .background(Color::TRANSPARENT)
        .on_close(Msg::ScreenshotPreviewDismiss)
        .child(card);

    Some(surface)
}

fn preview_action_btn(
    key: &'static str,
    icon: &'static str,
    label: Option<&'static str>,
    hovered: bool,
    accent: Color,
    target: HoverTarget,
    on_click: Msg,
) -> Element<Msg> {
    let fg = if hovered { accent } else { SUBTEXT1 };
    let border = if hovered { accent } else { SURFACE1 };
    let bg = if hovered { SURFACE0 } else { MANTLE };

    let base = row()
        .key(key)
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click);

    if let Some(label_text) = label {
        base.size((Length::Auto, px(PREVIEW_ACTION_H)))
            .padding((px(0.0), px(7.0)))
            .gap(px(5.0))
            .child(
                text(icon)
                    .font(font_ui())
                    .font_size(px(10.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .child(
                text(label_text)
                    .font(font_ui_semibold())
                    .font_size(px(9.5))
                    .color(if hovered { accent } else { TEXT }),
            )
            .into()
    } else {
        base.size((px(PREVIEW_ACTION_H), px(PREVIEW_ACTION_H)))
            .child(
                text(icon)
                    .font(font_ui())
                    .font_size(px(10.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .into()
    }
}
