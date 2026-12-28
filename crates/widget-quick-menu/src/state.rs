//! Quick Menu state, persistent config, logind power capability mapping, local hover state,
//! generic Settings drawer UI state, and lazy-decoded Yuki Nagato witch portrait assets.

use std::time::{Duration, Instant};

use sina_core::anim::RevealAnim;
use sina_core::config::TomlDoc;
use sina_core::palette::ThemePalette;
use sina_core::settings::SettingsSection;
use sina_core::types::ThemeFonts;
use sina_core::widget::RuntimeBridge;
use waywi::dbus::{LogindPowerCapabilities, PowerActionSupport};
use waywi::prelude::*;

pub const QUICK_MENU_WIDTH: f32 = 396.0;
pub const POWER_COUNTDOWN_SECS: u8 = 3;
pub const DEFAULT_BRIGHTNESS_STEP_PCT: u8 = 5;
pub const QUICK_MENU_POSE_LABELS: [&str; 3] = ["Profile Right", "3/4 Right", "Front View"];

// Embed ONLY the 1x PNG files needed for the 3 scrollable witch poses (~185 KB total).
// At ~0.50x display scale, 1x sources avoid >2x single-pass downscale aliasing.
// Only the active pose is decoded at a time; scrolling or closing evicts old pixels to 0 B.

// Pose 0: `21_witch_profile_right` (side profile, facing right)
const WITCH21_BASE: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/21_witch_profile_right/base_body.png"
);
const WITCH21_EYE_PRIMARY: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/21_witch_profile_right/expressions/expr01_witchhat_profile_looking_forward_eyes_strip.png"
);
const WITCH21_EYE_ALT: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/21_witch_profile_right/expressions/expr02_witchhat_profile_side_glance_viewer_eyes_strip.png"
);
const WITCH21_MOUTH: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/21_witch_profile_right/expressions/expr01_witchhat_profile_looking_forward_mouth_strip.png"
);

// Pose 1: `20_witch_3q_right` (3/4 angle, turning toward viewer)
const WITCH20_BASE: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/20_witch_3q_right/base_body.png"
);
const WITCH20_EYE_PRIMARY: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/20_witch_3q_right/expressions/expr01_witchhat_neutral_calm_eyes_strip.png"
);
const WITCH20_EYE_ALT: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/20_witch_3q_right/expressions/expr06_witchhat_side_glance_viewer_eyes_strip.png"
);
const WITCH20_MOUTH_PRIMARY: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/20_witch_3q_right/expressions/expr01_witchhat_neutral_calm_mouth_strip.png"
);
const WITCH20_MOUTH_ALT: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/20_witch_3q_right/expressions/expr06_witchhat_side_glance_viewer_mouth_strip.png"
);

// Pose 2: `19_witch_front_standard` (facing front straight at viewer)
const WITCH19_BASE: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/19_witch_front_standard/base_body.png"
);
const WITCH19_EYE_PRIMARY: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/19_witch_front_standard/expressions/expr01_witchhat_neutral_calm_eyes_strip.png"
);
const WITCH19_EYE_ALT: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/19_witch_front_standard/expressions/expr04_witchhat_gentle_smile_eyes_strip.png"
);
const WITCH19_MOUTH_PRIMARY: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/19_witch_front_standard/expressions/expr01_witchhat_neutral_calm_mouth_strip.png"
);
const WITCH19_MOUTH_ALT: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_yakusoku_psp_portraits/19_witch_front_standard/expressions/expr04_witchhat_gentle_smile_mouth_strip.png"
);

#[derive(Debug, Clone, Copy)]
pub struct WitchPoseSpec {
    pub base_w: f32,
    pub base_h: f32,
    pub eye_x: f32,
    pub eye_y: f32,
    pub eye_w: f32,
    pub eye_h: f32,
    pub mouth_x: f32,
    pub mouth_y: f32,
    pub mouth_w: f32,
    pub mouth_h: f32,
    pub base_png: &'static [u8],
    pub eye_primary_png: &'static [u8],
    pub eye_alt_png: &'static [u8],
    pub mouth_primary_png: &'static [u8],
    pub mouth_alt_png: Option<&'static [u8]>,
}

