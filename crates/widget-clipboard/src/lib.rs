//! Modular Wayland clipboard history, Polkit-gated secret masking, and Caffeine pill widget.

mod bar;
mod popup;
mod state;

#[cfg(not(test))]
use std::collections::HashMap;
use std::time::Instant;

use sina_core::config::TomlDoc;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next};
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::dbus::LowMemorySeverity;
use waywi::prelude::*;

pub use state::{
    ClipboardAuthAction, ClipboardEntry, ClipboardEntryKind, ClipboardPrivacyMode,
    ClipboardSecretMode, ClipboardState, MAX_CLIPBOARD_ENTRIES, PendingClipboardAuth,
    classify_sensitive_text, parse_hex_color, temp_open_image_path,
};

/// Polkit action ID used to authenticate reveal/copy of masked clipboard secrets.
pub const CLIPBOARD_POLKIT_ACTION_ID: &str = "org.freedesktop.policykit.exec";

const MAX_ITEMS_MIN: u16 = 10;
const MAX_ITEMS_MAX: u16 = 100;
const MAX_ITEMS_STEP: u16 = 10;
const MAX_ITEMS_DEFAULT: u16 = 30;

/// Persistent clipboard settings stored under `[clipboard]` (with legacy `[general]` fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardConfig {
    pub secret_mode: ClipboardSecretMode,
    pub mask_secrets: bool,
    pub max_items: u16,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            secret_mode: ClipboardSecretMode::Masked,
            mask_secrets: true,
            max_items: MAX_ITEMS_DEFAULT,
        }
    }
}

/// Popup-internal hover target owned locally by [`ClipboardWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipboardPopupHover {
    #[default]
    None,
    IncognitoToggle,
    Clear,
    Item(u64),
    Open(u64),
    Reveal(u64),
    Pin(u64),
    Delete(u64),
}

/// Scoped messages for [`ClipboardWidget`].
#[derive(Debug, Clone)]
pub enum ClipboardMsg {
    Event(Box<ClipboardEvent>),
    BarHover(BarHoverTarget, bool),
    BarPointerDown(PointerEvent),
    CaffeineClick,
    PopupHover(ClipboardPopupHover),
    PopupLeave(ClipboardPopupHover),
    PopupScroll(ScrollEvent),
    ClosePopup,
    CopyEntry(u64),
    OpenEntry(u64),
    RequestReveal(u64),
    ToggleIncognito,
    CyclePrivacyMode,
    PinEntry(u64),
    DeleteEntry(u64),
    ClearUnpinned,
}

/// Modular clipboard widget implementing [`Widget`].
#[derive(Debug)]
pub struct ClipboardWidget {
    pub state: ClipboardState,
    pub config: ClipboardConfig,
    pub enabled: bool,
    popup_hover: ClipboardPopupHover,
}

impl Default for ClipboardWidget {
    fn default() -> Self {
        Self {
            state: ClipboardState::default(),
            config: ClipboardConfig::default(),
            enabled: true,
            popup_hover: ClipboardPopupHover::None,
        }
    }
}

impl ClipboardWidget {
    fn read_config(doc: &TomlDoc) -> (ClipboardConfig, bool) {
        let secret_mode = doc
            .get_str_or_legacy(
                "clipboard",
                "secret_mode",
                "general",
                "clipboard_secret_mode",
            )
            .and_then(ClipboardSecretMode::parse)
            .unwrap_or_default();
        let mask_secrets = doc
            .get_bool_or_legacy(
                "clipboard",
                "mask_secrets",
                "general",
                "clipboard_mask_secrets",
            )
            .unwrap_or(true);
        let max_items = doc
            .get_i64_or_legacy("clipboard", "max_items", "general", "clipboard_max_items")
            .map_or(MAX_ITEMS_DEFAULT, |n| {
                n.clamp(i64::from(MAX_ITEMS_MIN), i64::from(MAX_ITEMS_MAX)) as u16
            });
        let enabled = doc
            .get_bool_or_legacy("clipboard", "enabled", "widgets", "show_clipboard")
            .unwrap_or(true);
        (
            ClipboardConfig {
                secret_mode,
                mask_secrets,
                max_items,
            },
            enabled,
        )
    }

