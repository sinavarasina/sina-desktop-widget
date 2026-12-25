//! Top-bar Powerline composition, animated expandable drawer, and floating hover tooltip.

use sina_core::config::MetricWidgetId;
use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
#[cfg(any(
    feature = "widget-sysinfo",
    feature = "widget-notifications",
    feature = "widget-visualizer",
    feature = "widget-privacy",
    feature = "widget-mpris",
    feature = "widget-clipboard",
    feature = "widget-tray",
    feature = "widget-clock",
))]
use sina_core::widget::Widget;
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::{BAR_HEIGHT, EXPAND_SIGN_WIDTH, MODULE_PAD_H, POPUP_TOP_MARGIN};
use sina_ui::tooltip::build_tooltip_surface;
use waywi::prelude::*;

use crate::app::{ShellMsg, ShellState};
#[cfg(any(
    feature = "widget-workspaces",
    feature = "widget-sysinfo",
    feature = "widget-window-info",
    feature = "widget-notifications",
    feature = "widget-visualizer",
    feature = "widget-privacy",
    feature = "widget-mpris",
    feature = "widget-clipboard",
    feature = "widget-tray",
    feature = "widget-clock",
))]
use crate::registry::WidgetMsg;

/// Builds the main top-bar panel surface (`LayerSurface::panel("bar", ...)`).
pub fn build_main_panel(state: &ShellState, env: &HostEnv<'_>) -> LayerSurface<ShellMsg> {
    let root = stack()
        .size(Size::fill())
        .child(build_left_modules(state, env))
        .child(
            build_right_modules(state, env)
                .position(Position::relative_to_parent(pct(100.0), pct(50.0)))
                .anchor(ElementAnchor::CenterRight),
        );

    LayerSurface::panel("bar", Output::Primary)
        .layer(Layer::Top)
        .inhibit_idle(state.caffeine_active)
        .anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT)
        .size((px(state.viewport.bar_width), px(BAR_HEIGHT)))
        .exclusive_zone(px(BAR_HEIGHT))
        .input_mode(InputMode::Selective)
        .keyboard_interactivity(KeyboardInteractivity::None)
        .background(Color::TRANSPARENT)
        .child(root)
}

fn build_left_modules(state: &ShellState, env: &HostEnv<'_>) -> Container<ShellMsg> {
    let cfg = &state.config;
    let layout = state.viewport.layout;
    let pal = env.palette;

    let mut r = row()
        .key("modules-left")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center);

    #[cfg(feature = "widget-workspaces")]
    if cfg.show_logo {
        r = r.child(
            state
                .widgets
                .workspaces
                .logo_view(env)
                .map(|m| ShellMsg::Widget(WidgetMsg::Workspaces(Box::new(m)))),
        );
    }

    let mut sysinfo_rendered = false;
    #[cfg(feature = "widget-sysinfo")]
    if cfg.show_sysinfo
        && layout.show_sysinfo
        && let Some(el) = state.widgets.sysinfo.bar_view(env)
    {
        r = r.child(el.map(|m| ShellMsg::Widget(WidgetMsg::SysInfo(Box::new(m)))));
        sysinfo_rendered = true;
    }

    if !sysinfo_rendered && cfg.show_logo && cfg!(feature = "widget-workspaces") {
        r = r.child(separator(
            "sep-l-logo-r",
            SepShape::ArrowR,
            pal.crust,
            Color::TRANSPARENT,
        ));
    }

    #[cfg(feature = "widget-workspaces")]
    if cfg.show_workspaces {
        r = r
            .child(separator(
                "sep-l-sys-l",
                SepShape::CurveL,
                pal.mantle,
                Color::TRANSPARENT,
            ))
            .child(
                state
                    .widgets
                    .workspaces
                    .workspaces_view(env)
                    .map(|m| ShellMsg::Widget(WidgetMsg::Workspaces(Box::new(m)))),
            )
            .child(separator(
                "sep-l-4",
                SepShape::SlashR,
                pal.mantle,
                Color::TRANSPARENT,
            ));
    }

    #[cfg(feature = "widget-window-info")]
    if cfg.show_window_info && layout.show_window_title {
        r = r
            .child(separator(
                "sep-l-5",
                SepShape::SlashRThin,
                pal.surface0,
                Color::TRANSPARENT,
            ))
            .child(separator(
                "sep-l-6",
                SepShape::SlashLInv,
                pal.crust,
                Color::TRANSPARENT,
            ))
            .child(
                state
                    .widgets
                    .window_info
                    .scroll_view(env)
                    .map(|m| ShellMsg::Widget(WidgetMsg::WindowInfo(Box::new(m)))),
            );
        if layout.show_window_category {
            r = r.child(
                state
                    .widgets
                    .window_info
                    .info_view(env)
                    .map(|m| ShellMsg::Widget(WidgetMsg::WindowInfo(Box::new(m)))),
            );
        } else {
            r = r.child(separator(
                "sep-l-7-compact",
                SepShape::SlashR,
                pal.crust,
                Color::TRANSPARENT,
            ));
        }
    }

    #[cfg(feature = "widget-notifications")]
    if cfg.show_notifications
        && let Some(el) = state.widgets.notifications.bar_view(env)
    {
        r = r
            .child(separator(
                "sep-l-8",
                SepShape::SlashRThin,
                pal.surface0,
                Color::TRANSPARENT,
            ))
            .child(el.map(|m| ShellMsg::Widget(WidgetMsg::Notifications(Box::new(m)))));
    }

    let _ = (cfg, layout, pal);
    r
}

