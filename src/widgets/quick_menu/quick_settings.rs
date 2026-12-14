//! Quick Settings panel rendered inside the Quick Menu lower slot.
//!
//! Features a horizontally scrollable 2-row tile deck (scalable to many quick toggles with
//! wheel scroll + pager controls + scrollbar) and a draggable/scrollable Brightness bar.

use waywi::dbus::PowerProfileKind;
use waywi::prelude::*;

use crate::app::clipboard::ClipboardPrivacyMode;
use crate::app::config::SettingToggleId;
use crate::app::handlers::quick_settings::active_brightness_target;
use crate::app::notifications::NotificationMode;
use crate::app::state::{ActiveSliderDrag, HoverTarget, Msg, State};
use crate::theme::{
    BLUE, CRUST, GREEN, MANTLE, MAUVE, OVERLAY0, PEACH, RED, SUBTEXT0, SUBTEXT1, SURFACE0,
    SURFACE1, TEAL, TEXT, font_ui, font_ui_bold, font_ui_semibold,
};

use super::QUICK_MENU_WIDTH;

const CARD_PAD: f32 = 10.0;
const HEADER_H: f32 = 20.0;
const TILE_W: f32 = 118.0;
const TILE_H: f32 = 44.0;
const TILE_GAP_X: f32 = 6.0;
const TILE_GAP_Y: f32 = 6.0;
const DECK_ROWS: usize = 2;
const DECK_H: f32 = TILE_H * 2.0 + TILE_GAP_Y;
const SCROLL_TRACK_H: f32 = 3.0;
const BRIGHTNESS_ROW_H: f32 = 32.0;
const BRIGHTNESS_BTN_W: f32 = 30.0;
const BRIGHTNESS_VAL_W: f32 = 38.0;
const BRIGHTNESS_GAP: f32 = 4.0;
const SECTION_GAP: f32 = 8.0;

pub const QS_VIEWPORT_W: f32 = QUICK_MENU_WIDTH - CARD_PAD * 2.0 - 2.0;
pub const QS_COL_STEP_PX: f32 = TILE_W + TILE_GAP_X;
pub const QS_BRIGHTNESS_TRACK_W: f32 =
    QS_VIEWPORT_W - BRIGHTNESS_BTN_W - BRIGHTNESS_VAL_W - BRIGHTNESS_GAP * 2.0;

struct QsTileSpec {
    icon: &'static str,
    title: &'static str,
    status: String,
    active: bool,
    accent: Color,
    msg: Msg,
    right_msg: Option<Msg>,
}

