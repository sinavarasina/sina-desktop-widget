//! Notification sound resolution and playback honoring DND/Silent mode and XDG Notifications v1.2
//! hints (`suppress-sound`, `sound-file`, `sound-name`, `category`, `urgency`).

use sina_core::widget::WidgetCtx;
use waywi::prelude::*;

use crate::NotificationsMsg;

const NOTIF_SOUND_VOLUME: f32 = 0.85;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum NotificationSoundPlan {
    #[default]
    Silent,
    File(String),
    CustomThemeName {
        name: String,
        fallback_preset: SoundPreset,
    },
    ThemeName {
        primary: &'static str,
        fallback_theme: Option<&'static str>,
        fallback_preset: SoundPreset,
    },
}

/// Decides which sound (if any) should play for an incoming notification.
///
/// - When `mutes_sounds` (DND or Silent) is enabled, ALL notification sounds are silenced.
/// - When `notif.suppress_sound` (`"suppress-sound"` hint) is set, remains silent.
/// - Explicit `"sound-file"` and `"sound-name"` hints take priority over urgency/category defaults.
/// - `NotificationUrgency::Low` notifications stay silent unless they explicitly specify a sound.
#[must_use]
pub fn resolve_notification_sound(
    notif: &DesktopNotification,
    mutes_sounds: bool,
) -> NotificationSoundPlan {
    if mutes_sounds || notif.suppress_sound {
        return NotificationSoundPlan::Silent;
    }

    if let Some(path) = notif
        .sound_file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return NotificationSoundPlan::File(path.to_owned());
    }

    let fallback_preset = preset_for_urgency(notif.urgency);
    if let Some(name) = notif
        .sound_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return NotificationSoundPlan::CustomThemeName {
            name: name.to_owned(),
            fallback_preset,
        };
    }

    match notif.urgency {
        NotificationUrgency::Low => NotificationSoundPlan::Silent,
        NotificationUrgency::Critical => NotificationSoundPlan::ThemeName {
            primary: "dialog-warning",
            fallback_theme: Some("bell"),
            fallback_preset: SoundPreset::Warning,
        },
        NotificationUrgency::Normal => match notif.category.as_deref() {
            Some(cat) if cat.starts_with("email") => NotificationSoundPlan::ThemeName {
                primary: "message-new-email",
                fallback_theme: Some("message-new-instant"),
                fallback_preset: SoundPreset::Notification,
            },
            Some(cat) if cat.starts_with("im") => NotificationSoundPlan::ThemeName {
                primary: "message-new-instant",
                fallback_theme: Some("message"),
                fallback_preset: SoundPreset::Notification,
            },
            Some("device.added") => NotificationSoundPlan::ThemeName {
                primary: "device-added",
                fallback_theme: Some("bell"),
                fallback_preset: SoundPreset::Notification,
            },
            Some("device.removed") => NotificationSoundPlan::ThemeName {
                primary: "device-removed",
                fallback_theme: Some("bell"),
                fallback_preset: SoundPreset::Notification,
            },
            Some("device.error") => NotificationSoundPlan::ThemeName {
                primary: "dialog-error",
                fallback_theme: Some("error"),
                fallback_preset: SoundPreset::Warning,
            },
            Some("network.connected") => NotificationSoundPlan::ThemeName {
                primary: "network-connectivity-established",
                fallback_theme: Some("message"),
                fallback_preset: SoundPreset::Notification,
            },
            Some("network.disconnected") => NotificationSoundPlan::ThemeName {
                primary: "network-connectivity-lost",
                fallback_theme: Some("dialog-warning"),
                fallback_preset: SoundPreset::Warning,
            },
            Some("network.error") => NotificationSoundPlan::ThemeName {
                primary: "network-connectivity-error",
                fallback_theme: Some("dialog-error"),
                fallback_preset: SoundPreset::Warning,
            },
            Some("transfer.complete") => NotificationSoundPlan::ThemeName {
                primary: "complete-download",
                fallback_theme: Some("complete"),
                fallback_preset: SoundPreset::Notification,
            },
            Some("transfer.error") => NotificationSoundPlan::ThemeName {
                primary: "dialog-error",
                fallback_theme: Some("error"),
                fallback_preset: SoundPreset::Warning,
            },
            Some(cat) if cat.starts_with("battery") || cat.starts_with("power") => {
                NotificationSoundPlan::ThemeName {
                    primary: "battery-low",
                    fallback_theme: Some("dialog-warning"),
                    fallback_preset: SoundPreset::Warning,
                }
            }
            _ => NotificationSoundPlan::ThemeName {
                primary: "message",
                fallback_theme: Some("bell"),
                fallback_preset: SoundPreset::Notification,
            },
        },
    }
}