fn build_right_modules(state: &ShellState, env: &HostEnv<'_>) -> Container<ShellMsg> {
    let cfg = &state.config;
    let pal = env.palette;
    let bar_ids = state.effective_bar_metrics();
    let drawer_ids = state.effective_drawer_metrics();
    let has_mantle_strip = (cfg.show_tray && cfg!(feature = "widget-tray"))
        || !bar_ids.is_empty()
        || !drawer_ids.is_empty();

    let mut r = row()
        .key("modules-right")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center);

    #[cfg(feature = "widget-visualizer")]
    if cfg.show_visualizer
        && let Some(el) = state.widgets.visualizer.bar_view(env)
    {
        r = r.child(el.map(|m| ShellMsg::Widget(WidgetMsg::Visualizer(Box::new(m)))));
    }

    #[cfg(feature = "widget-privacy")]
    if (cfg.show_privacy || env.share_picker_active)
        && let Some(el) = state.widgets.privacy.bar_view(env)
    {
        r = r.child(el.map(|m| ShellMsg::Widget(WidgetMsg::Privacy(Box::new(m)))));
    }

    #[cfg(feature = "widget-mpris")]
    if cfg.show_mpris
        && let Some(el) = state.widgets.mpris.bar_view(env)
    {
        r = r.child(el.map(|m| ShellMsg::Widget(WidgetMsg::Mpris(Box::new(m)))));
    }

    #[cfg(feature = "widget-clipboard")]
    if cfg.show_clipboard
        && let Some(el) = state.widgets.clipboard.bar_view(env)
    {
        r = r.child(el.map(|m| ShellMsg::Widget(WidgetMsg::Clipboard(Box::new(m)))));
    }

    if has_mantle_strip {
        r = r.child(separator(
            "sep-r-1",
            SepShape::SlashL,
            pal.mantle,
            Color::TRANSPARENT,
        ));

        #[cfg(feature = "widget-tray")]
        if cfg.show_tray
            && let Some(el) = state.widgets.tray.bar_view(env)
        {
            r = r.child(el.map(|m| ShellMsg::Widget(WidgetMsg::Tray(Box::new(m)))));
        }

        for &id in bar_ids {
            if let Some(el) = state.widgets.right_metric(id, env, None) {
                r = r.child(el);
            }
        }

        if !drawer_ids.is_empty() {
            r = r.child(build_expandable_drawer(state, env, drawer_ids));
        }

        r = r.child(separator(
            "sep-r-2",
            SepShape::CurveR,
            pal.mantle,
            Color::TRANSPARENT,
        ));
    }

    #[cfg(feature = "widget-clock")]
    if let Some(el) = state.widgets.clock.bar_view(env) {
        r = r
            .child(separator(
                "sep-r-3",
                SepShape::ArrowLThin,
                pal.surface0,
                Color::TRANSPARENT,
            ))
            .child(el.map(|m| ShellMsg::Widget(WidgetMsg::Clock(Box::new(m)))));
    }

    r
}

