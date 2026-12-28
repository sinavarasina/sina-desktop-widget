//! Modular native Wayland `ext-session-lock-v1` lockscreen widget backed by `waywi::pam`
//! (Linux-PAM runtime loader) and `Dbus::fprint_verify` (`fprintd`).

pub mod state;
mod view;

use sina_core::config::{TomlDoc, expand_tilde_path};
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::IpcAction;
use sina_core::widget::{AppEvent, HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

pub use state::{
    FprintAvailability, LockMediaInfo, LockscreenConfig, LockscreenHover, LockscreenState,
};

/// Local MVU messages handled by [`LockscreenWidget`].
#[derive(Debug, Clone)]
pub enum LockscreenMsg {
    SessionLock(SessionLockEvent),
    Pam(PamEvent),
    FprintProbed(FprintAvailability),
    Fprint(FprintEvent),
    Mpris(Box<MprisEvent>),
    Key(KeyEvent),
    Ime(ImeEvent),
    ToggleEcho,
    Submit,
    Hover(LockscreenHover),
    Leave(LockscreenHover),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
}

/// Native Wayland session lockscreen widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct LockscreenWidget {
    pub config: LockscreenConfig,
    pub state: LockscreenState,
    pub hover: LockscreenHover,
}

impl LockscreenWidget {
    /// Activates the native `ext-session-lock-v1` lockscreen immediately.
    pub fn lock(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, LockscreenMsg>) {
        if self.state.locked {
            return;
        }
        ctx.close_other_overlays(Self::ID);
        ctx.close_other_screen_tools(Self::ID);
        let service = self.config.resolve_pam_service();
        self.state.begin_lock(service);
        self.hover = LockscreenHover::None;

        // Lazily load lockscreen wallpaper if configured (reclaimed on unlock for 0 B idle RAM).
        let raw_path = self.config.wallpaper_path.trim();
        if !raw_path.is_empty() {
            let resolved = expand_tilde_path(raw_path);
            if resolved.is_file()
                && let Ok(asset) = ctx.bridge_mut().load_image(&resolved)
            {
                let _ = ctx
                    .bridge_mut()
                    .set_image_retention(asset, AssetRetention::ReclaimAfterPresent);
                self.state.bg_asset = Some(asset);
            }
        }

        if let Ok(dbus) = ctx.bridge().dbus() {
            let _ = dbus.logind().set_locked_hint(None, true);
            let _ = dbus.screensaver().set_server_active(true);
        }
        let _ = env;
        ctx.play_sound(SoundCue::ToggleOff);
    }

    fn unlock(&mut self, ctx: &mut WidgetCtx<'_, LockscreenMsg>) {
        if !self.state.locked {
            return;
        }
        if let Some(bg) = self.state.unlock_and_reset() {
            // Evict decoded pixels/GPU texture only — never `unload_image`, because `waywi`'s
            // asset cache deduplicates by path and `widget-wallpaper` may hold the same `AssetId`.
            let _ = ctx.bridge_mut().evict_image_pixels(bg);
        }
        self.hover = LockscreenHover::None;
        if let Ok(dbus) = ctx.bridge().dbus() {
            let _ = dbus.logind().set_locked_hint(None, false);
            let _ = dbus.screensaver().set_server_active(false);
        }
        ctx.emit_event(AppEvent::SessionUnlocked);
        ctx.play_sound(SoundCue::ToggleOn);
    }

    fn remeasure_cursor(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, LockscreenMsg>) {
        let display = self.state.visible_text();
        let byte_idx = if self.state.show_password
            || self.state.pam_prompt.as_ref().is_some_and(|(_, e)| *e)
        {
            self.state.input.cursor_bytes().min(display.len())
        } else {
            let chars_before = self.state.input.text()[..self.state.input.cursor_bytes()]
                .chars()
                .count();
            chars_before * '\u{2022}'.len_utf8()
        };
        let metrics =
            ctx.bridge_mut()
                .measure_text_cursor(&display, &env.fonts.ui, px(12.0), byte_idx);
        self.state.cursor_x = metrics.cursor_x.get();
    }

