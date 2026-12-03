//! Dynamic single-month and 12-month calendar tooltip surface (`Size::auto()`, right-aligned).

use waywi::prelude::*;
use waywi::system::{CalendarMonth, TimeFormat, shift_year_month};

use crate::app::state::{Msg, State};
use crate::theme::{
    BLUE, CRUST, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, RED, SURFACE1, TEXT, font_ui, font_ui_bold,
};

pub fn build_calendar_tooltip_surface(state: &State) -> Surface<Msg> {
    let (base_y, base_m) = state.calendar_target_ym();
    let count = if state.cal_year_mode { 12 } else { 1 };
    let cols_per_row = if state.cal_year_mode { 3 } else { 1 };
    let today = Some((state.now.year, state.now.month, state.now.day));

    let mut months_grid = Container::grid(vec![Track::Auto; cols_per_row])
        .size(Size::auto())
        .column_gap(16.logical_px())
        .row_gap(10.logical_px());
    for i in 0..count {
        let (y, m) = shift_year_month(base_y, base_m, i);
        let month = CalendarMonth::build(y, m, today);
        months_grid = months_grid.child(build_single_month_widget(&month));
    }

    let card = column()
        .key("calendar-popup-card")
        .size(Size::auto())
        .fill(CRUST)
        .corner_radius(6.logical_px())
        .border(1.logical_px(), SURFACE1)
        .padding(10.logical_px())
        .gap(8.logical_px())
        .on_pointer_down(|ev| {
            (ev.button == Some(MouseButton::Right)).then_some(Msg::ClockPointerDown(ev))
        })
        .on_scroll(|sc| Some(Msg::ClockScroll(sc)))
        .child(
            Text::new(state.now.format_hms(TimeFormat::H24))
                .font(font_ui_bold())
                .font_size(15.logical_px())
                .color(TEXT),
        )
        .child(months_grid);

    Surface::floating("bar-calendar-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::RIGHT)
        .margin(Edges::top_right(
            POPUP_TOP_MARGIN.logical_px(),
            8.logical_px(),
        ))
        .size(Size::auto())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseCalendar)
        .on_key(|ev| (ev.key == Key::Escape).then_some(Msg::CloseCalendar))
        .child(card)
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
        cell = cell.fill(fill).corner_radius(3.logical_px());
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
        .size(Size::auto())
        .gap(2.logical_px())
        .child(
            Text::new(month.title.clone())
                .font(font_ui_bold())
                .font_size(11.logical_px())
                .color(MAUVE),
        )
        .child(days_grid)
}