/// Scroll order: side profile (`21`) -> 3/4 view (`20`) -> front view (`19`).
pub const WITCH_POSES: [WitchPoseSpec; 3] = [
    WitchPoseSpec {
        base_w: 327.0,
        base_h: 336.0,
        eye_x: 184.0,
        eye_y: 127.0,
        eye_w: 34.0,
        eye_h: 42.0,
        mouth_x: 200.0,
        mouth_y: 175.0,
        mouth_w: 10.0,
        mouth_h: 18.0,
        base_png: WITCH21_BASE,
        eye_primary_png: WITCH21_EYE_PRIMARY,
        eye_alt_png: WITCH21_EYE_ALT,
        mouth_primary_png: WITCH21_MOUTH,
        mouth_alt_png: None,
    },
    WitchPoseSpec {
        base_w: 352.0,
        base_h: 346.0,
        eye_x: 143.0,
        eye_y: 145.0,
        eye_w: 74.0,
        eye_h: 42.0,
        mouth_x: 183.0,
        mouth_y: 185.0,
        mouth_w: 10.0,
        mouth_h: 18.0,
        base_png: WITCH20_BASE,
        eye_primary_png: WITCH20_EYE_PRIMARY,
        eye_alt_png: WITCH20_EYE_ALT,
        mouth_primary_png: WITCH20_MOUTH_PRIMARY,
        mouth_alt_png: Some(WITCH20_MOUTH_ALT),
    },
    WitchPoseSpec {
        base_w: 326.0,
        base_h: 349.0,
        eye_x: 125.0,
        eye_y: 148.0,
        eye_w: 82.0,
        eye_h: 42.0,
        mouth_x: 157.0,
        mouth_y: 188.0,
        mouth_w: 18.0,
        mouth_h: 18.0,
        base_png: WITCH19_BASE,
        eye_primary_png: WITCH19_EYE_PRIMARY,
        eye_alt_png: WITCH19_EYE_ALT,
        mouth_primary_png: WITCH19_MOUTH_PRIMARY,
        mouth_alt_png: Some(WITCH19_MOUTH_ALT),
    },
];

/// Eye gaze / expression toggle available for the active Quick Status witch pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YukiGaze {
    #[default]
    LookingForward,
    SideGlanceViewer,
}

/// Decoded layered sprite assets cached lazily per witch pose.
#[derive(Debug, Clone)]
pub struct YukiSpriteAssets {
    pub base: ImageAsset,
    pub eye_forward: SpriteSheet,
    pub eye_glance: SpriteSheet,
    pub mouth: SpriteSheet,
    pub mouth_alt: Option<SpriteSheet>,
}

impl YukiSpriteAssets {
    /// Lazily decodes the embedded PNGs for `spec` and builds timed blink & mouth `SpriteSheet`s.
    pub fn load(spec: &WitchPoseSpec, bridge: &mut dyn RuntimeBridge) -> Option<Self> {
        let base = bridge.load_image_static(spec.base_png).ok()?;
        let eye_fwd_asset = bridge.load_image_static(spec.eye_primary_png).ok()?;
        let eye_glc_asset = bridge.load_image_static(spec.eye_alt_png).ok()?;
        let mouth_asset = bridge.load_image_static(spec.mouth_primary_png).ok()?;

        let make_mouth_sheet = |asset: ImageAsset| {
            SpriteSheet::new(asset)
                .frame_size(
                    px(spec.mouth_w).ceil_u32().max(1),
                    px(spec.mouth_h).ceil_u32().max(1),
                )
                .timed_animation(
                    "react",
                    [
                        (1, Duration::from_millis(90)),
                        (2, Duration::from_millis(150)),
                        (1, Duration::from_millis(90)),
                        (0, Duration::from_millis(60)),
                    ],
                    PlaybackMode::Once,
                )
        };

        let mouth_alt = match spec.mouth_alt_png {
            Some(bytes) => Some(make_mouth_sheet(bridge.load_image_static(bytes).ok()?)),
            None => None,
        };

        let eye_forward = SpriteSheet::new(eye_fwd_asset)
            .frame_size(
                px(spec.eye_w).ceil_u32().max(1),
                px(spec.eye_h).ceil_u32().max(1),
            )
            .timed_animation(
                "blink",
                [
                    (0, Duration::from_millis(3600)),
                    (1, Duration::from_millis(70)),
                    (2, Duration::from_millis(110)),
                    (1, Duration::from_millis(70)),
                ],
                PlaybackMode::Loop,
            );

        let eye_glance = SpriteSheet::new(eye_glc_asset)
            .frame_size(
                px(spec.eye_w).ceil_u32().max(1),
                px(spec.eye_h).ceil_u32().max(1),
            )
            .timed_animation(
                "blink",
                [
                    (0, Duration::from_millis(2900)),
                    (1, Duration::from_millis(70)),
                    (2, Duration::from_millis(110)),
                    (1, Duration::from_millis(70)),
                ],
                PlaybackMode::Loop,
            );

        Some(Self {
            base,
            eye_forward,
            eye_glance,
            mouth: make_mouth_sheet(mouth_asset),
            mouth_alt,
        })
    }

