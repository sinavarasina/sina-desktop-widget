//! Pure state machine and `[lockscreen]` configuration for the native Wayland lockscreen.

use sina_core::config::TomlDoc;
use sina_core::secret::zeroize_string;
use waywi::pam::{PamAuthOptions, PamEvent, PamStatus, SecretString, pam_service_exists};
use waywi::prelude::*;

/// Candidate PAM service names probed in order when `[lockscreen] pam_service` is empty.
const DEFAULT_PAM_CANDIDATES: &[&str] = &[
    "sina-lock",
    "swaylock",
    "hyprlock",
    "login",
    "system-auth",
    "common-auth",
];

/// Persistent `[lockscreen]` settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockscreenConfig {
    /// Explicit PAM service name (`/etc/pam.d/<service>`). Empty = auto-probe standard services.
    pub pam_service: String,
    /// Enable parallel `fprintd` fingerprint verification while locked.
    pub enable_fingerprint: bool,
    /// Show compact MPRIS now-playing badge on the lockscreen.
    pub show_media: bool,
    /// Background wallpaper dimming percentage (`0..=85`) applied via `Image::tint`.
    pub wallpaper_dim_percent: u8,
    /// Optional lockscreen wallpaper path (falls back to `[wallpaper] path`).
    pub wallpaper_path: String,
}

impl Default for LockscreenConfig {
    fn default() -> Self {
        Self {
            pam_service: String::new(),
            enable_fingerprint: true,
            show_media: true,
            wallpaper_dim_percent: 45,
            wallpaper_path: String::new(),
        }
    }
}

impl LockscreenConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(svc) = doc.get_str("lockscreen", "pam_service") {
            cfg.pam_service = svc.trim().to_owned();
        }
        if let Some(fp) = doc.get_bool("lockscreen", "fingerprint") {
            cfg.enable_fingerprint = fp;
        }
        if let Some(media) = doc.get_bool("lockscreen", "show_media") {
            cfg.show_media = media;
        }
        if let Some(dim) = doc.get_i64("lockscreen", "wallpaper_dim_percent") {
            cfg.wallpaper_dim_percent = dim.clamp(0, 85) as u8;
        }
        if let Some(path) = doc
            .get_str("lockscreen", "wallpaper_path")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| doc.get_str("wallpaper", "path"))
        {
            cfg.wallpaper_path = path.trim().to_owned();
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_str("lockscreen", "pam_service", &self.pam_service);
        doc.set_bool("lockscreen", "fingerprint", self.enable_fingerprint);
        doc.set_bool("lockscreen", "show_media", self.show_media);
        doc.set_int(
            "lockscreen",
            "wallpaper_dim_percent",
            i64::from(self.wallpaper_dim_percent),
        );
    }

    /// Resolves the effective PAM service name, probing standard installed `/etc/pam.d/*` services
    /// when none is configured explicitly.
    #[must_use]
    pub fn resolve_pam_service(&self) -> String {
        let explicit = self.pam_service.trim();
        if !explicit.is_empty() {
            return explicit.to_owned();
        }
        for &candidate in DEFAULT_PAM_CANDIDATES {
            if pam_service_exists(candidate) {
                return candidate.to_owned();
            }
        }
        String::from("login")
    }

    /// Computes multiplicative `Image::tint` dimming color for the lockscreen wallpaper.
    #[must_use]
    pub fn resolve_wallpaper_tint(&self) -> Color {
        let dim = self.wallpaper_dim_percent.min(85);
        let scale = 1.0 - f32::from(dim) / 100.0;
        let ch = (255.0 * scale).round().clamp(24.0, 255.0) as u8;
        Color::rgba(ch, ch, ch, 255)
    }
}

/// Interactive hover targets on the lockscreen card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LockscreenHover {
    #[default]
    None,
    ToggleEcho,
    Submit,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
}

/// Detected runtime availability of `fprintd` fingerprint authentication on this host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FprintAvailability {
    #[default]
    Unknown,
    /// Reader detected and at least one finger is enrolled for the current user.
    Available,
    /// Reader detected via `fprintd`, but no fingers are enrolled for the current user.
    NoEnrolledFingers,
    /// `fprintd` service is not installed/running or no fingerprint reader hardware exists.
    Unavailable,
}

impl FprintAvailability {
    #[must_use]
    pub const fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }

    #[must_use]
    pub const fn status_label(self) -> &'static str {
        match self {
            Self::Unknown => "Checking\u{2026}",
            Self::Available => "Available",
            Self::NoEnrolledFingers => "No Enrolled",
            Self::Unavailable => "Unavailable",
        }
    }
}

/// Compact MPRIS media summary displayed on the lockscreen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockMediaInfo {
    pub service_name: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// Runtime state of the native `ext-session-lock-v1` lockscreen.
