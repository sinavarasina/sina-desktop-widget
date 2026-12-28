//! RuntimeBridge implementation forwarding `WidgetCtx` calls and deferred `WidgetEffect`s
//! into `waywi::EffectCtx<ShellMsg>`.

use std::path::Path;

use sina_core::widget::{RuntimeBridge, WidgetEffect};
use waywi::compositor::hyprland::HyprlandClient;
use waywi::dbus::DbusClient;
use waywi::geometry::LogicalPx;
use waywi::prelude::*;

use crate::app::ShellMsg;

/// Thin adapter exposing `waywi::EffectCtx<ShellMsg>` through the object-safe [`RuntimeBridge`].
pub struct ShellBridge<'a, 'b>(pub &'a mut EffectCtx<'b, ShellMsg>);

impl std::fmt::Debug for ShellBridge<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ShellBridge(..)")
    }
}

impl RuntimeBridge for ShellBridge<'_, '_> {
    fn quit(&mut self) {
        self.0.quit();
    }

    fn trim_memory(&mut self) {
        self.0.trim_memory();
    }

    fn capabilities(&self) -> &Capabilities {
        self.0.capabilities()
    }

    fn outputs(&self) -> &[OutputInfo] {
        self.0.outputs()
    }

    fn memory_config(&self) -> &MemoryConfig {
        self.0.memory_config()
    }

    fn focus(&mut self, surface: SurfaceKey, element: ElementKey) {
        self.0.focus(surface, element);
    }

    fn blur(&mut self, surface: SurfaceKey) {
        self.0.blur(surface);
    }

    fn load_image(&mut self, path: &Path) -> Result<ImageAsset> {
        self.0.load_image(path)
    }

    fn load_image_sized(&mut self, path: &Path, min_svg_px: u32) -> Result<ImageAsset> {
        self.0.load_image_sized(path, min_svg_px)
    }

    fn load_image_bytes(&mut self, bytes: &[u8]) -> Result<ImageAsset> {
        self.0.load_image_bytes(bytes)
    }

    fn load_image_bytes_sized(&mut self, bytes: &[u8], min_svg_px: u32) -> Result<ImageAsset> {
        self.0.load_image_bytes_sized(bytes, min_svg_px)
    }

    fn load_image_static(&mut self, bytes: &'static [u8]) -> Result<ImageAsset> {
        self.0.load_image_static(bytes)
    }

    fn load_image_static_sized(
        &mut self,
        bytes: &'static [u8],
        min_svg_px: u32,
    ) -> Result<ImageAsset> {
        self.0.load_image_static_sized(bytes, min_svg_px)
    }

    fn load_raw_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset> {
        self.0
            .load_raw_image(width, height, rowstride, format, data)
    }

    fn create_dynamic_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset> {
        self.0
            .create_dynamic_image(width, height, rowstride, format, data)
    }

    fn update_dynamic_image(
        &mut self,
        asset: ImageAsset,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset> {
        self.0
            .update_dynamic_image(asset, width, height, rowstride, format, data)
    }

    fn update_dynamic_image_region(
        &mut self,
        asset: ImageAsset,
        rect: BufferRect,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<()> {
        self.0
            .update_dynamic_image_region(asset, rect, rowstride, format, data)
    }

    fn set_image_retention(&mut self, asset: ImageAsset, retention: AssetRetention) -> bool {
        self.0.set_image_retention(asset, retention)
    }

    fn evict_image_pixels(&mut self, asset: ImageAsset) -> bool {
        self.0.evict_image_pixels(asset)
    }

    fn unload_image(&mut self, asset: ImageAsset) -> bool {
        self.0.unload_image(asset)
    }

    fn audio(&self) -> Result<&waywi::audio::AudioClient> {
        self.0.audio()
    }

    fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
        self.0.player()
    }

    fn hyprland(&self) -> Result<&HyprlandClient> {
        self.0.hyprland()
    }

    fn dbus(&self) -> Result<&DbusClient> {
        self.0.dbus()
    }

    fn pam(&self) -> Result<&waywi::pam::PamClient> {
        self.0.pam()
    }

    fn set_backlight_percent(&mut self, device_name: &str, percent: f32) -> Result<()> {
        self.0.set_backlight_percent(device_name, percent)
    }

    fn set_ddc_brightness(&mut self, i2c_bus: u32, percent: f32) {
        self.0.system().set_ddc_brightness(i2c_bus, percent);
    }

    fn set_output_power(&mut self, output: Output, mode: OutputPowerMode) -> Result<()> {
        self.0.set_output_power(output, mode)
    }

    fn set_clipboard_text(&mut self, text: &str) -> Result<()> {
        self.0.set_clipboard_text(text)
    }

    fn set_clipboard_secret_text(&mut self, text: &str) -> Result<()> {
        self.0.set_clipboard_secret_text(text)
    }

    fn set_clipboard(&mut self, offers: Vec<(String, Vec<u8>)>) -> Result<()> {
        self.0.set_clipboard(ClipboardSelection::Clipboard, offers)
    }

    fn set_clipboard_secret(&mut self, offers: Vec<(String, Vec<u8>)>) -> Result<()> {
        self.0
            .set_clipboard_secret(ClipboardSelection::Clipboard, offers)
    }

    fn activate_toplevel(&mut self, id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
        self.0.activate_toplevel(id)
    }

    fn measure_text_cursor(
        &mut self,
        text: &str,
        font: &Font,
        font_size: LogicalPx,
        cursor_byte: usize,
    ) -> waywi::text::TextCursorMetrics {
        self.0
            .measure_text_cursor(text, font, font_size, cursor_byte)
    }
}

/// Drains deferred widget-local effects into `ctx`, mapping each `M` into `ShellMsg`.
pub fn drain_widget_effects<M: 'static>(
    effects: Vec<WidgetEffect<M>>,
    ctx: &mut EffectCtx<'_, ShellMsg>,
    map: fn(M) -> ShellMsg,
) {
    for eff in effects {
        match eff {
            WidgetEffect::After { delay, msg } => ctx.after(delay, map(msg)),
            WidgetEffect::LoadImageAsync { path, map: inner } => {
                ctx.load_image_async(path, move |res| map(inner(res)));
            }
            WidgetEffect::SpawnBlocking { task, map: inner } => {
                ctx.spawn_blocking(task, move |val| map(inner(val)));
            }
            WidgetEffect::CaptureScreen {
                target,
                options,
                map: inner,
            } => {
                ctx.capture_screen(target, options, move |res| map(inner(res)));
            }
            WidgetEffect::RequestActivationToken { app_id, map: inner } => {
                ctx.request_activation_token(app_id.as_deref(), move |tok| map(inner(tok.ok())));
            }
        }
    }
}