    pub fn evict_pixels(&self, bridge: &mut dyn RuntimeBridge) {
        // Best-effort pixel eviction when switching poses or closing Quick Menu.
        let _ = bridge.evict_image_pixels(self.base);
        // Best-effort pixel eviction for eye forward sheet.
        let _ = bridge.evict_image_pixels(self.eye_forward.asset);
        // Best-effort pixel eviction for eye glance sheet.
        let _ = bridge.evict_image_pixels(self.eye_glance.asset);
        // Best-effort pixel eviction for primary mouth sheet.
        let _ = bridge.evict_image_pixels(self.mouth.asset);
        if let Some(ref alt) = self.mouth_alt {
            // Best-effort pixel eviction for alt mouth sheet.
            let _ = bridge.evict_image_pixels(alt.asset);
        }
    }
}

/// System power actions driven by `waywi`'s `org.freedesktop.login1` capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerAction {
    PowerOff,
    Reboot,
    RebootToFirmware,
    BootMenu,
    RebootToEntry,
    SoftReboot,
    Suspend,
    Hibernate,
    HybridSleep,
    SuspendThenHibernate,
    Halt,
    Lock,
    Logout,
}

impl PowerAction {
    pub const ALL: [Self; 12] = [
        Self::PowerOff,
        Self::Reboot,
        Self::RebootToFirmware,
        Self::BootMenu,
        Self::SoftReboot,
        Self::Suspend,
        Self::Hibernate,
        Self::HybridSleep,
        Self::SuspendThenHibernate,
        Self::Halt,
        Self::Lock,
        Self::Logout,
    ];

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::PowerOff => "\u{f011}",
            Self::Reboot => "\u{f021}",
            Self::RebootToFirmware => "\u{f2db}",
            Self::BootMenu => "\u{f0cb}",
            Self::RebootToEntry => "\u{f109}",
            Self::SoftReboot => "\u{f0e2}",
            Self::Suspend => "\u{f186}",
            Self::Hibernate => "\u{f2dc}",
            Self::HybridSleep => "\u{f0c2}",
            Self::SuspendThenHibernate => "\u{f252}",
            Self::Halt => "\u{f28d}",
            Self::Lock => "\u{f023}",
            Self::Logout => "\u{f2f5}",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PowerOff => "Power Off",
            Self::Reboot => "Reboot",
            Self::RebootToFirmware => "UEFI Setup",
            Self::BootMenu => "Boot Menu",
            Self::RebootToEntry => "Boot Entry",
            Self::SoftReboot => "Soft Reboot",
            Self::Suspend => "Suspend",
            Self::Hibernate => "Hibernate",
            Self::HybridSleep => "Hybrid Sleep",
            Self::SuspendThenHibernate => "Suspend->Hibernate",
            Self::Halt => "Halt",
            Self::Lock => "Lock",
            Self::Logout => "Logout",
        }
    }

    #[must_use]
    pub const fn accent(self, palette: &ThemePalette) -> Color {
        match self {
            Self::PowerOff | Self::Halt => palette.red,
            Self::Reboot | Self::SoftReboot | Self::RebootToEntry => palette.accent,
            Self::RebootToFirmware | Self::BootMenu | Self::Suspend | Self::Hibernate => {
                palette.blue
            }
            Self::HybridSleep | Self::SuspendThenHibernate => palette.subtext1,
            Self::Lock => palette.accent,
            Self::Logout => palette.text,
        }
    }

    #[must_use]
    pub const fn support(self, caps: &LogindPowerCapabilities) -> PowerActionSupport {
        match self {
            Self::PowerOff => caps.power_off,
            Self::Reboot => caps.reboot,
            Self::RebootToFirmware => caps.reboot_to_firmware_setup,
            Self::BootMenu => caps.reboot_to_boot_loader_menu,
            Self::RebootToEntry => caps.reboot_to_boot_loader_entry,
            Self::SoftReboot => caps.soft_reboot,
            Self::Suspend => caps.suspend,
            Self::Hibernate => caps.hibernate,
            Self::HybridSleep => caps.hybrid_sleep,
            Self::SuspendThenHibernate => caps.suspend_then_hibernate,
            Self::Halt => caps.halt,
            // Locking & terminating the active session are always exposed in the Power strip.
            Self::Lock | Self::Logout => PowerActionSupport::Yes,
        }
    }

    /// Returns all actions supported by the current host according to `LogindPowerCapabilities`.
    #[must_use]
    pub fn supported_actions(caps: &LogindPowerCapabilities) -> Vec<(Self, PowerActionSupport)> {
        Self::ALL
            .into_iter()
            .filter_map(|action| {
                let support = action.support(caps);
                support.is_supported().then_some((action, support))
            })
            .collect()
    }
}