#[derive(Debug)]
pub struct LockscreenState {
    pub locked: bool,
    pub compositor_locked: bool,
    pub username: String,
    pub input: TextInputState,
    pub show_password: bool,
    pub cursor_x: f32,
    pub pam_in_flight: bool,
    pub pam_attempt_seq: u64,
    pub pam_service: String,
    pub pending_secret: Option<SecretString>,
    /// True once the initial upfront password prompt has been consumed by PAM.
    pub pam_initial_prompt_consumed: bool,
    /// Active interactive follow-up PAM prompt `(message, echo)` (e.g. OTP / 2FA).
    pub pam_prompt: Option<(String, bool)>,
    pub status_message: Option<String>,
    pub error_message: Option<String>,
    pub fprint_availability: FprintAvailability,
    pub fprint_ready: bool,
    pub fprint_disabled: bool,
    pub fprint_finger_present: bool,
    pub fprint_status: Option<String>,
    pub media: Option<LockMediaInfo>,
    pub bg_asset: Option<ImageAsset>,
}

impl Default for LockscreenState {
    fn default() -> Self {
        let username = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("user"));
        Self {
            locked: false,
            compositor_locked: false,
            username,
            input: TextInputState::new(),
            show_password: false,
            cursor_x: 0.0,
            pam_in_flight: false,
            pam_attempt_seq: 0,
            pam_service: String::from("login"),
            pending_secret: None,
            pam_initial_prompt_consumed: false,
            pam_prompt: None,
            status_message: None,
            error_message: None,
            fprint_availability: FprintAvailability::Unknown,
            fprint_ready: false,
            fprint_disabled: false,
            fprint_finger_present: false,
            fprint_status: None,
            media: None,
            bg_asset: None,
        }
    }
}

impl LockscreenState {
    /// Returns the masked or plain text currently shown inside the password input box.
    #[must_use]
    pub fn visible_text(&self) -> String {
        let echo = self.show_password || self.pam_prompt.as_ref().is_some_and(|(_, e)| *e);
        if echo {
            self.input.display_text()
        } else {
            "\u{2022}".repeat(self.input.text().chars().count())
        }
    }

    /// Returns the active input placeholder label.
    #[must_use]
    pub fn prompt_placeholder(&self) -> &str {
        if self.pam_in_flight && self.pam_prompt.is_none() {
            "Verifying..."
        } else if let Some((ref msg, _)) = self.pam_prompt {
            let trimmed = msg.trim();
            if trimmed.is_empty() {
                "Enter response..."
            } else {
                trimmed
            }
        } else {
            "Password..."
        }
    }

    /// Enters the locked state, clearing any stale secrets and error banners.
    pub fn begin_lock(&mut self, pam_service: String) {
        self.clear_input_zeroized();
        self.locked = true;
        self.compositor_locked = false;
        self.show_password = false;
        self.pam_in_flight = false;
        self.pam_service = pam_service;
        self.pending_secret = None;
        self.pam_initial_prompt_consumed = false;
        self.pam_prompt = None;
        self.status_message = None;
        self.error_message = None;
        self.fprint_ready = false;
        self.fprint_disabled = false;
        self.fprint_finger_present = false;
        self.fprint_status = None;
    }

    /// Exits the locked state cleanly and returns any loaded background wallpaper asset.
    pub fn unlock_and_reset(&mut self) -> Option<ImageAsset> {
        self.clear_input_zeroized();
        self.locked = false;
        self.compositor_locked = false;
        self.show_password = false;
        self.pam_in_flight = false;
        self.pending_secret = None;
        self.pam_initial_prompt_consumed = false;
        self.pam_prompt = None;
        self.status_message = None;
        self.error_message = None;
        self.fprint_ready = false;
        self.fprint_finger_present = false;
        self.fprint_status = None;
        self.bg_asset.take()
    }

    /// Volatile-zeroizes the input buffer before clearing it.
    pub fn clear_input_zeroized(&mut self) {
        let mut raw = self.input.text().to_owned();
        zeroize_string(&mut raw);
        self.input.clear();
        self.cursor_x = 0.0;
    }

    /// Takes the current input buffer as a [`SecretString`], zeroizing the UI buffer immediately.
    pub fn take_input_secret(&mut self) -> SecretString {
        let raw = self.input.text().to_owned();
        self.clear_input_zeroized();
        SecretString::new(raw)
    }

    /// Starts a PAM authentication attempt with `secret` queued as the initial password response.
    pub fn start_pam_attempt(&mut self, secret: SecretString) {
        self.pam_attempt_seq = self.pam_attempt_seq.wrapping_add(1);
        self.pam_in_flight = true;
        self.pam_initial_prompt_consumed = false;
        self.pam_prompt = None;
        self.error_message = None;
        self.status_message = Some(String::from("Authenticating..."));
        self.pending_secret = Some(secret);
    }

