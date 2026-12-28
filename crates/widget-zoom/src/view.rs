//! Fullscreen animated Screen Magnifier overlay (`Layer::Overlay`) supporting:
//! - **Snapshot mode**: WayWi `screencopy` frozen frame with zero-copy GPU/CPU transforms,
//!   deadzone follow, scroll zoom, drag pan, and bottom HUD.
//! - **Live mode**: Click-through (`InputMode::Selective`) compact bottom HUD pill while
//!   Hyprland's native compositor zoom (`cursor:zoom_factor`) runs live at 60-144Hz.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use waywi::prelude::*;

use crate::ZoomMsg;
use crate::state::{ZoomHudHover, ZoomMode, ZoomState};

const HUD_HEIGHT: f32 = 32.0;
const HUD_BOTTOM_MARGIN: f32 = 16.0;
const HUD_BTN_SIZE: f32 = 22.0;

pub(crate) fn build_zoom_surface(
    state: &ZoomState,
    hover: ZoomHudHover,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<ZoomMsg>> {
    let w = state.viewport_w.max(320.0);
    let h = state.viewport_h.max(240.0);
    let active = state.is_active();
    let is_live = state.mode == ZoomMode::Live;

    if is_live {
        // Live Hyprland compositor zoom: mount ONLY the click-through bottom HUD pill so all
        // desktop windows remain 100% live and interactive underneath.
        let root = stack()
            .key("zoom-live-root")
            .size(Size::fill())
            .child_if(state.hud_progress > 0.02, || {
                build_zoom_hud(state, hover, w, h, true, env.palette, env.fonts)
            });

        let surface = LayerSurface::floating("screen-zoom", Output::Primary)
            .layer(Layer::Overlay)
            .ignore_exclusive_zone()
            .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
            .size(env.viewport.surface_size())
            .input_mode(InputMode::Selective)
            .keyboard_interactivity(KeyboardInteractivity::None)
            .background(Color::TRANSPARENT)
            .on_close(ZoomMsg::Close)
            .child(root);
        return Some(surface);
    }

    let snapshot = state.snapshot?;
    let zoomed_image = image(snapshot)
        .key("zoom-snapshot-image")
        .size((px(w), px(h)))
        .fit(ImageFit::Fill)
        .filter(state.image_filter())
        .transform(state.image_transform())
        .input_enabled(false);

    let stage = stack()
        .key("zoom-stage")
        .size(Size::fill())
        .clip(true)
        .child(zoomed_image)
        .when(active, |s| {
            let cursor = if state.drag_last.is_some() {
                CursorShape::Grabbing
            } else {
                CursorShape::Grab
            };
            s.cursor(cursor)
                .on_pointer_down(|ev| Some(ZoomMsg::PointerDown(ev)))
                .on_pointer_move(|ev| Some(ZoomMsg::PointerMove(ev)))
                .on_pointer_up(|_| Some(ZoomMsg::PointerUp))
                .on_scroll(|sc| Some(ZoomMsg::Scroll(sc)))
        });

    let root = stack()
        .key("zoom-root")
        .size(Size::fill())
        .child(stage)
        .child_if(state.hud_progress > 0.02, || {
            build_zoom_hud(state, hover, w, h, false, env.palette, env.fonts)
        });

    let surface = LayerSurface::floating("screen-zoom", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(if active {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        })
        .background(env.palette.crust)
        .on_close(ZoomMsg::Close)
        .when(active, |s| s.on_key(|ev| Some(ZoomMsg::Key(ev))))
        .child(root);

    Some(surface)
}

fn build_zoom_hud(
    state: &ZoomState,
    hover: ZoomHudHover,
    viewport_w: f32,
    viewport_h: f32,
    is_live: bool,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ZoomMsg> {
    let ease = state.hud_progress.clamp(0.0, 1.0);
    let slide = (1.0 - ease) * 14.0;
    let y = (viewport_h - HUD_HEIGHT - HUD_BOTTOM_MARGIN + slide).max(8.0);

    let zoom_label = format!("{:.1}x", state.zoom);
    let filter_active = state.crisp_pixels;

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key("zoom-hud-bar")
        .position(Position::absolute(px(viewport_w * 0.5), px(y)))
        .anchor(ElementAnchor::TopCenter)
        .size((Length::Auto, px(HUD_HEIGHT)))
        .padding((px(0.0), px(8.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .fill(palette.crust.with_opacity(0.92))
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .opacity(ease)
        .on_hover(ZoomMsg::HudHover(true))
        .on_leave(ZoomMsg::HudHover(false))
        .on_pointer_down(|_| None)
        .on_scroll(|sc| Some(ZoomMsg::Scroll(sc)))
        .when(is_live, |bar| {
            bar.child(
                text("\u{f111}")
                    .font(fonts.ui.clone())
                    .font_size(px(7.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(palette.green),
            )
            .child(
                text("LIVE")
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(9.0))
                    .color(palette.green)
                    .shadow(sina_ui::popup_shell::text_readability_shadow()),
            )
        })
        .child(
            text(zoom_label)
                .font(fonts.ui_semibold_tabular.clone())
                .font_size(px(10.5))
                .color(palette.accent)
                .shadow(sina_ui::popup_shell::text_readability_shadow()),
        )
        .child(hud_divider(palette))
        .child(hud_icon_btn(
            HudBtnSpec {
                key: "zoom-hud-minus",
                icon: "\u{f010}",
                active: false,
                accent: palette.accent,
                target: ZoomHudHover::Minus,
                on_click: ZoomMsg::Step(-1),
            },
            hover,
            palette,
            fonts,
        ))
        .child(hud_icon_btn(
            HudBtnSpec {
                key: "zoom-hud-plus",
                icon: "\u{f00e}",
                active: false,
                accent: palette.accent,
                target: ZoomHudHover::Plus,
                on_click: ZoomMsg::Step(1),
            },
            hover,
            palette,
            fonts,
        ))
        .child(hud_divider(palette))
        .child(hud_icon_btn(
            HudBtnSpec {
                key: "zoom-hud-live",
                icon: if is_live { "\u{f2dc}" } else { "\u{f03d}" },
                active: is_live,
                accent: palette.green,
                target: ZoomHudHover::Live,
                on_click: ZoomMsg::ToggleLive,
            },
            hover,
            palette,
            fonts,
        ))
        .child(hud_icon_btn(
            HudBtnSpec {
                key: "zoom-hud-filter",
                icon: "\u{f00a}",
                active: filter_active,
                accent: palette.peach,
                target: ZoomHudHover::Filter,
                on_click: ZoomMsg::ToggleFilter,
            },
            hover,
            palette,
            fonts,
        ))
        .child(hud_icon_btn(
            HudBtnSpec {
                key: "zoom-hud-reset",
                icon: "\u{f05b}",
                active: false,
                accent: palette.accent,
                target: ZoomHudHover::Reset,
                on_click: ZoomMsg::Reset,
            },
            hover,
            palette,
            fonts,
        ))
        .child_if(!is_live, || {
            hud_icon_btn(
                HudBtnSpec {
                    key: "zoom-hud-recapture",
                    icon: "\u{f021}",
                    active: false,
                    accent: palette.accent,
                    target: ZoomHudHover::Recapture,
                    on_click: ZoomMsg::Recapture,
                },
                hover,
                palette,
                fonts,
            )
        })
        .child(hud_divider(palette))
        .child(
            text(if filter_active { "px" } else { "aa" })
                .font(fonts.ui.clone())
                .font_size(px(9.0))
                .color(if filter_active {
                    palette.peach
                } else {
                    palette.overlay0
                }),
        )
        .child(hud_icon_btn(
            HudBtnSpec {
                key: "zoom-hud-close",
                icon: "\u{f00d}",
                active: false,
                accent: palette.red,
                target: ZoomHudHover::Close,
                on_click: ZoomMsg::Close,
            },
            hover,
            palette,
            fonts,
        ))
        .into()
}

fn hud_divider(palette: &ThemePalette) -> Element<ZoomMsg> {
    container()
        .size((px(1.0), px(14.0)))
        .fill(palette.surface1)
        .into()
}

struct HudBtnSpec {
    key: &'static str,
    icon: &'static str,
    active: bool,
    accent: Color,
    target: ZoomHudHover,
    on_click: ZoomMsg,
}

fn hud_icon_btn(
    spec: HudBtnSpec,
    hover: ZoomHudHover,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ZoomMsg> {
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
    let fg = if spec.active || hovered {
        spec.accent
    } else {
        palette.text
    };

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key(spec.key)
        .size((px(HUD_BTN_SIZE), px(HUD_BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(ZoomMsg::Hover(spec.target))
        .on_leave(ZoomMsg::Leave(spec.target))
        .on_click(spec.on_click)
        .child(
            text(spec.icon)
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .into()
}