/// Scheduled power action waiting on a cancelable countdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingPowerAction {
    pub action: PowerAction,
    pub seconds_left: u8,
}

/// Action rail slots displayed in a scrollable 2-slot vertical window inside Quick Menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickActionSlot {
    QuickSettings,
    Power,
    Toolbox,
    Config,
}

impl QuickActionSlot {
    pub const ALL: [Self; 4] = [
        Self::QuickSettings,
        Self::Power,
        Self::Toolbox,
        Self::Config,
    ];
    pub const VISIBLE: usize = 2;
}

/// Popup-internal hover targets kept strictly local to `widget-quick-menu`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuickMenuHover {
    #[default]
    None,
    ActionIndicator,
    QsToggle,
    PowerToggle,
    PowerCancel,
    PowerAction(PowerAction),
    PowerBootPrev,
    PowerBootNext,
    PowerBootArm,
    PowerBootClear,
    PowerBootNow,
    ToolboxToggle,
    ToolboxItem(usize),
    SettingsToggle,
    Sprite,
    QsScrollPrev,
    QsScrollNext,
    QsTile(usize),
    QsBrightnessTarget,
    QsBrightnessBar,
    SettingsTab(usize),
    SettingsRow(usize),
    SettingsAction(usize),
    SettingsDropdownOpt(usize, usize),
    SettingsStepperMinus(usize),
    SettingsStepperPlus(usize),
    SettingsTextApply(usize),
    SettingsTextClear(usize),
    SettingsMetricPlace(usize),
    SettingsMetricUp(usize),
    SettingsMetricDown(usize),
}

/// Persistent settings owned by `widget-quick-menu`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickMenuConfig {
    /// Cancelable power countdown in seconds (`0..=10`, default `3`).
    pub power_countdown_secs: u8,
    /// Brightness scroll step percentage (`1..=15`, default `5`).
    pub brightness_step_pct: u8,
    /// Quick Menu witch portrait pose (`0..=2`, default `0`).
    pub quick_menu_pose: usize,
}

impl Default for QuickMenuConfig {
    fn default() -> Self {
        Self {
            power_countdown_secs: POWER_COUNTDOWN_SECS,
            brightness_step_pct: DEFAULT_BRIGHTNESS_STEP_PCT,
            quick_menu_pose: 0,
        }
    }
}