fn collect_qs_tiles(state: &State) -> Vec<QsTileSpec> {
    let mut tiles = Vec::with_capacity(8);

    // 1. Awake (Caffeine idle-inhibit, moved out of Clipboard popup)
    tiles.push(QsTileSpec {
        icon: "\u{f0f4}",
        title: "Awake",
        status: if state.caffeine_active {
            String::from("Active")
        } else {
            String::from("Off")
        },
        active: state.caffeine_active,
        accent: PEACH,
        msg: Msg::ToggleCaffeine,
        right_msg: None,
    });

    // 2. 3-state Notification / DND mode (Off -> No Sound -> DND)
    let notif_mode = state.notifications.mode;
    let (notif_active, notif_accent) = match notif_mode {
        NotificationMode::Normal => (false, MAUVE),
        NotificationMode::Silent => (true, PEACH),
        NotificationMode::Dnd => (true, RED),
    };
    tiles.push(QsTileSpec {
        icon: notif_mode.icon(),
        title: "Notify",
        status: String::from(notif_mode.label()),
        active: notif_active,
        accent: notif_accent,
        msg: Msg::NotifCycleMode,
        right_msg: None,
    });

    // 3. Wi-Fi quick toggle (Left-click: radio power, Right-click: open Wi-Fi popup)
    if let Some(wifi_dev) = crate::app::wifi::WifiUiState::primary_device(&state.iwd) {
        let (wifi_status, wifi_accent) = if !wifi_dev.powered {
            (String::from("Off"), TEAL)
        } else if wifi_dev.ap_started {
            (
                format!("AP · {}", wifi_dev.ap_ssid.as_deref().unwrap_or("Hotspot")),
                PEACH,
            )
        } else if let Some(ssid) = wifi_dev.connected_ssid {
            (ssid, TEAL)
        } else {
            (String::from("On"), TEAL)
        };
        tiles.push(QsTileSpec {
            icon: "\u{f1eb}",
            title: "Wi-Fi",
            status: wifi_status,
            active: wifi_dev.powered,
            accent: wifi_accent,
            msg: Msg::WifiTogglePower,
            right_msg: Some(Msg::WifiOpenPopup),
        });
    }

    // 4. Bluetooth adapter toggle (Left-click: adapter power, Right-click: open Bluetooth popup)
    let bt_on = state.bluetooth.adapters.iter().any(|a| a.powered);
    let bt_connected = state
        .bluetooth
        .devices
        .iter()
        .filter(|d| d.connected)
        .count();
    let bt_status = if !bt_on {
        String::from("Off")
    } else if bt_connected > 0 {
        format!("On · {bt_connected}")
    } else {
        String::from("On")
    };
    tiles.push(QsTileSpec {
        icon: "\u{f293}",
        title: "Bluetooth",
        status: bt_status,
        active: bt_on,
        accent: BLUE,
        msg: Msg::BtTogglePower,
        right_msg: Some(Msg::IpcControl {
            action: crate::app::ipc::IpcAction::Open,
            target: crate::app::ipc::IpcTarget::Bluetooth,
        }),
    });

    // 5. 3-state Clipboard Privacy mode (Masked -> No Secrets -> Paused)
    let clip_mode = state.clipboard.privacy_mode;
    let (clip_active, clip_accent) = match clip_mode {
        ClipboardPrivacyMode::Masked => (false, MAUVE),
        ClipboardPrivacyMode::NoSecrets => (true, TEAL),
        ClipboardPrivacyMode::Paused => (true, MAUVE),
    };
    tiles.push(QsTileSpec {
        icon: clip_mode.icon(),
        title: "Private Clip",
        status: String::from(clip_mode.label()),
        active: clip_active,
        accent: clip_accent,
        msg: Msg::ClipboardCyclePrivacyMode,
        right_msg: None,
    });

    // 6. System Power Profile (when power-profiles-daemon / tuned-ppd exposes profiles)
    if let Some(pp) = state.power_profiles.as_ref()
        && !pp.profiles.is_empty()
    {
        let (icon, label, accent, active) = match &pp.active_profile {
            PowerProfileKind::PowerSaver => ("\u{f06c}", String::from("Saver"), GREEN, true),
            PowerProfileKind::Balanced => ("\u{f24e}", String::from("Balanced"), BLUE, false),
            PowerProfileKind::Performance => ("\u{f0e7}", String::from("Perf"), PEACH, true),
            PowerProfileKind::Custom(s) => ("\u{f0e4}", s.clone(), MAUVE, true),
        };
        tiles.push(QsTileSpec {
            icon,
            title: "Power Mode",
            status: label,
            active,
            accent,
            msg: Msg::QsCyclePowerProfile,
            right_msg: None,
        });
    }

    // 7. Foreground Booster toggle
    let booster_on = state.config.general.foreground_booster;
    tiles.push(QsTileSpec {
        icon: "\u{f135}",
        title: "Booster",
        status: if booster_on {
            String::from("Active")
        } else {
            String::from("Off")
        },
        active: booster_on,
        accent: TEAL,
        msg: Msg::SettingsToggle(SettingToggleId::ForegroundBooster),
        right_msg: None,
    });

    // 8. Audio Visualizer toggle
    let viz_on = state.config.widgets.show_visualizer;
    tiles.push(QsTileSpec {
        icon: "\u{f080}",
        title: "Visualizer",
        status: if viz_on {
            String::from("Visible")
        } else {
            String::from("Hidden")
        },
        active: viz_on,
        accent: MAUVE,
        msg: Msg::SettingsToggle(SettingToggleId::WidgetVisualizer),
        right_msg: None,
    });

    // 9. System XDG Sound Effects toggle
    let sfx_on = state.config.audio.xdg_sounds_enabled;
    tiles.push(QsTileSpec {
        icon: if sfx_on { "\u{f028}" } else { "\u{f0581}" },
        title: "Sound FX",
        status: if sfx_on {
            String::from("On")
        } else {
            String::from("Muted")
        },
        active: sfx_on,
        accent: GREEN,
        msg: Msg::SettingsToggle(SettingToggleId::XdgSoundsEnabled),
        right_msg: None,
    });

    tiles
}

#[must_use]
pub fn qs_tile_columns_width(tile_count: usize) -> f32 {
    let cols = tile_count.div_ceil(DECK_ROWS).max(1);
    (cols as f32) * TILE_W + (cols.saturating_sub(1) as f32) * TILE_GAP_X
}