    /// Builds [`PamAuthOptions`] for the current locked user and service.
    ///
    /// Disables `pam_acct_mgmt` (`check_account = false`) to match `swaylock` / `hyprlock`:
    /// screen-locker `/etc/pam.d/*` configs typically define only `auth` rules without `account`
    /// stacks, which otherwise fall through to `/etc/pam.d/other` (`pam_deny.so`) and reject valid
    /// passwords.
    #[must_use]
    pub fn pam_options(&self) -> PamAuthOptions {
        let mut opts = PamAuthOptions::new(self.pam_service.clone(), self.username.clone())
            .check_account(false);
        if let Ok(display) = std::env::var("WAYLAND_DISPLAY")
            && !display.trim().is_empty()
        {
            opts = opts.xdisplay(display);
        }
        opts
    }

    /// Processes a [`PamEvent`]; returns `true` when authentication succeeded and the session
    /// should unlock.
    pub fn handle_pam_event(&mut self, ev: PamEvent) -> bool {
        match ev {
            PamEvent::Prompt { message, echo } => {
                // `Pam::authenticate_with_response` queues the password upfront and still notifies
                // the UI when PAM requests the first `EchoOff` prompt; only surface follow-up
                // prompts (e.g. OTP / 2FA) as interactive input requests.
                if !echo && self.pending_secret.is_some() && !self.pam_initial_prompt_consumed {
                    self.pam_initial_prompt_consumed = true;
                    return false;
                }
                self.pam_prompt = Some((message, echo));
                self.status_message = None;
                false
            }
            PamEvent::Info(msg) => {
                let trimmed = msg.trim();
                if !trimmed.is_empty() {
                    self.status_message = Some(trimmed.to_owned());
                }
                false
            }
            PamEvent::ErrorMsg(msg) => {
                let trimmed = msg.trim();
                if !trimmed.is_empty() {
                    self.error_message = Some(trimmed.to_owned());
                }
                false
            }
            PamEvent::Authenticated => {
                self.pam_in_flight = false;
                self.pending_secret = None;
                self.pam_prompt = None;
                true
            }
            PamEvent::Failed { status, message } => {
                self.pam_in_flight = false;
                self.pending_secret = None;
                self.pam_prompt = None;
                self.status_message = None;
                self.error_message = Some(match status {
                    PamStatus::AuthError => String::from("Authentication failed"),
                    PamStatus::MaxTries => String::from("Too many attempts"),
                    PamStatus::AccountExpired => String::from("Account expired"),
                    _ if !message.trim().is_empty() => message.trim().to_owned(),
                    _ => String::from("Authentication failed"),
                });
                false
            }
            PamEvent::Cancelled => {
                self.pam_in_flight = false;
                self.pending_secret = None;
                self.pam_prompt = None;
                self.status_message = None;
                false
            }
            _ => false,
        }
    }

    /// Processes an `fprintd` [`FprintEvent`]; returns `true` on verified fingerprint match.
    pub fn handle_fprint_event(&mut self, ev: FprintEvent) -> bool {
        match ev {
            FprintEvent::Ready { .. } => {
                self.fprint_ready = true;
                self.fprint_status = Some(String::from("Touch fingerprint sensor"));
                false
            }
            FprintEvent::SensorState { finger_present, .. } => {
                self.fprint_finger_present = finger_present;
                if finger_present {
                    self.fprint_status = Some(String::from("Scanning fingerprint..."));
                }
                false
            }
            FprintEvent::VerifyStatus { result, .. } => match result {
                FprintVerifyResult::Match => {
                    self.fprint_status = Some(String::from("Fingerprint matched"));
                    true
                }
                FprintVerifyResult::NoMatch => {
                    self.fprint_status = Some(String::from("Fingerprint did not match"));
                    false
                }
                FprintVerifyResult::RetryScan | FprintVerifyResult::RemoveAndRetry => {
                    self.fprint_status = Some(String::from("Remove finger and try again"));
                    false
                }
                FprintVerifyResult::FingerNotCentered => {
                    self.fprint_status = Some(String::from("Center finger on sensor"));
                    false
                }
                FprintVerifyResult::SwipeTooShort => {
                    self.fprint_status = Some(String::from("Swipe too short — retry"));
                    false
                }
                FprintVerifyResult::Disconnected | FprintVerifyResult::UnknownError => {
                    self.fprint_ready = false;
                    self.fprint_disabled = true;
                    self.fprint_status = None;
                    false
                }
                _ => false,
            },
            FprintEvent::Error(_) => {
                // Gracefully disable fprintd on hosts without enrolled fingers or hardware.
                self.fprint_ready = false;
                self.fprint_disabled = true;
                self.fprint_status = None;
                false
            }
            _ => false,
        }
    }
}