impl QuickMenuConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(secs) = doc.get_u8_clamped("general", "power_countdown_secs", 0, 10) {
            cfg.power_countdown_secs = secs;
        }
        if let Some(step) = doc.get_u8_clamped("system", "brightness_step_pct", 1, 15) {
            cfg.brightness_step_pct = step;
        }
        if let Some(pose) = doc.get_i64("sprite", "quick_menu_pose")
            && pose >= 0
        {
            cfg.quick_menu_pose = (pose as usize) % WITCH_POSES.len();
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_int(
            "general",
            "power_countdown_secs",
            i64::from(self.power_countdown_secs.min(10)),
        );
        doc.set_int(
            "system",
            "brightness_step_pct",
            i64::from(self.brightness_step_pct.clamp(1, 15)),
        );
        doc.set_int(
            "sprite",
            "quick_menu_pose",
            (self.quick_menu_pose % WITCH_POSES.len()) as i64,
        );
    }
}

/// Reusable focused text-input buffer keyed by `SettingEntry::key`.
#[derive(Debug, Clone)]
pub struct ActiveTextInput {
    pub key: String,
    pub input: TextInputState,
    pub cursor_x: f32,
}

impl ActiveTextInput {
    #[must_use]
    pub fn new(key: impl Into<String>, initial: &str) -> Self {
        let mut input = TextInputState::new();
        input.set_text(initial);
        Self {
            key: key.into(),
            input,
            cursor_x: 0.0,
        }
    }

    pub fn remeasure_cursor(&mut self, fonts: &ThemeFonts, bridge: &mut dyn RuntimeBridge) {
        let display = self.input.display_text();
        let cursor_byte = self.input.display_cursor_bytes();
        let metrics = bridge.measure_text_cursor(&display, &fonts.ui, px(9.5), cursor_byte);
        self.cursor_x = metrics.cursor_x.get();
    }
}

/// Interactive UI state for the dynamic Quick Menu Settings drawer.
#[derive(Debug, Default)]
pub struct SettingsUiState {
    pub active_section: SettingsSection,
    pub rail_scroll_y: f32,
    pub list_scroll_y: f32,
    pub open_dropdown: Option<String>,
    pub active_text_input: Option<ActiveTextInput>,
}

impl SettingsUiState {
    pub fn select_section(&mut self, section: SettingsSection) {
        if self.active_section != section {
            self.active_section = section;
            self.list_scroll_y = 0.0;
            self.open_dropdown = None;
            self.active_text_input = None;
        }
    }

    pub fn unfocus_inputs(&mut self) {
        self.active_text_input = None;
    }

    #[must_use]
    pub fn is_text_focused(&self, key: &str) -> bool {
        self.active_text_input
            .as_ref()
            .is_some_and(|active| active.key == key)
    }
}

#[derive(Debug)]
pub struct QuickMenuState {
    pub popup_anim: RevealAnim,
    pub quick_settings_open: bool,
    pub power_menu_open: bool,
    pub settings_open: bool,
    pub toolbox_open: bool,
    /// Scroll window offset (`0..=max_action_scroll()`) into [`QuickActionSlot::ALL`].
    pub action_scroll: usize,
    /// Horizontal scroll offset (logical px) for the Quick Settings tile deck.
    pub qs_scroll_x: f32,
    /// Active display brightness target index across internal backlights + external DDC monitors.
    pub brightness_target_idx: usize,
    /// Selected index into `logind.boot_loader_entries` for one-shot next-boot control.
    pub boot_entry_idx: usize,
    /// Marquee tick counter for long `boot_loader_entries` names inside the Power card.
    pub boot_marquee_tick: u32,
    pub pending_power: Option<PendingPowerAction>,
    pub logind: LogindSnapshot,
    pub power_error: Option<String>,
    pub username: String,
    pub gaze: YukiGaze,
    pub mouth_reacting: bool,
    pub sprite_pose_idx: usize,
    pub sprite_assets: Option<YukiSpriteAssets>,
    cached_sprite_poses: [Option<YukiSpriteAssets>; 3],
}

impl Default for QuickMenuState {
    fn default() -> Self {
        let username = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("user"));

