//! Top-level bar surface composition and module submodules.

pub mod clock;
pub mod drawer;
pub mod left;
pub mod mpris;
pub mod right;
pub mod status_pill;
pub mod tray;
pub mod visualizer;

use waywi::prelude::*;

use crate::app::state::{Msg, State};
use crate::theme::BAR_HEIGHT;
use crate::widgets::annotate_overlay::build_annotate_surface;
use crate::widgets::bluetooth_popup::build_bluetooth_popup_surface;
use crate::widgets::calendar::build_calendar_tooltip_surface;
use crate::widgets::clipboard_popup::build_clipboard_popup_surface;
use crate::widgets::color_picker_overlay::build_color_picker_surface;
use crate::widgets::desktop_sprite::build_desktop_sprite_surface;
use crate::widgets::disk_popup::build_disk_popup_surface;
use crate::widgets::drun_bar::build_drun_surface;
use crate::widgets::force_kill_dialog::build_force_kill_dialog_surface;
use crate::widgets::mixer_popup::build_mixer_popup_surface;
use crate::widgets::mpris_popup::build_mpris_popup_surface;
use crate::widgets::notification_center::build_notification_center_surface;
use crate::widgets::polkit_dialog::build_polkit_dialog_surface;
use crate::widgets::quick_menu::build_quick_menu_surface;
use crate::widgets::screenshot_overlay::{
    build_screenshot_preview_surface, build_screenshot_surface,
};
use crate::widgets::telemetry_popup::build_telemetry_popup_surface;
use crate::widgets::tooltip::build_tooltip_surface;
use crate::widgets::tray_menu::build_tray_menu_surface;
use crate::widgets::wallpaper::build_wallpaper_surface;
use crate::widgets::wifi_popup::build_wifi_popup_surface;
use crate::widgets::zoom_overlay::build_zoom_surface;

pub fn build_surfaces(state: &State) -> Surfaces<Msg> {
    let bar_memo_dep = (
        state.bar_view_epoch,
        state.bar_width.to_bits(),
        state.caffeine_active,
    );
    let active_ws = state.active_workspace_key();

    Surfaces::new()
        .when_some(
            state.config.wallpaper.enabled.then_some(state.wallpaper_asset).flatten(),
            |s, wp| {
                s.surface(build_wallpaper_surface(
                    wp,
                    state.config.wallpaper.fit,
                    state.bar_width,
                    state.screen_height,
                ))
            },
        )
        .maybe_surface(build_desktop_sprite_surface(state))
        .surface(Surface::memo("bar", &bar_memo_dep, |_| build_main_panel(state)))
        .maybe_surface(build_tooltip_surface(state))
        .when_some(state.tray_menu.as_ref(), |s, menu| {
            s.surface(build_tray_menu_surface(state, menu))
        })
        .surface_if(state.notifications.is_center_visible(), || {
            build_notification_center_surface(state)
        })
        .surface_if(state.clipboard.is_popup_visible(), || {
            build_clipboard_popup_surface(state)
        })
        .maybe_surface(if state.share_picker.is_selecting_region() {
            crate::share_picker::view::build_daemon_region_surface(state)
        } else if state.share_picker.is_popup_visible() {
            crate::share_picker::view::build_daemon_popup_surface(state)
        } else {
            None
        })
        .surface_if(state.mpris.is_popup_visible(), || {
            build_mpris_popup_surface(state)
        })
        .surface_if(state.bt_ui.is_popup_visible(), || {
            build_bluetooth_popup_surface(state)
        })
        .surface_if(state.disk_ui.is_popup_visible(), || {
            build_disk_popup_surface(state)
        })
        .surface_if(state.audio_ui.is_popup_visible(), || {
            build_mixer_popup_surface(state)
        })
        .surface_if(state.telemetry_graph.is_popup_visible(), || {
            build_telemetry_popup_surface(state)
        })
        .surface_if(state.wifi_ui.is_popup_visible(), || {
            build_wifi_popup_surface(state)
        })
        .surface_if(state.calendar_open || state.calendar_anim.is_visible(), || {
            build_calendar_tooltip_surface(state)
        })
        .surface_if(state.quick_menu.is_popup_visible(), || {
            build_quick_menu_surface(state)
        })
        .surface_if(state.drun.is_visible(), || build_drun_surface(state))
        .surface_if(state.annotate.should_mount_surface(&active_ws), || {
            build_annotate_surface(state)
        })
        .when(state.zoom.should_mount_surface(), |s| {
            s.maybe_surface(build_zoom_surface(state))
        })
        .when(state.color_picker.should_mount_surface(), |s| {
            s.maybe_surface(build_color_picker_surface(state))
        })
        .when(state.screenshot.should_mount_surface(), |s| {
            s.maybe_surface(build_screenshot_surface(state))
        })
        .when(state.screenshot.has_visible_preview(), |s| {
            s.maybe_surface(build_screenshot_preview_surface(state))
        })
        .when(state.force_kill.is_visible(), |s| {
            s.maybe_surface(build_force_kill_dialog_surface(state))
        })
        .when(state.polkit.is_visible(), |s| {
            s.maybe_surface(build_polkit_dialog_surface(state))
        })
}

fn build_main_panel(state: &State) -> LayerSurface<Msg> {
    let root = stack()
        .size(Size::fill())
        .child(left::build_left_modules(state))
        .child(
            right::build_right_modules(state)
                .position(Position::relative_to_parent(pct(100.0), pct(50.0)))
                .anchor(ElementAnchor::CenterRight),
        );

    LayerSurface::panel("bar", Output::Primary)
        .layer(Layer::Top)
        .inhibit_idle(state.caffeine_active)
        .anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT)
        .size((px(state.bar_width), px(BAR_HEIGHT)))
        .exclusive_zone(px(BAR_HEIGHT))
        .input_mode(InputMode::Selective)
        .keyboard_interactivity(KeyboardInteractivity::None)
        .background(Color::TRANSPARENT)
        .child(root)
}
