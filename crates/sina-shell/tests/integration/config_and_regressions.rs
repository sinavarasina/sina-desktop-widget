//! Configuration TOML round-trip, legacy key migration, and audit bug regression tests.

use sina_core::config::{MemoryProfile, MetricPlacement, MetricWidgetId, RendererMode, TomlDoc};
use sina_core::palette::ColorPaletteId;
use sina_core::secret::zeroize_string;
use sina_shell::ShellConfig;

#[test]
fn shell_config_round_trips_through_toml_doc_without_loss() {
    let mut cfg = ShellConfig::from_doc(&TomlDoc::new());
    cfg.palette = ColorPaletteId::TokyoNight;
    cfg.renderer = RendererMode::Software;
    cfg.memory_profile = MemoryProfile::LowMemory;
    cfg.anim.animations_enabled = false;
    cfg.anim.popup_anim_ms = 240;
    cfg.anim.respect_reduced_motion = true;
    cfg.sound.sound_volume_pct = 45;
    cfg.show_mpris = false;
    cfg.show_visualizer = false;
    cfg.font_ui = String::from("Inter");
    cfg.font_mono = String::from("Iosevka");
    cfg.cycle_metric_placement(MetricWidgetId::Cpu);

    let mut doc = TomlDoc::new();
    cfg.write_to_doc(&mut doc);
    let raw = doc.to_toml();
    let reparsed_doc = TomlDoc::parse(&raw);
    let reparsed_shell = ShellConfig::from_doc(&reparsed_doc);

    assert_eq!(reparsed_shell.palette, ColorPaletteId::TokyoNight);
    assert_eq!(reparsed_shell.renderer, RendererMode::Software);
    assert_eq!(reparsed_shell.memory_profile, MemoryProfile::LowMemory);
    assert!(!reparsed_shell.anim.animations_enabled);
    assert_eq!(reparsed_shell.anim.popup_anim_ms, 240);
    assert!(reparsed_shell.anim.respect_reduced_motion);
    assert_eq!(reparsed_shell.sound.sound_volume_pct, 45);
    assert!(!reparsed_shell.show_mpris);
    assert!(!reparsed_shell.show_visualizer);
    assert_eq!(reparsed_shell.font_ui, "Inter");
    assert_eq!(reparsed_shell.font_mono, "Iosevka");

    let cpu_slot = reparsed_shell
        .right_metrics
        .iter()
        .find(|s| s.id == MetricWidgetId::Cpu)
        .expect("cpu slot present");
    assert_eq!(cpu_slot.placement, MetricPlacement::Drawer);
}

#[test]
fn toml_doc_preserves_unknown_sections_and_legacy_general_keys_remain_compatible() {
    let legacy_toml = r#"
[theme]
palette = "monotone"

[general]
renderer = "software"
clipboard_max_items = 60
screenshot_delay_ms = 1200
zoom_default_pct = 250

[visualizer]
palette = "minimal_neutral"

[user_custom]
keep_me = "preserved"
"#;

    let mut doc = TomlDoc::parse(legacy_toml);
    let cfg = ShellConfig::from_doc(&doc);
    assert_eq!(cfg.palette, ColorPaletteId::Monotone);
    assert_eq!(cfg.renderer, RendererMode::Software);

    cfg.write_to_doc(&mut doc);
    let out = doc.to_toml();
    assert!(out.contains("palette = \"monotone\""));
    assert!(out.contains("keep_me = \"preserved\""));
    assert!(out.contains("clipboard_max_items = 60"));
}

#[test]
fn secret_zeroization_clears_string_storage_without_panicking() {
    let mut secret = String::from("super-secret-polkit-passphrase");
    zeroize_string(&mut secret);
    assert!(secret.is_empty());
}

#[cfg(feature = "widget-quick-menu")]
#[test]
fn migrated_quick_menu_witch_sprite_asset_exists_in_crate_assets() {
    let sprite_path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../widget-quick-menu/assets/sprites/yuki_nagato_yakusoku_psp_portraits/21_witch_profile_right/base_body.png"
    ));
    assert!(
        sprite_path.is_file(),
        "migrated quick-menu sprite must exist at {}",
        sprite_path.display()
    );
}