        Self {
            popup_anim: RevealAnim::popup(),
            quick_settings_open: false,
            power_menu_open: false,
            settings_open: false,
            toolbox_open: false,
            action_scroll: 0,
            qs_scroll_x: 0.0,
            brightness_target_idx: 0,
            boot_entry_idx: 0,
            boot_marquee_tick: 0,
            pending_power: None,
            logind: LogindSnapshot::default(),
            power_error: None,
            username,
            gaze: YukiGaze::LookingForward,
            mouth_reacting: false,
            sprite_pose_idx: 0,
            sprite_assets: None,
            cached_sprite_poses: [None, None, None],
        }
    }
}

impl QuickMenuState {
    #[must_use]
    pub fn current_pose_spec(&self) -> WitchPoseSpec {
        WITCH_POSES[self.sprite_pose_idx % WITCH_POSES.len()]
    }

    #[must_use]
    pub const fn is_popup_open(&self) -> bool {
        self.popup_anim.is_open()
    }

    #[must_use]
    pub fn popup_progress(&self) -> f32 {
        self.popup_anim.progress()
    }

    #[must_use]
    pub fn is_popup_visible(&self) -> bool {
        self.popup_anim.is_visible()
    }

    #[must_use]
    pub const fn is_animating_popup(&self) -> bool {
        self.popup_anim.is_animating()
    }

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    fn load_or_cached_pose(
        &mut self,
        idx: usize,
        bridge: &mut dyn RuntimeBridge,
    ) -> Option<YukiSpriteAssets> {
        let slot = idx % WITCH_POSES.len();
        if let Some(ref cached) = self.cached_sprite_poses[slot] {
            return Some(cached.clone());
        }
        let loaded = YukiSpriteAssets::load(&WITCH_POSES[slot], bridge)?;
        self.cached_sprite_poses[slot] = Some(loaded.clone());
        Some(loaded)
    }

    pub fn ensure_sprite_loaded(&mut self, bridge: &mut dyn RuntimeBridge) {
        if self.sprite_assets.is_none() {
            let idx = self.sprite_pose_idx % WITCH_POSES.len();
            self.sprite_assets = self.load_or_cached_pose(idx, bridge);
        }
    }

    /// Scrolls through the 3 witch poses (`21_profile` <-> `20_3q` <-> `19_front`), lazily decoding
    /// the newly active pose and immediately evicting the previous pose's RGBA8 pixels.
    pub fn scroll_sprite_pose(&mut self, delta: i32, bridge: &mut dyn RuntimeBridge) {
        if delta == 0 {
            return;
        }
        let len = WITCH_POSES.len();
        let next_idx = if delta > 0 {
            (self.sprite_pose_idx + 1) % len
        } else {
            (self.sprite_pose_idx + len - 1) % len
        };
        if next_idx == self.sprite_pose_idx {
            return;
        }
        if let Some(ref prev) = self.sprite_assets {
            prev.evict_pixels(bridge);
        }
        self.sprite_pose_idx = next_idx;
        self.sprite_assets = self.load_or_cached_pose(next_idx, bridge);
        self.mouth_reacting = false;
    }

    /// Sets the active Quick Menu witch pose by index (`0..=2`), evicting old pixels when loaded.
    pub fn set_sprite_pose(&mut self, idx: usize, bridge: &mut dyn RuntimeBridge) {
        let target = idx % WITCH_POSES.len();
        if target == self.sprite_pose_idx {
            return;
        }
        if let Some(ref prev) = self.sprite_assets {
            prev.evict_pixels(bridge);
        }
        self.sprite_pose_idx = target;
        if self.popup_anim.is_open() || self.sprite_assets.is_some() {
            self.sprite_assets = self.load_or_cached_pose(target, bridge);
        }
        self.mouth_reacting = false;
    }

    /// Evicts decoded RGBA8 sprite pixels back to compressed PNG bytes while closed.
    pub fn evict_sprite_pixels(&self, bridge: &mut dyn RuntimeBridge) {
        if let Some(ref assets) = self.sprite_assets {
            assets.evict_pixels(bridge);
        }
    }

    pub fn open_popup(&mut self, bridge: &mut dyn RuntimeBridge) {
        self.popup_anim.set_open(true);
        self.power_error = None;
        self.ensure_sprite_loaded(bridge);
    }

    pub fn close_popup(&mut self) {
        self.popup_anim.set_open(false);
        self.quick_settings_open = false;
        self.power_menu_open = false;
        self.settings_open = false;
        self.toolbox_open = false;
        self.pending_power = None;
        self.mouth_reacting = false;
    }

