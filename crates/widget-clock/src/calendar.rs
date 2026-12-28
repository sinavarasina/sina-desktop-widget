//! Sharp `0px` theme-aware calendar popup (1-month & 12-month views) with click-outside
//! backdrop, `Escape` dismissal, `RevealAnim` slide-down, and time-format awareness.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::popup_shell::{PopupShellSpec, build_popup_surface};
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::prelude::*;
use waywi::system::{CalendarMonth, shift_year_month};

use crate::{CalendarHover, ClockMsg, ClockWidget};

const MONTH_BLOCK_W: f32 = 22.0 * 7.0 + 26.0 + 4.0 * 7.0;
const MONTH_COL_GAP: f32 = 16.0;
const MONTH_ROW_GAP: f32 = 10.0;
const SINGLE_MONTH_H: f32 = 148.0;
const HEADER_H: f32 = 34.0;
const CARD_PAD: f32 = 10.0;

/// Deterministic card dimensions `(width, height)` for single-month and 12-month views.
#[must_use]
pub fn calendar_card_dimensions(year_mode: bool) -> (f32, f32) {
    if year_mode {
        let w = MONTH_BLOCK_W * 3.0 + MONTH_COL_GAP * 2.0 + CARD_PAD * 2.0 + 2.0;
        let h = HEADER_H + 1.0 + SINGLE_MONTH_H * 4.0 + MONTH_ROW_GAP * 3.0 + CARD_PAD * 2.0 + 2.0;
        (w, h)
    } else {
        let w = MONTH_BLOCK_W + CARD_PAD * 2.0 + 2.0;
        let h = HEADER_H + 1.0 + SINGLE_MONTH_H + CARD_PAD * 2.0 + 2.0;
        (w, h)
    }
}

pub(crate) fn build_calendar_surface(
    widget: &ClockWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<ClockMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let now = &env.snapshots.now;
    let (base_y, base_m) = widget.calendar_target_ym(now);
    let count = if widget.cal_year_mode { 12 } else { 1 };
    let cols_per_row = if widget.cal_year_mode { 3 } else { 1 };
    let today = Some((now.year, now.month, now.day));
    let (card_w, card_h) = calendar_card_dimensions(widget.cal_year_mode);

    let months_grid = grid(vec![Track::Auto; cols_per_row])
        .size(Size::auto())
        .column_gap(px(MONTH_COL_GAP))
        .row_gap(px(MONTH_ROW_GAP))
        .children((0..count).map(|i| {
            let (y, m) = shift_year_month(base_y, base_m, i);
            let month = CalendarMonth::build(y, m, today);
            build_single_month_widget(palette, fonts, &month)
        }));

    let header = build_header(widget, env);
    let body = column()
        .size((Length::Fill, Length::Auto))
        .padding(px(CARD_PAD))
        .child(months_grid);

    let radii = env.radii();
    let card = column()
        .key("calendar-popup-card")
        .size((px(card_w), px(card_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Right)).then_some(ClockMsg::CalendarToggleMode)
        })
        .on_scroll(|sc| Some(ClockMsg::ClockScroll(sc)))
        .child(header)
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(palette.surface1),
        )
        .child(body)
        .into();

    let left_x = (env.viewport.bar_width - card_w - 8.0).max(8.0);
    build_popup_surface(
        env.viewport,
        PopupShellSpec::new(
            "bar-calendar-popup",
            "calendar-popup-box",
            "calendar-popup-backdrop",
            ClockMsg::CloseCalendar,
        )
        .left_x(left_x)
        .top_margin(POPUP_TOP_MARGIN)
        .size(card_w, card_h)
        .progress(widget.calendar_anim.progress()),
        card,
    )
    .on_close(ClockMsg::CloseCalendar)
}

