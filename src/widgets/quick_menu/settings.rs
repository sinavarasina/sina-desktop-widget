//! Expandable Quick Menu Settings panel with a scrollable vertical section rail,
//! Powerline-notched section banner, and scrollable Catppuccin Mocha sharp controls
//! (toggles, live IME path input, value/action badges, inline dropdowns, and steppers).

use waywi::prelude::*;

use crate::app::clipboard::ClipboardSecretMode;
use crate::app::config::{
    CONFIG_FILE_NAME, DesktopPoseMode, MemoryProfile, MetricPlacement, QUICK_MENU_POSE_LABELS,
    RendererMode, RightMetricSlot, SettingStepperId, SettingToggleId, SettingsDropdown,
    SettingsSection, WallpaperFit,
};
use crate::app::state::{HoverTarget, Msg, State};
use crate::app::visualizer::{VisualizerMode, VisualizerPalette};
use crate::theme::{
    BLUE, CRUST, GREEN, MANTLE, MAUVE, OVERLAY0, RED, SUBTEXT1, SURFACE0, SURFACE1, TEXT, font_ui,
    font_ui_semibold,
};
use crate::widgets::quick_menu::QUICK_MENU_WIDTH;
use crate::widgets::text::marquee_slice;

pub const SETTINGS_RAIL_W: f32 = 50.0;
const SETTINGS_GAP: f32 = 6.0;
const SETTINGS_BODY_W: f32 = QUICK_MENU_WIDTH - SETTINGS_RAIL_W - SETTINGS_GAP;

const RAIL_PAD: f32 = 4.0;
const RAIL_TAB_H: f32 = 48.0;
const RAIL_TAB_GAP: f32 = 4.0;

const BODY_PAD: f32 = 8.0;
const HEADER_H: f32 = 24.0;
const HEADER_GAP: f32 = 8.0;
const LIST_CONTENT_W: f32 = SETTINGS_BODY_W - BODY_PAD * 2.0 - 6.0;

#[must_use]
pub fn settings_panel_height(state: &State) -> f32 {
    state.layout().settings_panel_height
}

#[must_use]
pub fn settings_rail_view_h(state: &State) -> f32 {
    (settings_panel_height(state) - RAIL_PAD * 2.0).max(48.0)
}

#[must_use]
pub fn settings_list_view_h(state: &State) -> f32 {
    (settings_panel_height(state) - BODY_PAD * 2.0 - HEADER_H - HEADER_GAP).max(64.0)
}

const ROW_H: f32 = 30.0;
const SUBSECTION_H: f32 = 18.0;
const ROW_GAP: f32 = 6.0;
const DROPDOWN_OPT_H: f32 = 24.0;
const DROPDOWN_OPT_GAP: f32 = 3.0;
const DROPDOWN_BOX_W: f32 = 136.0;
const ERROR_LINE_H: f32 = 16.0;

/// Total logical height of all vertical section tabs for rail scroll clamping.
#[must_use]
pub fn settings_rail_content_height() -> f32 {
    let n = SettingsSection::ALL.len();
    (n as f32) * RAIL_TAB_H + (n.saturating_sub(1) as f32) * RAIL_TAB_GAP
}

/// Total logical height of the active section's settings rows, subsections, open dropdowns,
/// and optional error line for exact scroll clamping.
#[must_use]
pub fn settings_list_content_height(state: &State) -> f32 {
    let (base_rows, subsections): (usize, usize) = match state.settings_ui.active_section {
        SettingsSection::General => (16, 3),
        SettingsSection::Audio => (9, 3),
        SettingsSection::Desktop => (10, 2),
        SettingsSection::Bar => (10 + state.config.widgets.right_metrics.len(), 2),
    };

    let item_count = base_rows + subsections;
    let mut total = (base_rows as f32) * ROW_H
        + (subsections as f32) * SUBSECTION_H
        + (item_count.saturating_sub(1) as f32) * ROW_GAP;

    if state.settings_ui.active_section == SettingsSection::Desktop
        && state.settings_ui.wallpaper_error.is_some()
    {
        total += ERROR_LINE_H + ROW_GAP;
    }

    let extra_opts = match (
        state.settings_ui.active_section,
        state.settings_ui.open_dropdown,
    ) {
        (SettingsSection::General, Some(SettingsDropdown::ClipboardSecretMode)) => {
            ClipboardSecretMode::ALL.len()
        }
        (SettingsSection::General, Some(SettingsDropdown::Renderer)) => RendererMode::ALL.len(),
        (SettingsSection::General, Some(SettingsDropdown::MemoryProfile)) => {
            MemoryProfile::ALL.len()
        }
        (SettingsSection::Audio, Some(SettingsDropdown::VisualizerMode)) => {
            VisualizerMode::ALL.len()
        }
        (SettingsSection::Audio, Some(SettingsDropdown::VisualizerPalette)) => {
            VisualizerPalette::ALL.len()
        }
        (SettingsSection::Desktop, Some(SettingsDropdown::WallpaperFit)) => WallpaperFit::ALL.len(),
        (SettingsSection::Desktop, Some(SettingsDropdown::DesktopPose)) => {
            DesktopPoseMode::LABELS.len()
        }
        (SettingsSection::Desktop, Some(SettingsDropdown::QuickMenuPose)) => {
            QUICK_MENU_POSE_LABELS.len()
        }
        _ => 0,
    };

    if extra_opts > 0 {
        total += (extra_opts as f32) * DROPDOWN_OPT_H
            + (extra_opts.saturating_sub(1) as f32) * DROPDOWN_OPT_GAP
            + ROW_GAP;
    }

    total
}