    /// Instantly hides Quick Menu without closing animation (prevents fading UI in screencopy).
    pub fn close_popup_immediate(&mut self) {
        self.popup_anim = RevealAnim::popup();
        self.quick_settings_open = false;
        self.power_menu_open = false;
        self.settings_open = false;
        self.toolbox_open = false;
        self.pending_power = None;
        self.mouth_reacting = false;
    }

    pub fn start_power_countdown_secs(&mut self, action: PowerAction, secs: u8) {
        self.power_error = None;
        self.pending_power = Some(PendingPowerAction {
            action,
            seconds_left: secs.max(1),
        });
    }

    pub fn cancel_power_countdown(&mut self) {
        self.pending_power = None;
    }

    pub fn toggle_quick_settings(&mut self) {
        self.quick_settings_open = !self.quick_settings_open;
        if self.quick_settings_open {
            self.power_menu_open = false;
            self.settings_open = false;
            self.toolbox_open = false;
        }
        self.power_error = None;
    }

    pub fn toggle_power_menu(&mut self) {
        self.power_menu_open = !self.power_menu_open;
        if self.power_menu_open {
            self.quick_settings_open = false;
            self.settings_open = false;
            self.toolbox_open = false;
            self.boot_marquee_tick = 0;
        }
        self.power_error = None;
    }

