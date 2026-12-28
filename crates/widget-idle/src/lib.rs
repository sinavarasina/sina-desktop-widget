//! Modular configurable Wayland idle, display dimming, DPMS (`zwlr_output_power_management_v1`),
//! `org.freedesktop.ScreenSaver` server, and sleep-lock widget.

pub mod state;

use std::time::Duration;

use sina_core::config::TomlDoc;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{IpcAction, resolve_next};
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::dbus::{LogindEvent, LogindInhibitor, PowerAction, ScreenSaverServerEvent};
use waywi::desktop::{SpawnOptions, spawn_shell};
use waywi::prelude::*;
use waywi::system::hardware::PowerStatus;

pub use state::{
    IdleConfig, IdleLockAction, IdlePowerProfile, IdleRuntimeState, IdleTimeouts,
    IdleTransitionActions,
};

const BRIGHTNESS_POLL_INTERVAL: Duration = Duration::from_secs(10);

/// Local MVU messages handled by [`IdleWidget`].
#[derive(Debug, Clone)]
pub enum IdleMsg {
    IdleEvent(IdleEvent),
    BrightnessSampled(BrightnessSnapshot),
    OutputPower(OutputPowerEvent),
    Logind(Box<LogindEvent>),
    ScreenSaverServer(ScreenSaverServerEvent),
}

/// Modular idle management widget backed strictly by neutral `waywi` protocols and D-Bus services.
#[derive(Debug, Default)]
pub struct IdleWidget {
    pub config: IdleConfig,
    pub state: IdleRuntimeState,
    latest_brightness: BrightnessSnapshot,
    sleep_inhibitor: Option<LogindInhibitor>,
}

impl IdleWidget {
    fn sync_sleep_inhibitor(&mut self, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        let want = self.config.enabled
            && self.config.lock_before_sleep
            && self.config.lock_action != IdleLockAction::Off;
        if !want {
            self.sleep_inhibitor = None;
            return;
        }
        if self.sleep_inhibitor.is_some() || cfg!(test) {
            return;
        }
        if let Ok(dbus) = ctx.bridge().dbus() {
            self.sleep_inhibitor = dbus
                .logind()
                .inhibit_blocking(
                    "sleep",
                    "sina-desktop-widget",
                    "Lock session before sleep",
                    "delay",
                )
                .ok();
        }
    }

    fn apply_actions(&mut self, actions: IdleTransitionActions, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        if actions.dim_screen {
            self.dim_backlights(ctx);
        }
        if actions.restore_brightness {
            self.restore_backlights(ctx);
        }
        if actions.dpms_off {
            self.set_dpms(OutputPowerMode::Off, ctx);
        }
        if actions.dpms_on {
            self.set_dpms(OutputPowerMode::On, ctx);
        }
        if actions.lock_session {
            self.trigger_lock(ctx);
        }
        if actions.suspend_system
            && let Ok(dbus) = ctx.bridge().dbus()
        {
            // Best-effort non-blocking suspend request via logind.
            let _ = dbus.logind().power(PowerAction::Suspend, false);
        }
    }

    fn dim_backlights(&mut self, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        let target = f32::from(self.config.dim_percent.clamp(5, 80));
        self.state.saved_backlights.clear();
        for dev in &self.latest_brightness.backlights {
            let cur = dev.percent();
            if cur > target + 0.5 {
                self.state.saved_backlights.push((dev.name.clone(), cur));
                // Best-effort backlight dim; permissions may vary across hosts.
                let _ = ctx.bridge_mut().set_backlight_percent(&dev.name, target);
            }
        }
    }

    fn restore_backlights(&mut self, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        for (name, orig) in self.state.saved_backlights.drain(..) {
            // Best-effort backlight restore on user activity.
            let _ = ctx.bridge_mut().set_backlight_percent(&name, orig);
        }
    }

    fn set_dpms(&mut self, mode: OutputPowerMode, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        if ctx.bridge().capabilities().has(Capability::OutputPower) {
            // Best-effort Wayland zwlr_output_power_management_v1 DPMS toggle.
            let _ = ctx.bridge_mut().set_output_power(Output::All, mode);
        }
    }