/// Builds the two-column Settings drawer (left scrollable vertical rail + right scrollable pane).
pub fn build_settings_panel(state: &State) -> Element<Msg> {
    let panel_h = settings_panel_height(state);
    row()
        .key("quick-settings-panel")
        .size((px(QUICK_MENU_WIDTH), px(panel_h)))
        .gap(px(SETTINGS_GAP))
        .child(build_section_rail(state, panel_h))
        .child(build_section_body(state, panel_h))
        .into()
}

fn build_section_rail(state: &State, panel_h: f32) -> Element<Msg> {
    let tab_w = SETTINGS_RAIL_W - RAIL_PAD * 2.0;
    let rail_view_h = settings_rail_view_h(state);
    let content_h = settings_rail_content_height();
    let max_scroll = (content_h - rail_view_h).max(0.0);
    let scroll_y = state.settings_ui.rail_scroll_y.clamp(0.0, max_scroll);

    let tabs = SettingsSection::ALL.into_iter().map(|section| {
        let idx = section.index();
        let active = state.settings_ui.active_section == section;
        let hovered = state.hovered == HoverTarget::SettingsTab(idx);
        let bg = if active {
            MANTLE
        } else if hovered {
            SURFACE0
        } else {
            Color::TRANSPARENT
        };
        let border = if active {
            SURFACE1
        } else if hovered {
            SURFACE0
        } else {
            Color::TRANSPARENT
        };
        let icon_col = if active {
            MAUVE
        } else if hovered {
            TEXT
        } else {
            SUBTEXT1
        };
        let label_col = if active || hovered { TEXT } else { OVERLAY0 };

        let tab_borders = if active {
            let side = Border::new(px(1.0), border);
            BorderSides::per_side(side, side, side, Border::new(px(2.0), MAUVE))
        } else {
            BorderSides::all(Border::new(px(1.0), border))
        };

        column()
            .key(("settings-tab", idx))
            .size((px(tab_w), px(RAIL_TAB_H)))
            .gap(px(3.0))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(bg)
            .border_sides(tab_borders)
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::SettingsTab(idx)))
            .on_leave(Msg::Leave(HoverTarget::SettingsTab(idx)))
            .on_click(Msg::SettingsSelectSection(section))
            .child(
                text(section.icon())
                    .font(font_ui())
                    .font_size(px(12.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(icon_col),
            )
            .child(
                text(section.short_label())
                    .font(font_ui_semibold())
                    .font_size(px(8.5))
                    .color(label_col),
            )
    });

    let tab_col = column()
        .size((px(tab_w), px(content_h)))
        .gap(px(RAIL_TAB_GAP))
        .position(Position::absolute(px(0.0), px(-scroll_y)))
        .children(tabs);

    let viewport = stack()
        .size((px(tab_w), px(rail_view_h)))
        .position(Position::absolute(
            px(RAIL_PAD),
            px(RAIL_PAD),
        ))
        .clip(true)
        .on_scroll(|sc| Some(Msg::SettingsRailScroll(sc)))
        .child(tab_col);

    stack()
        .key("settings-section-rail")
        .size((px(SETTINGS_RAIL_W), px(panel_h)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .child(viewport)
        .child_if(max_scroll > 0.5, || {
            build_scrollbar_thumb(
                SETTINGS_RAIL_W - 3.0,
                RAIL_PAD,
                rail_view_h,
                content_h,
                scroll_y,
            )
        })
        .into()
}

fn build_section_body(state: &State, panel_h: f32) -> Element<Msg> {
    let section = state.settings_ui.active_section;
    let inner_w = SETTINGS_BODY_W - BODY_PAD * 2.0;
    let list_view_h = settings_list_view_h(state);

    let banner = build_notched_section_banner(section.title(), inner_w);
    let content_h = settings_list_content_height(state);
    let max_scroll = (content_h - list_view_h).max(0.0);
    let scroll_y = state.settings_ui.list_scroll_y.clamp(0.0, max_scroll);

    let rows = match section {
        SettingsSection::General => build_general_rows(state),
        SettingsSection::Audio => build_audio_rows(state),
        SettingsSection::Desktop => build_desktop_rows(state),
        SettingsSection::Bar => build_bar_rows(state),
    };

    let list_col = column()
        .size((px(LIST_CONTENT_W), px(content_h)))
        .gap(px(ROW_GAP))
        .position(Position::absolute(px(0.0), px(-scroll_y)))
        .children(rows);

    let viewport_group = stack()
        .size((px(inner_w), px(list_view_h)))
        .child(
            stack()
                .size((px(LIST_CONTENT_W), px(list_view_h)))
                .clip(true)
                .on_scroll(|sc| Some(Msg::SettingsListScroll(sc)))
                .child(list_col),
        )
        .child_if(max_scroll > 0.5, || {
            build_scrollbar_thumb(
                inner_w - 2.0,
                0.0,
                list_view_h,
                content_h,
                scroll_y,
            )
        });

    column()
        .key("settings-section-body")
        .size((px(SETTINGS_BODY_W), px(panel_h)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .padding(px(BODY_PAD))
        .gap(px(HEADER_GAP))
        .child(banner)
        .child(viewport_group)
        .into()
}

/// Powerline-notched section title banner (`>  Section  <`) matching the bar's sharp chevron language.
fn build_notched_section_banner(title: &'static str, width: f32) -> Element<Msg> {
    let ribbon_canvas = canvas(
        Size::new(px(width), px(HEADER_H)),
        move |p| {
            let notch = 9.0_f32;
            let mid_y = HEADER_H * 0.5;
            let mut pb = PathBuilder::new();
            pb.move_to(px(0.5), px(0.5))
                .line_to(px(width - 0.5), px(0.5))
                .line_to(px(width - notch), px(mid_y))
                .line_to(px(width - 0.5), px(HEADER_H - 0.5))
                .line_to(px(0.5), px(HEADER_H - 0.5))
                .line_to(px(notch), px(mid_y))
                .close();
            p.fill_path(&pb, SURFACE0);
            p.stroke_path(&pb, px(1.0), SURFACE1);

            let mut left_accent = PathBuilder::new();
            left_accent
                .move_to(px(2.0), px(1.5))
                .line_to(px(notch + 1.5), px(mid_y))
                .line_to(px(2.0), px(HEADER_H - 1.5));
            p.stroke_path(&left_accent, px(1.2), MAUVE);

            let mut right_accent = PathBuilder::new();
            right_accent
                .move_to(px(width - 2.0), px(1.5))
                .line_to(px(width - notch - 1.5), px(mid_y))
                .line_to(px(width - 2.0), px(HEADER_H - 1.5));
            p.stroke_path(&right_accent, px(1.2), MAUVE);
        },
    )
    .cache_key(("settings-banner", title, width.to_bits()))
    .key("settings-banner-bg");

    stack()
        .key(("settings-header", title))
        .size((px(width), px(HEADER_H)))
        .child(ribbon_canvas)
        .child(
            text(title)
                .font(font_ui_semibold())
                .font_size(px(10.5))
                .color(TEXT)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn build_scrollbar_thumb(
    x: f32,
    top_y: f32,
    view_h: f32,
    content_h: f32,
    scroll_y: f32,
) -> Element<Msg> {
    let ratio = (view_h / content_h).clamp(0.15, 1.0);
    let thumb_h = (view_h * ratio).max(18.0);
    let max_scroll = (content_h - view_h).max(1.0);
    let track_span = (view_h - thumb_h).max(0.0);
    let thumb_y = top_y + (scroll_y / max_scroll) * track_span;

    stack()
        .position(Position::absolute(px(x), px(top_y)))
        .size((px(2.0), px(view_h)))
        .fill(SURFACE0)
        .child(
            container()
                .position(Position::absolute(
                    px(0.0),
                    px(thumb_y - top_y),
                ))
                .size((px(2.0), px(thumb_h)))
                .fill(MAUVE),
        )
        .into()
}

// --- Section Row Builders ---

/// Minimalist sharp subsection divider (`| TITLE ───────`) matching Catppuccin Mocha geometry.
fn subsection_header(key: &'static str, title: &'static str) -> Element<Msg> {
    row()
        .key(("settings-sub", key))
        .size((px(LIST_CONTENT_W), px(SUBSECTION_H)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            container()
                .size((px(2.0), px(10.0)))
                .fill(MAUVE),
        )
        .child(
            text(title)
                .font(font_ui_semibold())
                .font_size(px(8.5))
                .color(MAUVE),
        )
        .child(
            container()
                .size((Length::Fill, px(1.0)))
                .fill(SURFACE0),
        )
        .into()
}

fn build_general_rows(state: &State) -> Vec<Element<Msg>> {
    let g = &state.config.general;
    let countdown_label = if g.power_countdown_secs == 0 {
        String::from("Off")
    } else {
        format!("{}s", g.power_countdown_secs)
    };
    let clip_max_label = format!("{}", g.clipboard_max_items);
    let zoom_pct_label = format!("{:.1}x", f32::from(g.zoom_default_pct) / 100.0);
    let mut rows = vec![
        subsection_header("gen-clock", "CLOCK & POWER"),
        toggle_row(
            state,
            0,
            "24-Hour Clock",
            g.clock_24h,
            SettingToggleId::Clock24h,
        ),
        toggle_row(
            state,
            1,
            "Date Clock Default",
            g.clock_alt_default,
            SettingToggleId::ClockAltDefault,
        ),
        toggle_row(
            state,
            2,
            "Foreground Booster",
            g.foreground_booster,
            SettingToggleId::ForegroundBooster,
        ),
        stepper_row(
            state,
            3,
            "Power Countdown",
            &countdown_label,
            SettingStepperId::PowerCountdownSecs,
        ),
        subsection_header("gen-clip-tools", "CLIPBOARD & TOOLKIT"),
        dropdown_row(
            state,
            65,
            "Secret Mode",
            g.clipboard_secret_mode.label(),
            SettingsDropdown::ClipboardSecretMode,
        ),
    ];
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::ClipboardSecretMode) {
        let labels: Vec<&'static str> = ClipboardSecretMode::ALL
            .iter()
            .map(|m| m.label())
            .collect();
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::ClipboardSecretMode,
            &labels,
            g.clipboard_secret_mode.index(),
            175,
        ));
    }
    rows.extend([
        toggle_row(
            state,
            60,
            "Mask Secrets",
            g.clipboard_mask_secrets,
            SettingToggleId::ClipboardMaskSecrets,
        ),
        stepper_row(
            state,
            61,
            "Clipboard Limit",
            &clip_max_label,
            SettingStepperId::ClipboardMaxItems,
        ),
        toggle_row(
            state,
            62,
            "Shot Copy Default",
            g.screenshot_copy_default,
            SettingToggleId::ScreenshotCopyDefault,
        ),
        toggle_row(
            state,
            63,
            "Shot Save Default",
            g.screenshot_save_default,
            SettingToggleId::ScreenshotSaveDefault,
        ),
        stepper_row(
            state,
            64,
            "Default Zoom",
            &zoom_pct_label,
            SettingStepperId::ZoomDefaultPct,
        ),
        toggle_row(
            state,
            66,
            "Auto-Mount USB",
            state.config.disk.auto_mount_removable,
            SettingToggleId::DiskAutoMountRemovable,
        ),
        subsection_header("gen-cfg", "RUNTIME & CONFIG"),
        toggle_row(
            state,
            67,
            "Reduced Motion",
            g.respect_reduced_motion,
            SettingToggleId::RespectReducedMotion,
        ),
        dropdown_row(
            state,
            6,
            "Renderer (restart)",
            g.renderer.label(),
            SettingsDropdown::Renderer,
        ),
    ]);

    if state.settings_ui.open_dropdown == Some(SettingsDropdown::Renderer) {
        let labels: Vec<&'static str> = RendererMode::ALL.iter().map(|r| r.label()).collect();
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::Renderer,
            &labels,
            g.renderer.index(),
            180,
        ));
    }

    rows.push(dropdown_row(
        state,
        7,
        "Memory (restart)",
        g.memory_profile.label(),
        SettingsDropdown::MemoryProfile,
    ));
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::MemoryProfile) {
        let labels: Vec<&'static str> = MemoryProfile::ALL.iter().map(|m| m.label()).collect();
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::MemoryProfile,
            &labels,
            g.memory_profile.index(),
            190,
        ));
    }

    rows.push(value_row(
        state,
        4,
        "Config Storage",
        CONFIG_FILE_NAME,
        SUBTEXT1,
    ));
    rows.push(action_row(
        state,
        5,
        "Reset Defaults",
        "Reset",
        RED,
        Msg::SettingsResetDefaults,
    ));
    rows
}

