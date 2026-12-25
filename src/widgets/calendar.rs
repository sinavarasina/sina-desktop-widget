//! Sharp `0px` Catppuccin Mocha calendar popup (1-month & 12-month views) with click-outside
//! backdrop, `Escape` dismissal, `RevealAnim` slide-down, and time-format awareness.

use waywi::prelude::*;
use waywi::system::{CalendarMonth, shift_year_month};

use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BLUE, CRUST, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, RED, SUBTEXT1, SURFACE0, SURFACE1,
    TEXT, font_ui, font_ui_bold, font_ui_semibold,
};
use crate::widgets::popup_shell::{PopupShellSpec, build_popup_surface};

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

pub fn build_calendar_tooltip_surface(state: &State) -> LayerSurface<Msg> {
    let (base_y, base_m) = state.calendar_target_ym();
    let count = if state.cal_year_mode { 12 } else { 1 };
    let cols_per_row = if state.cal_year_mode { 3 } else { 1 };
    let today = Some((state.now.year, state.now.month, state.now.day));
    let (card_w, card_h) = calendar_card_dimensions(state.cal_year_mode);

    let months_grid = grid(vec![Track::Auto; cols_per_row])
        .size(Size::auto())
        .column_gap(px(MONTH_COL_GAP))
        .row_gap(px(MONTH_ROW_GAP))
        .children((0..count).map(|i| {
            let (y, m) = shift_year_month(base_y, base_m, i);
            let month = CalendarMonth::build(y, m, today);
            build_single_month_widget(&month)
        }));

    let header = build_header(state);
    let body = column()
        .size((Length::Fill, Length::Auto))
        .padding(px(CARD_PAD))
        .child(months_grid);

    let card = column()
        .key("calendar-popup-card")
        .size((px(card_w), px(card_h)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Right)).then_some(Msg::CalendarToggleMode)
        })
        .on_scroll(|sc| Some(Msg::ClockScroll(sc)))
        .child(header)
        .child(container().size((Length::Fill, px(1.0))).fill(SURFACE1))
        .child(body)
        .into();

    let left_x = (state.bar_width - card_w - 8.0).max(8.0);
    build_popup_surface(
        state,
        PopupShellSpec::new(
            "bar-calendar-popup",
            "calendar-popup-box",
            "calendar-popup-backdrop",
            Msg::CloseCalendar,
        )
        .left_x(left_x)
        .top_margin(POPUP_TOP_MARGIN)
        .size(card_w, card_h)
        .progress(state.calendar_anim.progress()),
        card,
    )
}

fn build_header(state: &State) -> Element<Msg> {
    let nav_btn = |key: &'static str,
                   label: &'static str,
                   target: HoverTarget,
                   active: bool,
                   msg: Msg| {
        let hov = state.hovered == target;
        let fill = if hov || active { SURFACE0 } else { CRUST };
        let border = if active || hov { MAUVE } else { SURFACE1 };
        let fg = if active || hov { MAUVE } else { SUBTEXT1 };
        stack()
            .key(key)
            .size((Length::Auto, px(22.0)))
            .fill(fill)
            .border(px(1.0), border)
            .padding((px(0.0), px(6.0)))
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(target))
            .on_leave(Msg::Leave(target))
            .on_click(msg)
            .child(
                text(label)
                    .font(font_ui_semibold())
                    .font_size(px(10.0))
                    .color(fg)
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
    };

    let step = if state.cal_year_mode { 12 } else { 1 };
    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(nav_btn(
            "cal-prev",
            "<",
            HoverTarget::CalPrevMonth,
            false,
            Msg::CalendarShiftMonth(-step),
        ))
        .child(nav_btn(
            "cal-today",
            "Today",
            HoverTarget::CalToday,
            state.cal_month_offset == 0,
            Msg::CalendarResetToday,
        ))
        .child(nav_btn(
            "cal-next",
            ">",
            HoverTarget::CalNextMonth,
            false,
            Msg::CalendarShiftMonth(step),
        ))
        .child(nav_btn(
            "cal-mode",
            if state.cal_year_mode { "12M" } else { "1M" },
            HoverTarget::CalToggleMode,
            state.cal_year_mode,
            Msg::CalendarToggleMode,
        ));

    row()
        .key("calendar-header")
        .size((Length::Fill, px(HEADER_H)))
        .fill(MANTLE)
        .padding((px(0.0), px(CARD_PAD)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            text(state.now.format_hms(state.time_format()))
                .font(font_ui_bold())
                .font_size(px(13.0))
                .color(TEXT),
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
) -> Element<Msg> {
    stack()
        .size((px(width), px(16.0)))
        .when_some(bg, |cell, fill| cell.fill(fill))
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

fn build_single_month_widget(month: &CalendarMonth) -> Container<Msg> {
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
    .children(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().map(|wd| {
        calendar_cell(22.0, String::from(wd), font_ui_bold(), 10.0, BLUE, None)
    }))
    .child(calendar_cell(
        26.0,
        String::from("Wk"),
        font_ui(),
        9.0,
        OVERLAY0,
        None,
    ))
    .children(month.rows.iter().flat_map(|week_row| {
        week_row
            .days
            .iter()
            .map(|cell| {
                let label = cell.day.map_or_else(String::new, |d| d.to_string());
                if cell.is_today {
                    calendar_cell(22.0, label, font_ui_bold(), 10.0, CRUST, Some(RED))
                } else {
                    calendar_cell(22.0, label, font_ui(), 10.0, TEXT, None)
                }
            })
            .chain(std::iter::once(calendar_cell(
                26.0,
                format!("W{:02}", week_row.iso_week),
                font_ui(),
                9.0,
                OVERLAY0,
                None,
            )))
    }));

    column()
        .size((px(MONTH_BLOCK_W), px(SINGLE_MONTH_H)))
        .gap(px(2.0))
        .child(
            text(month.title.clone())
                .font(font_ui_bold())
                .font_size(px(11.0))
                .color(MAUVE),
        )
        .child(days_grid)
}