    fn apply_secret_mode_policy(&mut self, mode: ClipboardSecretMode) {
        if self.state.privacy_mode == ClipboardPrivacyMode::Paused {
            if mode == ClipboardSecretMode::NoMemorySaved {
                self.state.purge_and_zeroize_secrets();
            }
        } else {
            self.state.set_privacy_mode(mode.to_privacy_mode());
        }
    }

    fn close_popup_with_cancel(
        &mut self,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, ClipboardMsg>,
    ) {
        if let Some(pending) = self.state.take_pending_auth()
            && let Ok(dbus) = ctx.bridge().dbus()
        {
            // Best-effort cancellation of in-flight Polkit auth dialog on popup close.
            let _ = dbus.polkit().cancel_check_authorization(&pending.cancel_id);
        }
        self.popup_hover = ClipboardPopupHover::None;
        self.state.close_popup();
        if !self.state.is_popup_visible() {
            self.state.evict_thumbs(env, ctx.bridge_mut());
        }
    }

    fn handle_bar_pointer(
        &mut self,
        ev: PointerEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, ClipboardMsg>,
    ) {
        match ev.button {
            Some(MouseButton::Left) => {
                if self.state.is_popup_open() {
                    self.close_popup_with_cancel(env, ctx);
                    ctx.play_sound(SoundCue::MenuPopdown);
                } else {
                    ctx.close_other_overlays(Self::ID);
                    self.state.popup_left_x = (ev.position.x.get() - 160.0)
                        .clamp(8.0, (env.viewport.bar_width - 336.0).max(8.0));
                    self.state.ensure_thumbs_loaded(ctx.bridge_mut());
                    self.state.open_popup();
                    ctx.play_sound(SoundCue::MenuPopup);
                }
            }
            Some(MouseButton::Right) => {
                ctx.emit_action(HostAction::ToggleCaffeine);
            }
            _ => {}
        }
    }

    fn request_auth(
        &mut self,
        id: u64,
        action: ClipboardAuthAction,
        ctx: &mut WidgetCtx<'_, ClipboardMsg>,
    ) {
        if self.state.pending_auth.is_some() || self.state.pending_reveal_id.is_some() {
            return;
        }
        let cancel_id = self.state.begin_auth(id, action);
        #[cfg(not(test))]
        {
            let Ok(dbus) = ctx.bridge().dbus() else {
                self.state.take_pending_auth();
                ctx.play_sound(SoundCue::DialogError);
                return;
            };
            // `polkitd` rejects non-empty `details` from non-root callers with `NotAuthorized`.
            // Pass an empty details map so `AllowUserInteraction` invokes the registered Polkit agent.
            let details = HashMap::new();
            let subject = PolkitSubject::current_process();
            if dbus
                .polkit()
                .check_authorization_with(
                    &subject,
                    CLIPBOARD_POLKIT_ACTION_ID,
                    &details,
                    PolkitCheckFlags::ALLOW_USER_INTERACTION,
                    &cancel_id,
                )
                .is_err()
            {
                self.state.take_pending_auth();
                ctx.play_sound(SoundCue::DialogError);
            }
        }
        #[cfg(test)]
        {
            // Headless unit tests drive `on_dbus_result` directly without a live polkitd bus.
            let _ = (cancel_id, ctx);
        }
    }

    fn finish_auth(
        &mut self,
        id: u64,
        action: ClipboardAuthAction,
        authorized: bool,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, ClipboardMsg>,
    ) {
        if !authorized {
            ctx.play_sound(SoundCue::DialogCancel);
            return;
        }
        match action {
            ClipboardAuthAction::Reveal => {
                if self.state.set_entry_revealed(id, true) {
                    ctx.play_sound(SoundCue::ToggleOn);
                }
            }
            ClipboardAuthAction::Copy => {
                if self.state.copy_entry(id, ctx.bridge_mut()) {
                    self.close_popup_with_cancel(env, ctx);
                    ctx.play_sound(SoundCue::ToggleOn);
                }
            }
        }
    }

