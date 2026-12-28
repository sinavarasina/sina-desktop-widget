//! Fullscreen native Screenshot overlay (`Layer::Overlay`) supporting Area drag selection,
//! Hyprland Window snapping, and Full-screen capture with Copy (`image/png`) & Save toggles,
//! plus the Android-style floating post-capture preview card.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::prelude::*;

use crate::ScreenshotMsg;
use crate::state::{ScreenshotHover, ScreenshotMode, ScreenshotState};

const TOOLBAR_H: f32 = 34.0;
const BTN_H: f32 = 24.0;

pub(crate) fn build_screenshot_surface(
    state: &ScreenshotState,
    hover: ScreenshotHover,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<ScreenshotMsg>> {
    let snapshot = state.snapshot?;
    let palette = env.palette;
    let fonts = env.fonts;
    let w = state.viewport_w.max(320.0);
    let h = state.viewport_h.max(240.0);
    let selection = state.active_selection_rect();
    let mode = state.mode;

    let bg_img = image(snapshot)
        .key("screenshot-bg")
        .size((px(w), px(h)))
        .fit(ImageFit::Fill)
        .filter(ImageFilter::Nearest)
        .input_enabled(false);

    let dim = palette.crust.with_opacity(0.46);
    let stage = stack()
        .key("screenshot-stage")
        .size(Size::fill())
        .cursor(if mode == ScreenshotMode::Window {
            CursorShape::Pointer
        } else {
            CursorShape::Crosshair
        })
        .on_pointer_down(|ev| Some(ScreenshotMsg::PointerDown(ev)))
        .on_pointer_up(|ev| Some(ScreenshotMsg::PointerUp(ev)))
        // Only subscribe to pointer motion when dragging an Area selection or snapping Windows,
        // avoiding unnecessary full view syncs while hovering the crosshair before drag starts.
        .when(
            mode == ScreenshotMode::Window || state.drag_start.is_some(),
            |s| s.on_pointer_move(|ev| Some(ScreenshotMsg::PointerMove(ev))),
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
                    ScreenshotMode::Area => palette.accent,
                    ScreenshotMode::Window => palette.blue,
                    ScreenshotMode::Full => palette.green,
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
                        .border(px(2.0), accent)
                        .border_dash(Dash::new([px(8.0), px(5.0)]))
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
                && let Some(win) = state.hovered_window()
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
            let radii = sina_core::palette::current_edge_radii();
            s.child(
                row()
                    .key("screenshot-sel-badge")
                    .position(Position::absolute(px(badge_x), px(badge_y)))
                    .size(Size::auto())
                    .padding((px(2.0), px(6.0)))
                    .align(Align::Center)
                    .fill(palette.crust.with_opacity(0.92))
                    .border(px(1.0), palette.surface1)
                    .corner_radius(px(radii.chip))
                    .input_enabled(false)
                    .child(
                        text(badge_text)
                            .font(fonts.ui_semibold_tabular.clone())
                            .font_size(px(9.5))
                            .color(palette.accent)
                            .shadow(sina_ui::popup_shell::text_readability_shadow()),
                    ),
            )
        });

    let root = stack()
        .key("screenshot-root")
        .size(Size::fill())
        .child(stage)
        .child(build_screenshot_toolbar(state, hover, w, palette, fonts));

    let surface = LayerSurface::floating("screen-screenshot", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(palette.crust)
        .on_close(ScreenshotMsg::Close)
        .on_key(|ev| Some(ScreenshotMsg::Key(ev)))
        .child(root);

    Some(surface)
}

fn build_screenshot_toolbar(
    state: &ScreenshotState,
    hover: ScreenshotHover,
    viewport_w: f32,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ScreenshotMsg> {
    let mode = state.mode;
    let radii = sina_core::palette::current_edge_radii();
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
        .fill(palette.crust.with_opacity(0.95))
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .on_pointer_down(|_| None)
        .child(mode_pill(
            ScreenshotMode::Area,
            mode == ScreenshotMode::Area,
            hover == ScreenshotHover::ModeBtn(ScreenshotMode::Area),
            palette,
            fonts,
        ))
        .child(mode_pill(
            ScreenshotMode::Window,
            mode == ScreenshotMode::Window,
            hover == ScreenshotHover::ModeBtn(ScreenshotMode::Window),
            palette,
            fonts,
        ))
        .child(mode_pill(
            ScreenshotMode::Full,
            mode == ScreenshotMode::Full,
            hover == ScreenshotHover::ModeBtn(ScreenshotMode::Full),
            palette,
            fonts,
        ))
        .child(divider(palette))
        .child(toggle_pill(
            TogglePillSpec {
                key: "ss-copy",
                icon: "\u{f0c5}",
                label: "Copy",
                active: state.copy_to_clipboard,
                accent: palette.green,
                target: ScreenshotHover::CopyToggle,
                on_click: ScreenshotMsg::ToggleCopy,
            },
            hover,
            palette,
            fonts,
        ))
        .child(toggle_pill(
            TogglePillSpec {
                key: "ss-save",
                icon: "\u{f0c7}",
                label: "Save",
                active: state.save_to_file,
                accent: palette.blue,
                target: ScreenshotHover::SaveToggle,
                on_click: ScreenshotMsg::ToggleSave,
            },
            hover,
            palette,
            fonts,
        ))
        .child(divider(palette))
        .child(close_btn(hover == ScreenshotHover::Close, palette, fonts))
        .into()
}

fn mode_pill(
    mode: ScreenshotMode,
    active: bool,
    hovered: bool,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ScreenshotMsg> {
    let target = ScreenshotHover::ModeBtn(mode);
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
        palette.surface1
    };
    let fg = if active || hovered {
        palette.accent
    } else {
        palette.text
    };

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key(("ss-mode", mode as u8))
        .size((Length::Auto, px(BTN_H)))
        .padding((px(0.0), px(7.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(ScreenshotMsg::Hover(target))
        .on_leave(ScreenshotMsg::Leave(target))
        .on_click(ScreenshotMsg::SetMode(mode))
        .child(
            text(mode.icon())
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .child(
            text(mode.label())
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(fg),
        )
        .into()
}

struct TogglePillSpec {
    key: &'static str,
    icon: &'static str,
    label: &'static str,
    active: bool,
    accent: Color,
    target: ScreenshotHover,
    on_click: ScreenshotMsg,
}

fn toggle_pill(
    spec: TogglePillSpec,
    hover: ScreenshotHover,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ScreenshotMsg> {
    let hovered = hover == spec.target;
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
        palette.surface1
    };
    let fg = if spec.active {
        spec.accent
    } else if hovered {
        palette.text
    } else {
        palette.subtext1
    };

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key(spec.key)
        .size((Length::Auto, px(BTN_H)))
        .padding((px(0.0), px(7.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(ScreenshotMsg::Hover(spec.target))
        .on_leave(ScreenshotMsg::Leave(spec.target))
        .on_click(spec.on_click)
        .child(
            text(spec.icon)
                .font(fonts.ui.clone())
                .font_size(px(10.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .child(
            text(spec.label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(fg),
        )
        .into()
}

fn close_btn(hovered: bool, palette: &ThemePalette, fonts: &ThemeFonts) -> Element<ScreenshotMsg> {
    let radii = sina_core::palette::current_edge_radii();
    row()
        .key("ss-close")
        .size((px(BTN_H), px(BTN_H)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if hovered {
            palette.surface0
        } else {
            palette.mantle
        })
        .border(
            px(1.0),
            if hovered {
                palette.red
            } else {
                palette.surface1
            },
        )
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(ScreenshotMsg::Hover(ScreenshotHover::Close))
        .on_leave(ScreenshotMsg::Leave(ScreenshotHover::Close))
        .on_click(ScreenshotMsg::Close)
        .child(
            text("\u{f00d}")
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if hovered {
                    palette.red
                } else {
                    palette.subtext1
                }),
        )
        .into()
}

fn divider(palette: &ThemePalette) -> Element<ScreenshotMsg> {
    container()
        .size((px(1.0), px(14.0)))
        .fill(palette.surface1)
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
pub(crate) fn build_screenshot_preview_surface(
    state: &ScreenshotState,
    hover: ScreenshotHover,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<ScreenshotMsg>> {
    let preview = state.preview.as_ref()?;
    let ease = preview.anim.progress();
    if ease <= 0.01 {
        return None;
    }

    let palette = env.palette;
    let fonts = env.fonts;
    let slide_y = (1.0 - ease) * 18.0;
    let has_file = preview.saved_path.is_some();

    let radii = sina_core::palette::current_edge_radii();
    let thumb_box = stack()
        .key("ss-preview-thumb")
        .size((px(PREVIEW_THUMB_W), px(PREVIEW_THUMB_H)))
        .fill(palette.mantle)
        .border(px(1.0), palette.surface0)
        .corner_radius(px(radii.panel))
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_click(ScreenshotMsg::PreviewOpen)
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
                .fill(palette.crust.with_opacity(0.88))
                .border(px(1.0), palette.surface1)
                .corner_radius(px(radii.chip))
                .input_enabled(false)
                .child(
                    text(format!("{}×{}", preview.width_px, preview.height_px))
                        .font(fonts.ui_semibold_tabular.clone())
                        .font_size(px(8.5))
                        .color(palette.accent)
                        .shadow(sina_ui::popup_shell::text_readability_shadow()),
                )
                .child(
                    text(if preview.copied && has_file {
                        "saved · copied"
                    } else if has_file {
                        "saved"
                    } else {
                        "copied"
                    })
                    .font(fonts.ui.clone())
                    .font_size(px(8.0))
                    .color(palette.green),
                ),
        );

    let actions = row()
        .size((px(PREVIEW_THUMB_W), px(PREVIEW_ACTION_H)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(preview_action_btn(
            PreviewActionSpec {
                key: "ss-prev-open",
                icon: "\u{f08e}",
                label: Some("Open"),
                accent: palette.accent,
                target: ScreenshotHover::PreviewOpen,
                on_click: ScreenshotMsg::PreviewOpen,
            },
            hover,
            palette,
            fonts,
        ))
        .child(preview_action_btn(
            PreviewActionSpec {
                key: "ss-prev-copy",
                icon: "\u{f0c5}",
                label: None,
                accent: palette.green,
                target: ScreenshotHover::PreviewCopy,
                on_click: ScreenshotMsg::PreviewCopy,
            },
            hover,
            palette,
            fonts,
        ))
        .when(has_file, |r| {
            r.child(preview_action_btn(
                PreviewActionSpec {
                    key: "ss-prev-folder",
                    icon: "\u{f07b}",
                    label: None,
                    accent: palette.blue,
                    target: ScreenshotHover::PreviewFolder,
                    on_click: ScreenshotMsg::PreviewFolder,
                },
                hover,
                palette,
                fonts,
            ))
            .child(preview_action_btn(
                PreviewActionSpec {
                    key: "ss-prev-del",
                    icon: "\u{f1f8}",
                    label: None,
                    accent: palette.red,
                    target: ScreenshotHover::PreviewDelete,
                    on_click: ScreenshotMsg::PreviewDelete,
                },
                hover,
                palette,
                fonts,
            ))
        })
        .child(preview_action_btn(
            PreviewActionSpec {
                key: "ss-prev-close",
                icon: "\u{f00d}",
                label: None,
                accent: palette.red,
                target: ScreenshotHover::PreviewClose,
                on_click: ScreenshotMsg::PreviewDismiss,
            },
            hover,
            palette,
            fonts,
        ));

    let radii = sina_core::palette::current_edge_radii();
    let shadow_pad_x = 16.0_f32;
    let shadow_pad_top = 10.0_f32;
    let shadow_pad_bottom = 22.0_f32;
    let card = column()
        .key("ss-preview-card")
        .position(Position::absolute(
            px(shadow_pad_x),
            px(shadow_pad_top + slide_y),
        ))
        .size((px(PREVIEW_W), px(PREVIEW_FULL_H)))
        .padding(px(8.0))
        .gap(px(8.0))
        .align(Align::Center)
        .fill(palette.crust.with_opacity(0.96))
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .opacity(ease)
        .on_hover(ScreenshotMsg::PreviewHover(true))
        .on_leave(ScreenshotMsg::PreviewHover(false))
        .child(thumb_box)
        .child(actions);

    let surface = LayerSurface::floating("screen-screenshot-preview", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::BOTTOM | Anchor::LEFT)
        .margin(Edges::new(px(0.0), px(0.0), px(0.0), px(0.0)))
        .size((
            px(PREVIEW_W + shadow_pad_x * 2.0),
            px(PREVIEW_FULL_H + 18.0 + shadow_pad_top + shadow_pad_bottom),
        ))
        .input_mode(InputMode::Selective)
        .keyboard_interactivity(KeyboardInteractivity::None)
        .background(Color::TRANSPARENT)
        .on_close(ScreenshotMsg::PreviewDismiss)
        .child(card);

    Some(surface)
}

struct PreviewActionSpec {
    key: &'static str,
    icon: &'static str,
    label: Option<&'static str>,
    accent: Color,
    target: ScreenshotHover,
    on_click: ScreenshotMsg,
}

fn preview_action_btn(
    spec: PreviewActionSpec,
    hover: ScreenshotHover,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ScreenshotMsg> {
    let hovered = hover == spec.target;
    let fg = if hovered {
        spec.accent
    } else {
        palette.subtext1
    };
    let border = if hovered {
        spec.accent
    } else {
        palette.surface1
    };
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };

    let radii = sina_core::palette::current_edge_radii();
    let base = row()
        .key(spec.key)
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(ScreenshotMsg::Hover(spec.target))
        .on_leave(ScreenshotMsg::Leave(spec.target))
        .on_click(spec.on_click);

    if let Some(label_text) = spec.label {
        base.size((Length::Auto, px(PREVIEW_ACTION_H)))
            .padding((px(0.0), px(7.0)))
            .gap(px(5.0))
            .child(
                text(spec.icon)
                    .font(fonts.ui.clone())
                    .font_size(px(10.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .child(
                text(label_text)
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(9.5))
                    .color(if hovered { spec.accent } else { palette.text }),
            )
            .into()
    } else {
        base.size((px(PREVIEW_ACTION_H), px(PREVIEW_ACTION_H)))
            .child(
                text(spec.icon)
                    .font(fonts.ui.clone())
                    .font_size(px(10.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .into()
    }
}
