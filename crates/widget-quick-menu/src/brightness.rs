//! Display brightness target selection and local drag/scroll control for Quick Settings.

use sina_core::widget::RuntimeBridge;
use waywi::system::BrightnessSnapshot;

#[derive(Debug, Clone)]
pub(crate) enum BrightnessTargetInfo {
    Backlight {
        name: String,
        percent: f32,
        max_brightness: u64,
    },
    Ddc {
        i2c_bus: u32,
        percent: f32,
    },
}

impl BrightnessTargetInfo {
    #[must_use]
    pub(crate) fn percent(&self) -> f32 {
        match self {
            Self::Backlight { percent, .. } | Self::Ddc { percent, .. } => *percent,
        }
    }

    #[must_use]
    pub(crate) fn short_label(&self, total_targets: usize) -> String {
        if total_targets <= 1 {
            return String::from("Brightness");
        }
        match self {
            Self::Backlight { name, .. } => {
                let short = name.split('_').next().unwrap_or(name);
                format!("Brightness · {short}")
            }
            Self::Ddc { i2c_bus, .. } => format!("Brightness · DDC {i2c_bus}"),
        }
    }
}

/// Enumerates active brightness targets (internal backlights first, then DDC/CI monitors).
#[must_use]
pub(crate) fn brightness_target_count(snap: &BrightnessSnapshot) -> usize {
    snap.backlights.len() + snap.external_monitors.len()
}

/// Resolves the currently selected brightness target from `brightness`.
#[must_use]
pub(crate) fn active_brightness_target(
    brightness: Option<&BrightnessSnapshot>,
    target_idx: usize,
) -> Option<(BrightnessTargetInfo, usize)> {
    let snap = brightness?;
    let total = brightness_target_count(snap);
    if total == 0 {
        return None;
    }
    let idx = target_idx % total;
    if idx < snap.backlights.len() {
        let bl = &snap.backlights[idx];
        Some((
            BrightnessTargetInfo::Backlight {
                name: bl.name.clone(),
                percent: bl.percent(),
                max_brightness: bl.max_brightness,
            },
            total,
        ))
    } else {
        let mon = &snap.external_monitors[idx - snap.backlights.len()];
        Some((
            BrightnessTargetInfo::Ddc {
                i2c_bus: mon.i2c_bus,
                percent: mon.percent(),
            },
            total,
        ))
    }
}