fn build_audio_rows(state: &State) -> Vec<Element<Msg>> {
    let a = &state.config.audio;
    let vol_label = format!("{}%", a.sound_volume_pct);
    let gain_label = format!("{}%", a.visualizer_gain_pct);
    let theme_label = marquee_slice(&state.sounds.detected_theme, 16, 0);
    let mut rows = vec![
        subsection_header("audio-engine", "SOUND ENGINE"),
        toggle_row(
            state,
            10,
            "XDG Sound Theme",
            a.xdg_sounds_enabled,
            SettingToggleId::XdgSoundsEnabled,
        ),
        toggle_row(
            state,
            11,
            "UI Feedback Sounds",
            a.ui_feedback_sounds,
            SettingToggleId::UiFeedbackSounds,
        ),
        toggle_row(
            state,
            12,
            "Notification Sounds",
            a.notification_sounds,
            SettingToggleId::NotificationSounds,
        ),
        stepper_row(
            state,
            13,
            "Sound Volume",
            &vol_label,
            SettingStepperId::SoundVolumePct,
        ),
        subsection_header("audio-theme", "THEME"),
        value_row(state, 14, "Active Theme", &theme_label, MAUVE),
        action_row(
            state,
            15,
            "Preview Cue",
            "Test",
            MAUVE,
            Msg::SettingsPreviewSound,
        ),
        subsection_header("audio-viz", "VISUALIZER"),
        dropdown_row(
            state,
            16,
            "Visualizer Mode",
            state.config.widgets.visualizer_mode.label(),
            SettingsDropdown::VisualizerMode,
        ),
    ];
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::VisualizerMode) {
        let labels: Vec<&'static str> = VisualizerMode::ALL.iter().map(|m| m.label()).collect();
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::VisualizerMode,
            &labels,
            state.config.widgets.visualizer_mode.index(),
            150,
        ));
    }
    rows.push(dropdown_row(
        state,
        17,
        "Visualizer Palette",
        a.visualizer_palette.label(),
        SettingsDropdown::VisualizerPalette,
    ));
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::VisualizerPalette) {
        let labels: Vec<&'static str> = VisualizerPalette::ALL
            .iter()
            .map(|p| p.label())
            .collect();
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::VisualizerPalette,
            &labels,
            a.visualizer_palette.index(),
            160,
        ));
    }
    rows.push(stepper_row(
        state,
        18,
        "Visualizer Gain",
        &gain_label,
        SettingStepperId::VisualizerGainPct,
    ));
    rows
}