#[must_use]
const fn preset_for_urgency(urgency: NotificationUrgency) -> SoundPreset {
    match urgency {
        NotificationUrgency::Critical => SoundPreset::Warning,
        NotificationUrgency::Low | NotificationUrgency::Normal => SoundPreset::Notification,
    }
}

/// Plays a resolved [`NotificationSoundPlan`] through the O(1)-cached `SoundEngine` and WayWi's
/// native `AudioPlayer`, offloading any cold disk lookup / audio decode onto `ctx.spawn_blocking`.
pub(crate) fn play_notification_sound(
    plan: &NotificationSoundPlan,
    ctx: &mut WidgetCtx<'_, NotificationsMsg>,
) {
    let (enabled, notif_enabled, headless, vol_scale) = {
        let sounds = ctx.sounds_mut();
        (
            sounds.event_sounds_enabled,
            sounds.notification_sounds_enabled,
            sounds.headless_test_mode,
            sounds.volume_scale,
        )
    };
    if !enabled || !notif_enabled || headless || cfg!(test) {
        return;
    }

    let vol = (NOTIF_SOUND_VOLUME * vol_scale).clamp(0.0, 1.0);
    let Ok(player) = ctx.bridge().player().cloned() else {
        return;
    };

    match plan {
        NotificationSoundPlan::Silent => {}
        NotificationSoundPlan::File(path) => {
            let path = path.clone();
            ctx.spawn_blocking(
                move || {
                    if let Ok(asset) = player.load_file(&path) {
                        player.play_at(asset, vol);
                    } else {
                        player.play_preset(SoundPreset::Notification, vol);
                    }
                    Vec::new()
                },
                NotificationsMsg::SoundAssetsPreloaded,
            );
        }
        NotificationSoundPlan::CustomThemeName {
            name,
            fallback_preset,
        } => {
            if let Some(cached) = ctx.sounds_mut().lookup_cached(name) {
                match cached {
                    Some(asset) => player.play_at(asset, vol),
                    None => player.play_preset(*fallback_preset, vol),
                }
                return;
            }
            let name = name.clone();
            let fallback = *fallback_preset;
            ctx.spawn_blocking(
                move || {
                    let asset = player.load_system_sound(&name).ok();
                    match asset {
                        Some(sound) => player.play_at(sound, vol),
                        None => player.play_preset(fallback, vol),
                    }
                    vec![(name, asset)]
                },
                NotificationsMsg::SoundAssetsPreloaded,
            );
        }
        NotificationSoundPlan::ThemeName {
            primary,
            fallback_theme,
            fallback_preset,
        } => {
            let primary_cached = ctx.sounds_mut().lookup_cached(primary);
            if let Some(Some(asset)) = primary_cached {
                player.play_at(asset, vol);
                return;
            }
            let fb_cached = fallback_theme.and_then(|fb| ctx.sounds_mut().lookup_cached(fb));
            if let Some(Some(asset)) = fb_cached {
                player.play_at(asset, vol);
                return;
            }
            if primary_cached.is_some() && (fallback_theme.is_none() || fb_cached.is_some()) {
                player.play_preset(*fallback_preset, vol);
                return;
            }
            let primary = (*primary).to_owned();
            let fallback_theme = fallback_theme.map(str::to_owned);
            let fallback = *fallback_preset;
            ctx.spawn_blocking(
                move || {
                    let mut resolved = Vec::with_capacity(2);
                    let mut chosen = player.load_system_sound(&primary).ok();
                    resolved.push((primary, chosen));
                    if chosen.is_none()
                        && let Some(fb) = fallback_theme
                    {
                        let fb_asset = player.load_system_sound(&fb).ok();
                        chosen = fb_asset;
                        resolved.push((fb, fb_asset));
                    }
                    match chosen {
                        Some(sound) => player.play_at(sound, vol),
                        None => player.play_preset(fallback, vol),
                    }
                    resolved
                },
                NotificationsMsg::SoundAssetsPreloaded,
            );
        }
    }
}
