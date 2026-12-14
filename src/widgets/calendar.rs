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

pub fn build_calendar_tooltip_surface(state: &State) -> Surface<Msg> {
    let (base_y, base_m) = state.calendar_target_ym();
    let count = if state.cal_year_mode { 12 } else { 1 };
    let cols_per_row = if state.cal_year_mode { 3 } else { 1 };
    let today = Some((state.now.year, state.now.month, state.now.day));
    let (card_w, card_h) = calendar_card_dimensions(state.cal_year_mode);

    let mut months_grid = Container::grid(vec![Track::Auto; cols_per_row])
        .size(Size::auto())
        .column_gap(MONTH_COL_GAP.logical_px())
        .row_gap(MONTH_ROW_GAP.logical_px());
    for i in 0..count {
        let (y, m) = shift_year_month(base_y, base_m, i);
        let month = CalendarMonth::build(y, m, today);
        months_grid = months_grid.child(build_single_month_widget(&month));
    }

    let header = build_header(state);
    let body = column()
        .size((Length::Fill, Length::Auto))
        .padding(CARD_PAD.logical_px())
        .child(months_grid);

    let card = column()
        .key("calendar-popup-card")
        .size((card_w.logical_px(), card_h.logical_px()))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Right)).then_some(Msg::CalendarToggleMode)
        })
        .on_scroll(|sc| Some(Msg::ClockScroll(sc)))
        .child(header)
        .child(
            Container::new()
                .size((Length::Fill, 1.logical_px()))
                .fill(SURFACE1),
        )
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
            .size((Length::Auto, 22.logical_px()))
            .fill(fill)
            .border(1.logical_px(), border)
            .padding((0.logical_px(), 6.logical_px()))
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(target))
            .on_leave(Msg::Leave(target))
            .on_click(msg)
            .child(
                Text::new(label)
                    .font(font_ui_semibold())
                    .font_size(10.logical_px())
                    .color(fg)
                    .position(Position::relative_to_parent(50.percent(), 50.percent()))
                    .anchor(ElementAnchor::Center),
            )
    };

    let step = if state.cal_year_mode { 12 } else { 1 };
    let controls = row()
        .size(Size::auto())
        .gap(4.logical_px())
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
        .size((Length::Fill, HEADER_H.logical_px()))
        .fill(MANTLE)
        .padding((0.logical_px(), CARD_PAD.logical_px()))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            Text::new(state.now.format_hms(state.time_format()))
                .font(font_ui_bold())
                .font_size(13.logical_px())
                .color(TEXT),
        )
        .child(controls)
        .into()
}

fn calendar_cell(
    width: f32,
    text: String,
    font: Font,
    font_size: f32,
    color: Color,
    bg: Option<Color>,
) -> Element<Msg> {
    let mut cell = stack().size((width.logical_px(), 16.logical_px()));
    if let Some(fill) = bg {
        cell = cell.fill(fill);
    }
    cell.child(
        Text::new(text)
            .font(font)
            .font_size(font_size.logical_px())
            .color(color)
            .position(Position::relative_to_parent(50.percent(), 50.percent()))
            .anchor(ElementAnchor::Center),
    )
    .into()
}

fn build_single_month_widget(month: &CalendarMonth) -> Container<Msg> {
    let mut days_grid = Container::grid([
        Track::Px(22.logical_px()),
        Track::Px(22.logical_px()),
        Track::Px(22.logical_px()),
        Track::Px(22.logical_px()),
        Track::Px(22.logical_px()),
        Track::Px(22.logical_px()),
        Track::Px(22.logical_px()),
        Track::Px(26.logical_px()),
    ])
    .size(Size::auto())
    .column_gap(4.logical_px())
    .row_gap(2.logical_px())
    .align(Align::Center);

    for wd in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
        days_grid = days_grid.child(calendar_cell(
            22.0,
            String::from(wd),
            font_ui_bold(),
            10.0,
            BLUE,
            None,
        ));
    }
    days_grid = days_grid.child(calendar_cell(
        26.0,
        String::from("Wk"),
        font_ui(),
        9.0,
        OVERLAY0,
        None,
    ));

    for week_row in &month.rows {
        for cell in &week_row.days {
            let label = cell.day.map_or_else(String::new, |d| d.to_string());
            let cell_el = if cell.is_today {
                calendar_cell(22.0, label, font_ui_bold(), 10.0, CRUST, Some(RED))
            } else {
                calendar_cell(22.0, label, font_ui(), 10.0, TEXT, None)
            };
            days_grid = days_grid.child(cell_el);
        }
        days_grid = days_grid.child(calendar_cell(
            26.0,
            format!("W{:02}", week_row.iso_week),
            font_ui(),
            9.0,
            OVERLAY0,
            None,
        ));
    }

    column()
        .size((MONTH_BLOCK_W.logical_px(), SINGLE_MONTH_H.logical_px()))
        .gap(2.logical_px())
        .child(
            Text::new(month.title.clone())
                .font(font_ui_bold())
                .font_size(11.logical_px())
                .color(MAUVE),
        )
        .child(days_grid)
}
