//! Declarative compile-time widget registry macro wiring modular `Widget` crates into MVU.

use std::time::Instant;

use sina_core::asset::PathAssetCache;
use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::settings::{QuickSettingTile, SettingEntry, SettingValue, ToolboxEntry};
use sina_core::sounds::SoundEngine;
use sina_core::types::{BarHoverTarget, IpcAction};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::desktop::icons::XdgIconLookup;
use waywi::prelude::*;

use crate::app::ShellMsg;
use crate::bridge::{ShellBridge, drain_widget_effects};

/// Shared mutable service handles passed into registry fan-out methods.
pub struct DispatchServices<'a, 'b> {
    pub ctx: &'a mut EffectCtx<'b, ShellMsg>,
    pub sounds: &'a mut SoundEngine,
    pub sounds_muted: bool,
    pub icon_lookup: &'a mut XdgIconLookup,
    pub asset_cache: &'a mut PathAssetCache,
}

impl std::fmt::Debug for DispatchServices<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DispatchServices(..)")
    }
}

macro_rules! register_widgets {
    (
        $(
            $(#[$meta:meta])*
            $field:ident : $variant:ident => $ty:ty
        ),* $(,)?
    ) => {
        /// Aggregated runtime state of all registered modular widget crates.
        #[derive(Debug)]
        pub struct WidgetRegistry {
            $(
                $(#[$meta])*
                pub $field: $ty,
            )*
        }

        /// Sum message type routed automatically to each registered widget crate.
        #[derive(Debug, Clone)]
        pub enum WidgetMsg {
            $(
                $(#[$meta])*
                $variant(Box<<$ty as Widget>::Msg>),
            )*
        }

        impl WidgetRegistry {
            pub fn init_all(
                doc: &TomlDoc,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> (Self, Vec<HostAction>) {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    let $field = {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        let widget = <$ty as Widget>::init(doc, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                        widget
                    };
                )*
                let _ = (doc, env, svc);
                (
                    Self {
                        $(
                            $(#[$meta])*
                            $field,
                        )*
                    },
                    actions,
                )
            }

            pub fn hydrate_all(
                &mut self,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.on_hydrate(env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (env, svc);
                actions
            }

            #[must_use]
            pub fn affects_bar(&self, msg: &WidgetMsg) -> bool {
                match msg {
                    $(
                        $(#[$meta])*
                        WidgetMsg::$variant(inner) => self.$field.affects_bar(inner),
                    )*
                    #[allow(unreachable_patterns)]
                    _ => false,
                }
            }

            pub fn dispatch_msg(
                &mut self,
                msg: WidgetMsg,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                match msg {
                    $(
                        $(#[$meta])*
                        WidgetMsg::$variant(inner) => {
                            let mut bridge = ShellBridge(svc.ctx);
                            let mut wctx = WidgetCtx::new(
                                &mut bridge,
                                svc.sounds,
                                svc.sounds_muted,
                                svc.icon_lookup,
                                svc.asset_cache,
                            );
                            self.$field.update(*inner, env, &mut wctx);
                            let (effs, acts) = wctx.into_parts();
                                                        drain_widget_effects(effs, svc.ctx, |m| {
                                ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                            });
                            acts
                        }
                    )*
                    #[allow(unreachable_patterns)]
                    _ => {
                        let _ = (env, svc);
                        Vec::new()
                    }
                }
            }

            pub fn broadcast_system_event(
                &mut self,
                ev: &SystemEvent<'_>,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.on_system_event(ev, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (ev, env, svc);
                actions
            }

            pub fn broadcast_app_event(
                &mut self,
                ev: &AppEvent,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.on_app_event(ev, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (ev, env, svc);
                actions
            }

            pub fn dispatch_dbus_result(
                &mut self,
                res: &DbusActionResult,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> (bool, Vec<HostAction>) {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        let handled = self.$field.on_dbus_result(res, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                        if handled {
                            return (true, actions);
                        }
                    }
                )*
                let _ = (res, env, svc);
                (false, actions)
            }

            pub fn dispatch_ipc(
                &mut self,
                target: &str,
                action: IpcAction,
                args: &str,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> (bool, Vec<HostAction>) {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        let handled = self.$field.on_ipc(target, action, args, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                        if handled {
                            return (true, actions);
                        }
                    }
                )*
                let _ = (target, action, args, env, svc);
                (false, actions)
            }

            pub fn collect_subscriptions(&self, env: &HostEnv<'_>, out: &mut Subscriptions<ShellMsg>) {
                $(
                    $(#[$meta])*
                    {
                        let mapped = self
                            .$field
                            .subscriptions(env)
                            .map(|m| ShellMsg::Widget(WidgetMsg::$variant(Box::new(m))));
                        out.extend(mapped);
                    }
                )*
                let _ = (env, out);
            }

            pub fn collect_surfaces(&self, env: &HostEnv<'_>, out: &mut Surfaces<ShellMsg>) {
                $(
                    $(#[$meta])*
                    {
                        let mapped = self
                            .$field
                            .surfaces(env)
                            .map(|m| ShellMsg::Widget(WidgetMsg::$variant(Box::new(m))));
                        out.extend(mapped);
                    }
                )*
                let _ = (env, out);
            }

            #[must_use]
            pub fn right_metric(
                &self,
                id: MetricWidgetId,
                env: &HostEnv<'_>,
                fixed_width: Option<f32>,
            ) -> Option<Element<ShellMsg>> {
                $(
                    $(#[$meta])*
                    if let Some(el) = self.$field.right_metric(id, env, fixed_width) {
                        return Some(el.map(|m| ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))));
                    }
                )*
                let _ = (id, env, fixed_width);
                None
            }

            #[must_use]
            pub fn resolve_tooltip(
                &self,
                target: BarHoverTarget,
                env: &HostEnv<'_>,
            ) -> Option<String> {
                $(
                    $(#[$meta])*
                    if let Some(tip) = self.$field.tooltip(target, env) {
                        return Some(tip);
                    }
                )*
                let _ = (target, env);
                None
            }

            #[must_use]
            pub fn any_animating(&self) -> bool {
                let mut animating = false;
                $(
                    $(#[$meta])*
                    {
                        animating |= self.$field.is_animating();
                    }
                )*
                animating
            }

            pub fn advance_animations(
                &mut self,
                now: Instant,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    if self.$field.is_animating() {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.advance_animation(now, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (now, env, svc);
                actions
            }

            #[must_use]
            pub fn any_overlay_open(&self) -> bool {
                let mut open = false;
                $(
                    $(#[$meta])*
                    {
                        open |= self.$field.is_overlay_open();
                    }
                )*
                open
            }

            #[must_use]
            pub fn any_opaque_fullscreen(&self) -> bool {
                let mut opaque = false;
                $(
                    $(#[$meta])*
                    {
                        opaque |= self.$field.is_opaque_fullscreen();
                    }
                )*
                opaque
            }

            pub fn close_other_overlays(
                &mut self,
                keep: Option<&str>,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    if keep != Some(<$ty as Widget>::ID) {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.close_if_conflicting(keep, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (keep, env, svc);
                actions
            }

            pub fn close_other_screen_tools(
                &mut self,
                keep: Option<&str>,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    if keep != Some(<$ty as Widget>::ID) {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.close_screen_tool(keep.unwrap_or(""), env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (keep, env, svc);
                actions
            }

            pub fn collect_quick_tiles(&self, env: &HostEnv<'_>, out: &mut Vec<QuickSettingTile>) {
                $(
                    $(#[$meta])*
                    {
                        out.extend(self.$field.quick_settings_tiles(env));
                    }
                )*
                let _ = (env, out);
            }

            pub fn dispatch_quick_tile(
                &mut self,
                tile_id: &str,
                button: MouseButton,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> (bool, Vec<HostAction>) {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        let handled = self.$field.on_quick_tile(tile_id, button, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                        if handled {
                            return (true, actions);
                        }
                    }
                )*
                let _ = (tile_id, button, env, svc);
                (false, actions)
            }

            pub fn collect_toolbox_entries(&self, out: &mut Vec<ToolboxEntry>) {
                $(
                    $(#[$meta])*
                    if let Some(entry) = self.$field.toolbox_entry() {
                        out.push(entry);
                    }
                )*
                let _ = out;
            }

            pub fn collect_settings(&self, env: &HostEnv<'_>, out: &mut Vec<SettingEntry>) {
                $(
                    $(#[$meta])*
                    {
                        out.extend(self.$field.settings_entries(env));
                    }
                )*
                let _ = (env, out);
            }

            pub fn apply_setting(
                &mut self,
                key: &str,
                value: &SettingValue,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> (bool, Vec<HostAction>) {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        let handled = self.$field.apply_setting(key, value, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                        if handled {
                            return (true, actions);
                        }
                    }
                )*
                let _ = (key, value, env, svc);
                (false, actions)
            }

            pub fn load_all_configs(
                &mut self,
                doc: &TomlDoc,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.load_config(doc, env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (doc, env, svc);
                actions
            }

            pub fn write_all_configs(&self, doc: &mut TomlDoc) {
                $(
                    $(#[$meta])*
                    {
                        self.$field.write_config(doc);
                    }
                )*
                let _ = doc;
            }

            pub fn reset_all_configs(
                &mut self,
                env: &HostEnv<'_>,
                svc: &mut DispatchServices<'_, '_>,
            ) -> Vec<HostAction> {
                let mut actions = Vec::new();
                $(
                    $(#[$meta])*
                    {
                        let mut bridge = ShellBridge(svc.ctx);
                        let mut wctx = WidgetCtx::new(
                            &mut bridge,
                            svc.sounds,
                            svc.sounds_muted,
                            svc.icon_lookup,
                            svc.asset_cache,
                        );
                        self.$field.reset_config(env, &mut wctx);
                        let (effs, acts) = wctx.into_parts();
                                                drain_widget_effects(effs, svc.ctx, |m| {
                            ShellMsg::Widget(WidgetMsg::$variant(Box::new(m)))
                        });
                        actions.extend(acts);
                    }
                )*
                let _ = (env, svc);
                actions
            }
        }
    };
}

register_widgets! {
    #[cfg(feature = "widget-wallpaper")]      wallpaper:      Wallpaper      => widget_wallpaper::WallpaperWidget,
    #[cfg(feature = "widget-desktop-sprite")] desktop_sprite: DesktopSprite  => widget_desktop_sprite::DesktopSpriteWidget,
    #[cfg(feature = "widget-workspaces")]     workspaces:     Workspaces     => widget_workspaces::WorkspacesWidget,
    #[cfg(feature = "widget-sysinfo")]        sysinfo:        SysInfo        => widget_sysinfo::SysInfoWidget,
    #[cfg(feature = "widget-window-info")]    window_info:    WindowInfo     => widget_window_info::WindowInfoWidget,
    #[cfg(feature = "widget-notifications")]  notifications:  Notifications  => widget_notifications::NotificationsWidget,
    #[cfg(feature = "widget-visualizer")]     visualizer:     Visualizer     => widget_visualizer::VisualizerWidget,
    #[cfg(feature = "widget-privacy")]        privacy:        Privacy        => widget_privacy::PrivacyWidget,
    #[cfg(feature = "widget-mpris")]          mpris:          Mpris          => widget_mpris::MprisWidget,
    #[cfg(feature = "widget-clipboard")]      clipboard:      Clipboard      => widget_clipboard::ClipboardWidget,
    #[cfg(feature = "widget-tray")]           tray:           Tray           => widget_tray::TrayWidget,
    #[cfg(feature = "widget-audio")]          audio:          Audio          => widget_audio::AudioWidget,
    #[cfg(feature = "widget-telemetry")]      telemetry:      Telemetry      => widget_telemetry::TelemetryWidget,
    #[cfg(feature = "widget-battery")]        battery:        Battery        => widget_battery::BatteryWidget,
    #[cfg(feature = "widget-wifi")]           wifi:           Wifi           => widget_wifi::WifiWidget,
    #[cfg(feature = "widget-bluetooth")]      bluetooth:      Bluetooth      => widget_bluetooth::BluetoothWidget,
    #[cfg(feature = "widget-disk")]           disk:           Disk           => widget_disk::DiskWidget,
    #[cfg(feature = "widget-clock")]          clock:          Clock          => widget_clock::ClockWidget,
    #[cfg(feature = "widget-drun")]           drun:           Drun           => widget_drun::DrunWidget,
    #[cfg(feature = "widget-quick-menu")]     quick_menu:     QuickMenu      => widget_quick_menu::QuickMenuWidget,
    #[cfg(feature = "widget-annotate")]       annotate:       Annotate       => widget_annotate::AnnotateWidget,
    #[cfg(feature = "widget-zoom")]           zoom:           Zoom           => widget_zoom::ZoomWidget,
    #[cfg(feature = "widget-color-picker")]   color_picker:   ColorPicker    => widget_color_picker::ColorPickerWidget,
    #[cfg(feature = "widget-screenshot")]     screenshot:     Screenshot     => widget_screenshot::ScreenshotWidget,
    #[cfg(feature = "widget-polkit")]         polkit:         Polkit         => widget_polkit::PolkitWidget,
    #[cfg(feature = "widget-force-kill")]     force_kill:     ForceKill      => widget_force_kill::ForceKillWidget,
    #[cfg(feature = "widget-share-picker")]   share_picker:   SharePicker    => widget_share_picker::SharePickerWidget,
    #[cfg(feature = "widget-idle")]           idle:           Idle           => widget_idle::IdleWidget,
    #[cfg(feature = "widget-lockscreen")]     lockscreen:     Lockscreen     => widget_lockscreen::LockscreenWidget,
}
