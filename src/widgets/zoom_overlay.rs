//! Fullscreen animated Screen Magnifier overlay (`Layer::Overlay`) supporting:
//! - **Snapshot mode**: WayWi `screencopy` frozen frame with zero-copy GPU/CPU transforms,
//!   deadzone follow, scroll zoom, drag pan, and bottom HUD.
//! - **Live mode**: Click-through (`InputMode::Selective`) compact bottom HUD pill while
//!   Hyprland's native compositor zoom (`cursor:zoom_factor`) runs live at 60–144Hz.

use waywi::prelude::*;

use crate::app::state::{HoverTarget, Msg, State};
use crate::app::zoom::ZoomMode;
use crate::theme::{
    CRUST, GREEN, MANTLE, MAUVE, OVERLAY0, PEACH, RED, SUBTEXT1, SURFACE0, SURFACE1, TEXT,
    font_ui, font_ui_semibold,
};

const HUD_HEIGHT: f32 = 32.0;
const HUD_BOTTOM_MARGIN: f32 = 16.0;
const HUD_BTN_SIZE: f32 = 22.0;

pub fn build_zoom_surface(state: &State) -> Option<LayerSurface<Msg>> {
    let w = state.zoom.viewport_w.max(320.0);
    let h = state.zoom.viewport_h.max(240.0);
    let active = state.zoom.is_active();
    let is_live = state.zoom.mode == ZoomMode::Live;

    if is_live {
        // Live Hyprland compositor zoom: mount ONLY the click-through bottom HUD pill so all
        // desktop windows remain 100% live and interactive underneath.
        let root = stack()
            .key("zoom-live-root")
            .size(Size::fill())
            .child_if(state.zoom.hud_progress > 0.02, || {
                build_zoom_hud(state, w, h, true)
            });

        let surface = LayerSurface::floating("screen-zoom", Output::Primary)
            .layer(Layer::Overlay)
            .ignore_exclusive_zone()
            .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
            .size(state.viewport_size())
            .input_mode(InputMode::Selective)
            .keyboard_interactivity(KeyboardInteractivity::None)
            .background(Color::TRANSPARENT)
            .on_close(Msg::CloseZoom)
            .child(root);
        return Some(surface);
    }

    let snapshot = state.zoom.snapshot?;
    let zoomed_image = image(snapshot)
        .key("zoom-snapshot-image")
        .size((px(w), px(h)))
        .fit(ImageFit::Fill)
        .filter(state.zoom.image_filter())
        .transform(state.zoom.image_transform())
        .input_enabled(false);

    let stage = stack()
        .key("zoom-stage")
        .size(Size::fill())
        .clip(true)
        .child(zoomed_image)
        .when(active, |s| {
            let cursor = if state.zoom.drag_last.is_some() {
                CursorShape::Grabbing
            } else {
                CursorShape::Grab
            };
            s.cursor(cursor)
                .on_pointer_down(|ev| Some(Msg::ZoomPointerDown(ev)))
                .on_pointer_move(|ev| Some(Msg::ZoomPointerMove(ev)))
                .on_pointer_up(|_| Some(Msg::ZoomPointerUp))
                .on_scroll(|sc| Some(Msg::ZoomScroll(sc)))
        });

    let root = stack()
        .key("zoom-root")
        .size(Size::fill())
        .child(stage)
        .child_if(state.zoom.hud_progress > 0.02, || {
            build_zoom_hud(state, w, h, false)
        });

    let surface = LayerSurface::floating("screen-zoom", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(if active {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        })
        .background(CRUST)
        .on_close(Msg::CloseZoom)
        .when(active, |s| s.on_key(|ev| Some(Msg::ZoomKey(ev))))
        .child(root);

    Some(surface)
}

fn build_zoom_hud(state: &State, viewport_w: f32, viewport_h: f32, is_live: bool) -> Element<Msg> {
    let ease = state.zoom.hud_progress.clamp(0.0, 1.0);
    let slide = (1.0 - ease) * 14.0;
    let y = (viewport_h - HUD_HEIGHT - HUD_BOTTOM_MARGIN + slide).max(8.0);

    let zoom_label = format!("{:.1}x", state.zoom.zoom);
    let filter_active = state.zoom.crisp_pixels;

    row()
        .key("zoom-hud-bar")
        .position(Position::absolute(px(viewport_w * 0.5), px(y)))
        .anchor(ElementAnchor::TopCenter)
        .size((Length::Auto, px(HUD_HEIGHT)))
        .padding((px(0.0), px(8.0)))
        .gap(px(5.0))
        .align(Align::Center)
        .fill(CRUST.with_opacity(0.92))
        .border(px(1.0), SURFACE1)
        .opacity(ease)
        .on_hover(Msg::ZoomHudHover(true))
        .on_leave(Msg::ZoomHudHover(false))
        .on_pointer_down(|_| None)
        .on_scroll(|sc| Some(Msg::ZoomScroll(sc)))
        .when(is_live, |bar| {
            bar.child(
                text("\u{f111}")
                    .font(font_ui())
                    .font_size(px(7.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(GREEN),
            )
            .child(
                text("LIVE")
                    .font(font_ui_semibold())
                    .font_size(px(9.0))
                    .color(GREEN),
            )
        })
        .child(
            text(zoom_label)
                .font(font_ui_semibold())
                .font_size(px(10.5))
                .color(MAUVE),
        )
        .child(hud_divider())
        .child(hud_icon_btn(
            "zoom-hud-minus",
            "\u{f010}",
            false,
            state.hovered == HoverTarget::ZoomHudMinus,
            MAUVE,
            HoverTarget::ZoomHudMinus,
            Msg::ZoomStep(-1),
        ))
        .child(hud_icon_btn(
            "zoom-hud-plus",
            "\u{f00e}",
            false,
            state.hovered == HoverTarget::ZoomHudPlus,
            MAUVE,
            HoverTarget::ZoomHudPlus,
            Msg::ZoomStep(1),
        ))
        .child(hud_divider())
        .child(hud_icon_btn(
            "zoom-hud-live",
            if is_live { "\u{f2dc}" } else { "\u{f03d}" },
            is_live,
            state.hovered == HoverTarget::ZoomHudLive,
            GREEN,
            HoverTarget::ZoomHudLive,
            Msg::ZoomToggleLive,
        ))
        .child(hud_icon_btn(
            "zoom-hud-filter",
            "\u{f00a}",
            filter_active,
            state.hovered == HoverTarget::ZoomHudFilter,
            PEACH,
            HoverTarget::ZoomHudFilter,
            Msg::ZoomToggleFilter,
        ))
        .child(hud_icon_btn(
            "zoom-hud-reset",
            "\u{f05b}",
            false,
            state.hovered == HoverTarget::ZoomHudReset,
            MAUVE,
            HoverTarget::ZoomHudReset,
            Msg::ZoomReset,
        ))
        .child_if(!is_live, || {
            hud_icon_btn(
                "zoom-hud-recapture",
                "\u{f021}",
                false,
                state.hovered == HoverTarget::ZoomHudRecapture,
                MAUVE,
                HoverTarget::ZoomHudRecapture,
                Msg::ZoomRecapture,
            )
        })
        .child(hud_divider())
        .child(
            text(if filter_active { "px" } else { "aa" })
                .font(font_ui())
                .font_size(px(9.0))
                .color(if filter_active { PEACH } else { OVERLAY0 }),
        )
        .child(hud_icon_btn(
            "zoom-hud-close",
            "\u{f00d}",
            false,
            state.hovered == HoverTarget::ZoomHudClose,
            RED,
            HoverTarget::ZoomHudClose,
            Msg::CloseZoom,
        ))
        .into()
}

fn hud_divider() -> Element<Msg> {
    container()
        .size((px(1.0), px(14.0)))
        .fill(SURFACE1)
        .into()
}

fn hud_icon_btn(
    key: &'static str,
    icon: &'static str,
    active: bool,
    hovered: bool,
    accent: Color,
    hover_target: HoverTarget,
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
    let fg = if active || hovered { accent } else { SUBTEXT1 };

    row()
        .key(key)
        .size((px(HUD_BTN_SIZE), px(HUD_BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(hover_target))
        .on_leave(Msg::Leave(hover_target))
        .on_click(on_click)
        .child(
            text(icon)
                .font(font_ui())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if active || hovered { fg } else { TEXT }),
        )
        .into()
}