fn build_desktop_rows(state: &State) -> Vec<Element<Msg>> {
    let wp = &state.config.wallpaper;
    let sp = &state.config.sprite;
    let mut rows = vec![
        subsection_header("desk-wp", "WALLPAPER"),
        toggle_row(
            state,
            20,
            "Enable Wallpaper",
            wp.enabled,
            SettingToggleId::WallpaperEnabled,
        ),
        build_wallpaper_path_row(state, 21),
    ];

    if let Some(ref err) = state.settings_ui.wallpaper_error {
        rows.push(
            row()
                .key("settings-wp-err")
                .size((px(LIST_CONTENT_W), px(ERROR_LINE_H)))
                .padding((px(0.0), px(6.0)))
                .align(Align::Center)
                .child(
                    text(marquee_slice(err, 44, 0))
                        .font(font_ui())
                        .font_size(px(9.0))
                        .color(RED),
                )
                .into(),
        );
    }

    rows.push(dropdown_row(
        state,
        22,
        "Fit Mode",
        wp.fit.label(),
        SettingsDropdown::WallpaperFit,
    ));
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::WallpaperFit) {
        let labels: Vec<&'static str> = WallpaperFit::ALL.iter().map(|f| f.label()).collect();
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::WallpaperFit,
            &labels,
            wp.fit.index(),
            200,
        ));
    }

    // Companion / Character Sprite subsection (Yuki Nagato)
    rows.push(subsection_header("desk-yuki", "COMPANION · YUKI"));
    rows.push(toggle_row(
        state,
        30,
        "Desktop Sprite",
        sp.desktop_enabled,
        SettingToggleId::SpriteDesktopEnabled,
    ));
    rows.push(toggle_row(
        state,
        31,
        "Workspace Rotate",
        sp.rotate_on_workspace,
        SettingToggleId::SpriteRotateOnWorkspace,
    ));
    rows.push(toggle_row(
        state,
        32,
        "Notif Mouth React",
        sp.mouth_on_notification,
        SettingToggleId::SpriteMouthOnNotification,
    ));
    rows.push(dropdown_row(
        state,
        33,
        "Desktop Pose",
        sp.desktop_pose.label(),
        SettingsDropdown::DesktopPose,
    ));
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::DesktopPose) {
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::DesktopPose,
            &DesktopPoseMode::LABELS,
            sp.desktop_pose.index(),
            300,
        ));
    }

    let qm_label = QUICK_MENU_POSE_LABELS[sp.quick_menu_pose % QUICK_MENU_POSE_LABELS.len()];
    rows.push(dropdown_row(
        state,
        34,
        "Quick Menu Pose",
        qm_label,
        SettingsDropdown::QuickMenuPose,
    ));
    if state.settings_ui.open_dropdown == Some(SettingsDropdown::QuickMenuPose) {
        rows.push(dropdown_options_block(
            state,
            SettingsDropdown::QuickMenuPose,
            &QUICK_MENU_POSE_LABELS,
            sp.quick_menu_pose % QUICK_MENU_POSE_LABELS.len(),
            350,
        ));
    }

    let scale_label = format!("{}%", sp.desktop_scale_pct);
    let interval_label = format!("{}s", sp.rotate_interval_secs);
    rows.push(stepper_row(
        state,
        35,
        "Desktop Scale",
        &scale_label,
        SettingStepperId::DesktopScalePct,
    ));
    rows.push(stepper_row(
        state,
        36,
        "Rotate Interval",
        &interval_label,
        SettingStepperId::SpriteRotateIntervalSecs,
    ));
    rows
}

