//! Left bar group: Gentoo launcher logo, Hyprland workspaces, and active window scroller.

mod logo;
pub mod notifications;
mod sysinfo;
mod window_info;
mod window_scroll;
pub mod workspaces;

use waywi::prelude::*;

use crate::app::state::{Msg, State};
use crate::theme::{BAR_HEIGHT, CRUST, MANTLE, SURFACE0};
use crate::widgets::separators::{SepShape, separator};

use logo::build_logo;
use notifications::build_notification_segment;
use sysinfo::build_sysinfo;
use window_info::build_window_info;
use window_scroll::build_window_scroll;
use workspaces::build_workspaces;

pub fn build_left_modules(state: &State) -> Container<Msg> {
    let w = &state.config.widgets;
    let layout = state.layout();

    row()
        .key("modules-left")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child_if(w.show_logo, || build_logo(state))
        .apply(|r| {
            if w.show_sysinfo && layout.show_sysinfo {
                r.child(build_sysinfo(state))
            } else if w.show_logo {
                r.child(separator(
                    "sep-l-logo-r",
                    SepShape::ArrowR,
                    CRUST,
                    Color::TRANSPARENT,
                ))
            } else {
                r
            }
        })
        .when(w.show_workspaces, |r| {
            r.child(separator(
                "sep-l-sys-l",
                SepShape::CurveL,
                MANTLE,
                Color::TRANSPARENT,
            ))
            .child(build_workspaces(state))
            .child(separator(
                "sep-l-4",
                SepShape::SlashR,
                MANTLE,
                Color::TRANSPARENT,
            ))
        })
        .when(w.show_window_info && layout.show_window_title, |r| {
            r.child(separator(
                "sep-l-5",
                SepShape::SlashRThin,
                SURFACE0,
                Color::TRANSPARENT,
            ))
            .child(separator(
                "sep-l-6",
                SepShape::SlashLInv,
                CRUST,
                Color::TRANSPARENT,
            ))
            .child(build_window_scroll(state))
            .apply(|r| {
                if layout.show_window_category {
                    r.child(build_window_info(state))
                } else {
                    r.child(separator(
                        "sep-l-7-compact",
                        SepShape::SlashR,
                        CRUST,
                        Color::TRANSPARENT,
                    ))
                }
            })
        })
        .when(w.show_notifications, |r| {
            r.child(separator(
                "sep-l-8",
                SepShape::SlashRThin,
                SURFACE0,
                Color::TRANSPARENT,
            ))
            .child(build_notification_segment(state))
        })
}
