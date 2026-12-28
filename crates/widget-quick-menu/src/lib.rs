//! Modular Quick Menu, Quick Settings deck, Brightness control, Power menu, Toolbox strip,
//! and dynamic Settings drawer widget crate.

mod brightness;
mod quick_settings;
mod settings;
mod state;
mod view;

use std::time::{Duration, Instant};

use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{IpcAction, clean_dbus_error, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, RuntimeBridge, Widget, WidgetCtx};
use waywi::dbus::{PowerProfileKind, PowerProfileSnapshot};
use waywi::prelude::*;
use waywi::system::BrightnessSnapshot;

use crate::brightness::{
    active_brightness_target, apply_brightness_percent, brightness_target_count,
};
use crate::quick_settings::{QS_BRIGHTNESS_TRACK_W, QS_COL_STEP_PX, qs_max_scroll_x};
use crate::settings::{
    settings_list_content_height, settings_list_view_h, settings_rail_content_height,
    settings_rail_view_h,
};

pub use crate::state::{
    ActiveTextInput, DEFAULT_BRIGHTNESS_STEP_PCT, POWER_COUNTDOWN_SECS, PendingPowerAction,
    PowerAction, QUICK_MENU_POSE_LABELS, QUICK_MENU_WIDTH, QuickActionSlot, QuickMenuConfig,
    QuickMenuHover, QuickMenuState, SettingsUiState, WITCH_POSES, WitchPoseSpec, YukiGaze,
    YukiSpriteAssets,
};

const SCROLL_STEP_PX: f32 = 28.0;

/// Local MVU message type for [`QuickMenuWidget`].
#[derive(Debug, Clone)]
pub enum QuickMenuMsg {
    ClosePopup,
    Hover(QuickMenuHover),
    Leave(QuickMenuHover),

    // Action rail & lower panels
    ToggleQs,
    TogglePower,
    ToggleSettings,
    ToggleToolbox,
    ActionScroll(ScrollEvent),
    ActionCycle,

    // Power & boot loader controls
    LogindEvent(Box<LogindEvent>),
    PowerAction(PowerAction),
    PowerTick,
    CancelPower,
    BootEntryCycle(i32),
    BootEntryArm,
    BootEntryClear,
    MarqueeTick,

    // Quick Settings deck, Power Profile, & Brightness slider
    QsScrollX(ScrollEvent),
    QsPageStep(i32),
    QsTileClick {
        tile_id: &'static str,
        button: MouseButton,
    },
    QsCyclePowerProfile,
    PowerProfilesUpdated(Box<PowerProfileSnapshot>),
    BrightnessSampled(Box<BrightnessSnapshot>),
    QsBrightnessPointerDown(PointerEvent),
    QsBrightnessScroll(ScrollEvent),
    QsBrightnessCycleTarget,
    BrightnessDragMove(PointerEvent),
    BrightnessDragEnd(PointerEvent),

    // Toolbox strip
    ToolboxLaunch(&'static str),

    // Quick Menu witch portrait sprite
    SpriteClick,
    SpriteScroll(ScrollEvent),
    SpriteReactEnd,

    // Dynamic Settings drawer
    SettingsSelectSection(SettingsSection),
    SettingsRailScroll(ScrollEvent),
    SettingsListScroll(ScrollEvent),
    SettingToggle {
        key: &'static str,
    },
    SettingStep {
        key: &'static str,
        delta: i32,
    },
    SettingToggleDropdown {
        key: &'static str,
    },
    SettingSelectDropdown {
        key: &'static str,
        index: usize,
    },
    SettingTextFocus {
        key: &'static str,
        initial: String,
    },
    SettingTextApply {
        key: &'static str,
    },
    SettingTextClear {
        key: &'static str,
    },
    SettingAction {
        key: &'static str,
    },
    SettingCycleMetric {
        key: &'static str,
        id: MetricWidgetId,
    },
    SettingMoveMetric {
        key: &'static str,
        id: MetricWidgetId,
        delta: i32,
    },
    SettingsKey(Box<KeyEvent>),
    SettingsIme(Box<ImeEvent>),
}

/// Self-contained Quick Menu widget with zero dependencies on sibling widget crates.
#[derive(Debug, Default)]
pub struct QuickMenuWidget {
    pub config: QuickMenuConfig,
    pub state: QuickMenuState,
    pub settings_ui: SettingsUiState,
    pub hovered: QuickMenuHover,
    pub brightness: Option<BrightnessSnapshot>,
    pub power_profiles: Option<PowerProfileSnapshot>,
    pub brightness_drag_left_x: Option<f32>,
}

impl QuickMenuWidget {
    #[must_use]
    pub const fn is_popup_open(&self) -> bool {
        self.state.is_popup_open()
    }

    fn open_popup(&mut self, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        ctx.close_other_overlays(Self::ID);
        refresh_power_capabilities_if_empty(&mut self.state, ctx.bridge());
        self.state.open_popup(ctx.bridge_mut());
        ctx.emit_action(HostAction::UpdateClockSlidePinned(true));
    }

    fn close_popup(&mut self, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        self.brightness_drag_left_x = None;
        self.hovered = QuickMenuHover::None;
        self.state.close_popup();
        self.settings_ui.unfocus_inputs();
        self.settings_ui.open_dropdown = None;
        ctx.emit_action(HostAction::UpdateClockSlidePinned(false));
    }

