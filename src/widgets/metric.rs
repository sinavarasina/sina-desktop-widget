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

    let mut lines_col = column().size(Size::auto()).align(Align::Start);
    for line in cfg.metric.lines {
        lines_col = lines_col.child(metric_row(line, fg));
    }

    let container_size = match cfg.fixed_width {
        Some(w) => Size::new(w.logical_px(), BAR_HEIGHT.logical_px()),
        None => Size::new(Length::Auto, BAR_HEIGHT.logical_px()),
    };

    let mut cell = row()
        .key(cfg.key)
        .size(container_size)
        .fill(bg)
        .padding((0.logical_px(), MODULE_PAD_H.logical_px()))
        .align(Align::Center)
        .on_hover(Msg::Hover(cfg.target))
        .on_leave(Msg::Leave(cfg.target))
        .child(lines_col);

    if let Some(cb) = cfg.on_pointer_down {
        cell = cell
            .cursor(CursorShape::Pointer)
            .on_pointer_down(move |ev| Some(cb(ev)));
    }
    if let Some(sc) = cfg.on_scroll {
        cell = cell.on_scroll(move |ev| Some(sc(ev)));
    }
    cell.into()
}

/// Renders one icon + value row, drawing the strike-through across the row itself when the
/// line is muted so only that row's state is struck (output and input stay independent).
fn metric_row(line: MetricLine, fg: Color) -> Element<Msg> {
    let icon_cell = stack()
        .size((METRIC_ICON_WIDTH.logical_px(), 10.logical_px()))
        .child(
            Text::new(line.icon)
                .font(font_ui_semibold())
                .font_size(8.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg)
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center),
        );

    let value_el = Text::new(line.text)
        .font(font_ui_semibold())
        .font_size(8.logical_px())
        .line_height(1.1)
        .color(fg);

    let content = row()
        .size((Length::Auto, 10.logical_px()))
        .gap(METRIC_ICON_GAP.logical_px())
        .align(Align::Center)
        .child(icon_cell)
        .child(value_el);

    if !line.strikethrough {
        return content.into();
    }

    stack()
        .size((Length::Auto, 10.logical_px()))
        .child(content)
        .child(
            Container::new()
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center)
                .size((92.percent(), 1.logical_px()))
                .fill(SUBTEXT0),
        )
        .into()
}