    fn trigger_lock(&mut self, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        match self.config.lock_action {
            IdleLockAction::Off => return,
            IdleLockAction::Builtin => {
                ctx.emit_action(HostAction::DispatchIpc {
                    target: String::from("lock"),
                    action: IpcAction::Open,
                    args: String::new(),
                });
            }
            IdleLockAction::LogindSession => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort session lock request via logind.
                    let _ = dbus.logind().lock_session(None);
                }
            }
            IdleLockAction::CustomCommand => {
                let cmd = self.config.lock_command.trim();
                if !cmd.is_empty() {
                    // Best-effort detached lock command launch.
                    let _ = spawn_shell(cmd, &SpawnOptions::default());
                }
            }
        }
        if let Ok(dbus) = ctx.bridge().dbus() {
            // Best-effort state hint sync with logind and ScreenSaver server.
            let _ = dbus.logind().set_locked_hint(None, true);
            let _ = dbus.screensaver().set_server_active(true);
        }
    }

    fn sync_logind_idle_hint(&self, idle: bool, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        if let Ok(dbus) = ctx.bridge().dbus() {
            // Best-effort idle hint sync with systemd-logind & ScreenSaver D-Bus server.
            let _ = dbus.logind().set_idle_hint(None, idle);
            dbus.screensaver().set_server_idle(idle);
        }
    }

    fn handle_screensaver_event(
        &mut self,
        ev: ScreenSaverServerEvent,
        ctx: &mut WidgetCtx<'_, IdleMsg>,
    ) {
        match ev {
            ScreenSaverServerEvent::Inhibited(info) => {
                self.state.screensaver_inhibitors.insert(info.cookie);
            }
            ScreenSaverServerEvent::Uninhibited { cookie, .. } => {
                self.state.screensaver_inhibitors.remove(&cookie);
            }
            ScreenSaverServerEvent::LockRequested
            | ScreenSaverServerEvent::SetActiveRequested(true) => {
                self.trigger_lock(ctx);
            }
            ScreenSaverServerEvent::SimulateUserActivity
            | ScreenSaverServerEvent::SetActiveRequested(false) => {
                let actions = self.state.on_resumed();
                self.apply_actions(actions, ctx);
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort unlock/idle hint reset.
                    let _ = dbus.logind().set_locked_hint(None, false);
                    let _ = dbus.screensaver().set_server_active(false);
                }
            }
            _ => {}
        }
    }

    fn handle_logind_event(&mut self, ev: LogindEvent, ctx: &mut WidgetCtx<'_, IdleMsg>) {
        match ev {
            LogindEvent::Snapshot(snap) => {
                self.state.on_external_power = snap.on_external_power;
            }
            LogindEvent::PreparingForSleep(true) => {
                if self.config.enabled && self.config.lock_before_sleep {
                    self.trigger_lock(ctx);
                }
                // Release the delay inhibitor immediately so systemd-logind can suspend cleanly.
                self.sleep_inhibitor = None;
            }
            LogindEvent::PreparingForSleep(false) => {
                let actions = self.state.on_resumed();
                self.apply_actions(actions, ctx);
                self.sync_sleep_inhibitor(ctx);
            }
            LogindEvent::LockRequested => {
                if self.config.enabled {
                    self.trigger_lock(ctx);
                }
            }
            LogindEvent::UnlockRequested => {
                let actions = self.state.on_resumed();
                self.apply_actions(actions, ctx);
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Best-effort locked hint reset on session unlock.
                    let _ = dbus.logind().set_locked_hint(None, false);
                    let _ = dbus.screensaver().set_server_active(false);
                }
            }
            _ => {}
        }
    }
}

impl Widget for IdleWidget {
    type Msg = IdleMsg;