fn build_bar_rows(state: &State) -> Vec<Element<Msg>> {
    let w = &state.config.widgets;
    let mut rows = vec![
        subsection_header("bar-left", "BAR MODULES"),
        toggle_row(
            state,
            39,
            "Launcher Logo",
            w.show_logo,
            SettingToggleId::WidgetLogo,
        ),
        toggle_row(
            state,
            40,
            "System Info",
            w.show_sysinfo,
            SettingToggleId::WidgetSysInfo,
        ),
        toggle_row(
            state,
            41,
            "Workspaces",
            w.show_workspaces,
            SettingToggleId::WidgetWorkspaces,
        ),
        toggle_row(
            state,
            42,
            "Window Title",
            w.show_window_info,
            SettingToggleId::WidgetWindowInfo,
        ),
        toggle_row(
            state,
            43,
            "Notifications",
            w.show_notifications,
            SettingToggleId::WidgetNotifications,
        ),
        toggle_row(
            state,
            47,
            "Privacy Pill",
            w.show_privacy,
            SettingToggleId::WidgetPrivacy,
        ),
        toggle_row(
            state,
            44,
            "Media (MPRIS)",
            w.show_mpris,
            SettingToggleId::WidgetMpris,
        ),
        toggle_row(
            state,
            48,
            "Clipboard",
            w.show_clipboard,
            SettingToggleId::WidgetClipboard,
        ),
        toggle_row(
            state,
            45,
            "System Tray",
            w.show_tray,
            SettingToggleId::WidgetTray,
        ),
        toggle_row(
            state,
            46,
            "Audio Visualizer",
            w.show_visualizer,
            SettingToggleId::WidgetVisualizer,
        ),
        subsection_header("bar-metrics", "METRICS & DRAWER"),
    ];

    let total = w.right_metrics.len();
    for (idx, slot) in w.right_metrics.iter().copied().enumerate() {
        rows.push(metric_slot_row(state, 50 + idx, idx, total, slot));
    }
    rows
}

