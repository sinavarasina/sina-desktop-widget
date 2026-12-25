//! Non-overlapping two-column metric badge shared across bar and drawer modules.

use waywi::prelude::*;

use crate::app::format::{MetricLine, ModuleMetric};
use crate::app::state::{HoverTarget, Msg};
use crate::theme::{
    BAR_HEIGHT, MANTLE, METRIC_ICON_GAP, METRIC_ICON_WIDTH, MODULE_PAD_H, SUBTEXT0, SURFACE0, TEXT,
    font_ui_semibold,
};

pub struct MetricModuleConfig {
    pub key: &'static str,
    pub metric: ModuleMetric,
    pub target: HoverTarget,
    pub hovered: bool,
    pub fixed_width: Option<f32>,
    pub on_pointer_down: Option<fn(PointerEvent) -> Msg>,
    pub on_scroll: Option<fn(ScrollEvent) -> Msg>,
}

/// Renders one bar or drawer telemetry module with dedicated icon columns so PUA glyphs never overlap digits.
pub fn metric_module(cfg: MetricModuleConfig) -> Element<Msg> {
    let dim_inactive = cfg.metric.inactive;
    let bg = if cfg.hovered || dim_inactive {
        SURFACE0
    } else {
        MANTLE
    };
    let fg = if dim_inactive { SUBTEXT0 } else { TEXT };

    let lines_col = column()
        .size(Size::auto())
        .align(Align::Start)
        .children(cfg.metric.lines.into_iter().map(|line| metric_row(line, fg)));

    let container_size = match cfg.fixed_width {
        Some(w) => Size::new(px(w), px(BAR_HEIGHT)),
        None => Size::new(Length::Auto, px(BAR_HEIGHT)),
    };

    row()
        .key(cfg.key)
        .size(container_size)
        .fill(bg)
        .padding((px(0.0), px(MODULE_PAD_H)))
        .align(Align::Center)
        .on_hover(Msg::Hover(cfg.target))
        .on_leave(Msg::Leave(cfg.target))
        .child(lines_col)
        .when_some(cfg.on_pointer_down, |cell, cb| {
            cell.cursor(CursorShape::Pointer)
                .on_pointer_down(move |ev| Some(cb(ev)))
        })
        .when_some(cfg.on_scroll, |cell, sc| {
            cell.on_scroll(move |ev| Some(sc(ev)))
        })
        .into()
}

/// Renders one icon + value row, drawing the strike-through across the row itself when the
/// line is muted so only that row's state is struck (output and input stay independent).
fn metric_row(line: MetricLine, fg: Color) -> Element<Msg> {
    let icon_cell = stack()
        .size((px(METRIC_ICON_WIDTH), px(10.0)))
        .child(
            text(line.icon)
                .font(font_ui_semibold())
                .font_size(px(8.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        );

    let value_el = text(line.text)
        .font(font_ui_semibold())
        .font_size(px(8.0))
        .line_height(1.1)
        .color(fg);

    let content = row()
        .size((Length::Auto, px(10.0)))
        .gap(px(METRIC_ICON_GAP))
        .align(Align::Center)
        .child(icon_cell)
        .child(value_el);

    if !line.strikethrough {
        return content.into();
    }

    stack()
        .size((Length::Auto, px(10.0)))
        .child(content)
        .child(
            container()
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center)
                .size((pct(92.0), px(1.0)))
                .fill(SUBTEXT0),
        )
        .into()
}