    fn handle_submit(&mut self, ctx: &mut WidgetCtx<'_, LockscreenMsg>) {
        if !self.state.locked {
            return;
        }
        // If PAM is waiting on a follow-up prompt (e.g. 2FA/OTP), submit response directly.
        if self.state.pam_in_flight && self.state.pam_prompt.is_some() {
            let secret = self.state.take_input_secret();
            self.state.pam_prompt = None;
            self.state.status_message = Some(String::from("Verifying..."));
            if let Ok(pam) = ctx.bridge().pam() {
                let _ = pam.submit_response(secret);
            }
            return;
        }
        if self.state.pam_in_flight {
            return;
        }
        let secret = self.state.take_input_secret();
        if secret.is_empty() {
            self.state.error_message = Some(String::from("Enter password"));
            ctx.play_sound(SoundCue::DialogError);
            return;
        }
        self.state.start_pam_attempt(secret);
    }

    fn handle_key(
        &mut self,
        ev: KeyEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, LockscreenMsg>,
    ) {
        if !self.state.locked {
            return;
        }
        if ev.key == Key::Tab {
            self.state.show_password = !self.state.show_password;
            self.remeasure_cursor(env, ctx);
            return;
        }
        match self.state.input.handle_key(&ev) {
            TextInputOutcome::Submitted => self.handle_submit(ctx),
            TextInputOutcome::Cancelled => {
                self.state.clear_input_zeroized();
                self.state.error_message = None;
            }
            TextInputOutcome::Edited => {
                self.state.error_message = None;
                self.remeasure_cursor(env, ctx);
            }
            TextInputOutcome::CursorMoved => {
                self.remeasure_cursor(env, ctx);
            }
            TextInputOutcome::Unchanged => {}
        }
    }

    fn handle_ime(
        &mut self,
        ev: ImeEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, LockscreenMsg>,
    ) {
        if !self.state.locked {
            return;
        }
        let outcome = self.state.input.handle_ime(&ev);
        if outcome.text_changed() {
            self.state.error_message = None;
        }
        if outcome.needs_redraw() {
            self.remeasure_cursor(env, ctx);
        }
    }
}

impl Widget for LockscreenWidget {
    type Msg = LockscreenMsg;