    fn cycle_privacy_mode(&mut self, ctx: &mut WidgetCtx<'_, ClipboardMsg>) {
        let next = self.state.privacy_mode.cycle_next();
        self.state.set_privacy_mode(next);
        let cue = match next {
            ClipboardPrivacyMode::Masked => SoundCue::ToggleOff,
            ClipboardPrivacyMode::NoSecrets | ClipboardPrivacyMode::Paused => SoundCue::ToggleOn,
        };
        ctx.play_sound(cue);
    }
}

impl Widget for ClipboardWidget {
    type Msg = ClipboardMsg;

    const ID: &'static str = "clipboard";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let (config, enabled) = Self::read_config(doc);
        let mut state = ClipboardState::default();
        state.max_entries = usize::from(config.max_items);
        state.mask_secrets = config.mask_secrets;
        state.set_privacy_mode(config.secret_mode.to_privacy_mode());
        Self {
            state,
            config,
            enabled,
            popup_hover: ClipboardPopupHover::None,
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            ClipboardMsg::Event(ev) => {
                if let ClipboardEvent::Changed(snap) = *ev {
                    self.state.push_snapshot(snap, env, ctx.bridge_mut());
                }
            }
            ClipboardMsg::BarHover(target, entered) => {
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(target));
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(target));
                }
            }
            ClipboardMsg::BarPointerDown(ev) => self.handle_bar_pointer(ev, env, ctx),
            ClipboardMsg::CaffeineClick => {
                ctx.emit_action(HostAction::ToggleCaffeine);
            }
            ClipboardMsg::PopupHover(target) => {
                self.popup_hover = target;
            }
            ClipboardMsg::PopupLeave(target) => {
                if self.popup_hover == target {
                    self.popup_hover = ClipboardPopupHover::None;
                }
            }
            ClipboardMsg::PopupScroll(sc) => {
                let max_scroll = popup::max_clipboard_scroll_y(
                    &self.state.entries,
                    env.viewport.layout.clipboard_max_cards,
                );
                if max_scroll <= 0.0 {
                    self.state.scroll_y = 0.0;
                    return;
                }
                let delta_px = if sc.discrete_y != 0 {
                    (sc.discrete_y as f32) * popup::SCROLL_STEP_PX
                } else {
                    let dy = sc.delta_y.get();
                    if sc.stop_y && dy.abs() <= f32::EPSILON {
                        0.0
                    } else {
                        dy
                    }
                };
                if delta_px.abs() > f32::EPSILON {
                    self.state.scroll_y = (self.state.scroll_y + delta_px).clamp(0.0, max_scroll);
                }
            }
            ClipboardMsg::ClosePopup => {
                if self.state.is_popup_open() {
                    self.close_popup_with_cancel(env, ctx);
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            ClipboardMsg::CopyEntry(id) => {
                if self.state.entry_is_masked(id) {
                    self.request_auth(id, ClipboardAuthAction::Copy, ctx);
                    return;
                }
                if self.state.copy_entry(id, ctx.bridge_mut()) {
                    self.close_popup_with_cancel(env, ctx);
                    ctx.play_sound(SoundCue::ToggleOn);
                }
            }
            ClipboardMsg::OpenEntry(id) => {
                if self.state.open_entry(id, ctx.bridge()) {
                    self.close_popup_with_cancel(env, ctx);
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            ClipboardMsg::RequestReveal(id) => {
                if !self.state.entry_is_sensitive(id) {
                    return;
                }
                if !self.state.entry_is_masked(id) {
                    self.state.set_entry_revealed(id, false);
                    ctx.play_sound(SoundCue::ToggleOff);
                } else {
                    self.request_auth(id, ClipboardAuthAction::Reveal, ctx);
                }
            }
            ClipboardMsg::ToggleIncognito => {
                let next = if self.state.incognito
                    || self.state.privacy_mode == ClipboardPrivacyMode::Paused
                {
                    self.config.secret_mode.to_privacy_mode()
                } else {
                    ClipboardPrivacyMode::Paused
                };
                self.state.set_privacy_mode(next);
                ctx.play_sound(if next == ClipboardPrivacyMode::Paused {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
            }
            ClipboardMsg::CyclePrivacyMode => self.cycle_privacy_mode(ctx),
            ClipboardMsg::PinEntry(id) => {
                if self.state.toggle_pin(id) {
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            ClipboardMsg::DeleteEntry(id) => {
                if self.state.delete_entry(id, env, ctx.bridge_mut()) {
                    let max_scroll = popup::max_clipboard_scroll_y(
                        &self.state.entries,
                        env.viewport.layout.clipboard_max_cards,
                    );
                    self.state.scroll_y = self.state.scroll_y.clamp(0.0, max_scroll);
                    ctx.play_sound(SoundCue::ToggleOff);
                }
            }
            ClipboardMsg::ClearUnpinned => {
                if self.state.clear_unpinned(env, ctx.bridge_mut()) {
                    ctx.play_sound(SoundCue::ToggleOff);
                }
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::LowMemory(low) = ev
            && low.severity() >= LowMemorySeverity::Medium
            && !self.state.is_popup_visible()
        {
            self.state.evict_thumbs_if_idle(env, ctx.bridge_mut());
        }
    }

    fn on_app_event(
        &mut self,
        ev: &sina_core::widget::AppEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let sina_core::widget::AppEvent::WidgetVisibilityChanged {
            key: "widgets.show_clipboard",
            visible,
        } = *ev
        {
            self.enabled = visible;
            if !visible && self.state.is_popup_open() {
                self.close_popup_with_cancel(env, ctx);
            }
        }
    }

    fn on_dbus_result(
        &mut self,
        res: &DbusActionResult,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if let DbusActionReply::PolkitAuth(ref auth) = res.reply
            && res.target == CLIPBOARD_POLKIT_ACTION_ID
        {
            if let Some(pending) = self.state.take_pending_auth() {
                self.finish_auth(pending.id, pending.action, auth.is_authorized, env, ctx);
            }
            return true;
        }
        if res.lane == DbusActionLane::System
            && res.error.is_some()
            && res.target == CLIPBOARD_POLKIT_ACTION_ID
            && self.state.take_pending_auth().is_some()
        {
            ctx.play_sound(SoundCue::DialogError);
            return true;
        }
        false
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(target, "clipboard" | "clip") {
            return false;
        }
        let was_open = self.state.is_popup_open();
        let next = resolve_next(was_open, action);
        if next {
            ctx.close_other_overlays(Self::ID);
            self.state.ensure_thumbs_loaded(ctx.bridge_mut());
            self.state.open_popup();
        } else {
            self.close_popup_with_cancel(env, ctx);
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

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated || !self.enabled {
            return Subscriptions::none();
        }
        Subscriptions::new().with(Clipboard::subscribe_with(
            ClipboardWatchOptions::new()
                .selection(ClipboardSelection::Clipboard)
                .sensitive_policy(self.state.sensitive_policy()),
            |ev| ClipboardMsg::Event(Box::new(ev)),
        ))
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        if !self.enabled {
            return None;
        }
        Some(bar::build_clipboard_pill(&self.state, env))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.state.is_popup_visible() {
            Surfaces::new().surface(popup::build_clipboard_popup_surface(
                &self.state,
                self.popup_hover,
                env,
            ))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        match target {
            BarHoverTarget::ClipboardBar => {
                let n = self.state.entries.len();
                let mode = self.state.privacy_mode.label();
                let caff = if env.caffeine_active { "ON" } else { "OFF" };
                Some(format!(
                    "Clipboard ({n}) · {mode}\nLeft-click: history · Right-click: Awake ({caff})"
                ))
            }
            BarHoverTarget::CaffeineBadge => Some(String::from(
                "Keep-Awake active (idle-inhibit)\nClick to disable",
            )),
            _ => None,
        }
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating_popup()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if self.state.is_animating_popup() {
            self.state.advance_popup_animation(now);
            if !self.state.is_popup_visible() {
                self.state.evict_thumbs(env, ctx.bridge_mut());
            }
        }
    }

    fn is_overlay_open(&self) -> bool {
        self.state.is_popup_open()
    }

    fn close_overlay(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.close_popup_with_cancel(env, ctx);
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            ClipboardMsg::PopupHover(_)
                | ClipboardMsg::PopupLeave(_)
                | ClipboardMsg::PopupScroll(_)
                | ClipboardMsg::RequestReveal(_)
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Tools,
                "Clipboard",
                "clipboard.secret_mode",
                "Secret Mode",
                SettingControl::Dropdown {
                    selected: self.config.secret_mode.index(),
                    options: ClipboardSecretMode::ALL
                        .iter()
                        .map(|m| m.label().to_owned())
                        .collect(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Clipboard",
                "clipboard.mask_secrets",
                "Mask Secrets",
                SettingControl::Toggle(self.config.mask_secrets),
            ),
            SettingEntry::new(
                SettingsSection::Tools,
                "Clipboard",
                "clipboard.max_items",
                "History Max Items",
                SettingControl::Stepper {
                    value: i64::from(self.config.max_items),
                    min: i64::from(MAX_ITEMS_MIN),
                    max: i64::from(MAX_ITEMS_MAX),
                    step: i64::from(MAX_ITEMS_STEP),
                    suffix: "",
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
            ("clipboard.secret_mode", SettingValue::SelectIndex(idx)) => {
                let mode = ClipboardSecretMode::from_index(*idx);
                if mode != self.config.secret_mode {
                    self.config.secret_mode = mode;
                    self.apply_secret_mode_policy(mode);
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("clipboard.mask_secrets", SettingValue::Toggle) => {
                self.config.mask_secrets = !self.config.mask_secrets;
                self.state.mask_secrets = self.config.mask_secrets;
                ctx.save_config();
                ctx.play_sound(if self.config.mask_secrets {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("clipboard.max_items", SettingValue::Step(delta)) => {
                let cur = i32::from(self.config.max_items);
                // Accept both unit step directions (`±1`) and pre-scaled deltas (`±10`).
                let scaled = if delta.abs() == 1 {
                    delta * i32::from(MAX_ITEMS_STEP)
                } else {
                    *delta
                };
                let next =
                    (cur + scaled).clamp(i32::from(MAX_ITEMS_MIN), i32::from(MAX_ITEMS_MAX)) as u16;
                if next != self.config.max_items {
                    self.config.max_items = next;
                    self.state.max_entries = usize::from(next);
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let prev = self.config;
        let (next, enabled) = Self::read_config(doc);
        self.config = next;
        self.enabled = enabled;
        self.state.max_entries = usize::from(self.config.max_items);
        self.state.mask_secrets = self.config.mask_secrets;
        if prev.secret_mode != self.config.secret_mode {
            self.apply_secret_mode_policy(self.config.secret_mode);
        }
        if !self.enabled {
            self.close_popup_with_cancel(env, ctx);
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_str("clipboard", "secret_mode", self.config.secret_mode.as_str());
        doc.set_bool("clipboard", "mask_secrets", self.config.mask_secrets);
        doc.set_int("clipboard", "max_items", i64::from(self.config.max_items));
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = ClipboardConfig::default();
        self.state.max_entries = usize::from(self.config.max_items);
        self.state.mask_secrets = self.config.mask_secrets;
        self.state
            .set_privacy_mode(self.config.secret_mode.to_privacy_mode());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::layout::Viewport;
    use sina_core::palette::CATPPUCCIN_MOCHA;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::ThemeFonts;
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
    use waywi::compositor::hyprland::HyprlandClient;
    use waywi::dbus::{DbusBus, DbusClient, PolkitAuthResult};
    use waywi::desktop::icons::XdgIconLookup;
    use waywi::image::AssetId;
    use waywi::text::TextCursorMetrics;
    use waywi::{Error, ErrorDomain, ErrorKind};

    struct MockBridge {
        caps: Capabilities,
        mem: MemoryConfig,
        next_asset_id: u64,
        unloaded_assets: Vec<AssetId>,
        copied_texts: Vec<(String, bool)>,
    }

    impl MockBridge {
        fn new() -> Self {
            Self {
                caps: Capabilities::new(),
                mem: MemoryConfig::balanced(),
                next_asset_id: 1,
                unloaded_assets: Vec::new(),
                copied_texts: Vec::new(),
            }
        }

        fn err() -> Error {
            Error::new(ErrorKind::NotAvailable, ErrorDomain::Runtime, "mock")
        }
    }

    impl RuntimeBridge for MockBridge {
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
            Err(Self::err())
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            let id = AssetId::new(self.next_asset_id);
            self.next_asset_id += 1;
            Ok(ImageAsset {
                id,
                width: 64,
                height: 48,
            })
        }
        fn load_image_bytes_sized(&mut self, bytes: &[u8], _min_svg_px: u32) -> Result<ImageAsset> {
            self.load_image_bytes(bytes)
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(Self::err())
        }
        fn load_raw_image(
            &mut self,
            width: u32,
            height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            let id = AssetId::new(self.next_asset_id);
            self.next_asset_id += 1;
            Ok(ImageAsset { id, width, height })
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _retention: AssetRetention) -> bool {
            true
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            true
        }
        fn unload_image(&mut self, asset: ImageAsset) -> bool {
            self.unloaded_assets.push(asset.id);
            true
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            Err(Self::err())
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(Self::err())
        }
        fn hyprland(&self) -> Result<&HyprlandClient> {
            Err(Self::err())
        }
        fn dbus(&self) -> Result<&DbusClient> {
            Err(Self::err())
        }
        fn set_backlight_percent(&mut self, _device_name: &str, _percent: f32) -> Result<()> {
            Err(Self::err())
        }
        fn set_clipboard_text(&mut self, text: &str) -> Result<()> {
            self.copied_texts.push((text.to_owned(), false));
            Ok(())
        }
        fn set_clipboard_secret_text(&mut self, text: &str) -> Result<()> {
            self.copied_texts.push((text.to_owned(), true));
            Ok(())
        }
        fn set_clipboard(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn activate_toplevel(&mut self, _id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            Err(Self::err())
        }
        fn measure_text_cursor(
            &mut self,
            text: &str,
            _font: &Font,
            font_size: waywi::geometry::LogicalPx,
            _cursor_byte: usize,
        ) -> TextCursorMetrics {
            let w = (text.chars().count() as f32) * (font_size.get() * 0.6);
            TextCursorMetrics {
                size: LogicalSize::new(px(w), px(font_size.get() * 1.2)),
                cursor_x: px(w),
                cursor_y: px(0.0),
                line_height: px(font_size.get() * 1.2),
            }
        }
    }

    struct Harness {
        bridge: MockBridge,
        sounds: SoundEngine,
        icons: XdgIconLookup,
        cache: PathAssetCache,
        pins: AssetPinSet,
        fonts: ThemeFonts,
        snaps: SharedSnapshots,
        viewport: Viewport,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                bridge: MockBridge::new(),
                sounds: SoundEngine::new(true, true),
                icons: XdgIconLookup::new(),
                cache: PathAssetCache::default(),
                pins: AssetPinSet::default(),
                fonts: ThemeFonts::default(),
                snaps: SharedSnapshots::default(),
                viewport: Viewport::default(),
            }
        }

        #[expect(
            dead_code,
            reason = "helper kept for standalone env assertions in tests"
        )]
        fn make_env(&self) -> HostEnv<'_> {
            HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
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
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            }
        }

        fn init_widget(&mut self, doc: &TomlDoc) -> ClipboardWidget {
            let env = HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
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
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut tmp_cache = PathAssetCache::default();
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                false,
                &mut self.icons,
                &mut tmp_cache,
            );
            ClipboardWidget::init(doc, &env, &mut ctx)
        }

        fn dbus_result(&mut self, widget: &mut ClipboardWidget, res: &DbusActionResult) -> bool {
            let env = HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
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
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut tmp_cache = PathAssetCache::default();
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                false,
                &mut self.icons,
                &mut tmp_cache,
            );
            widget.on_dbus_result(res, &env, &mut ctx)
        }

        fn evict_thumbs(&mut self, widget: &mut ClipboardWidget) {
            let env = HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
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
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            widget.state.evict_thumbs(&env, &mut self.bridge);
        }

        fn dispatch(&mut self, widget: &mut ClipboardWidget, msg: ClipboardMsg) -> Vec<HostAction> {
            let env = HostEnv {
                viewport: self.viewport,
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snaps,
                pinned_assets: &self.pins,
                asset_cache: &self.cache,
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
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut tmp_cache = PathAssetCache::default();
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                false,
                &mut self.icons,
                &mut tmp_cache,
            );
            widget.update(msg, &env, &mut ctx);
            ctx.into_parts().1
        }
    }

    fn text_snap(s: &str) -> ClipboardSnapshot {
        ClipboardSnapshot {
            selection: ClipboardSelection::Clipboard,
            mime_types: vec![String::from("text/plain;charset=utf-8")],
            text: Some(s.to_owned()),
            bytes: s.as_bytes().to_vec(),
            primary_mime: Some(String::from("text/plain;charset=utf-8")),
            cleared: false,
            sensitive: false,
            privacy_hint: None,
        }
    }

    #[test]
    fn secret_classification_polkit_gating_and_no_secrets_purge() {
        assert_eq!(
            classify_sensitive_text("ghp_1234567890abcdef1234567890abcdef"),
            Some("API Key")
        );
        assert_eq!(
            classify_sensitive_text(
                "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----"
            ),
            Some("Private Key")
        );
        assert_eq!(
            classify_sensitive_text("https://admin:supersecret@db.internal/prod"),
            Some("Credential URL")
        );
        assert_eq!(classify_sensitive_text("hello normal text"), None);
        assert_eq!(
            parse_hex_color("#cba6f7"),
            Some(Color::rgb(0xcb, 0xa6, 0xf7))
        );

        let mut h = Harness::new();
        let doc = TomlDoc::new();
        let mut widget = h.init_widget(&doc);

        let raw_key = "sk-proj-1234567890abcdef1234567890";
        h.dispatch(
            &mut widget,
            ClipboardMsg::Event(Box::new(ClipboardEvent::Changed(text_snap(raw_key)))),
        );
        assert_eq!(widget.state.entries.len(), 1);
        let id = widget.state.entries[0].id;
        assert!(widget.state.entries[0].is_masked());
        assert!(!widget.state.entries[0].can_open());

        // Request reveal -> pending auth.
        h.dispatch(&mut widget, ClipboardMsg::RequestReveal(id));
        assert_eq!(widget.state.pending_reveal_id, Some(id));

        // Deny via D-Bus PolkitAuth -> stays masked.
        let denied = DbusActionResult {
            lane: DbusActionLane::System,
            bus: DbusBus::System,
            operation: String::from("polkit.CheckAuthorization"),
            target: String::from(CLIPBOARD_POLKIT_ACTION_ID),
            reply: DbusActionReply::PolkitAuth(Box::new(PolkitAuthResult {
                is_authorized: false,
                is_challenge: false,
                details: std::collections::HashMap::new(),
            })),
            error: None,
        };
        let consumed = h.dbus_result(&mut widget, &denied);
        assert!(consumed);
        assert!(widget.state.entries[0].is_masked());

        // Approve reveal -> revealed plaintext.
        h.dispatch(&mut widget, ClipboardMsg::RequestReveal(id));
        let approved = DbusActionResult {
            reply: DbusActionReply::PolkitAuth(Box::new(PolkitAuthResult {
                is_authorized: true,
                is_challenge: false,
                details: std::collections::HashMap::new(),
            })),
            ..denied
        };
        assert!(h.dbus_result(&mut widget, &approved));
        assert!(!widget.state.entries[0].is_masked());
        assert_eq!(widget.state.entries[0].preview_line(), raw_key);

        // Switching to NoSecrets via quick tile purges and zeroizes stored secrets.
        h.dispatch(&mut widget, ClipboardMsg::CyclePrivacyMode);
        assert_eq!(widget.state.privacy_mode, ClipboardPrivacyMode::NoSecrets);
        assert!(widget.state.entries.is_empty());
    }

    #[test]
    fn pinned_assets_are_not_unloaded_on_eviction_and_legacy_config_falls_back() {
        let legacy = TomlDoc::parse(
            "[general]\nclipboard_secret_mode = \"no_memory_saved\"\nclipboard_mask_secrets = false\nclipboard_max_items = 50\n",
        );
        let mut h = Harness::new();
        let mut widget = h.init_widget(&legacy);
        assert_eq!(
            widget.config.secret_mode,
            ClipboardSecretMode::NoMemorySaved
        );
        assert!(!widget.config.mask_secrets);
        assert_eq!(widget.config.max_items, 50);

        // Open popup, add an image entry, pin its asset, then close -> pinned asset must NOT unload.
        widget.state.open_popup();
        h.dispatch(
            &mut widget,
            ClipboardMsg::Event(Box::new(ClipboardEvent::Changed(ClipboardSnapshot {
                selection: ClipboardSelection::Clipboard,
                mime_types: vec![String::from("image/png")],
                text: None,
                bytes: vec![1, 2, 3, 4],
                primary_mime: Some(String::from("image/png")),
                cleared: false,
                sensitive: false,
                privacy_hint: None,
            }))),
        );
        let asset_id = match widget.state.entries[0].kind {
            ClipboardEntryKind::Image {
                thumb: Some(asset), ..
            } => asset.id,
            _ => panic!("expected image thumb"),
        };
        h.pins.pin(asset_id);
        h.evict_thumbs(&mut widget);
        assert!(!h.bridge.unloaded_assets.contains(&asset_id));

        // Unpin, reload thumb, and evict -> now unloaded.
        h.pins.unpin(asset_id);
        widget.state.ensure_thumbs_loaded(&mut h.bridge);
        let next_id = match widget.state.entries[0].kind {
            ClipboardEntryKind::Image {
                thumb: Some(asset), ..
            } => asset.id,
            _ => panic!("expected reloaded image thumb"),
        };
        h.evict_thumbs(&mut widget);
        assert!(h.bridge.unloaded_assets.contains(&next_id));
    }

    #[test]
    fn popup_scroll_clamps_to_viewport_and_does_not_collapse_short_lists() {
        let mut h = Harness::new();
        let mut widget = h.init_widget(&TomlDoc::new());
        let push_text = |h: &mut Harness, widget: &mut ClipboardWidget, s: &str| {
            h.dispatch(
                widget,
                ClipboardMsg::Event(Box::new(ClipboardEvent::Changed(ClipboardSnapshot {
                    selection: ClipboardSelection::Clipboard,
                    mime_types: vec![String::from("text/plain")],
                    text: Some(s.to_owned()),
                    bytes: s.as_bytes().to_vec(),
                    primary_mime: Some(String::from("text/plain")),
                    cleared: false,
                    sensitive: false,
                    privacy_hint: None,
                }))),
            );
        };

        // Short list (3 items < 7 max visible): scrolling down must stay clamped at 0.0.
        for i in 0..3 {
            push_text(&mut h, &mut widget, &format!("short item {i}"));
        }
        h.dispatch(
            &mut widget,
            ClipboardMsg::PopupScroll(ScrollEvent {
                discrete_y: 3,
                ..ScrollEvent::default()
            }),
        );
        assert_eq!(widget.state.scroll_y, 0.0);

        // Long list (12 items > 7 max visible): scrolling down clamps at max_clipboard_scroll_y.
        for i in 3..12 {
            push_text(&mut h, &mut widget, &format!("long item {i}"));
        }
        let max_scroll = popup::max_clipboard_scroll_y(&widget.state.entries, 7);
        assert!(max_scroll > 0.0);

        // Smooth touchpad pixel delta advances proportionally.
        h.dispatch(
            &mut widget,
            ClipboardMsg::PopupScroll(ScrollEvent {
                delta_y: px(20.0),
                ..ScrollEvent::default()
            }),
        );
        assert!((widget.state.scroll_y - 20.0).abs() < 0.01);

        // Large discrete scroll clamps cleanly at bottom, never past max_scroll.
        h.dispatch(
            &mut widget,
            ClipboardMsg::PopupScroll(ScrollEvent {
                discrete_y: 50,
                ..ScrollEvent::default()
            }),
        );
        assert!((widget.state.scroll_y - max_scroll).abs() < 0.01);

        // Scrolling back up clamps at 0.0.
        h.dispatch(
            &mut widget,
            ClipboardMsg::PopupScroll(ScrollEvent {
                discrete_y: -50,
                ..ScrollEvent::default()
            }),
        );
        assert_eq!(widget.state.scroll_y, 0.0);
    }
}
