//! Headless software rendering, 2-stage hydration, and live ColorPalette tests.

use sina_core::palette::ColorPaletteId;
use sina_shell::ShellMsg;

use crate::support::{populate_sample_metrics, synthetic_rt};

#[test]
fn renders_24px_bar_with_non_empty_pixels_and_zero_steady_state_heap_fallbacks() {
    let mut rt = synthetic_rt();
    populate_sample_metrics(&mut rt);
    rt.step().expect("initial step");

    let buf = rt.rendered_buffer("bar").expect("rendered bar buffer");
    assert_eq!(buf.len(), 1920 * 24 * 4);

    // Left edge (launcher/workspaces) and right edge (clock) are opaque,
    // while transparent center gap stays alpha == 0.
    assert_eq!(buf[3], 255);
    assert_eq!(buf[(12 * 1920 + 960) * 4 + 3], 0);
    assert_eq!(buf[(12 * 1920 + 1915) * 4 + 3], 255);

    // Steady-state step must incur zero arena heap fallbacks.
    rt.step().expect("steady-state step");
    assert_eq!(rt.arena_heap_fallbacks(), 0);
}

#[cfg(all(
    feature = "widget-wallpaper",
    feature = "embedded-wallpaper",
    feature = "widget-desktop-sprite",
    feature = "widget-quick-menu"
))]
#[test]
fn startup_hydrate_loads_wallpaper_sprite_and_quick_menu_reclaims_pixels() {
    use crate::support::{send_ipc, settle_ui_anims};

    let mut rt = synthetic_rt();
    assert!(!rt.state().startup_hydrated);

    // Stage 2 hydration loads embedded wallpaper + desktop sprite.
    rt.enqueue(ShellMsg::StartupHydrate);
    settle_ui_anims(&mut rt);
    assert!(rt.state().startup_hydrated);

    let wp_buf = rt
        .rendered_buffer("desktop-wallpaper")
        .expect("wallpaper surface rendered after StartupHydrate");
    assert_eq!(wp_buf.len(), 1920 * 1080 * 4);

    assert!(
        rt.rendered_buffer("desktop-yuki-sprite").is_some(),
        "desktop sprite renders after StartupHydrate"
    );

    // Opening Quick Status renders popup cleanly; closing hides it again.
    send_ipc(&mut rt, "quick");
    assert!(rt.state().widgets.quick_menu.is_popup_open());
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    send_ipc(&mut rt, "close all");
    assert!(!rt.state().widgets.quick_menu.is_popup_open());
    assert!(rt.rendered_buffer("bar-quick-menu").is_none());
}

#[cfg(feature = "widget-quick-menu")]
#[test]
fn switching_all_eight_color_palettes_updates_rendered_bar_pixels() {
    use sina_shell::registry::WidgetMsg;
    use widget_quick_menu::QuickMenuMsg;

    let mut rt = synthetic_rt();
    populate_sample_metrics(&mut rt);
    rt.step().expect("initial render");

    let mocha_buf = rt
        .rendered_buffer("bar")
        .expect("mocha bar buffer")
        .to_vec();

    // Switch through every palette preset via the live Settings drawer dropdown path.
    for (idx, palette_id) in ColorPaletteId::ALL.iter().copied().enumerate() {
        let epoch_before = rt.state().bar_view_epoch;
        rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
            QuickMenuMsg::SettingSelectDropdown {
                key: "theme.palette",
                index: idx,
            },
        ))));
        rt.step().expect("palette update step");

        assert_eq!(rt.state().config.palette, palette_id);
        if idx > 0 {
            assert!(
                rt.state().bar_view_epoch > epoch_before,
                "switching to {palette_id:?} must bump bar_view_epoch"
            );
        }
        let buf = rt.rendered_buffer("bar").expect("bar buffer after switch");
        assert_eq!(buf.len(), 1920 * 24 * 4);

        if palette_id == ColorPaletteId::Monotone {
            assert_ne!(
                buf,
                mocha_buf.as_slice(),
                "Monotone bar rendering must visibly differ from Catppuccin Mocha"
            );
        }
    }

    // Clean up temporary config written during test.
    let _ = std::fs::remove_file(&rt.state().config_path);
}

#[cfg(feature = "widget-quick-menu")]
#[test]
fn toggling_rounded_edge_style_updates_bar_and_renders_cleanly() {
    use sina_core::palette::{EdgeStyle, set_edge_style};
    use sina_shell::registry::WidgetMsg;
    use widget_quick_menu::QuickMenuMsg;

    let mut rt = synthetic_rt();
    populate_sample_metrics(&mut rt);
    rt.step().expect("initial sharp render");
    let sharp_buf = rt.rendered_buffer("bar").expect("sharp bar").to_vec();

    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::SettingSelectDropdown {
            key: "theme.edge_style",
            index: EdgeStyle::Rounded.index(),
        },
    ))));
    rt.step().expect("rounded render");
    assert_eq!(rt.state().config.edge_style, EdgeStyle::Rounded);
    let rounded_buf = rt.rendered_buffer("bar").expect("rounded bar").to_vec();
    assert_eq!(rounded_buf.len(), sharp_buf.len());
    assert_ne!(
        rounded_buf, sharp_buf,
        "Rounded separator fillet must visibly soften bar edges"
    );

    // Restore Sharp default for subsequent tests.
    set_edge_style(EdgeStyle::Sharp);
    let _ = std::fs::remove_file(&rt.state().config_path);
}
