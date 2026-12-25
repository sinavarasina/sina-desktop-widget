//! Modular right-edge clock pill, hover-revealed Quick Menu button, and 1-month/12-month
//! calendar popup widget (`widget-clock`).

mod bar;
pub mod calendar;

use std::time::{Duration, Instant};

use sina_core::anim::RevealAnim;
use sina_core::config::TomlDoc;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::prelude::*;
use waywi::system::{LocalDateTime, TimeFormat, shift_year_month};

pub use crate::calendar::calendar_card_dimensions;

const CLOCK_MENU_LEAVE_GRACE_MS: u64 = 140;
const CLOCK_MENU_TIMER_MS: u64 = 145;

/// Popup-internal hover targets owned by the Calendar popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CalendarHover {
    #[default]
    None,
    PrevMonth,
    Today,
    NextMonth,
    ToggleMode,
}

/// Messages handled by [`ClockWidget`].
#[derive(Debug, Clone)]
pub enum ClockMsg {
    BarHover(BarHoverTarget, bool),
    ClockPointerDown(PointerEvent),
    ClockScroll(ScrollEvent),
    ClockMenuClick,
    ClockMenuTimeoutCheck,
    CalendarHover(CalendarHover),
    CalendarLeave(CalendarHover),
    CalendarShiftMonth(i32),
    CalendarResetToday,
    CalendarToggleMode,
    CloseCalendar,
}

/// Right-edge clock pill, hover-revealed menu trigger, and calendar popup widget.
#[derive(Debug)]
pub struct ClockWidget {
    pub clock_24h: bool,
    pub clock_alt: bool,
    pub clock_alt_default: bool,
    pub clock_show_seconds: bool,
    pub cal_year_mode: bool,
    pub cal_year_mode_default: bool,
    pub cal_month_offset: i32,
    pub calendar_open: bool,
    pub calendar_anim: RevealAnim,
    pub clock_menu_anim: RevealAnim,
    pub clock_menu_leave_deadline: Option<Instant>,
    pub hovered: CalendarHover,
}

impl Default for ClockWidget {
    fn default() -> Self {
        Self {
            clock_24h: true,
            clock_alt: false,
            clock_alt_default: false,
            clock_show_seconds: false,
            cal_year_mode: false,
            cal_year_mode_default: false,
            cal_month_offset: 0,
            calendar_open: false,
            calendar_anim: RevealAnim::popup(),
            clock_menu_anim: RevealAnim::popup(),
            clock_menu_leave_deadline: None,
            hovered: CalendarHover::None,
        }
    }
}

impl ClockWidget {
    /// Returns the configured 12h/24h time format.
    #[must_use]
    pub const fn time_format(&self) -> TimeFormat {
        if self.clock_24h {
            TimeFormat::H24
        } else {
            TimeFormat::H12
        }
    }

    /// Returns whether 24-hour clock display is enabled (for shell `HostEnv::clock_24h` sync).
    #[must_use]
    pub const fn clock_24h(&self) -> bool {
        self.clock_24h
    }

    /// Formats the active bar clock pill text (`HH:MM`, `HH:MM:SS`, or long date).
    #[must_use]
    pub fn clock_display(&self, env: &HostEnv<'_>) -> String {
        let now = &env.snapshots.now;
        if self.clock_alt {
            now.format_long_date()
        } else if self.clock_show_seconds {
            now.format_hms(self.time_format())
        } else {
            now.format_hm(self.time_format())
        }
    }

    /// Resolves the `(year, month)` currently displayed by the calendar popup.
    #[must_use]
    pub fn calendar_target_ym(&self, now: &LocalDateTime) -> (i32, u8) {
        shift_year_month(now.year, now.month, self.cal_month_offset)
    }

    /// Synchronizes the clock slide-out menu animation when the shell updates `clock_slide_pinned`.
    pub fn on_clock_slide_pin_changed(&mut self, pinned: bool, hovered_clock_group: bool) {
        if pinned {
            self.clock_menu_anim.set_open(true);
            self.clock_menu_leave_deadline = None;
        } else if !hovered_clock_group {
            self.clock_menu_anim.set_open(false);
            self.clock_menu_leave_deadline = None;
        }
    }

    fn open_calendar(&mut self) {
        self.calendar_open = true;
        self.calendar_anim.set_open(true);
    }

    fn close_calendar(&mut self) {
        self.calendar_open = false;
        self.hovered = CalendarHover::None;
        self.calendar_anim.set_open(false);
    }
}

impl Widget for ClockWidget {
    type Msg = ClockMsg;