    const ID: &'static str = "lockscreen";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            config: LockscreenConfig::from_doc(doc),
            state: LockscreenState::default(),
            hover: LockscreenHover::None,
        }
    }

    fn on_hydrate(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if cfg!(test) {
            self.state.fprint_availability = FprintAvailability::Unavailable;
            return;
        }
        let username = self.state.username.clone();
        ctx.spawn_blocking(
            move || probe_fprint_availability(&username),
            LockscreenMsg::FprintProbed,
        );
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            LockscreenMsg::SessionLock(ev) => match ev {
                SessionLockEvent::Locked => {
                    self.state.compositor_locked = true;
                }
                SessionLockEvent::Finished => {
                    // Compositor rejected or ended the lock session externally.
                    self.unlock(ctx);
                }
            },
            LockscreenMsg::Pam(ev) => {
                let unlocked = self.state.handle_pam_event(ev);
                if unlocked {
                    self.unlock(ctx);
                } else if self.state.error_message.is_some() {
                    ctx.play_sound(SoundCue::DialogError);
                }
            }
            LockscreenMsg::FprintProbed(avail) => {
                self.state.fprint_availability = avail;
                if !avail.is_available() {
                    self.state.fprint_ready = false;
                    self.state.fprint_disabled = true;
                    self.state.fprint_status = None;
                }
            }
            LockscreenMsg::Fprint(ev) => {
                if self.state.handle_fprint_event(ev) {
                    self.unlock(ctx);
                } else if self.state.fprint_disabled {
                    self.state.fprint_availability = FprintAvailability::Unavailable;
                }
            }
            LockscreenMsg::Mpris(ev) => match *ev {
                MprisEvent::PlayersUpdated(players) => {
                    let active = players
                        .iter()
                        .find(|p| p.status == MprisPlaybackStatus::Playing)
                        .or_else(|| players.first());
                    self.state.media = active.and_then(|p| {
                        let title = p.title.as_deref().unwrap_or("").trim();
                        if title.is_empty() {
                            return None;
                        }
                        Some(LockMediaInfo {
                            service_name: p.service_name.clone(),
                            title: title.to_owned(),
                            artist: p.artist.as_deref().unwrap_or("").trim().to_owned(),
                            playing: p.status == MprisPlaybackStatus::Playing,
                        })
                    });
                }
                MprisEvent::PlayerChanged(p) => {
                    let title = p.title.as_deref().unwrap_or("").trim();
                    let is_current = self
                        .state
                        .media
                        .as_ref()
                        .is_some_and(|m| m.service_name == p.service_name);
                    if p.status == MprisPlaybackStatus::Playing
                        || is_current
                        || self.state.media.is_none()
                    {
                        self.state.media = if title.is_empty() {
                            None
                        } else {
                            Some(LockMediaInfo {
                                service_name: p.service_name,
                                title: title.to_owned(),
                                artist: p.artist.as_deref().unwrap_or("").trim().to_owned(),
                                playing: p.status == MprisPlaybackStatus::Playing,
                            })
                        };
                    }
                }
                MprisEvent::PlayerRemoved { service_name }
                    if self
                        .state
                        .media
                        .as_ref()
                        .is_some_and(|m| m.service_name == service_name) =>
                {
                    self.state.media = None;
                }
                _ => {}
            },
            LockscreenMsg::Key(ev) => self.handle_key(ev, env, ctx),
            LockscreenMsg::Ime(ev) => self.handle_ime(ev, env, ctx),
            LockscreenMsg::ToggleEcho => {
                self.state.show_password = !self.state.show_password;
                self.remeasure_cursor(env, ctx);
            }
            LockscreenMsg::Submit => self.handle_submit(ctx),
            LockscreenMsg::Hover(h) => self.hover = h,
            LockscreenMsg::Leave(h) => {
                if self.hover == h {
                    self.hover = LockscreenHover::None;
                }
            }
            LockscreenMsg::MediaPrev => {
                if let Some(ref media) = self.state.media
                    && let Ok(dbus) = ctx.bridge().dbus()
                {
                    let _ = dbus.mpris().previous(&media.service_name);
                }
            }
            LockscreenMsg::MediaPlayPause => {
                if let Some(ref media) = self.state.media
                    && let Ok(dbus) = ctx.bridge().dbus()
                {
                    let _ = dbus.mpris().play_pause(&media.service_name);
                }
            }
            LockscreenMsg::MediaNext => {
                if let Some(ref media) = self.state.media
                    && let Ok(dbus) = ctx.bridge().dbus()
                {
                    let _ = dbus.mpris().next(&media.service_name);
                }
            }
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(target, "lock" | "lockscreen") {
            return false;
        }
        // Security: IPC can only activate the lockscreen, never bypass/unlock it.
        if matches!(action, IpcAction::Open | IpcAction::Toggle) {
            self.lock(env, ctx);
        }
        true
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if !self.state.locked {
            return Surfaces::none();
        }
        Surfaces::new().surface(view::build_lock_surface(
            &self.state,
            &self.config,
            self.hover,
            env,
        ))
    }

    fn subscriptions(&self, _env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !self.state.locked {
            return Subscriptions::none();
        }
        let mut subs =
            Subscriptions::new().with(SessionLock::subscribe(LockscreenMsg::SessionLock));

        if self.state.pam_in_flight
            && let Some(ref secret) = self.state.pending_secret
        {
            subs = subs.with(Pam::authenticate_with_response(
                self.state.pam_options(),
                secret.clone(),
                LockscreenMsg::Pam,
            ));
        }

        if !cfg!(test)
            && self.config.enable_fingerprint
            && self.state.fprint_availability.is_available()
            && !self.state.fprint_disabled
        {
            subs = subs.with(Dbus::fprint_verify(
                self.state.username.clone(),
                LockscreenMsg::Fprint,
            ));
        }

        if !cfg!(test) && self.config.show_media {
            subs = subs.with(Dbus::mpris(|ev| LockscreenMsg::Mpris(Box::new(ev))));
        }

        subs
    }

    fn is_overlay_open(&self) -> bool {
        self.state.locked
    }

    fn is_opaque_fullscreen(&self) -> bool {
        self.state.locked
    }

    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        false
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Power,
                "Lockscreen",
                "lockscreen.pam_service",
                "PAM Service",
                SettingControl::TextInput {
                    value: self.config.pam_service.clone(),
                    placeholder: "Auto (swaylock / login)",
                    error: None,
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Lockscreen",
                "lockscreen.fingerprint",
                "Fingerprint (fprintd)",
                if self.state.fprint_availability.is_available() {
                    SettingControl::Toggle(self.config.enable_fingerprint)
                } else {
                    SettingControl::Info(self.state.fprint_availability.status_label().to_owned())
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Lockscreen",
                "lockscreen.show_media",
                "Show Media Controls",
                SettingControl::Toggle(self.config.show_media),
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Lockscreen",
                "lockscreen.wallpaper_dim_percent",
                "Background Dimming",
                SettingControl::Stepper {
                    value: i64::from(self.config.wallpaper_dim_percent),
                    min: 0,
                    max: 85,
                    step: 5,
                    suffix: "%",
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
            ("lockscreen.pam_service", SettingValue::ApplyText(raw)) => {
                self.config.pam_service = raw.trim().to_owned();
                ctx.save_config();
                ctx.play_sound(SoundCue::ToggleOn);
                true
            }
            ("lockscreen.pam_service", SettingValue::ClearText) => {
                self.config.pam_service.clear();
                ctx.save_config();
                ctx.play_sound(SoundCue::ToggleOff);
                true
            }
            ("lockscreen.fingerprint", SettingValue::Toggle) => {
                if !self.state.fprint_availability.is_available() {
                    return true;
                }
                self.config.enable_fingerprint = !self.config.enable_fingerprint;
                ctx.save_config();
                ctx.play_sound(if self.config.enable_fingerprint {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("lockscreen.show_media", SettingValue::Toggle) => {
                self.config.show_media = !self.config.show_media;
                ctx.save_config();
                ctx.play_sound(if self.config.show_media {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("lockscreen.wallpaper_dim_percent", SettingValue::Step(delta)) => {
                let next = (i64::from(self.config.wallpaper_dim_percent) + i64::from(*delta) * 5)
                    .clamp(0, 85);
                self.config.wallpaper_dim_percent = next as u8;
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
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.config = LockscreenConfig::from_doc(doc);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = LockscreenConfig::default();
    }
}

/// Probes `fprintd` on a background thread to detect whether a fingerprint reader and enrolled
/// fingers are available for `username` on this host.
fn probe_fprint_availability(username: &str) -> FprintAvailability {
    let dbus = waywi::dbus::DbusClient::new();
    let fprint = dbus.fprint();
    let Ok(devices) = fprint.devices_blocking() else {
        return FprintAvailability::Unavailable;
    };
    if devices.is_empty() {
        return FprintAvailability::Unavailable;
    }
    for dev in &devices {
        if let Ok(fingers) = fprint.list_enrolled_fingers_blocking(&dev.object_path, username)
            && !fingers.is_empty()
        {
            return FprintAvailability::Available;
        }
    }
    FprintAvailability::NoEnrolledFingers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_and_computes_wallpaper_dim_tint() {
        let mut doc = TomlDoc::new();
        let cfg = LockscreenConfig {
            pam_service: String::from("swaylock"),
            enable_fingerprint: false,
            show_media: false,
            wallpaper_dim_percent: 60,
            wallpaper_path: String::new(),
        };
        cfg.write_to_doc(&mut doc);
        let parsed = LockscreenConfig::from_doc(&doc);
        assert_eq!(parsed.pam_service, "swaylock");
        assert!(!parsed.enable_fingerprint);
        assert!(!parsed.show_media);
        assert_eq!(parsed.wallpaper_dim_percent, 60);
        assert_eq!(parsed.resolve_pam_service(), "swaylock");

        let tint = parsed.resolve_wallpaper_tint();
        assert_eq!(tint.a, 255);
        assert!(tint.r < 120 && tint.r == tint.g && tint.g == tint.b);
    }

    #[test]
    fn pam_failure_allows_retry_and_success_or_fprint_match_unlocks() {
        let mut state = LockscreenState::default();
        state.begin_lock(String::from("swaylock"));
        assert!(state.locked);
        assert!(
            !state.pam_options().check_account,
            "screen-locker PAM services (swaylock/hyprlock) omit account stacks and must not run pam_acct_mgmt"
        );

        state.start_pam_attempt(SecretString::new(String::from("wrong")));
        assert!(state.pam_in_flight);
        // First EchoOff prompt is answered automatically by the upfront secret.
        assert!(!state.handle_pam_event(PamEvent::Prompt {
            message: String::from("Password: "),
            echo: false,
        }));
        assert!(state.pam_prompt.is_none());
        assert!(!state.handle_pam_event(PamEvent::Failed {
            status: PamStatus::AuthError,
            message: String::from("bad password"),
        }));
        assert!(!state.pam_in_flight);
        assert!(state.error_message.is_some());
        assert!(state.locked);

        // Retry succeeds via PAM.
        state.start_pam_attempt(SecretString::new(String::from("correct")));
        assert!(state.handle_pam_event(PamEvent::Authenticated));

        // Fingerprint match unlocks directly too.
        state.begin_lock(String::from("login"));
        assert!(!state.handle_fprint_event(FprintEvent::Ready {
            device_path: String::from("/net/reactivated/Fprint/Device/0"),
        }));
        assert!(state.fprint_ready);
        assert!(state.handle_fprint_event(FprintEvent::VerifyStatus {
            result: FprintVerifyResult::Match,
            done: true,
        }));
    }
}
