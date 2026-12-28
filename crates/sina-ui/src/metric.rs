//! Generic non-overlapping two-column metric badge shared across bar and drawer modules.

use sina_core::palette::ThemePalette;
use sina_core::types::{MetricLine, ModuleMetric, ThemeFonts};
use waywi::prelude::*;

use crate::theme::{BAR_HEIGHT, METRIC_ICON_GAP, METRIC_ICON_WIDTH, MODULE_PAD_H};

/// Configuration for one themed bar or drawer telemetry metric cell.
pub struct MetricModuleConfig<M> {
    pub key: &'static str,
    pub metric: ModuleMetric,
    pub hovered: bool,
    pub fixed_width: Option<f32>,
    pub on_hover: Option<M>,
    pub on_leave: Option<M>,
    pub on_pointer_down: Option<fn(PointerEvent) -> M>,
    pub on_scroll: Option<fn(ScrollEvent) -> M>,
}

impl<M: std::fmt::Debug> std::fmt::Debug for MetricModuleConfig<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetricModuleConfig")
            .field("key", &self.key)
            .field("hovered", &self.hovered)
            .field("fixed_width", &self.fixed_width)
            .finish_non_exhaustive()
    }
}

/// Renders one bar or drawer telemetry module with dedicated icon columns so PUA glyphs never overlap digits.
pub fn metric_module<M: Clone + 'static>(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    cfg: MetricModuleConfig<M>,
) -> Element<M> {
    let dim_inactive = cfg.metric.inactive;
    let bg = if cfg.hovered || dim_inactive {
        palette.surface0
    } else {
        palette.mantle
    };
    let fg = if dim_inactive {
        palette.subtext0
    } else {
        palette.text
    };

    let lines_col = column().size(Size::auto()).align(Align::Start).children(
        cfg.metric
            .lines
            .into_iter()
            .map(|line| metric_row(palette, fonts, line, fg)),
    );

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
        .when_some(cfg.on_hover, Container::on_hover)
        .when_some(cfg.on_leave, Container::on_leave)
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

fn metric_row<M: 'static>(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    line: MetricLine,
    fg: Color,
) -> Element<M> {
    let row_fg = if line.dimmed { palette.subtext0 } else { fg };
    let icon_cell = stack().size((px(METRIC_ICON_WIDTH), px(10.0))).child(
        text(line.icon)
            .font(fonts.ui_semibold.clone())
            .font_size(px(8.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(row_fg)
            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
            .anchor(ElementAnchor::Center),
    );

    let value_el = text(line.text)
        .font(fonts.ui_semibold_tabular.clone())
        .font_size(px(8.0))
        .line_height(1.1)
        .color(row_fg);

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
                .fill(palette.subtext0),
        )
        .into()
}