#[must_use]
pub fn qs_max_scroll_x(state: &State) -> f32 {
    let tiles = collect_qs_tiles(state);
    (qs_tile_columns_width(tiles.len()) - QS_VIEWPORT_W).max(0.0)
}

#[must_use]
pub fn quick_settings_panel_height(state: &State) -> f32 {
    let has_scroll = qs_max_scroll_x(state) > 0.5;
    let scroll_extra = if has_scroll {
        SCROLL_TRACK_H + 5.0
    } else {
        0.0
    };
    CARD_PAD * 2.0
        + 2.0
        + HEADER_H
        + SECTION_GAP
        + DECK_H
        + scroll_extra
        + SECTION_GAP
        + BRIGHTNESS_ROW_H
}

pub fn build_quick_settings_card(state: &State) -> Element<Msg> {
    let tiles = collect_qs_tiles(state);
    let content_w = qs_tile_columns_width(tiles.len());
    let max_scroll = (content_w - QS_VIEWPORT_W).max(0.0);
    let scroll_x = state.quick_menu.qs_scroll_x.clamp(0.0, max_scroll);
    let has_scroll = max_scroll > 0.5;
    let panel_h = quick_settings_panel_height(state);

    let header = build_header(state, scroll_x, max_scroll);
    let deck = build_tile_deck(state, &tiles, content_w, scroll_x);
    let brightness = build_brightness_bar(state);

    let mut inner = column()
        .key("quick-settings-card")
        .size((QUICK_MENU_WIDTH.logical_px(), panel_h.logical_px()))
        .fill(CRUST)
        .border(1.logical_px(), SURFACE1)
        .padding(CARD_PAD.logical_px())
        .gap(SECTION_GAP.logical_px())
        .child(header)
        .child(deck);

    if has_scroll {
        inner = inner.child(build_scroll_track(content_w, scroll_x, max_scroll));
    }

    inner.child(brightness).into()
}

fn build_header(state: &State, scroll_x: f32, max_scroll: f32) -> Element<Msg> {
    let can_prev = scroll_x > 0.5;
    let can_next = scroll_x + 0.5 < max_scroll;
    let prev_hov = state.hovered == HoverTarget::QsScrollPrev;
    let next_hov = state.hovered == HoverTarget::QsScrollNext;

    let left = row()
        .size(Size::auto())
        .gap(6.logical_px())
        .align(Align::Center)
        .child(
            Container::new()
                .size((2.logical_px(), 12.logical_px()))
                .fill(MAUVE),
        )
        .child(
            Text::new("QUICK SETTINGS")
                .font(font_ui_bold())
                .font_size(9.5.logical_px())
                .color(TEXT),
        );

    let nav_btn = |key: &'static str,
                   glyph: &'static str,
                   enabled: bool,
                   hovered: bool,
                   target: HoverTarget,
                   delta: i32| {
        let fg = if !enabled {
            SURFACE1
        } else if hovered {
            MAUVE
        } else {
            SUBTEXT1
        };
        let border = if enabled && hovered { MAUVE } else { SURFACE1 };
        let bg = if enabled && hovered { SURFACE0 } else { MANTLE };
        let mut b = row()
            .key(key)
            .size((18.logical_px(), 18.logical_px()))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(bg)
            .border(1.logical_px(), border)
            .child(
                Text::new(glyph)
                    .font(font_ui())
                    .font_size(9.logical_px())
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            );
        if enabled {
            b = b
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(target))
                .on_leave(Msg::Leave(target))
                .on_click(Msg::QsPageStep(delta));
        }
        b
    };

    let controls = row()
        .size(Size::auto())
        .gap(4.logical_px())
        .align(Align::Center)
        .child(nav_btn(
            "qs-scroll-prev",
            "\u{f053}",
            can_prev,
            prev_hov,
            HoverTarget::QsScrollPrev,
            -1,
        ))
        .child(nav_btn(
            "qs-scroll-next",
            "\u{f054}",
            can_next,
            next_hov,
            HoverTarget::QsScrollNext,
            1,
        ));

    row()
        .size((QS_VIEWPORT_W.logical_px(), HEADER_H.logical_px()))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(left)
        .child(controls)
        .into()
}