/// Applies `percent` (`1.0..=100.0`) to the active backlight or DDC monitor and updates the
/// local optimistic snapshot immediately.
pub(crate) fn apply_brightness_percent(
    brightness: &mut Option<BrightnessSnapshot>,
    target_idx: usize,
    percent: f32,
    bridge: &mut dyn RuntimeBridge,
) {
    let pct = percent.clamp(1.0, 100.0);
    let Some((target, _)) = active_brightness_target(brightness.as_ref(), target_idx) else {
        return;
    };
    match target {
        BrightnessTargetInfo::Backlight {
            name,
            max_brightness,
            ..
        } => {
            let sys_ok = bridge.set_backlight_percent(&name, pct).is_ok();
            if !sys_ok
                && max_brightness > 0
                && let Ok(dbus) = bridge.dbus()
            {
                let raw = ((f64::from(pct) / 100.0) * (max_brightness as f64))
                    .round()
                    .clamp(1.0, max_brightness as f64) as u32;
                // Fallback to systemd-logind SetBrightness when direct sysfs write lacks permission.
                let _ = dbus.logind().set_brightness("backlight", &name, raw);
            }
            if let Some(snap) = brightness.as_mut()
                && let Some(bl) = snap.backlights.iter_mut().find(|b| b.name == name)
                && bl.max_brightness > 0
            {
                let raw = ((f64::from(pct) / 100.0) * (bl.max_brightness as f64))
                    .round()
                    .clamp(0.0, bl.max_brightness as f64) as u64;
                bl.brightness = raw;
                bl.actual_brightness = raw;
            }
        }
        BrightnessTargetInfo::Ddc {
            i2c_bus,
            percent: cur_pct,
        } => {
            if (cur_pct.round() - pct.round()).abs() >= 1.0 {
                bridge.set_ddc_brightness(i2c_bus, pct);
            }
            if let Some(snap) = brightness.as_mut()
                && let Some(mon) = snap
                    .external_monitors
                    .iter_mut()
                    .find(|m| m.i2c_bus == i2c_bus)
                && mon.max_luminance > 0
            {
                mon.current_luminance = ((pct / 100.0) * f32::from(mon.max_luminance))
                    .round()
                    .clamp(0.0, f32::from(mon.max_luminance))
                    as u16;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use waywi::system::{BacklightDevice, DdcMonitorInfo};

    #[test]
    fn active_brightness_target_indexes_backlights_then_ddc_monitors() {
        let snap = BrightnessSnapshot {
            backlights: vec![BacklightDevice {
                name: String::from("intel_backlight"),
                path: PathBuf::from("/sys/class/backlight/intel_backlight"),
                brightness: 500,
                actual_brightness: 500,
                max_brightness: 1000,
                device_type: None,
            }],
            external_monitors: vec![DdcMonitorInfo {
                i2c_bus: 4,
                device_path: PathBuf::from("/dev/i2c-4"),
                current_luminance: 75,
                max_luminance: 100,
            }],
        };

        assert_eq!(brightness_target_count(&snap), 2);
        let (first, total) = active_brightness_target(Some(&snap), 0).expect("first target");
        assert_eq!(total, 2);
        assert!((first.percent() - 50.0).abs() < 0.01);
        assert_eq!(first.short_label(total), "Brightness · intel");

        let (second, _) = active_brightness_target(Some(&snap), 1).expect("second target");
        assert!((second.percent() - 75.0).abs() < 0.01);
        assert_eq!(second.short_label(total), "Brightness · DDC 4");
    }

    #[test]
    fn apply_brightness_invokes_both_backlight_and_ddc_bridge_methods() {
        struct RecordingBridge {
            backlight_calls: Vec<(String, f32)>,
            ddc_calls: Vec<(u32, f32)>,
            caps: waywi::prelude::Capabilities,
            mem: waywi::prelude::MemoryConfig,
        }
        impl RuntimeBridge for RecordingBridge {
            fn quit(&mut self) {}
            fn trim_memory(&mut self) {}
            fn capabilities(&self) -> &waywi::prelude::Capabilities {
                &self.caps
            }
            fn outputs(&self) -> &[waywi::prelude::OutputInfo] {
                &[]
            }
            fn memory_config(&self) -> &waywi::prelude::MemoryConfig {
                &self.mem
            }
            fn focus(&mut self, _: waywi::prelude::SurfaceKey, _: waywi::prelude::ElementKey) {}
            fn blur(&mut self, _: waywi::prelude::SurfaceKey) {}
            fn load_image(
                &mut self,
                _: &std::path::Path,
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn load_image_sized(
                &mut self,
                _: &std::path::Path,
                _: u32,
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn load_image_bytes(
                &mut self,
                _: &[u8],
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn load_image_bytes_sized(
                &mut self,
                _: &[u8],
                _: u32,
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn load_image_static(
                &mut self,
                _: &'static [u8],
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn load_image_static_sized(
                &mut self,
                _: &'static [u8],
                _: u32,
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn load_raw_image(
                &mut self,
                _: u32,
                _: u32,
                _: usize,
                _: waywi::prelude::RawPixelFormat,
                _: &[u8],
            ) -> waywi::prelude::Result<waywi::prelude::ImageAsset> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn set_image_retention(
                &mut self,
                _: waywi::prelude::ImageAsset,
                _: waywi::prelude::AssetRetention,
            ) -> bool {
                false
            }
            fn evict_image_pixels(&mut self, _: waywi::prelude::ImageAsset) -> bool {
                false
            }
            fn unload_image(&mut self, _: waywi::prelude::ImageAsset) -> bool {
                false
            }
            fn audio(&self) -> waywi::prelude::Result<&waywi::audio::AudioClient> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn player(&self) -> waywi::prelude::Result<&waywi::audio::AudioPlayer> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn hyprland(
                &self,
            ) -> waywi::prelude::Result<&waywi::compositor::hyprland::HyprlandClient> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn dbus(&self) -> waywi::prelude::Result<&waywi::dbus::DbusClient> {
                Err(waywi::prelude::WaywiError::invalid_state("stub"))
            }
            fn set_backlight_percent(&mut self, dev: &str, pct: f32) -> waywi::prelude::Result<()> {
                self.backlight_calls.push((dev.to_owned(), pct));
                Ok(())
            }
            fn set_ddc_brightness(&mut self, i2c_bus: u32, pct: f32) {
                self.ddc_calls.push((i2c_bus, pct));
            }
            fn set_clipboard_text(&mut self, _: &str) -> waywi::prelude::Result<()> {
                Ok(())
            }
            fn set_clipboard_secret_text(&mut self, _: &str) -> waywi::prelude::Result<()> {
                Ok(())
            }
            fn set_clipboard(&mut self, _: Vec<(String, Vec<u8>)>) -> waywi::prelude::Result<()> {
                Ok(())
            }
            fn set_clipboard_secret(
                &mut self,
                _: Vec<(String, Vec<u8>)>,
            ) -> waywi::prelude::Result<()> {
                Ok(())
            }
            fn activate_toplevel(
                &mut self,
                _: waywi::wayland_ext::ForeignToplevelId,
            ) -> waywi::prelude::Result<()> {
                Ok(())
            }
            fn measure_text_cursor(
                &mut self,
                _: &str,
                _: &waywi::prelude::Font,
                _: waywi::geometry::LogicalPx,
                _: usize,
            ) -> waywi::text::TextCursorMetrics {
                waywi::text::TextCursorMetrics::default()
            }
        }

        let mut bridge = RecordingBridge {
            backlight_calls: Vec::new(),
            ddc_calls: Vec::new(),
            caps: waywi::prelude::Capabilities::new(),
            mem: waywi::prelude::MemoryConfig::default(),
        };
        let mut snap = Some(BrightnessSnapshot {
            backlights: vec![BacklightDevice {
                name: String::from("intel_backlight"),
                path: PathBuf::from("/sys/class/backlight/intel_backlight"),
                brightness: 500,
                actual_brightness: 500,
                max_brightness: 1000,
                device_type: None,
            }],
            external_monitors: vec![DdcMonitorInfo {
                i2c_bus: 4,
                device_path: PathBuf::from("/dev/i2c-4"),
                current_luminance: 75,
                max_luminance: 100,
            }],
        });

        apply_brightness_percent(&mut snap, 0, 62.0, &mut bridge);
        apply_brightness_percent(&mut snap, 1, 45.0, &mut bridge);

        assert_eq!(
            bridge.backlight_calls,
            vec![(String::from("intel_backlight"), 62.0)]
        );
        assert_eq!(bridge.ddc_calls, vec![(4, 45.0)]);
    }
}