    fn close_popup_immediate(&mut self, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        self.brightness_drag_left_x = None;
        self.hovered = QuickMenuHover::None;
        self.state.close_popup_immediate();
        self.state.evict_sprite_pixels(ctx.bridge_mut());
        self.settings_ui.unfocus_inputs();
        self.settings_ui.open_dropdown = None;
        ctx.emit_action(HostAction::UpdateClockSlidePinned(false));
    }

    fn handle_logind_event(&mut self, ev: LogindEvent) {
        if let LogindEvent::Snapshot(snap) = ev {
            let snap = *snap;
            if let Some(ref armed) = snap.reboot_to_boot_loader_entry
                && let Some(pos) = snap.boot_loader_entries.iter().position(|e| e == armed)
            {
                self.state.boot_entry_idx = pos;
            } else if !snap.boot_loader_entries.is_empty() {
                self.state.boot_entry_idx %= snap.boot_loader_entries.len();
            } else {
                self.state.boot_entry_idx = 0;
            }
            self.state.logind = snap;
        }
    }

    fn handle_boot_entry_arm(&mut self, clear: bool, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        let support = self
            .state
            .logind
            .power_capabilities
            .reboot_to_boot_loader_entry;
        if !support.is_supported() {
            self.state.power_error = Some(String::from("Boot entry not supported"));
            ctx.play_sound(SoundCue::DialogError);
            return;
        }
        let entry_opt = if clear {
            None
        } else {
            self.state.selected_boot_entry().map(str::to_owned)
        };
        if !clear && entry_opt.is_none() {
            return;
        }
        self.state.power_error = None;
        let interactive = support.needs_auth();
        if let Ok(dbus) = ctx.bridge().dbus()
            && let Err(err) = dbus
                .logind()
                .set_reboot_to_boot_loader_entry(entry_opt.as_deref(), interactive)
        {
            self.state.power_error = Some(err.to_string());
            ctx.play_sound(SoundCue::DialogError);
            return;
        }
        self.state.logind.reboot_to_boot_loader_entry = entry_opt;
        ctx.play_sound(if clear {
            SoundCue::ToggleOff
        } else {
            SoundCue::ToggleOn
        });
    }

    fn handle_power_action(&mut self, action: PowerAction, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        // Locking the session is non-destructive and executes immediately without countdown.
        if action == PowerAction::Lock {
            self.execute_power_action(action, ctx);
            return;
        }
        let support = action.support(&self.state.logind.power_capabilities);
        if !support.is_supported() {
            self.state.power_error = Some(format!("{} not supported", action.label()));
            ctx.play_sound(SoundCue::DialogError);
            return;
        }
        let countdown = self.config.power_countdown_secs;
        if countdown == 0 {
            self.execute_power_action(action, ctx);
        } else {
            self.state.start_power_countdown_secs(action, countdown);
            ctx.play_sound(SoundCue::ToggleOn);
        }
    }

    fn handle_power_countdown_tick(&mut self, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        let Some(mut pending) = self.state.pending_power else {
            return;
        };
        if pending.seconds_left > 1 {
            pending.seconds_left -= 1;
            self.state.pending_power = Some(pending);
            return;
        }
        self.state.pending_power = None;
        self.execute_power_action(pending.action, ctx);
    }

    fn execute_power_action(&mut self, action: PowerAction, ctx: &mut WidgetCtx<'_, QuickMenuMsg>) {
        if action == PowerAction::Lock {
            self.state.power_error = None;
            self.close_popup_immediate(ctx);
            ctx.emit_action(HostAction::DispatchIpc {
                target: String::from("lock"),
                action: IpcAction::Open,
                args: String::new(),
            });
            return;
        }
        let support = action.support(&self.state.logind.power_capabilities);
        if !support.is_supported() {
            self.state.power_error = Some(format!("{} not supported", action.label()));
            ctx.play_sound(SoundCue::DialogError);
            return;
        }
        let interactive = support.needs_auth();
        self.state.power_error = None;

        let Ok(dbus) = ctx.bridge().dbus() else {
            return;
        };

        let res = match action {
            PowerAction::PowerOff => dbus
                .logind()
                .power(waywi::dbus::PowerAction::PowerOff, interactive),
            PowerAction::Reboot => dbus
                .logind()
                .power(waywi::dbus::PowerAction::Reboot, interactive),
            PowerAction::RebootToFirmware => dbus
                .logind()
                .power(waywi::dbus::PowerAction::RebootToFirmwareSetup, interactive),
            PowerAction::BootMenu => dbus.logind().reboot_to_boot_loader_menu(0, interactive),
            PowerAction::RebootToEntry => {
                if let Some(entry) = self.state.selected_boot_entry().map(str::to_owned) {
                    dbus.logind()
                        .reboot_to_boot_loader_entry(&entry, interactive)
                } else {
                    self.state.power_error = Some(String::from("No boot entry selected"));
                    ctx.play_sound(SoundCue::DialogError);
                    return;
                }
            }
            PowerAction::SoftReboot => dbus
                .logind()
                .power(waywi::dbus::PowerAction::SoftReboot, interactive),
            PowerAction::Suspend => dbus
                .logind()
                .power(waywi::dbus::PowerAction::Suspend, interactive),
            PowerAction::Hibernate => dbus
                .logind()
                .power(waywi::dbus::PowerAction::Hibernate, interactive),
            PowerAction::HybridSleep => dbus
                .logind()
                .power(waywi::dbus::PowerAction::HybridSleep, interactive),
            PowerAction::SuspendThenHibernate => dbus
                .logind()
                .power(waywi::dbus::PowerAction::SuspendThenHibernate, interactive),
            PowerAction::Halt => dbus
                .logind()
                .power(waywi::dbus::PowerAction::Halt, interactive),
            PowerAction::Lock => return,
            PowerAction::Logout => dbus.logind().terminate_session(None),
        };

        if let Err(err) = res {
            self.state.power_error = Some(err.to_string());
            ctx.play_sound(SoundCue::DialogError);
        } else {
            ctx.play_sound(power_lifecycle_cue(action));
            self.close_popup(ctx);
        }
    }