/// Unified reorderable metric row: `[ Label ]  [ Bar | Drawer | Off ]  [ ▲ ] [ ▼ ]`.
fn metric_slot_row(
    state: &State,
    row_id: usize,
    idx: usize,
    total: usize,
    slot: RightMetricSlot,
) -> Element<Msg> {
    let place_target = HoverTarget::SettingsMetricPlace(idx);
    let up_target = HoverTarget::SettingsMetricUp(idx);
    let down_target = HoverTarget::SettingsMetricDown(idx);
    let place_hovered = state.hovered == place_target;
    let up_hovered = state.hovered == up_target;
    let down_hovered = state.hovered == down_target;
    let can_up = idx > 0;
    let can_down = idx + 1 < total;

    let (place_accent, place_border) = match slot.placement {
        MetricPlacement::Bar => (MAUVE, MAUVE),
        MetricPlacement::Drawer => (BLUE, BLUE),
        MetricPlacement::Hidden => (OVERLAY0, SURFACE1),
    };

    let place_btn = row()
        .key(("settings-metric-place", slot.id as usize))
        .size((px(56.0), px(22.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if place_hovered { SURFACE0 } else { CRUST })
        .border(px(1.0), place_border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(place_target))
        .on_leave(Msg::Leave(place_target))
        .on_click(Msg::SettingsCycleMetricPlacement(slot.id))
        .child(
            text(slot.placement.label())
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(place_accent),
        );

    let arrow_btn = |key_tag: &'static str,
                     glyph: &'static str,
                     target: HoverTarget,
                     hovered: bool,
                     enabled: bool,
                     delta: i32| {
        row()
            .key((key_tag, slot.id as usize))
            .size((px(20.0), px(22.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(if enabled && hovered { SURFACE0 } else { CRUST })
            .border(
                px(1.0),
                if enabled && hovered {
                    MAUVE
                } else if enabled {
                    SURFACE1
                } else {
                    SURFACE0
                },
            )
            .child(
                text(glyph)
                    .font(font_ui())
                    .font_size(px(9.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if !enabled {
                        SURFACE1
                    } else if hovered {
                        MAUVE
                    } else {
                        SUBTEXT1
                    }),
            )
            .when(enabled, |btn| {
                btn.cursor(CursorShape::Pointer)
                    .on_hover(Msg::Hover(target))
                    .on_leave(Msg::Leave(target))
                    .on_click(Msg::SettingsMoveMetric { id: slot.id, delta })
            })
    };

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(place_btn)
        .child(arrow_btn(
            "settings-metric-up",
            "\u{f0d8}",
            up_target,
            up_hovered,
            can_up,
            -1,
        ))
        .child(arrow_btn(
            "settings-metric-dn",
            "\u{f0d7}",
            down_target,
            down_hovered,
            can_down,
            1,
        ));

    let any_hover = place_hovered || (can_up && up_hovered) || (can_down && down_hovered);
    let label_col = if slot.placement == MetricPlacement::Hidden {
        OVERLAY0
    } else if any_hover {
        TEXT
    } else {
        SUBTEXT1
    };

    row_shell(row_id, any_hover, None)
        .child(row_label(slot.id.label(), label_col))
        .child(controls)
        .into()
}

// --- Shared Control Primitives ---

fn row_shell(row_id: usize, hovered: bool, border_override: Option<Color>) -> Container<Msg> {
    let border = border_override.unwrap_or(if hovered { SURFACE1 } else { SURFACE0 });
    stack()
        .key(("settings-row", row_id))
        .size((px(LIST_CONTENT_W), px(ROW_H)))
        .fill(MANTLE)
        .border(px(1.0), border)
}

fn row_label(label: &'static str, color: Color) -> Element<Msg> {
    text(label)
        .font(font_ui())
        .font_size(px(10.5))
        .color(color)
        .position(Position::absolute(px(8.0), px(ROW_H * 0.5)))
        .anchor(ElementAnchor::CenterLeft)
        .into()
}

fn toggle_row(
    state: &State,
    row_id: usize,
    label: &'static str,
    checked: bool,
    toggle_id: SettingToggleId,
) -> Element<Msg> {
    let target = HoverTarget::SettingsRow(row_id);
    let hovered = state.hovered == target;

    let track_w = 34.0_f32;
    let track_h = 16.0_f32;
    let thumb_w = 12.0_f32;
    let thumb_h = 10.0_f32;
    let thumb_x = if checked { track_w - thumb_w - 3.0 } else { 3.0 };
    let track_border = if checked { MAUVE } else { SURFACE1 };
    let thumb_col = if checked { MAUVE } else { OVERLAY0 };

    let switch = stack()
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .size((px(track_w), px(track_h)))
        .fill(CRUST)
        .border(px(1.0), track_border)
        .child(
            container()
                .position(Position::absolute(px(thumb_x), px(3.0)))
                .size((px(thumb_w), px(thumb_h)))
                .fill(thumb_col),
        );

    row_shell(row_id, hovered, None)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(Msg::SettingsToggle(toggle_id))
        .child(row_label(label, if hovered { TEXT } else { SUBTEXT1 }))
        .child(switch)
        .into()
}

fn build_wallpaper_path_row(state: &State, row_id: usize) -> Element<Msg> {
    let focused = state.settings_ui.wallpaper_focused;
    let display = state.settings_ui.wallpaper_input.display_text();
    let is_empty = display.is_empty();
    let input_w = 186.0_f32;
    let input_h = 22.0_f32;

    // Show the tail of long paths so the user always sees what they are typing.
    let visible_text = if is_empty {
        String::from("Built-in dark Gentoo")
    } else {
        tail_chars(&display, 26)
    };
    let cursor_x = state
        .settings_ui
        .wallpaper_cursor_x
        .clamp(0.0, input_w - 10.0);

    let input_box = stack()
        .key("settings-wp-input")
        .size((px(input_w), px(input_h)))
        .fill(CRUST)
        .border(px(1.0), if focused { MAUVE } else { SURFACE1 })
        .cursor(CursorShape::Text)
        .on_click(Msg::SettingsWallpaperPathFocus)
        .child(
            text(visible_text)
                .font(font_ui())
                .font_size(px(9.5))
                .color(if is_empty { OVERLAY0 } else { TEXT })
                .position(Position::absolute(
                    px(5.0),
                    px(input_h * 0.5),
                ))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child_if(focused, || {
            container()
                .position(Position::absolute(
                    px(5.0 + cursor_x),
                    px(5.0),
                ))
                .size((px(1.5), px(12.0)))
                .fill(MAUVE)
        });

    let apply_hovered = state.hovered == HoverTarget::SettingsPathApply;
    let apply_btn = row()
        .key("settings-wp-apply")
        .size((px(22.0), px(input_h)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if apply_hovered { SURFACE0 } else { CRUST })
        .border(px(1.0), if apply_hovered { GREEN } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::SettingsPathApply))
        .on_leave(Msg::Leave(HoverTarget::SettingsPathApply))
        .on_click(Msg::SettingsWallpaperPathApply)
        .child(
            text("\u{f00c}")
                .font(font_ui())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if apply_hovered { GREEN } else { SUBTEXT1 }),
        );

    let clear_hovered = state.hovered == HoverTarget::SettingsPathClear;
    let clear_btn = row()
        .key("settings-wp-clear")
        .size((px(22.0), px(input_h)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if clear_hovered { SURFACE0 } else { CRUST })
        .border(px(1.0), if clear_hovered { RED } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::SettingsPathClear))
        .on_leave(Msg::Leave(HoverTarget::SettingsPathClear))
        .on_click(Msg::SettingsWallpaperPathClear)
        .child(
            text("\u{f00d}")
                .font(font_ui())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if clear_hovered { RED } else { SUBTEXT1 }),
        );

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 6.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(input_box)
        .child(apply_btn)
        .child(clear_btn);

    row_shell(row_id, focused, focused.then_some(MAUVE))
        .child(row_label("Path", if focused { TEXT } else { SUBTEXT1 }))
        .child(controls)
        .into()
}

fn value_row(
    state: &State,
    row_id: usize,
    label: &'static str,
    value: &str,
    accent: Color,
) -> Element<Msg> {
    let pill = row()
        .size((px(116.0), px(20.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(
            text(value.to_owned())
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(accent),
        );

    let hovered = state.hovered == HoverTarget::SettingsRow(row_id);
    row_shell(row_id, hovered, None)
        .child(row_label(label, SUBTEXT1))
        .child(pill)
        .into()
}

fn action_row(
    state: &State,
    row_id: usize,
    label: &'static str,
    button_label: &'static str,
    accent: Color,
    msg: Msg,
) -> Element<Msg> {
    let target = HoverTarget::SettingsAction(row_id);
    let hovered = state.hovered == target;

    let btn = row()
        .key(("settings-action", row_id))
        .size((px(92.0), px(20.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if hovered { SURFACE0 } else { CRUST })
        .border(px(1.0), if hovered { accent } else { SURFACE1 })
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(msg)
        .child(
            text(button_label)
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(if hovered { accent } else { TEXT }),
        );

    row_shell(row_id, hovered, None)
        .child(row_label(label, if hovered { TEXT } else { SUBTEXT1 }))
        .child(btn)
        .into()
}

fn dropdown_row(
    state: &State,
    row_id: usize,
    label: &'static str,
    current_value: &'static str,
    dropdown: SettingsDropdown,
) -> Element<Msg> {
    let target = HoverTarget::SettingsRow(row_id);
    let hovered = state.hovered == target;
    let is_open = state.settings_ui.open_dropdown == Some(dropdown);
    let caret = if is_open { "\u{f0d8}" } else { "\u{f0d7}" };

    let trigger = stack()
        .size((px(DROPDOWN_BOX_W), px(22.0)))
        .fill(if is_open || hovered { SURFACE0 } else { CRUST })
        .border(px(1.0), if is_open { MAUVE } else { SURFACE1 })
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(
            text(current_value)
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(if is_open { MAUVE } else { TEXT })
                .position(Position::absolute(px(8.0), px(11.0)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child(
            text(caret)
                .font(font_ui())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if is_open { MAUVE } else { SUBTEXT1 })
                .position(Position::absolute(
                    px(DROPDOWN_BOX_W - 8.0),
                    px(11.0),
                ))
                .anchor(ElementAnchor::CenterRight),
        );

    row_shell(row_id, hovered, is_open.then_some(MAUVE))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(Msg::SettingsToggleDropdown(dropdown))
        .child(row_label(
            label,
            if is_open || hovered { TEXT } else { SUBTEXT1 },
        ))
        .child(trigger)
        .into()
}

fn dropdown_options_block(
    state: &State,
    dropdown: SettingsDropdown,
    options: &[&'static str],
    active_index: usize,
    hover_base: usize,
) -> Element<Msg> {
    let block_h = (options.len() as f32) * DROPDOWN_OPT_H
        + (options.len().saturating_sub(1) as f32) * DROPDOWN_OPT_GAP;

    let opts = options.iter().enumerate().map(|(idx, &opt_label)| {
        let target = HoverTarget::SettingsDropdownOpt(hover_base + idx);
        let hovered = state.hovered == target;
        let selected = idx == active_index;
        let bg = if selected || hovered { SURFACE0 } else { CRUST };
        let border = if selected {
            MAUVE
        } else if hovered {
            SURFACE1
        } else {
            SURFACE0
        };
        let fg = if selected {
            MAUVE
        } else if hovered {
            TEXT
        } else {
            SUBTEXT1
        };

        row()
            .key(("settings-dd-opt", hover_base + idx))
            .size((px(DROPDOWN_BOX_W), px(DROPDOWN_OPT_H)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(bg)
            .border(px(1.0), border)
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(target))
            .on_leave(Msg::Leave(target))
            .on_click(Msg::SettingsSelectDropdown {
                dropdown,
                index: idx,
            })
            .child(
                text(opt_label)
                    .font(if selected {
                        font_ui_semibold()
                    } else {
                        font_ui()
                    })
                    .font_size(px(9.5))
                    .color(fg),
            )
    });

    let opt_col = column()
        .size((px(DROPDOWN_BOX_W), px(block_h)))
        .gap(px(DROPDOWN_OPT_GAP))
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(0.0),
        ))
        .anchor(ElementAnchor::TopRight)
        .children(opts);

    stack()
        .key(("settings-dd-block", hover_base))
        .size((px(LIST_CONTENT_W), px(block_h)))
        .child(opt_col)
        .into()
}

fn stepper_row(
    state: &State,
    row_id: usize,
    label: &'static str,
    value_label: &str,
    stepper_id: SettingStepperId,
) -> Element<Msg> {
    let minus_target = HoverTarget::SettingsStepperMinus(row_id);
    let plus_target = HoverTarget::SettingsStepperPlus(row_id);
    let minus_hovered = state.hovered == minus_target;
    let plus_hovered = state.hovered == plus_target;

    let step_btn = |key_tag: &'static str,
                    glyph: &'static str,
                    target: HoverTarget,
                    hovered: bool,
                    delta: i32| {
        row()
            .key((key_tag, row_id))
            .size((px(22.0), px(22.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(if hovered { SURFACE0 } else { CRUST })
            .border(px(1.0), if hovered { MAUVE } else { SURFACE1 })
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(target))
            .on_leave(Msg::Leave(target))
            .on_click(Msg::SettingsStep {
                id: stepper_id,
                delta,
            })
            .child(
                text(glyph)
                    .font(font_ui_semibold())
                    .font_size(px(11.0))
                    .color(if hovered { MAUVE } else { TEXT }),
            )
    };

    let val_box = row()
        .size((px(58.0), px(22.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .child(
            text(value_label.to_owned())
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(TEXT),
        );

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(step_btn("settings-step-m", "-", minus_target, minus_hovered, -1))
        .child(val_box)
        .child(step_btn("settings-step-p", "+", plus_target, plus_hovered, 1));

    row_shell(row_id, minus_hovered || plus_hovered, None)
        .child(row_label(
            label,
            if minus_hovered || plus_hovered {
                TEXT
            } else {
                SUBTEXT1
            },
        ))
        .child(controls)
        .into()
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_owned();
    }
    let skip = count.saturating_sub(max_chars.saturating_sub(1));
    let tail: String = s.chars().skip(skip).collect();
    format!("…{tail}")
}