fn build_expandable_drawer(
    state: &ShellState,
    env: &HostEnv<'_>,
    drawer_ids: &[MetricWidgetId],
) -> Element<ShellMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let p = state.drawer_anim.progress();
    let sign_w = ((1.0 - p) * EXPAND_SIGN_WIDTH).round();
    let total_revealed_w: f32 = drawer_ids.iter().map(|id| id.drawer_width()).sum();
    let revealed_w = (p * total_revealed_w).round();

    row()
        .key("expandable-mon")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .child_if(sign_w >= 1.0, || {
            let sign_inner = row()
                .size((px(EXPAND_SIGN_WIDTH), px(BAR_HEIGHT)))
                .fill(pal.mantle)
                .padding((px(0.0), px(MODULE_PAD_H)))
                .align(Align::Center)
                .cursor(CursorShape::Pointer)
                .on_hover(ShellMsg::BarHover(BarHoverTarget::ExpandSign))
                .on_leave(ShellMsg::BarLeave(BarHoverTarget::ExpandSign))
                .child(
                    text("exp\n  \u{e114}")
                        .font(fonts.ui.clone())
                        .font_size(px(8.0))
                        .line_height(1.2)
                        .color(pal.subtext0.with_opacity(1.0 - p)),
                );
            stack()
                .key("expand-sign-clip")
                .size((px(sign_w), px(BAR_HEIGHT)))
                .clip(true)
                .child(sign_inner)
        })
        .child_if(revealed_w >= 1.0 && total_revealed_w >= 1.0, || {
            let mut inner_revealed = row()
                .size((px(total_revealed_w), px(BAR_HEIGHT)))
                .align(Align::Center);
            for &id in drawer_ids {
                if let Some(el) = state.widgets.right_metric(id, env, Some(id.drawer_width())) {
                    inner_revealed = inner_revealed.child(el);
                }
            }
            stack()
                .key("drawer-reveal-clip")
                .size((px(revealed_w), px(BAR_HEIGHT)))
                .clip(true)
                .child(inner_revealed)
        })
        .into()
}

/// Builds the floating hover tooltip surface for the currently hovered top-bar target.
pub fn build_bar_tooltip(state: &ShellState, env: &HostEnv<'_>) -> Option<LayerSurface<ShellMsg>> {
    if env.has_open_bar_popup || state.hovered_bar == BarHoverTarget::None {
        return None;
    }

    let body = if state.hovered_bar == BarHoverTarget::CaffeineBadge {
        String::from("Keep-Awake active (idle-inhibit)\nClick to disable")
    } else {
        state.widgets.resolve_tooltip(state.hovered_bar, env)?
    };

    let (anchor, margin) = if state.hovered_bar.is_left_bar() {
        let default_x = match state.hovered_bar {
            BarHoverTarget::SysInfo => 38.0,
            BarHoverTarget::Workspace(_)
            | BarHoverTarget::NamedWs(_)
            | BarHoverTarget::SpecialWs(_) => 140.0,
            BarHoverTarget::WindowInfo => 340.0,
            _ => 8.0,
        };
        let left_margin = state
            .hover_anchor_x
            .unwrap_or(default_x)
            .clamp(8.0, (state.viewport.bar_width - 140.0).max(8.0));
        (
            Anchor::TOP | Anchor::LEFT,
            Edges::new(px(POPUP_TOP_MARGIN), px(0.0), px(0.0), px(left_margin)),
        )
    } else {
        let right_margin = state
            .hovered_bar
            .right_margin_hint(state.clock_alt, state.tray_count);
        (
            Anchor::TOP | Anchor::RIGHT,
            Edges::top_right(px(POPUP_TOP_MARGIN), px(right_margin)),
        )
    };

    Some(build_tooltip_surface(
        env.palette,
        env.fonts,
        &body,
        anchor,
        margin,
    ))
}