    const ID: &'static str = "clock";

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let mut widget = Self::default();
        widget.load_config(doc, env, ctx);
        widget
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            ClockMsg::BarHover(target, entered) => {
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(target));
                    self.clock_menu_anim.set_open(true);
                    self.clock_menu_leave_deadline = None;
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(target));
                    if !env.clock_slide_pinned {
                        self.clock_menu_leave_deadline =
                            Some(Instant::now() + Duration::from_millis(CLOCK_MENU_LEAVE_GRACE_MS));
                    }
                }
            }
            ClockMsg::ClockPointerDown(ev) => match ev.button {
                Some(MouseButton::Left) => {
                    self.clock_alt = !self.clock_alt;
                    ctx.emit_action(HostAction::UpdateClockAlt(self.clock_alt));
                }
                Some(MouseButton::Middle) => {
                    if self.calendar_open {
                        self.close_calendar();
                        ctx.play_sound(SoundCue::MenuPopdown);
                    } else {
                        ctx.close_other_overlays(Self::ID);
                        self.open_calendar();
                        ctx.play_sound(SoundCue::MenuPopup);
                    }
                }
                Some(MouseButton::Right) => {
                    self.cal_year_mode = !self.cal_year_mode;
                }
                _ => {}
            },
            ClockMsg::ClockScroll(sc) => {
                let step = scroll_direction_y(sc);
                if step != 0 {
                    self.cal_month_offset = (self.cal_month_offset - step).clamp(-120, 120);
                }
            }
            ClockMsg::ClockMenuClick => {
                if !env.clock_slide_pinned {
                    self.clock_menu_anim.set_open(true);
                    self.clock_menu_leave_deadline = None;
                }
                ctx.emit_event(AppEvent::ClockMenuToggleRequested);
            }
            ClockMsg::ClockMenuTimeoutCheck => {
                self.clock_menu_leave_deadline = None;
                if !env.hovered_bar.is_clock_group() && !env.clock_slide_pinned {
                    self.clock_menu_anim.set_open(false);
                }
            }
            ClockMsg::CalendarHover(target) => {
                self.hovered = target;
            }
            ClockMsg::CalendarLeave(target) => {
                if self.hovered == target {
                    self.hovered = CalendarHover::None;
                }
            }
            ClockMsg::CalendarShiftMonth(delta) => {
                self.cal_month_offset = (self.cal_month_offset + delta).clamp(-120, 120);
                ctx.play_sound(SoundCue::TabChanged);
            }
            ClockMsg::CalendarResetToday => {
                self.cal_month_offset = 0;
                ctx.play_sound(SoundCue::TabChanged);
            }
            ClockMsg::CalendarToggleMode => {
                self.cal_year_mode = !self.cal_year_mode;
                ctx.play_sound(SoundCue::TabChanged);
            }
            ClockMsg::CloseCalendar => {
                if self.calendar_open {
                    self.close_calendar();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, SystemEvent::TimeTick(_))
            && !env.clock_slide_pinned
            && !env.hovered_bar.is_clock_group()
            && self.clock_menu_leave_deadline.is_none()
            && self.clock_menu_anim.is_open()
        {
            self.clock_menu_anim.set_open(false);
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        let normalized = target.trim().to_ascii_lowercase();
        if !matches!(normalized.as_str(), "calendar" | "cal") {
            return false;
        }
        let was_open = self.calendar_open;
        let next = resolve_next(was_open, action);
        if next {
            ctx.close_other_overlays(Self::ID);
            self.open_calendar();
        } else {
            self.close_calendar();
        }
        if was_open != self.calendar_open {
            ctx.play_sound(if self.calendar_open {
                SoundCue::MenuPopup
            } else {
                SoundCue::MenuPopdown
            });
        }
        true
    }

    fn subscriptions(&self, _env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::none().when(self.clock_menu_leave_deadline.is_some(), |s| {
            s.with(Timer::once(
                "clock-menu-leave-grace",
                Duration::from_millis(CLOCK_MENU_TIMER_MS),
                ClockMsg::ClockMenuTimeoutCheck,
            ))
        })
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        Some(bar::build_clock_group(self, env))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.calendar_anim.is_visible() {
            Surfaces::new().surface(calendar::build_calendar_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn is_animating(&self) -> bool {
        self.calendar_anim.is_animating() || self.clock_menu_anim.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.calendar_anim.is_animating() {
            self.calendar_anim.advance(now);
        }
        if self.clock_menu_anim.is_animating() {
            self.clock_menu_anim.advance(now);
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.calendar_open
    }

    fn close_overlay(&mut self, env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.calendar_open {
            self.close_calendar();
        }
        if !env.hovered_bar.is_clock_group() && !env.clock_slide_pinned {
            self.clock_menu_anim.set_open(false);
            self.clock_menu_leave_deadline = None;
        }
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            ClockMsg::ClockScroll(_)
                | ClockMsg::CalendarHover(_)
                | ClockMsg::CalendarLeave(_)
                | ClockMsg::CalendarShiftMonth(_)
                | ClockMsg::CalendarResetToday
                | ClockMsg::CalendarToggleMode
                | ClockMsg::CloseCalendar
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::General,
                "Clock & Calendar",
                "general.clock_24h",
                "24-Hour Clock",
                SettingControl::Toggle(self.clock_24h),
            ),
            SettingEntry::new(
                SettingsSection::General,
                "Clock & Calendar",
                "general.clock_alt_default",
                "Show Date by Default",
                SettingControl::Toggle(self.clock_alt_default),
            ),
            SettingEntry::new(
                SettingsSection::General,
                "Clock & Calendar",
                "general.clock_show_seconds",
                "Show Seconds on Clock",
                SettingControl::Toggle(self.clock_show_seconds),
            ),
            SettingEntry::new(
                SettingsSection::General,
                "Clock & Calendar",
                "general.calendar_year_mode_default",
                "12-Month Calendar Default",
                SettingControl::Toggle(self.cal_year_mode_default),
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        let SettingValue::Toggle = value else {
            return false;
        };
        let new_val = match key {
            "general.clock_24h" => {
                self.clock_24h = !self.clock_24h;
                self.clock_24h
            }
            "general.clock_alt_default" => {
                self.clock_alt_default = !self.clock_alt_default;
                self.clock_alt = self.clock_alt_default;
                ctx.emit_action(HostAction::UpdateClockAlt(self.clock_alt));
                self.clock_alt_default
            }
            "general.clock_show_seconds" => {
                self.clock_show_seconds = !self.clock_show_seconds;
                self.clock_show_seconds
            }
            "general.calendar_year_mode_default" => {
                self.cal_year_mode_default = !self.cal_year_mode_default;
                self.cal_year_mode = self.cal_year_mode_default;
                self.cal_year_mode_default
            }
            _ => return false,
        };
        ctx.save_config();
        ctx.play_sound(if new_val {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        });
        true
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let Some(v) = doc.get_bool("general", "clock_24h") {
            self.clock_24h = v;
        }
        if let Some(v) = doc.get_bool("general", "clock_alt_default")
            && v != self.clock_alt_default
        {
            self.clock_alt_default = v;
            self.clock_alt = v;
            ctx.emit_action(HostAction::UpdateClockAlt(self.clock_alt));
        }
        if let Some(v) = doc.get_bool("general", "clock_show_seconds") {
            self.clock_show_seconds = v;
        }
        if let Some(v) = doc.get_bool("general", "calendar_year_mode_default")
            && v != self.cal_year_mode_default
        {
            self.cal_year_mode_default = v;
            self.cal_year_mode = v;
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_bool("general", "clock_24h", self.clock_24h);
        doc.set_bool("general", "clock_alt_default", self.clock_alt_default);
        doc.set_bool("general", "clock_show_seconds", self.clock_show_seconds);
        doc.set_bool(
            "general",
            "calendar_year_mode_default",
            self.cal_year_mode_default,
        );
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.clock_24h = true;
        self.clock_alt_default = false;
        self.clock_alt = false;
        self.clock_show_seconds = false;
        self.cal_year_mode_default = false;
        self.cal_year_mode = false;
        ctx.emit_action(HostAction::UpdateClockAlt(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_dimensions_scale_for_year_mode() {
        let (w1, h1) = calendar_card_dimensions(false);
        let (w12, h12) = calendar_card_dimensions(true);
        assert!(w12 > w1 * 2.5);
        assert!(h12 > h1 * 3.0);
    }

    #[test]
    fn clock_config_writes_all_general_keys() {
        let widget = ClockWidget {
            clock_24h: false,
            clock_alt_default: true,
            clock_show_seconds: true,
            cal_year_mode_default: true,
            ..ClockWidget::default()
        };
        let mut doc = TomlDoc::new();
        widget.write_config(&mut doc);
        assert_eq!(doc.get_bool("general", "clock_24h"), Some(false));
        assert_eq!(doc.get_bool("general", "clock_alt_default"), Some(true));
        assert_eq!(doc.get_bool("general", "clock_show_seconds"), Some(true));
        assert_eq!(
            doc.get_bool("general", "calendar_year_mode_default"),
            Some(true)
        );
    }
}
