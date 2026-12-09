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

pub fn build_screenshot_surface(state: &State) -> Option<Surface<Msg>> {
    let snapshot = state.screenshot.snapshot?;
    let w = state.screenshot.viewport_w.max(320.0);
    let h = state.screenshot.viewport_h.max(240.0);
    let selection = state.screenshot.active_selection_rect();
    let mode = state.screenshot.mode;

    let bg_img = Image::new(snapshot)
        .key("screenshot-bg")
        .size((w.logical_px(), h.logical_px()))
        .fit(ImageFit::Fill)
        .filter(ImageFilter::Nearest)
        .input_enabled(false);

    let mut stage = stack()
        .key("screenshot-stage")
        .size(Size::fill())
        .cursor(if mode == ScreenshotMode::Window {
            CursorShape::Pointer
        } else {
            CursorShape::Crosshair
        })
        .on_pointer_down(|ev| Some(Msg::ScreenshotPointerDown(ev)))
        .on_pointer_up(|ev| Some(Msg::ScreenshotPointerUp(ev)))
        .child(bg_img);

    // Only subscribe to pointer motion when dragging an Area selection or snapping Windows,
    // avoiding unnecessary full view syncs while hovering the crosshair before drag starts.
    if mode == ScreenshotMode::Window || state.screenshot.drag_start.is_some() {
        stage = stage.on_pointer_move(|ev| Some(Msg::ScreenshotPointerMove(ev)));
    }

    // Dim everything outside the active selection rect using axis-aligned Container bands so
    // WayWi uses partial dirty rects and fast-path fills instead of re-rasterizing a fullscreen Canvas.
    let dim = CRUST.with_opacity(0.46);
    match selection {
        Some((rx, ry, rw, rh)) => {
            let rx = rx.clamp(0.0, w);
            let ry = ry.clamp(0.0, h);
            let rw = rw.clamp(0.0, (w - rx).max(0.0));
            let rh = rh.clamp(0.0, (h - ry).max(0.0));

            if ry > 0.0 {
                stage = stage.child(
                    Container::new()
                        .key("screenshot-scrim-top")
                        .position(Position::absolute(0.logical_px(), 0.logical_px()))
                        .size((w.logical_px(), ry.logical_px()))
                        .fill(dim)
                        .input_enabled(false),
                );
            }
            let bottom_y = ry + rh;
            if bottom_y < h {
                stage = stage.child(
                    Container::new()
                        .key("screenshot-scrim-bottom")
                        .position(Position::absolute(0.logical_px(), bottom_y.logical_px()))
                        .size((w.logical_px(), (h - bottom_y).logical_px()))
                        .fill(dim)
                        .input_enabled(false),
                );
            }
            if rx > 0.0 && rh > 0.0 {
                stage = stage.child(
                    Container::new()
                        .key("screenshot-scrim-left")
                        .position(Position::absolute(0.logical_px(), ry.logical_px()))
                        .size((rx.logical_px(), rh.logical_px()))
                        .fill(dim)
                        .input_enabled(false),
                );
            }
            let right_x = rx + rw;
            if right_x < w && rh > 0.0 {
                stage = stage.child(
                    Container::new()
                        .key("screenshot-scrim-right")
                        .position(Position::absolute(right_x.logical_px(), ry.logical_px()))
                        .size(((w - right_x).logical_px(), rh.logical_px()))
                        .fill(dim)
                        .input_enabled(false),
                );
            }
            let accent = match mode {
                ScreenshotMode::Area => MAUVE,
                ScreenshotMode::Window => BLUE,
                ScreenshotMode::Full => GREEN,
            };
            stage = stage.child(
                Container::new()
                    .key("screenshot-sel-outline")
                    .position(Position::absolute(rx.logical_px(), ry.logical_px()))
                    .size((rw.logical_px(), rh.logical_px()))
                    .border(1.5.logical_px(), accent)
                    .input_enabled(false),
            );
        }
        None => {
            stage = stage.child(
                Container::new()
                    .key("screenshot-scrim-full")
                    .size(Size::fill())
                    .fill(dim)
                    .input_enabled(false),
            );
        }
    }

    // Live dimension / window badge anchored near the selection rectangle.
    if let Some((rx, ry, rw, rh)) = selection {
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
        let badge = row()
            .key("screenshot-sel-badge")
            .position(Position::absolute(badge_x.logical_px(), badge_y.logical_px()))
            .size(Size::auto())
            .padding((2.logical_px(), 6.logical_px()))
            .align(Align::Center)
            .fill(CRUST.with_opacity(0.92))
            .border(1.logical_px(), SURFACE1)
            .input_enabled(false)
            .child(
                Text::new(badge_text)
                    .font(font_ui_semibold())
                    .font_size(9.5.logical_px())
                    .color(MAUVE),
            );
        stage = stage.child(badge);
    }

    let root = stack()
        .key("screenshot-root")
        .size(Size::fill())
        .child(stage)
        .child(build_screenshot_toolbar(state, w));

    let surface = Surface::floating("screen-screenshot", Output::Primary)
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
            (viewport_w * 0.5).logical_px(),
            POPUP_TOP_MARGIN.logical_px(),
        ))
        .anchor(ElementAnchor::TopCenter)
        .size((Length::Auto, TOOLBAR_H.logical_px()))
        .padding((0.logical_px(), 8.logical_px()))
        .gap(5.logical_px())
        .align(Align::Center)
        .fill(CRUST.with_opacity(0.95))
        .border(1.logical_px(), SURFACE1)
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
        .size((Length::Auto, BTN_H.logical_px()))
        .padding((0.logical_px(), 7.logical_px()))
        .gap(5.logical_px())
        .align(Align::Center)
        .fill(bg)
        .border(1.logical_px(), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(Msg::ScreenshotSetMode(mode))
        .child(
            Text::new(mode.icon())
                .font(font_ui())
                .font_size(10.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .child(
            Text::new(mode.label())
                .font(font_ui_semibold())
                .font_size(9.5.logical_px())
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
        .size((Length::Auto, BTN_H.logical_px()))
        .padding((0.logical_px(), 7.logical_px()))
        .gap(4.logical_px())
        .align(Align::Center)
        .fill(bg)
        .border(1.logical_px(), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click)
        .child(
            Text::new(icon)
                .font(font_ui())
                .font_size(10.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .child(
            Text::new(label)
                .font(font_ui_semibold())
                .font_size(9.5.logical_px())
                .color(fg),
        )
        .into()
}

fn close_btn(hovered: bool) -> Element<Msg> {
    row()
        .key("ss-close")
        .size((BTN_H.logical_px(), BTN_H.logical_px()))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if hovered { SURFACE0 } else { MANTLE })
        .border(1.logical_px(), if hovered { RED } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::ScreenshotClose))
        .on_leave(Msg::Leave(HoverTarget::ScreenshotClose))
        .on_click(Msg::CloseScreenshot)
        .child(
            Text::new("\u{f00d}")
                .font(font_ui())
                .font_size(10.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered { RED } else { SUBTEXT1 }),
        )
        .into()
}

fn divider() -> Element<Msg> {
    Container::new()
        .size((1.logical_px(), 14.logical_px()))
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
pub fn build_screenshot_preview_surface(state: &State) -> Option<Surface<Msg>> {
    let preview = state.screenshot.preview.as_ref()?;
    let ease = preview.anim.progress();
    if ease <= 0.01 {
        return None;
    }

    let slide_y = (1.0 - ease) * 18.0;
    let has_file = preview.saved_path.is_some();

    let thumb_box = stack()
        .key("ss-preview-thumb")
        .size((PREVIEW_THUMB_W.logical_px(), PREVIEW_THUMB_H.logical_px()))
        .fill(MANTLE)
        .border(1.logical_px(), SURFACE0)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_click(Msg::ScreenshotPreviewOpen)
        .child(
            Image::new(preview.thumb)
                .size(Size::fill())
                .fit(ImageFit::Contain),
        )
        .child(
            row()
                .position(Position::absolute(4.logical_px(), 4.logical_px()))
                .size(Size::auto())
                .padding((1.logical_px(), 5.logical_px()))
                .gap(4.logical_px())
                .align(Align::Center)
                .fill(CRUST.with_opacity(0.88))
                .border(1.logical_px(), SURFACE1)
                .input_enabled(false)
                .child(
                    Text::new(format!("{}×{}", preview.width_px, preview.height_px))
                        .font(font_ui_semibold())
                        .font_size(8.5.logical_px())
                        .color(MAUVE),
                )
                .child(
                    Text::new(if preview.copied && has_file {
                        "saved · copied"
                    } else if has_file {
                        "saved"
                    } else {
                        "copied"
                    })
                    .font(font_ui())
                    .font_size(8.logical_px())
                    .color(GREEN),
                ),
        );

    let mut actions = row()
        .size((PREVIEW_THUMB_W.logical_px(), PREVIEW_ACTION_H.logical_px()))
        .gap(4.logical_px())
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
        ));

    if has_file {
        actions = actions
            .child(preview_action_btn(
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
            ));
    }

    actions = actions.child(preview_action_btn(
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
        .position(Position::absolute(0.logical_px(), slide_y.logical_px()))
        .size((PREVIEW_W.logical_px(), PREVIEW_FULL_H.logical_px()))
        .padding(8.logical_px())
        .gap(8.logical_px())
        .align(Align::Center)
        .fill(CRUST.with_opacity(0.96))
        .border(1.logical_px(), SURFACE1)
        .opacity(ease)
        .on_hover(Msg::ScreenshotPreviewHover(true))
        .on_leave(Msg::ScreenshotPreviewHover(false))
        .child(thumb_box)
        .child(actions);

    let surface = Surface::floating("screen-screenshot-preview", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::BOTTOM | Anchor::LEFT)
        .margin(Edges::new(
            0.logical_px(),
            0.logical_px(),
            16.logical_px(),
            16.logical_px(),
        ))
        .size((PREVIEW_W.logical_px(), (PREVIEW_FULL_H + 18.0).logical_px()))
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
        .border(1.logical_px(), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click);

    if let Some(text) = label {
        base.size((Length::Auto, PREVIEW_ACTION_H.logical_px()))
            .padding((0.logical_px(), 7.logical_px()))
            .gap(5.logical_px())
            .child(
                Text::new(icon)
                    .font(font_ui())
                    .font_size(10.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .child(
                Text::new(text)
                    .font(font_ui_semibold())
                    .font_size(9.5.logical_px())
                    .color(if hovered { accent } else { TEXT }),
            )
            .into()
    } else {
        base.size((PREVIEW_ACTION_H.logical_px(), PREVIEW_ACTION_H.logical_px()))
            .child(
                Text::new(icon)
                    .font(font_ui())
                    .font_size(10.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .into()
    }
}