    const ID: &'static str = "idle";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            config: IdleConfig::from_doc(doc),
            state: IdleRuntimeState::default(),
            latest_brightness: BrightnessSnapshot::default(),
            sleep_inhibitor: None,
        }
    }

    fn on_hydrate(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.sync_sleep_inhibitor(ctx);
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            IdleMsg::IdleEvent(ev) => match ev {
                IdleEvent::Idled(timeout) => {
                    let audio_active = env.snapshots.has_active_audio_output();
                    let actions = self.state.on_idled(
                        timeout,
                        &self.config,
                        env.caffeine_active,
                        audio_active,
                    );
                    if actions.dim_screen
                        || actions.dpms_off
                        || actions.lock_session
                        || actions.suspend_system
                    {
                        self.sync_logind_idle_hint(true, ctx);
                    }
                    self.apply_actions(actions, ctx);
                }
                IdleEvent::Resumed(_) => {
                    self.sync_logind_idle_hint(false, ctx);
                    let actions = self.state.on_resumed();
                    self.apply_actions(actions, ctx);
                }
            },
            IdleMsg::BrightnessSampled(snap) => {
                if !self.state.is_dimmed {
                    self.latest_brightness = snap;
                }
            }
            IdleMsg::OutputPower(ev) => {
                if let OutputPowerEvent::ModeChanged { mode, .. } = ev {
                    self.state.dpms_off = matches!(mode, OutputPowerMode::Off);
                }
            }
            IdleMsg::Logind(ev) => self.handle_logind_event(*ev, ctx),
            IdleMsg::ScreenSaverServer(ev) => self.handle_screensaver_event(ev, ctx),
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::BatterySampled(bats) = ev
            && !bats.is_empty()
        {
            let discharging = bats.iter().any(|b| b.status == PowerStatus::Discharging);
            self.state.on_external_power = !discharging;
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        args: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match target {
            "dpms" => {
                let arg = args.trim().to_ascii_lowercase();
                let want_on = match arg.as_str() {
                    "on" | "wake" => true,
                    "off" | "sleep" => false,
                    _ => resolve_next(!self.state.dpms_off, action),
                };
                self.state.dpms_off = !want_on;
                self.set_dpms(
                    if want_on {
                        OutputPowerMode::On
                    } else {
                        OutputPowerMode::Off
                    },
                    ctx,
                );
                true
            }
            "idle" => {
                let arg = args.trim().to_ascii_lowercase();
                match arg.as_str() {
                    "pause" => {
                        self.state.paused = true;
                        let actions = self.state.on_resumed();
                        self.apply_actions(actions, ctx);
                    }
                    "resume" => {
                        self.state.paused = false;
                    }
                    _ => {
                        self.state.paused = resolve_next(self.state.paused, action);
                        if self.state.paused {
                            let actions = self.state.on_resumed();
                            self.apply_actions(actions, ctx);
                        }
                    }
                }
                ctx.play_sound(if self.state.paused {
                    SoundCue::ToggleOff
                } else {
                    SoundCue::ToggleOn
                });
                true
            }
            _ => false,
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated || !self.config.enabled || cfg!(test) {
            return Subscriptions::new();
        }
        let timeouts = self.config.timeouts_for(self.state.active_profile());
        let watches = timeouts.watch_durations();

        let mut subs = Subscriptions::new()
            .with(Dbus::screensaver_server(IdleMsg::ScreenSaverServer))
            .with(Dbus::logind(|ev| IdleMsg::Logind(Box::new(ev))))
            .with(OutputPower::subscribe(IdleMsg::OutputPower))
            .when(timeouts.dim_secs > 0, |s| {
                s.with(
                    System::brightness()
                        .every(BRIGHTNESS_POLL_INTERVAL, IdleMsg::BrightnessSampled),
                )
            });

        for dur in watches {
            subs = subs.with(Idle::notify(dur, IdleMsg::IdleEvent));
        }
        subs
    }

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        let profile = self.state.edit_profile;
        let timeouts = self.config.timeouts_for(profile);
        let mut out = vec![
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.enabled",
                "Idle Management",
                SettingControl::Toggle(self.config.enabled),
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.edit_profile",
                "Timeout Profile",
                SettingControl::Dropdown {
                    selected: profile.index(),
                    options: vec![
                        IdlePowerProfile::Ac.label().to_owned(),
                        IdlePowerProfile::Battery.label().to_owned(),
                    ],
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.dim_secs",
                "Dim Screen After",
                SettingControl::Stepper {
                    value: i64::from(timeouts.dim_secs),
                    min: 0,
                    max: 3600,
                    step: 30,
                    suffix: "s",
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.dim_percent",
                "Dim Brightness",
                SettingControl::Stepper {
                    value: i64::from(self.config.dim_percent),
                    min: 5,
                    max: 80,
                    step: 5,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.dpms_secs",
                "Screen Off (DPMS)",
                SettingControl::Stepper {
                    value: i64::from(timeouts.dpms_secs),
                    min: 0,
                    max: 3600,
                    step: 30,
                    suffix: "s",
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.lock_action",
                "Lock Action",
                SettingControl::Dropdown {
                    selected: self.config.lock_action.index(),
                    options: IdleLockAction::ALL
                        .into_iter()
                        .map(|a| a.label().to_owned())
                        .collect(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.lock_secs",
                "Lock After",
                SettingControl::Stepper {
                    value: i64::from(timeouts.lock_secs),
                    min: 0,
                    max: 3600,
                    step: 30,
                    suffix: "s",
                },
            ),
        ];

        if self.config.lock_action == IdleLockAction::CustomCommand {
            out.push(SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.lock_command",
                "Lock Command",
                SettingControl::TextInput {
                    value: self.config.lock_command.clone(),
                    placeholder: "e.g. hyprlock",
                    error: None,
                },
            ));
        }

        out.extend([
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Behavior",
                "idle.suspend_secs",
                "Suspend After",
                SettingControl::Stepper {
                    value: i64::from(timeouts.suspend_secs),
                    min: 0,
                    max: 7200,
                    step: 60,
                    suffix: "s",
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Inhibitors",
                "idle.inhibit_on_audio",
                "Inhibit on Audio",
                SettingControl::Toggle(self.config.inhibit_on_audio),
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Idle Inhibitors",
                "idle.lock_before_sleep",
                "Lock Before Sleep",
                SettingControl::Toggle(self.config.lock_before_sleep),
            ),
        ]);
        out
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        let profile = self.state.edit_profile;
        match (key, value) {
            ("idle.enabled", SettingValue::Toggle) => {
                self.config.enabled = !self.config.enabled;
                if !self.config.enabled {
                    let actions = self.state.on_resumed();
                    self.apply_actions(actions, ctx);
                }
                self.sync_sleep_inhibitor(ctx);
                ctx.save_config();
                ctx.play_sound(if self.config.enabled {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("idle.edit_profile", SettingValue::SelectIndex(idx)) => {
                self.state.edit_profile = IdlePowerProfile::from_index(*idx);
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.dim_secs", SettingValue::Step(delta)) => {
                let field = match profile {
                    IdlePowerProfile::Ac => &mut self.config.ac_dim_secs,
                    IdlePowerProfile::Battery => &mut self.config.bat_dim_secs,
                };
                *field = (i32::from(*field) + delta * 30).clamp(0, 3600) as u16;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.dim_percent", SettingValue::Step(delta)) => {
                self.config.dim_percent =
                    (i32::from(self.config.dim_percent) + delta * 5).clamp(5, 80) as u8;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.dpms_secs", SettingValue::Step(delta)) => {
                let field = match profile {
                    IdlePowerProfile::Ac => &mut self.config.ac_dpms_secs,
                    IdlePowerProfile::Battery => &mut self.config.bat_dpms_secs,
                };
                *field = (i32::from(*field) + delta * 30).clamp(0, 3600) as u16;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.lock_action", SettingValue::SelectIndex(idx)) => {
                self.config.lock_action = IdleLockAction::from_index(*idx);
                self.sync_sleep_inhibitor(ctx);
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.lock_secs", SettingValue::Step(delta)) => {
                let field = match profile {
                    IdlePowerProfile::Ac => &mut self.config.ac_lock_secs,
                    IdlePowerProfile::Battery => &mut self.config.bat_lock_secs,
                };
                *field = (i32::from(*field) + delta * 30).clamp(0, 3600) as u16;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.lock_command", SettingValue::ApplyText(txt)) => {
                self.config.lock_command = txt.trim().to_owned();
                ctx.save_config();
                ctx.play_sound(SoundCue::ToggleOn);
                true
            }
            ("idle.lock_command", SettingValue::ClearText) => {
                self.config.lock_command.clear();
                ctx.save_config();
                ctx.play_sound(SoundCue::DialogCancel);
                true
            }
            ("idle.suspend_secs", SettingValue::Step(delta)) => {
                let field = match profile {
                    IdlePowerProfile::Ac => &mut self.config.ac_suspend_secs,
                    IdlePowerProfile::Battery => &mut self.config.bat_suspend_secs,
                };
                *field = (i32::from(*field) + delta * 60).clamp(0, 7200) as u16;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                true
            }
            ("idle.inhibit_on_audio", SettingValue::Toggle) => {
                self.config.inhibit_on_audio = !self.config.inhibit_on_audio;
                ctx.save_config();
                ctx.play_sound(if self.config.inhibit_on_audio {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("idle.lock_before_sleep", SettingValue::Toggle) => {
                self.config.lock_before_sleep = !self.config.lock_before_sleep;
                self.sync_sleep_inhibitor(ctx);
                ctx.save_config();
                ctx.play_sound(if self.config.lock_before_sleep {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.config = IdleConfig::from_doc(doc);
        self.sync_sleep_inhibitor(ctx);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = IdleConfig::default();
        let actions = self.state.on_resumed();
        self.apply_actions(actions, ctx);
        self.sync_sleep_inhibitor(ctx);
    }
}