    pub fn toggle_settings_menu(&mut self) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            self.quick_settings_open = false;
            self.power_menu_open = false;
            self.toolbox_open = false;
        }
        self.power_error = None;
    }

    pub fn toggle_toolbox_menu(&mut self) {
        self.toolbox_open = !self.toolbox_open;
        if self.toolbox_open {
            self.quick_settings_open = false;
            self.settings_open = false;
            self.power_menu_open = false;
        }
        self.power_error = None;
    }

    #[must_use]
    pub fn has_boot_loader_entries(&self) -> bool {
        !self.logind.boot_loader_entries.is_empty()
            && self
                .logind
                .power_capabilities
                .reboot_to_boot_loader_entry
                .is_supported()
    }

    #[must_use]
    pub fn selected_boot_entry(&self) -> Option<&str> {
        let len = self.logind.boot_loader_entries.len();
        if len == 0 {
            return None;
        }
        Some(self.logind.boot_loader_entries[self.boot_entry_idx % len].as_str())
    }

    pub fn cycle_boot_entry(&mut self, delta: i32) {
        let len = self.logind.boot_loader_entries.len();
        if len <= 1 || delta == 0 {
            return;
        }
        let cur = self.boot_entry_idx % len;
        self.boot_entry_idx = if delta > 0 {
            (cur + 1) % len
        } else {
            (cur + len - 1) % len
        };
        self.boot_marquee_tick = 0;
    }

    pub fn advance_boot_marquee(&mut self) {
        self.boot_marquee_tick = self.boot_marquee_tick.wrapping_add(1);
    }

    #[must_use]
    pub const fn max_action_scroll() -> usize {
        QuickActionSlot::ALL
            .len()
            .saturating_sub(QuickActionSlot::VISIBLE)
    }

    #[must_use]
    pub const fn has_actions_above(&self) -> bool {
        self.action_scroll > 0
    }

    #[must_use]
    pub const fn has_actions_below(&self) -> bool {
        self.action_scroll + QuickActionSlot::VISIBLE < QuickActionSlot::ALL.len()
    }

    #[must_use]
    pub fn visible_action_slots(&self) -> [QuickActionSlot; QuickActionSlot::VISIBLE] {
        let start = self.action_scroll.min(Self::max_action_scroll());
        [QuickActionSlot::ALL[start], QuickActionSlot::ALL[start + 1]]
    }

    /// Scrolls the 2-slot left action rail by `delta` (`>0` reveals items below, `<0` reveals items above).
    pub fn scroll_actions(&mut self, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        let max_scroll = Self::max_action_scroll();
        let next = if delta > 0 {
            (self.action_scroll + 1).min(max_scroll)
        } else {
            self.action_scroll.saturating_sub(1)
        };
        if next != self.action_scroll {
            self.action_scroll = next;
            true
        } else {
            false
        }
    }

    /// Cycles the action rail on click of the scroll indicator bar.
    pub fn cycle_action_scroll(&mut self) -> bool {
        let max_scroll = Self::max_action_scroll();
        if max_scroll == 0 {
            return false;
        }
        self.action_scroll = if self.action_scroll < max_scroll {
            self.action_scroll + 1
        } else {
            0
        };
        true
    }

    pub fn interact_sprite(&mut self) {
        self.gaze = match self.gaze {
            YukiGaze::LookingForward => YukiGaze::SideGlanceViewer,
            YukiGaze::SideGlanceViewer => YukiGaze::LookingForward,
        };
        self.mouth_reacting = true;
    }

    #[must_use]
    pub fn supported_power_actions(&self) -> Vec<(PowerAction, PowerActionSupport)> {
        PowerAction::supported_actions(&self.logind.power_capabilities)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_power_actions_filters_by_real_logind_capabilities() {
        let mut caps = LogindPowerCapabilities::default();
        caps.power_off = PowerActionSupport::Yes;
        caps.reboot = PowerActionSupport::Challenge;
        caps.reboot_to_firmware_setup = PowerActionSupport::No;
        caps.reboot_to_boot_loader_menu = PowerActionSupport::NotAvailable;
        caps.suspend = PowerActionSupport::Yes;
        caps.hibernate = PowerActionSupport::NotAvailable;
        caps.hybrid_sleep = PowerActionSupport::NotAvailable;
        caps.suspend_then_hibernate = PowerActionSupport::No;
        caps.soft_reboot = PowerActionSupport::Yes;
        caps.halt = PowerActionSupport::NotAvailable;

        let actions = PowerAction::supported_actions(&caps);
        let kinds: Vec<PowerAction> = actions.iter().map(|(a, _)| *a).collect();
        assert_eq!(
            kinds,
            vec![
                PowerAction::PowerOff,
                PowerAction::Reboot,
                PowerAction::SoftReboot,
                PowerAction::Suspend,
                PowerAction::Lock,
                PowerAction::Logout,
            ]
        );
        assert!(actions[1].1.needs_auth());
        assert!(!actions[0].1.needs_auth());
    }

    #[test]
    fn quick_menu_config_round_trips_and_clamps() {
        let cfg = QuickMenuConfig {
            power_countdown_secs: 6,
            brightness_step_pct: 10,
            quick_menu_pose: 2,
        };
        let mut doc = TomlDoc::new();
        cfg.write_to_doc(&mut doc);
        let reparsed = TomlDoc::parse(&doc.to_toml());
        assert_eq!(QuickMenuConfig::from_doc(&reparsed), cfg);

        let clamped_doc = TomlDoc::parse(
            "[general]\npower_countdown_secs = 99\n[system]\nbrightness_step_pct = 50\n[sprite]\nquick_menu_pose = 5\n",
        );
        let clamped = QuickMenuConfig::from_doc(&clamped_doc);
        assert_eq!(clamped.power_countdown_secs, 10);
        assert_eq!(clamped.brightness_step_pct, 15);
        assert_eq!(clamped.quick_menu_pose, 2);
    }

    #[test]
    fn action_rail_scroll_and_panel_toggles_are_mutually_exclusive() {
        let mut st = QuickMenuState::default();
        assert_eq!(
            st.visible_action_slots(),
            [QuickActionSlot::QuickSettings, QuickActionSlot::Power]
        );
        assert!(st.scroll_actions(1));
        assert!(st.has_actions_above());
        assert!(st.has_actions_below());
        assert!(st.scroll_actions(1));
        assert!(!st.has_actions_below());
        assert!(st.cycle_action_scroll());
        assert_eq!(st.action_scroll, 0);

        st.toggle_quick_settings();
        assert!(st.quick_settings_open);
        st.toggle_power_menu();
        assert!(st.power_menu_open && !st.quick_settings_open);
        st.toggle_settings_menu();
        assert!(st.settings_open && !st.power_menu_open);
        st.toggle_toolbox_menu();
        assert!(st.toolbox_open && !st.settings_open);
    }
}