fn build_header(widget: &ClockWidget, env: &HostEnv<'_>) -> Element<ClockMsg> {
    let palette = env.palette;
    let fonts = env.fonts;

    let nav_btn = |key: &'static str,
                   label: &'static str,
                   target: CalendarHover,
                   active: bool,
                   msg: ClockMsg| {
        let hov = widget.hovered == target;
        let fill = if hov || active {
            palette.surface0
        } else {
            palette.crust
        };
        let border = if active || hov {
            palette.accent
        } else {
            palette.surface1
        };
        let fg = if active || hov {
            palette.accent
        } else {
            palette.subtext1
        };
        let radii = env.radii();
        stack()
            .key(key)
            .size((Length::Auto, px(22.0)))
            .fill(fill)
            .border(px(1.0), border)
            .corner_radius(px(radii.control))
            .padding((px(0.0), px(6.0)))
            .cursor(CursorShape::Pointer)
            .on_hover(ClockMsg::CalendarHover(target))
            .on_leave(ClockMsg::CalendarLeave(target))
            .on_click(msg)
            .child(
                text(label)
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(10.0))
                    .color(fg)
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
    };

    let step = if widget.cal_year_mode { 12 } else { 1 };
    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(nav_btn(
            "cal-prev",
            "<",
            CalendarHover::PrevMonth,
            false,
            ClockMsg::CalendarShiftMonth(-step),
        ))
        .child(nav_btn(
            "cal-today",
            "Today",
            CalendarHover::Today,
            widget.cal_month_offset == 0,
            ClockMsg::CalendarResetToday,
        ))
        .child(nav_btn(
            "cal-next",
            ">",
            CalendarHover::NextMonth,
            false,
            ClockMsg::CalendarShiftMonth(step),
        ))
        .child(nav_btn(
            "cal-mode",
            if widget.cal_year_mode { "12M" } else { "1M" },
            CalendarHover::ToggleMode,
            widget.cal_year_mode,
            ClockMsg::CalendarToggleMode,
        ));

    row()
        .key("calendar-header")
        .size((Length::Fill, px(HEADER_H)))
        .fill(palette.mantle)
        .padding((px(0.0), px(CARD_PAD)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            text(env.snapshots.now.format_hms(widget.time_format()))
                .font(fonts.ui_bold.clone())
                .font_size(px(13.0))
                .color(palette.text),
        )
        .child(controls)
        .into()
}

fn calendar_cell(
    width: f32,
    content: String,
    font: Font,
    font_size: f32,
    color: Color,
    bg: Option<Color>,
) -> Element<ClockMsg> {
    stack()
        .size((px(width), px(16.0)))
        .when_some(bg, |cell, fill| {
            cell.fill(fill)
                .corner_radius(px(sina_core::palette::current_edge_radii().chip))
        })
        .child(
            text(content)
                .font(font)
                .font_size(px(font_size))
                .color(color)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_single_month_widget(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    month: &CalendarMonth,
) -> Container<ClockMsg> {
    let days_grid = grid([
        Track::Px(px(22.0)),
        Track::Px(px(22.0)),
        Track::Px(px(22.0)),
        Track::Px(px(22.0)),
        Track::Px(px(22.0)),
        Track::Px(px(22.0)),
        Track::Px(px(22.0)),
        Track::Px(px(26.0)),
    ])
    .size(Size::auto())
    .column_gap(px(4.0))
    .row_gap(px(2.0))
    .align(Align::Center)
    .children(
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .into_iter()
            .map(|wd| {
                calendar_cell(
                    22.0,
                    String::from(wd),
                    fonts.ui_bold.clone(),
                    10.0,
                    palette.blue,
                    None,
                )
            }),
    )
    .child(calendar_cell(
        26.0,
        String::from("Wk"),
        fonts.ui.clone(),
        9.0,
        palette.overlay0,
        None,
    ))
    .children(month.rows.iter().flat_map(|week_row| {
        week_row
            .days
            .iter()
            .map(|cell| {
                let label = cell.day.map_or_else(String::new, |d| d.to_string());
                if cell.is_today {
                    calendar_cell(
                        22.0,
                        label,
                        fonts.ui_bold_tabular.clone(),
                        10.0,
                        palette.crust,
                        Some(palette.red),
                    )
                } else {
                    calendar_cell(
                        22.0,
                        label,
                        fonts.ui_tabular.clone(),
                        10.0,
                        palette.text,
                        None,
                    )
                }
            })
            .chain(std::iter::once(calendar_cell(
                26.0,
                format!("W{:02}", week_row.iso_week),
                fonts.ui_tabular.clone(),
                9.0,
                palette.overlay0,
                None,
            )))
    }));

    column()
        .size((px(MONTH_BLOCK_W), px(SINGLE_MONTH_H)))
        .gap(px(2.0))
        .child(
            text(month.title.clone())
                .font(fonts.ui_bold.clone())
                .font_size(px(11.0))
                .color(palette.accent),
        )
        .child(days_grid)
}