fn build_tile_deck(
    state: &State,
    tiles: &[QsTileSpec],
    content_w: f32,
    scroll_x: f32,
) -> Element<Msg> {
    let mut strip = row()
        .key("qs-tile-strip")
        .position(Position::absolute((-scroll_x).logical_px(), 0.logical_px()))
        .size((content_w.logical_px(), DECK_H.logical_px()))
        .gap(TILE_GAP_X.logical_px())
        .align(Align::Start);

    for (col_idx, chunk) in tiles.chunks(DECK_ROWS).enumerate() {
        let mut col = column()
            .key(("qs-tile-col", col_idx))
            .size((TILE_W.logical_px(), DECK_H.logical_px()))
            .gap(TILE_GAP_Y.logical_px());
        for (row_offset, spec) in chunk.iter().enumerate() {
            let idx = col_idx * DECK_ROWS + row_offset;
            col = col.child(build_tile(state, idx, spec));
        }
        strip = strip.child(col);
    }

    stack()
        .key("qs-tile-viewport")
        .size((QS_VIEWPORT_W.logical_px(), DECK_H.logical_px()))
        .clip(true)
        .on_scroll(|sc| Some(Msg::QsScrollX(sc)))
        .child(strip)
        .into()
}

fn build_tile(state: &State, idx: usize, spec: &QsTileSpec) -> Element<Msg> {
    let target = HoverTarget::QsTile(idx);
    let hovered = state.hovered == target;
    let active = spec.active;
    let accent = spec.accent;

    let bg = if active {
        if hovered { SURFACE1 } else { SURFACE0 }
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border_col = if hovered {
        accent
    } else if active {
        SURFACE1
    } else {
        SURFACE0
    };
    let left_bar = if active { accent } else { SURFACE1 };
    let icon_bg = if active { MANTLE } else { CRUST };
    let icon_border = if active || hovered { accent } else { SURFACE0 };
    let icon_fg = if active || hovered { accent } else { SUBTEXT0 };
    let title_col = if active || hovered { TEXT } else { SUBTEXT1 };
    let status_col = if active { accent } else { OVERLAY0 };

    let icon_badge = row()
        .size((26.logical_px(), 26.logical_px()))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(icon_bg)
        .border(1.logical_px(), icon_border)
        .child(
            Text::new(spec.icon)
                .font(font_ui())
                .font_size(11.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(icon_fg),
        );

    let labels = column()
        .size((72.logical_px(), Length::Auto))
        .gap(1.logical_px())
        .child(
            Text::new(spec.title)
                .font(font_ui_semibold())
                .font_size(9.5.logical_px())
                .color(title_col)
                .ellipsis()
                .max_lines(1),
        )
        .child(
            Text::new(spec.status.clone())
                .font(font_ui())
                .font_size(8.5.logical_px())
                .color(status_col)
                .ellipsis()
                .max_lines(1),
        );

    let mut tile = row()
        .key(("qs-tile", idx))
        .size((TILE_W.logical_px(), TILE_H.logical_px()))
        .fill(bg)
        .border_sides(BorderSides::per_side(
            Border::new(1.logical_px(), border_col),
            Border::new(1.logical_px(), border_col),
            Border::new(1.logical_px(), border_col),
            Border::new(2.logical_px(), left_bar),
        ))
        .padding((0.logical_px(), 7.logical_px()))
        .gap(7.logical_px())
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .child(icon_badge)
        .child(labels);

    if let Some(right_msg) = spec.right_msg.clone() {
        let left_msg = spec.msg.clone();
        tile = tile.on_pointer_down(move |ev| match ev.button {
            Some(MouseButton::Left) => Some(left_msg.clone()),
            Some(MouseButton::Right) => Some(right_msg.clone()),
            _ => None,
        });
    } else {
        tile = tile.on_click(spec.msg.clone());
    }

    tile.into()
}

fn build_scroll_track(content_w: f32, scroll_x: f32, max_scroll: f32) -> Element<Msg> {
    let thumb_w = ((QS_VIEWPORT_W / content_w.max(1.0)) * QS_VIEWPORT_W).clamp(36.0, QS_VIEWPORT_W);
    let travel = (QS_VIEWPORT_W - thumb_w).max(0.0);
    let thumb_x = if max_scroll > 0.0 {
        (scroll_x / max_scroll).clamp(0.0, 1.0) * travel
    } else {
        0.0
    };

    stack()
        .key("qs-scroll-track")
        .size((QS_VIEWPORT_W.logical_px(), SCROLL_TRACK_H.logical_px()))
        .fill(MANTLE)
        .child(
            Container::new()
                .position(Position::absolute(thumb_x.logical_px(), 0.logical_px()))
                .size((thumb_w.logical_px(), SCROLL_TRACK_H.logical_px()))
                .fill(MAUVE),
        )
        .into()
}

fn build_brightness_bar(state: &State) -> Element<Msg> {
    let target_info = active_brightness_target(state);
    let available = target_info.is_some();
    let dragging = matches!(state.active_drag, Some(ActiveSliderDrag::QsBrightness { .. }));
    let bar_hovered = state.hovered == HoverTarget::QsBrightnessBar || dragging;
    let btn_hovered = state.hovered == HoverTarget::QsBrightnessTarget;

    let (pct, label, multi_target) = match target_info {
        Some((info, total)) => (info.percent(), info.short_label(total), total > 1),
        None => (0.0, String::from("No display backlight"), false),
    };
    let ratio = (pct / 100.0).clamp(0.0, 1.0);
    let fill_w = (QS_BRIGHTNESS_TRACK_W * ratio).clamp(0.0, QS_BRIGHTNESS_TRACK_W);

    let mut target_btn = row()
        .key("qs-brightness-target")
        .size((BRIGHTNESS_BTN_W.logical_px(), BRIGHTNESS_ROW_H.logical_px()))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if multi_target && btn_hovered {
            SURFACE0
        } else {
            MANTLE
        })
        .border(
            1.logical_px(),
            if multi_target && btn_hovered {
                PEACH
            } else {
                SURFACE1
            },
        )
        .child(
            Text::new("\u{f185}")
                .font(font_ui())
                .font_size(12.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(if available { PEACH } else { OVERLAY0 }),
        );
    if multi_target {
        target_btn = target_btn
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::QsBrightnessTarget))
            .on_leave(Msg::Leave(HoverTarget::QsBrightnessTarget))
            .on_click(Msg::QsBrightnessCycleTarget);
    }

    let track_border = if available && bar_hovered {
        PEACH
    } else {
        SURFACE1
    };
    let fill_tint = Color::rgba(250, 179, 135, if bar_hovered { 48 } else { 32 });

    let mut track = stack()
        .key("qs-brightness-track")
        .size((
            QS_BRIGHTNESS_TRACK_W.logical_px(),
            BRIGHTNESS_ROW_H.logical_px(),
        ))
        .fill(MANTLE)
        .border(1.logical_px(), track_border)
        .clip(true);

    if available && fill_w > 0.5 {
        track = track
            .child(
                Container::new()
                    .position(Position::absolute(0.logical_px(), 0.logical_px()))
                    .size((fill_w.logical_px(), BRIGHTNESS_ROW_H.logical_px()))
                    .fill(fill_tint)
                    .input_enabled(false),
            )
            .child(
                Container::new()
                    .position(Position::absolute(
                        0.logical_px(),
                        (BRIGHTNESS_ROW_H - 3.0).logical_px(),
                    ))
                    .size((fill_w.logical_px(), 3.logical_px()))
                    .fill(PEACH)
                    .input_enabled(false),
            )
            .child(
                Container::new()
                    .position(Position::absolute(
                        (fill_w - 2.0).max(0.0).logical_px(),
                        0.logical_px(),
                    ))
                    .size((2.logical_px(), BRIGHTNESS_ROW_H.logical_px()))
                    .fill(PEACH)
                    .input_enabled(false),
            );
    }

    track = track.child(
        row()
            .size(Size::fill())
            .padding((0.logical_px(), 10.logical_px()))
            .align(Align::Center)
            .input_enabled(false)
            .child(
                Text::new(label)
                    .font(font_ui_semibold())
                    .font_size(9.5.logical_px())
                    .color(if available { TEXT } else { OVERLAY0 })
                    .ellipsis()
                    .max_lines(1),
            ),
    );

    if available {
        track = track
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::QsBrightnessBar))
            .on_leave(Msg::Leave(HoverTarget::QsBrightnessBar))
            .on_pointer_down(|ev| Some(Msg::QsBrightnessPointerDown(ev)))
            .on_scroll(|sc| Some(Msg::QsBrightnessScroll(sc)));
    }

    let readout = row()
        .key("qs-brightness-readout")
        .size((BRIGHTNESS_VAL_W.logical_px(), BRIGHTNESS_ROW_H.logical_px()))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(MANTLE)
        .border(1.logical_px(), SURFACE1)
        .child(
            Text::new(if available {
                format!("{}%", pct.round() as u32)
            } else {
                String::from("--")
            })
            .font(font_ui_bold())
            .font_size(9.5.logical_px())
            .color(if available { PEACH } else { OVERLAY0 }),
        );

    row()
        .key("qs-brightness-row")
        .size((QS_VIEWPORT_W.logical_px(), BRIGHTNESS_ROW_H.logical_px()))
        .gap(BRIGHTNESS_GAP.logical_px())
        .align(Align::Center)
        .child(target_btn)
        .child(track)
        .child(readout)
        .into()
}