    pub(crate) fn effective_power_profiles<'a>(
        &'a self,
        env: &'a HostEnv<'_>,
    ) -> Option<&'a PowerProfileSnapshot> {
        env.snapshots
            .power_profiles
            .as_ref()
            .or(self.power_profiles.as_ref())
    }

    fn handle_cycle_power_profile(
        &mut self,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, QuickMenuMsg>,
    ) {
        let Some(snap) = self.effective_power_profiles(env) else {
            return;
        };
        if snap.profiles.len() <= 1 {
            return;
        }
        let cur_pos = snap
            .profiles
            .iter()
            .position(|p| p == &snap.active_profile)
            .unwrap_or(0);
        let next: PowerProfileKind = snap.profiles[(cur_pos + 1) % snap.profiles.len()].clone();
        if let Ok(dbus) = ctx.bridge().dbus() {
            // Fire-and-forget D-Bus profile switch; snapshot subscription updates authoritative state.
            let _ = dbus.power_profiles().set_profile(next.clone());
        }
        if let Some(pp) = self.power_profiles.as_mut() {
            pp.active_profile = next;
        }
        ctx.play_sound(SoundCue::ToggleOn);
    }

    fn handle_brightness_sampled(&mut self, snap: BrightnessSnapshot) {
        let total = brightness_target_count(&snap);
        let had_targets = self
            .brightness
            .as_ref()
            .is_some_and(|prev| brightness_target_count(prev) > 0);
        if had_targets && self.brightness_drag_left_x.is_some() {
            return;
        }
        if total > 0 {
            self.state.brightness_target_idx %= total;
        } else {
            self.state.brightness_target_idx = 0;
        }
        self.brightness = Some(snap);
    }

    fn clamp_settings_list_scroll(&mut self, env: &HostEnv<'_>) {
        let content_h = settings_list_content_height(env.settings_entries, &self.settings_ui);
        let max_scroll = (content_h - settings_list_view_h(env)).max(0.0);
        self.settings_ui.list_scroll_y = self.settings_ui.list_scroll_y.clamp(0.0, max_scroll);
    }

    fn handle_settings_key(
        &mut self,
        ev: &KeyEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, QuickMenuMsg>,
    ) {
        if !self.state.settings_open || self.settings_ui.active_text_input.is_none() {
            if ev.key == Key::Escape {
                if self.settings_ui.open_dropdown.is_some() {
                    self.settings_ui.open_dropdown = None;
                    self.clamp_settings_list_scroll(env);
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    let was_open = self.state.is_popup_open();
                    self.close_popup(ctx);
                    if was_open {
                        ctx.play_sound(SoundCue::MenuPopdown);
                    }
                }
            }
            return;
        }

        let outcome = match self.settings_ui.active_text_input.as_mut() {
            Some(active) => active.input.handle_key(ev),
            None => return,
        };

        match outcome {
            TextInputOutcome::Cancelled => {
                self.settings_ui.active_text_input = None;
                ctx.play_sound(SoundCue::DialogCancel);
            }
            TextInputOutcome::Submitted => {
                if let Some(active) = self.settings_ui.active_text_input.take() {
                    let value = active.input.text().to_owned();
                    ctx.emit_action(HostAction::ApplySetting {
                        key: active.key,
                        value: SettingValue::ApplyText(value),
                    });
                }
            }
            TextInputOutcome::Edited | TextInputOutcome::CursorMoved => {
                if let Some(active) = self.settings_ui.active_text_input.as_mut() {
                    active.remeasure_cursor(env.fonts, ctx.bridge_mut());
                }
            }
            TextInputOutcome::Unchanged => {}
        }
    }

    fn handle_settings_ime(
        &mut self,
        ev: &ImeEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, QuickMenuMsg>,
    ) {
        if !self.state.settings_open {
            return;
        }
        let Some(active) = self.settings_ui.active_text_input.as_mut() else {
            return;
        };
        let outcome = active.input.handle_ime(ev);
        if outcome.needs_redraw() {
            active.remeasure_cursor(env.fonts, ctx.bridge_mut());
        }
    }
}

impl Widget for QuickMenuWidget {
    type Msg = QuickMenuMsg;

    const ID: &'static str = "quick_menu";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let config = QuickMenuConfig::from_doc(doc);
        let mut state = QuickMenuState::default();
        state.sprite_pose_idx = config.quick_menu_pose % WITCH_POSES.len();
        Self {
            config,
            state,
            settings_ui: SettingsUiState::default(),
            hovered: QuickMenuHover::None,
            brightness: None,
            power_profiles: None,
            brightness_drag_left_x: None,
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            QuickMenuMsg::ClosePopup => {
                let was_open = self.state.is_popup_open();
                self.close_popup(ctx);
                if was_open {
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            QuickMenuMsg::Hover(target) => {
                self.hovered = target;
            }
            QuickMenuMsg::Leave(target) => {
                if self.hovered == target {
                    self.hovered = QuickMenuHover::None;
                }
            }
            QuickMenuMsg::ToggleQs => {
                self.state.toggle_quick_settings();
                self.settings_ui.unfocus_inputs();
                self.settings_ui.open_dropdown = None;
                if self.state.quick_settings_open
                    && self.power_profiles.is_none()
                    && let Ok(dbus) = ctx.bridge().dbus()
                    && let Some(snap) = dbus.power_profiles().cached_snapshot()
                {
                    self.power_profiles = Some(snap);
                }
                ctx.play_sound(if self.state.quick_settings_open {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
            }
            QuickMenuMsg::TogglePower => {
                refresh_power_capabilities_if_empty(&mut self.state, ctx.bridge());
                self.state.toggle_power_menu();
                self.settings_ui.unfocus_inputs();
                self.settings_ui.open_dropdown = None;
                ctx.play_sound(if self.state.power_menu_open {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
            }
            QuickMenuMsg::ToggleSettings => {
                self.state.toggle_settings_menu();
                self.settings_ui.unfocus_inputs();
                if !self.state.settings_open {
                    self.settings_ui.open_dropdown = None;
                }
                ctx.play_sound(if self.state.settings_open {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
            }
            QuickMenuMsg::ToggleToolbox => {
                self.state.toggle_toolbox_menu();
                self.settings_ui.unfocus_inputs();
                self.settings_ui.open_dropdown = None;
                ctx.play_sound(if self.state.toolbox_open {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
            }
            QuickMenuMsg::ActionScroll(sc) => {
                let dir = scroll_direction_y(sc);
                if self.state.scroll_actions(dir) {
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            QuickMenuMsg::ActionCycle => {
                if self.state.cycle_action_scroll() {
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            QuickMenuMsg::LogindEvent(ev) => self.handle_logind_event(*ev),
            QuickMenuMsg::PowerAction(action) => self.handle_power_action(action, ctx),
            QuickMenuMsg::PowerTick => self.handle_power_countdown_tick(ctx),
            QuickMenuMsg::CancelPower => {
                if self.state.pending_power.is_some() {
                    self.state.cancel_power_countdown();
                    ctx.play_sound(SoundCue::DialogCancel);
                }
            }
            QuickMenuMsg::BootEntryCycle(delta) => {
                self.state.cycle_boot_entry(delta);
                ctx.play_sound(SoundCue::TabChanged);
            }
            QuickMenuMsg::BootEntryArm => self.handle_boot_entry_arm(false, ctx),
            QuickMenuMsg::BootEntryClear => self.handle_boot_entry_arm(true, ctx),
            QuickMenuMsg::MarqueeTick => self.state.advance_boot_marquee(),
            QuickMenuMsg::QsScrollX(sc) => {
                let max_scroll = qs_max_scroll_x(self, env);
                if max_scroll <= 0.5 {
                    self.state.qs_scroll_x = 0.0;
                    return;
                }
                let delta_px = if sc.delta_x.get().abs() > 0.1 || sc.discrete_x != 0 {
                    if sc.discrete_x != 0 {
                        (sc.discrete_x as f32) * (QS_COL_STEP_PX * 0.5)
                    } else {
                        sc.delta_x.get() * 2.0
                    }
                } else {
                    let step_y = scroll_direction_y(sc);
                    (step_y as f32) * (QS_COL_STEP_PX * 0.5)
                };
                if delta_px.abs() > 0.01 {
                    self.state.qs_scroll_x =
                        (self.state.qs_scroll_x + delta_px).clamp(0.0, max_scroll);
                }
            }
            QuickMenuMsg::QsPageStep(delta) => {
                let max_scroll = qs_max_scroll_x(self, env);
                if max_scroll <= 0.5 || delta == 0 {
                    return;
                }
                let next = (self.state.qs_scroll_x + (delta as f32) * QS_COL_STEP_PX)
                    .clamp(0.0, max_scroll);
                if (next - self.state.qs_scroll_x).abs() > 0.5 {
                    self.state.qs_scroll_x = next;
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            QuickMenuMsg::QsTileClick { tile_id, button } => {
                ctx.emit_action(HostAction::TriggerQuickTile { tile_id, button });
            }
            QuickMenuMsg::QsCyclePowerProfile => self.handle_cycle_power_profile(env, ctx),
            QuickMenuMsg::PowerProfilesUpdated(snap) => {
                self.power_profiles = Some(*snap);
            }
            QuickMenuMsg::BrightnessSampled(snap) => self.handle_brightness_sampled(*snap),
            QuickMenuMsg::QsBrightnessPointerDown(ev) => {
                if ev.button != Some(MouseButton::Left) {
                    return;
                }
                if active_brightness_target(
                    self.brightness.as_ref(),
                    self.state.brightness_target_idx,
                )
                .is_none()
                {
                    return;
                }
                let track_left_x = ev.position.x.get() - ev.local_position.x.get();
                self.brightness_drag_left_x = Some(track_left_x);
                let pct =
                    ((ev.local_position.x.get() / QS_BRIGHTNESS_TRACK_W).clamp(0.0, 1.0)) * 100.0;
                apply_brightness_percent(
                    &mut self.brightness,
                    self.state.brightness_target_idx,
                    pct,
                    ctx.bridge_mut(),
                );
            }
            QuickMenuMsg::QsBrightnessScroll(sc) => {
                let step = -scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let Some((target, _)) = active_brightness_target(
                    self.brightness.as_ref(),
                    self.state.brightness_target_idx,
                ) else {
                    return;
                };
                let step_pct = f32::from(self.config.brightness_step_pct.clamp(1, 15));
                let next = (target.percent() + (step as f32) * step_pct).clamp(1.0, 100.0);
                apply_brightness_percent(
                    &mut self.brightness,
                    self.state.brightness_target_idx,
                    next,
                    ctx.bridge_mut(),
                );
            }
            QuickMenuMsg::QsBrightnessCycleTarget => {
                let total = self.brightness.as_ref().map_or(0, brightness_target_count);
                if total > 1 {
                    self.state.brightness_target_idx =
                        (self.state.brightness_target_idx + 1) % total;
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            QuickMenuMsg::BrightnessDragMove(ev) => {
                let Some(track_left_x) = self.brightness_drag_left_x else {
                    return;
                };
                let pct = (((ev.position.x.get() - track_left_x) / QS_BRIGHTNESS_TRACK_W)
                    .clamp(0.0, 1.0))
                    * 100.0;
                apply_brightness_percent(
                    &mut self.brightness,
                    self.state.brightness_target_idx,
                    pct,
                    ctx.bridge_mut(),
                );
            }
            QuickMenuMsg::BrightnessDragEnd(ev) => {
                let Some(track_left_x) = self.brightness_drag_left_x.take() else {
                    return;
                };
                let pct = (((ev.position.x.get() - track_left_x) / QS_BRIGHTNESS_TRACK_W)
                    .clamp(0.0, 1.0))
                    * 100.0;
                apply_brightness_percent(
                    &mut self.brightness,
                    self.state.brightness_target_idx,
                    pct,
                    ctx.bridge_mut(),
                );
            }
            QuickMenuMsg::ToolboxLaunch(ipc_target) => {
                // Hide immediately before launching screen tools so Quick Menu never enters screencopy.
                self.close_popup_immediate(ctx);
                ctx.emit_action(HostAction::DispatchIpc {
                    target: ipc_target.to_owned(),
                    action: IpcAction::Toggle,
                    args: String::new(),
                });
            }
            QuickMenuMsg::SpriteClick => self.state.interact_sprite(),
            QuickMenuMsg::SpriteScroll(sc) => {
                let delta = scroll_direction_y(sc);
                let prev = self.state.sprite_pose_idx;
                self.state.scroll_sprite_pose(delta, ctx.bridge_mut());
                if self.state.sprite_pose_idx != prev {
                    self.config.quick_menu_pose = self.state.sprite_pose_idx;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            QuickMenuMsg::SpriteReactEnd => {
                self.state.mouth_reacting = false;
            }
            QuickMenuMsg::SettingsSelectSection(section) => {
                if self.settings_ui.active_section != section {
                    self.settings_ui.select_section(section);
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            QuickMenuMsg::SettingsRailScroll(sc) => {
                let step = scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let max_scroll =
                    (settings_rail_content_height() - settings_rail_view_h(env)).max(0.0);
                self.settings_ui.rail_scroll_y = (self.settings_ui.rail_scroll_y
                    + (step as f32) * SCROLL_STEP_PX)
                    .clamp(0.0, max_scroll);
            }
            QuickMenuMsg::SettingsListScroll(sc) => {
                let step = scroll_direction_y(sc);
                if step == 0 {
                    return;
                }
                let content_h =
                    settings_list_content_height(env.settings_entries, &self.settings_ui);
                let max_scroll = (content_h - settings_list_view_h(env)).max(0.0);
                self.settings_ui.list_scroll_y = (self.settings_ui.list_scroll_y
                    + (step as f32) * SCROLL_STEP_PX)
                    .clamp(0.0, max_scroll);
            }
            QuickMenuMsg::SettingToggle { key } => {
                self.settings_ui.unfocus_inputs();
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::Toggle,
                });
            }
            QuickMenuMsg::SettingStep { key, delta } => {
                self.settings_ui.unfocus_inputs();
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::Step(delta),
                });
            }
            QuickMenuMsg::SettingToggleDropdown { key } => {
                self.settings_ui.unfocus_inputs();
                if self.settings_ui.open_dropdown.as_deref() == Some(key) {
                    self.settings_ui.open_dropdown = None;
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    self.settings_ui.open_dropdown = Some(key.to_owned());
                    ctx.play_sound(SoundCue::MenuPopup);
                }
                self.clamp_settings_list_scroll(env);
            }
            QuickMenuMsg::SettingSelectDropdown { key, index } => {
                self.settings_ui.open_dropdown = None;
                self.clamp_settings_list_scroll(env);
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::SelectIndex(index),
                });
            }
            QuickMenuMsg::SettingTextFocus { key, initial } => {
                self.settings_ui.open_dropdown = None;
                let needs_init = !self.settings_ui.is_text_focused(key);
                if needs_init {
                    let mut active = ActiveTextInput::new(key, &initial);
                    active.remeasure_cursor(env.fonts, ctx.bridge_mut());
                    self.settings_ui.active_text_input = Some(active);
                } else if let Some(active) = self.settings_ui.active_text_input.as_mut() {
                    active.remeasure_cursor(env.fonts, ctx.bridge_mut());
                }
            }
            QuickMenuMsg::SettingTextApply { key } => {
                let text = if self.settings_ui.is_text_focused(key) {
                    self.settings_ui
                        .active_text_input
                        .take()
                        .map_or_else(String::new, |a| a.input.text().to_owned())
                } else {
                    env.settings_entries
                        .iter()
                        .find(|e| e.key == key)
                        .and_then(|e| match &e.control {
                            SettingControl::TextInput { value, .. } => Some(value.clone()),
                            _ => None,
                        })
                        .unwrap_or_default()
                };
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::ApplyText(text),
                });
            }
            QuickMenuMsg::SettingTextClear { key } => {
                if self.settings_ui.is_text_focused(key) {
                    self.settings_ui.active_text_input = None;
                }
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::ClearText,
                });
            }
            QuickMenuMsg::SettingAction { key } => {
                self.settings_ui.unfocus_inputs();
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::TriggerAction,
                });
            }
            QuickMenuMsg::SettingCycleMetric { key, id } => {
                self.settings_ui.unfocus_inputs();
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::CycleMetric(id),
                });
            }
            QuickMenuMsg::SettingMoveMetric { key, id, delta } => {
                self.settings_ui.unfocus_inputs();
                ctx.emit_action(HostAction::ApplySetting {
                    key: key.to_owned(),
                    value: SettingValue::MoveMetric { id, delta },
                });
            }
            QuickMenuMsg::SettingsKey(ev) => self.handle_settings_key(&ev, env, ctx),
            QuickMenuMsg::SettingsIme(ev) => self.handle_settings_ime(&ev, env, ctx),
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let AppEvent::ClockMenuToggleRequested = ev {
            if self.state.is_popup_open() {
                self.close_popup(ctx);
                ctx.play_sound(SoundCue::MenuPopdown);
            } else {
                self.open_popup(ctx);
                ctx.play_sound(SoundCue::MenuPopup);
            }
        }
    }

    fn on_dbus_result(
        &mut self,
        res: &DbusActionResult,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if res.target.starts_with("/org/freedesktop/login1") {
            self.state.power_error = res.error.as_deref().map(clean_dbus_error);
            if res.error.is_some() {
                ctx.play_sound(SoundCue::DialogError);
            }
            return true;
        }
        false
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match target {
            "quick" | "quickmenu" | "menu" | "power" => {
                let was_open = self.state.is_popup_open();
                let next = resolve_next(was_open, action);
                if next {
                    self.open_popup(ctx);
                } else {
                    self.close_popup(ctx);
                }
                if was_open != self.state.is_popup_open() {
                    ctx.play_sound(if self.state.is_popup_open() {
                        SoundCue::MenuPopup
                    } else {
                        SoundCue::MenuPopdown
                    });
                }
                true
            }
            "toolbox" | "tools" | "tool" => {
                let was_open = self.state.is_popup_open() && self.state.toolbox_open;
                let next = resolve_next(was_open, action);
                if next {
                    self.open_popup(ctx);
                    if !self.state.toolbox_open {
                        self.state.toggle_toolbox_menu();
                    }
                } else {
                    self.close_popup(ctx);
                }
                let now_open = self.state.is_popup_open() && self.state.toolbox_open;
                if was_open != now_open {
                    ctx.play_sound(if now_open {
                        SoundCue::MenuPopup
                    } else {
                        SoundCue::MenuPopdown
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::new()
            .when(env.startup_hydrated, |s| {
                s.with(Dbus::logind(|ev| QuickMenuMsg::LogindEvent(Box::new(ev))))
            })
            .when(!cfg!(test) && self.state.quick_settings_open, |s| {
                s.with(System::brightness().every(Duration::from_secs(2), |snap| {
                    QuickMenuMsg::BrightnessSampled(Box::new(snap))
                }))
            })
            .when(
                self.state.power_menu_open && self.state.has_boot_loader_entries(),
                |s| {
                    s.with(Timer::every(
                        "quick-menu-marquee",
                        Duration::from_millis(200),
                        QuickMenuMsg::MarqueeTick,
                    ))
                },
            )
            .when(self.state.pending_power.is_some(), |s| {
                s.with(Timer::every(
                    "power-countdown",
                    Duration::from_secs(1),
                    QuickMenuMsg::PowerTick,
                ))
            })
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        Surfaces::new().surface_if(self.state.is_popup_visible(), || {
            view::build_quick_menu_surface(self, env)
        })
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating_popup()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.state.is_animating_popup() {
            self.state.advance_popup_animation(now);
            if !self.state.is_popup_visible() {
                self.state.evict_sprite_pixels(ctx.bridge_mut());
            }
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_popup_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.state.is_popup_open() || self.brightness_drag_left_x.is_some() {
            self.close_popup(ctx);
        }
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        matches!(
            msg,
            QuickMenuMsg::ClosePopup
                | QuickMenuMsg::ToolboxLaunch(_)
                | QuickMenuMsg::PowerAction(_)
                | QuickMenuMsg::PowerTick
                | QuickMenuMsg::SettingsKey(_)
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Power,
                "Battery & Power",
                "general.power_countdown_secs",
                "Power Countdown",
                SettingControl::Stepper {
                    value: i64::from(self.config.power_countdown_secs),
                    min: 0,
                    max: 10,
                    step: 1,
                    suffix: "s",
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Battery & Power",
                "system.brightness_step_pct",
                "Brightness Step",
                SettingControl::Stepper {
                    value: i64::from(self.config.brightness_step_pct),
                    min: 1,
                    max: 15,
                    step: 1,
                    suffix: "%",
                },
            ),
            SettingEntry::new(
                SettingsSection::Appearance,
                "Desktop Sprite",
                "sprite.quick_menu_pose",
                "Quick Menu Pose",
                SettingControl::Dropdown {
                    selected: self.config.quick_menu_pose % WITCH_POSES.len(),
                    options: QUICK_MENU_POSE_LABELS
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect(),
                },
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
        match (key, value) {
            ("general.power_countdown_secs", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.power_countdown_secs);
                let next = (cur + delta).clamp(0, 10) as u8;
                if next != self.config.power_countdown_secs {
                    self.config.power_countdown_secs = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("system.brightness_step_pct", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.brightness_step_pct);
                let next = (cur + delta).clamp(1, 15) as u8;
                if next != self.config.brightness_step_pct {
                    self.config.brightness_step_pct = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("sprite.quick_menu_pose", SettingValue::SelectIndex(idx)) => {
                let pose = idx % WITCH_POSES.len();
                self.config.quick_menu_pose = pose;
                self.state.set_sprite_pose(pose, ctx.bridge_mut());
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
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
        let next = QuickMenuConfig::from_doc(doc);
        if next == self.config {
            return;
        }
        let prev_pose = self.config.quick_menu_pose;
        self.config = next;
        if prev_pose != self.config.quick_menu_pose {
            self.state
                .set_sprite_pose(self.config.quick_menu_pose, ctx.bridge_mut());
        }
        self.settings_ui.open_dropdown = None;
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = QuickMenuConfig::default();
        self.settings_ui.open_dropdown = None;
        self.settings_ui.unfocus_inputs();
        self.settings_ui.list_scroll_y = 0.0;
        self.state
            .set_sprite_pose(self.config.quick_menu_pose, ctx.bridge_mut());
    }
}

fn power_lifecycle_cue(action: PowerAction) -> SoundCue {
    match action {
        PowerAction::Lock => SoundCue::ToggleOff,
        PowerAction::Logout => SoundCue::DesktopLogout,
        PowerAction::Suspend
        | PowerAction::Hibernate
        | PowerAction::HybridSleep
        | PowerAction::SuspendThenHibernate => SoundCue::SuspendStart,
        PowerAction::PowerOff
        | PowerAction::Reboot
        | PowerAction::RebootToFirmware
        | PowerAction::BootMenu
        | PowerAction::RebootToEntry
        | PowerAction::SoftReboot
        | PowerAction::Halt => SoundCue::SystemShutdown,
    }
}

fn refresh_power_capabilities_if_empty(state: &mut QuickMenuState, bridge: &dyn RuntimeBridge) {
    let caps = &state.logind.power_capabilities;
    let empty = !caps.power_off.is_supported()
        && !caps.reboot.is_supported()
        && !caps.suspend.is_supported()
        && !caps.hibernate.is_supported();
    if empty
        && let Ok(dbus) = bridge.dbus()
        && let Some(snap) = dbus.logind().cached_snapshot()
    {
        state.logind = snap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::config::MetricPlacement;
    use sina_core::layout::Viewport;
    use sina_core::palette::{CATPPUCCIN_MOCHA, PaletteRole};
    use sina_core::settings::{QuickSettingTile, ToolboxEntry};
    use sina_core::sounds::SoundEngine;
    use sina_core::types::{BarHoverTarget, ThemeFonts};
    use sina_core::widget::SharedSnapshots;
    use waywi::desktop::icons::XdgIconLookup;

    struct DummyBridge {
        caps: Capabilities,
        mem: MemoryConfig,
    }

    impl DummyBridge {
        fn new() -> Self {
            Self {
                caps: Capabilities::default(),
                mem: MemoryConfig::balanced(),
            }
        }
    }

    impl RuntimeBridge for DummyBridge {
        fn quit(&mut self) {}
        fn trim_memory(&mut self) {}
        fn capabilities(&self) -> &Capabilities {
            &self.caps
        }
        fn outputs(&self) -> &[OutputInfo] {
            &[]
        }
        fn memory_config(&self) -> &MemoryConfig {
            &self.mem
        }
        fn focus(&mut self, _surface: SurfaceKey, _element: ElementKey) {}
        fn blur(&mut self, _surface: SurfaceKey) {}
        fn load_image(&mut self, _path: &Path) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_bytes_sized(
            &mut self,
            _bytes: &[u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn load_raw_image(
            &mut self,
            _width: u32,
            _height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _retention: AssetRetention) -> bool {
            true
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            true
        }
        fn unload_image(&mut self, _asset: ImageAsset) -> bool {
            true
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn dbus(&self) -> Result<&waywi::dbus::DbusClient> {
            Err(Error::invalid_state("stub bridge"))
        }
        fn set_backlight_percent(&mut self, _device_name: &str, _percent: f32) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_text(&mut self, _text: &str) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret_text(&mut self, _text: &str) -> Result<()> {
            Ok(())
        }
        fn set_clipboard(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn activate_toplevel(&mut self, _id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            Ok(())
        }
        fn measure_text_cursor(
            &mut self,
            _text: &str,
            _font: &Font,
            _font_size: waywi::geometry::LogicalPx,
            _cursor_byte: usize,
        ) -> waywi::text::TextCursorMetrics {
            waywi::text::TextCursorMetrics::default()
        }
    }

    fn make_env<'a>(
        fonts: &'a ThemeFonts,
        snaps: &'a SharedSnapshots,
        pins: &'a AssetPinSet,
        cache: &'a PathAssetCache,
        quick_tiles: &'a [QuickSettingTile],
        toolbox_entries: &'a [ToolboxEntry],
        settings_entries: &'a [SettingEntry],
    ) -> HostEnv<'a> {
        HostEnv {
            viewport: Viewport::default(),
            palette: &CATPPUCCIN_MOCHA,
            fonts,
            anim: AnimConfig::default(),
            snapshots: snaps,
            pinned_assets: pins,
            asset_cache: cache,
            startup_hydrated: true,
            bar_occluded: false,
            has_open_bar_popup: false,
            caffeine_active: false,
            clock_24h: true,
            clock_alt: false,
            clock_slide_pinned: false,
            tray_count: 0,
            hovered_bar: BarHoverTarget::None,
            hover_anchor_x: None,
            last_picked_color: None,
            active_tool_badge: None,
            share_picker_active: false,
            share_picker_popup_open: false,
            show_mpris: true,
            quick_tiles,
            toolbox_entries,
            settings_entries,
        }
    }

    #[test]
    fn clock_toggle_and_ipc_emit_clock_slide_pin_updates() {
        let fonts = ThemeFonts::default();
        let snaps = SharedSnapshots::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::default();
        let env = make_env(&fonts, &snaps, &pins, &cache, &[], &[], &[]);

        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::new(true, true);
        let mut icons = XdgIconLookup::new();
        let mut asset_cache = PathAssetCache::default();

        let doc = TomlDoc::new();
        let mut widget = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            QuickMenuWidget::init(&doc, &env, &mut ctx)
        };

        let (_, actions) = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            widget.on_app_event(&AppEvent::ClockMenuToggleRequested, &env, &mut ctx);
            ctx.into_parts()
        };
        assert!(widget.is_popup_open());
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateClockSlidePinned(true)))
        );

        let (_, actions) = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            assert!(widget.on_ipc("toolbox", IpcAction::Open, "", &env, &mut ctx));
            ctx.into_parts()
        };
        assert!(widget.is_popup_open() && widget.state.toolbox_open);
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateClockSlidePinned(true)))
        );

        let (_, actions) = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            assert!(widget.on_ipc("quick", IpcAction::Close, "", &env, &mut ctx));
            ctx.into_parts()
        };
        assert!(!widget.is_popup_open());
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::UpdateClockSlidePinned(false)))
        );
    }

    #[test]
    fn quick_tiles_toolbox_and_dynamic_settings_emit_host_actions() {
        let fonts = ThemeFonts::default();
        let snaps = SharedSnapshots::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::default();
        let tiles = [QuickSettingTile {
            id: "caffeine",
            icon: "\u{f0f4}",
            title: "Awake",
            status: String::from("Off"),
            active: false,
            accent: PaletteRole::Peach,
            has_secondary_action: false,
        }];
        let tools = [ToolboxEntry {
            id: "screenshot",
            ipc_target: "screenshot",
            icon: "\u{f030}",
            label: "Screenshot",
            accent: PaletteRole::Accent,
        }];
        let settings = [
            SettingEntry::new(
                SettingsSection::Appearance,
                "Wallpaper",
                "wallpaper.path",
                "Path",
                SettingControl::TextInput {
                    value: String::from("/tmp/a.png"),
                    placeholder: "Set custom wallpaper path",
                    error: Some(String::from("Not found")),
                },
            ),
            SettingEntry::new(
                SettingsSection::Bar,
                "Metrics",
                "bar.metric.cpu",
                "CPU",
                SettingControl::MetricSlot {
                    id: MetricWidgetId::Cpu,
                    placement: MetricPlacement::Bar,
                    can_move_up: false,
                    can_move_down: true,
                },
            ),
        ];
        let env = make_env(&fonts, &snaps, &pins, &cache, &tiles, &tools, &settings);

        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::new(true, true);
        let mut icons = XdgIconLookup::new();
        let mut asset_cache = PathAssetCache::default();

        let doc = TomlDoc::new();
        let mut widget = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            QuickMenuWidget::init(&doc, &env, &mut ctx)
        };

        // Quick tile click -> HostAction::TriggerQuickTile
        let (_, actions) = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            widget.update(
                QuickMenuMsg::QsTileClick {
                    tile_id: "caffeine",
                    button: MouseButton::Left,
                },
                &env,
                &mut ctx,
            );
            ctx.into_parts()
        };
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::TriggerQuickTile {
                tile_id: "caffeine",
                button: MouseButton::Left
            }
        )));

        // Toolbox launch -> HostAction::DispatchIpc
        let (_, actions) = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            widget.update(QuickMenuMsg::ToolboxLaunch("screenshot"), &env, &mut ctx);
            ctx.into_parts()
        };
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::DispatchIpc {
                target,
                action: IpcAction::Toggle,
                ..
            } if target == "screenshot"
        )));

        // Generic text input focus + apply -> HostAction::ApplySetting
        let (_, actions) = {
            let mut ctx = WidgetCtx::new(
                &mut bridge,
                &mut sounds,
                false,
                &mut icons,
                &mut asset_cache,
            );
            widget.update(
                QuickMenuMsg::SettingTextFocus {
                    key: "wallpaper.path",
                    initial: String::from("/tmp/new.png"),
                },
                &env,
                &mut ctx,
            );
            widget.update(
                QuickMenuMsg::SettingTextApply {
                    key: "wallpaper.path",
                },
                &env,
                &mut ctx,
            );
            ctx.into_parts()
        };
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::ApplySetting {
                key,
                value: SettingValue::ApplyText(v)
            } if key == "wallpaper.path" && v == "/tmp/new.png"
        )));

        // Internal hover does not affect top bar; closing popup does.
        assert!(!widget.affects_bar(&QuickMenuMsg::Hover(QuickMenuHover::Sprite)));
        assert!(widget.affects_bar(&QuickMenuMsg::ClosePopup));

        // Dynamic Settings height includes error line cleanly.
        widget
            .settings_ui
            .select_section(SettingsSection::Appearance);
        assert!(settings_list_content_height(&settings, &widget.settings_ui) > 60.0);
    }
}
