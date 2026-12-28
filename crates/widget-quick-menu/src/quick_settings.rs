//! Quick Settings panel rendered inside the Quick Menu lower slot.
//!
//! Consumes `env.quick_tiles` from registered widgets, appends a local `"power_profile"` tile
//! when `power-profiles-daemon` exposes profiles, and renders a draggable/scrollable Brightness bar.

use sina_core::palette::PaletteRole;
use sina_core::settings::QuickSettingTile;
use sina_core::widget::HostEnv;
use waywi::dbus::PowerProfileKind;
use waywi::prelude::*;

use crate::brightness::active_brightness_target;
use crate::state::{QUICK_MENU_WIDTH, QuickMenuHover};
use crate::{QuickMenuMsg, QuickMenuWidget};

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

pub(crate) const QS_VIEWPORT_W: f32 = QUICK_MENU_WIDTH - CARD_PAD * 2.0 - 2.0;
pub(crate) const QS_COL_STEP_PX: f32 = TILE_W + TILE_GAP_X;
pub(crate) const QS_BRIGHTNESS_TRACK_W: f32 =
    QS_VIEWPORT_W - BRIGHTNESS_BTN_W - BRIGHTNESS_VAL_W - BRIGHTNESS_GAP * 2.0;

pub(crate) const POWER_PROFILE_TILE_ID: &str = "power_profile";

fn collect_all_tiles(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
    let mut tiles = Vec::with_capacity(env.quick_tiles.len() + 1);
    tiles.extend(env.quick_tiles.iter().cloned());

    if let Some(pp) = widget.effective_power_profiles(env)
        && !pp.profiles.is_empty()
    {
        let (icon, label, accent, active) = match &pp.active_profile {
            PowerProfileKind::PowerSaver => {
                ("\u{f06c}", String::from("Saver"), PaletteRole::Green, true)
            }
            PowerProfileKind::Balanced => (
                "\u{f24e}",
                String::from("Balanced"),
                PaletteRole::Blue,
                false,
            ),
            PowerProfileKind::Performance => {
                ("\u{f0e7}", String::from("Perf"), PaletteRole::Peach, true)
            }
            PowerProfileKind::Custom(s) => ("\u{f0e4}", s.clone(), PaletteRole::Accent, true),
        };
        tiles.push(QuickSettingTile {
            id: POWER_PROFILE_TILE_ID,
            icon,
            title: "Power Mode",
            status: label,
            active,
            accent,
            has_secondary_action: false,
        });
    }
    tiles
}

#[must_use]
pub(crate) fn qs_tile_columns_width(tile_count: usize) -> f32 {
    let cols = tile_count.div_ceil(DECK_ROWS).max(1);
    (cols as f32) * TILE_W + (cols.saturating_sub(1) as f32) * TILE_GAP_X
}

#[must_use]
pub(crate) fn qs_max_scroll_x(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> f32 {
    let extra = usize::from(
        widget
            .effective_power_profiles(env)
            .is_some_and(|pp| !pp.profiles.is_empty()),
    );
    (qs_tile_columns_width(env.quick_tiles.len() + extra) - QS_VIEWPORT_W).max(0.0)
}

#[must_use]
pub(crate) fn quick_settings_panel_height(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> f32 {
    let has_scroll = qs_max_scroll_x(widget, env) > 0.5;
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

pub(crate) fn build_quick_settings_card(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let tiles = collect_all_tiles(widget, env);
    let content_w = qs_tile_columns_width(tiles.len());
    let max_scroll = (content_w - QS_VIEWPORT_W).max(0.0);
    let scroll_x = widget.state.qs_scroll_x.clamp(0.0, max_scroll);
    let has_scroll = max_scroll > 0.5;
    let panel_h = quick_settings_panel_height(widget, env);

    let header = build_header(widget, env, scroll_x, max_scroll);
    let deck = build_tile_deck(widget, env, &tiles, content_w, scroll_x);
    let brightness = build_brightness_bar(widget, env);

    let radii = env.radii();
    column()
        .key("quick-settings-card")
        .size((px(QUICK_MENU_WIDTH), px(panel_h)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .padding(px(CARD_PAD))
        .gap(px(SECTION_GAP))
        .child(header)
        .child(deck)
        .child_if(has_scroll, || {
            build_scroll_track(env, content_w, scroll_x, max_scroll)
        })
        .child(brightness)
        .into()
}

fn build_header(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    scroll_x: f32,
    max_scroll: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let can_prev = scroll_x > 0.5;
    let can_next = scroll_x + 0.5 < max_scroll;
    let prev_hov = widget.hovered == QuickMenuHover::QsScrollPrev;
    let next_hov = widget.hovered == QuickMenuHover::QsScrollNext;

    let left = row()
        .size(Size::auto())
        .gap(px(6.0))
        .align(Align::Center)
        .child(container().size((px(2.0), px(12.0))).fill(pal.accent))
        .child(
            text("QUICK SETTINGS")
                .font(fonts.ui_bold.clone())
                .font_size(px(9.5))
                .color(pal.text),
        );

    let nav_btn = |key: &'static str,
                   glyph: &'static str,
                   enabled: bool,
                   hovered: bool,
                   target: QuickMenuHover,
                   delta: i32| {
        let fg = if !enabled {
            pal.surface1
        } else if hovered {
            pal.accent
        } else {
            pal.subtext1
        };
        let border = if enabled && hovered {
            pal.accent
        } else {
            pal.surface1
        };
        let bg = if enabled && hovered {
            pal.surface0
        } else {
            pal.mantle
        };
        row()
            .key(key)
            .size((px(18.0), px(18.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(bg)
            .border(px(1.0), border)
            .corner_radius(px(env.radii().chip))
            .child(
                text(glyph)
                    .font(fonts.ui.clone())
                    .font_size(px(9.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(fg),
            )
            .when(enabled, |b| {
                b.cursor(CursorShape::Pointer)
                    .on_hover(QuickMenuMsg::Hover(target))
                    .on_leave(QuickMenuMsg::Leave(target))
                    .on_click(QuickMenuMsg::QsPageStep(delta))
            })
    };

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .child(nav_btn(
            "qs-scroll-prev",
            "\u{f053}",
            can_prev,
            prev_hov,
            QuickMenuHover::QsScrollPrev,
            -1,
        ))
        .child(nav_btn(
            "qs-scroll-next",
            "\u{f054}",
            can_next,
            next_hov,
            QuickMenuHover::QsScrollNext,
            1,
        ));

    row()
        .size((px(QS_VIEWPORT_W), px(HEADER_H)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(left)
        .child(controls)
        .into()
}

fn build_tile_deck(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    tiles: &[QuickSettingTile],
    content_w: f32,
    scroll_x: f32,
) -> Element<QuickMenuMsg> {
    let strip = row()
        .key("qs-tile-strip")
        .position(Position::absolute(px(-scroll_x), px(0.0)))
        .size((px(content_w), px(DECK_H)))
        .gap(px(TILE_GAP_X))
        .align(Align::Start)
        .children(tiles.chunks(DECK_ROWS).enumerate().map(|(col_idx, chunk)| {
            column()
                .key(("qs-tile-col", col_idx))
                .size((px(TILE_W), px(DECK_H)))
                .gap(px(TILE_GAP_Y))
                .children(chunk.iter().enumerate().map(move |(row_offset, spec)| {
                    let idx = col_idx * DECK_ROWS + row_offset;
                    build_tile(widget, env, idx, spec)
                }))
        }));

    stack()
        .key("qs-tile-viewport")
        .size((px(QS_VIEWPORT_W), px(DECK_H)))
        .clip(true)
        .on_scroll(|sc| Some(QuickMenuMsg::QsScrollX(sc)))
        .child(strip)
        .into()
}

fn build_tile(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    idx: usize,
    spec: &QuickSettingTile,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let target = QuickMenuHover::QsTile(idx);
    let hovered = widget.hovered == target;
    let active = spec.active;
    let accent = pal.role(spec.accent);

    let bg = if active {
        if hovered { pal.surface1 } else { pal.surface0 }
    } else if hovered {
        pal.surface0
    } else {
        pal.mantle
    };
    let border_col = if hovered {
        accent
    } else if active {
        pal.surface1
    } else {
        pal.surface0
    };
    let left_bar = if active { accent } else { pal.surface1 };
    let icon_bg = if active { pal.mantle } else { pal.crust };
    let icon_border = if active || hovered {
        accent
    } else {
        pal.surface0
    };
    let icon_fg = if active || hovered {
        accent
    } else {
        pal.subtext0
    };
    let title_col = if active || hovered {
        pal.text
    } else {
        pal.subtext1
    };
    let status_col = if active { accent } else { pal.overlay0 };

    let radii = env.radii();
    let icon_badge = row()
        .size((px(26.0), px(26.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(icon_bg)
        .border(px(1.0), icon_border)
        .corner_radius(px(radii.chip))
        .child(
            text(spec.icon)
                .font(fonts.ui.clone())
                .font_size(px(11.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(icon_fg),
        );

    let labels = column()
        .size((px(72.0), Length::Auto))
        .gap(px(1.0))
        .child(
            text(spec.title)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(title_col)
                .ellipsis()
                .max_lines(1),
        )
        .child(
            text(spec.status.clone())
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(status_col)
                .ellipsis()
                .max_lines(1),
        );

    let tile_id = spec.id;
    let has_secondary = spec.has_secondary_action;

    row()
        .key(("qs-tile", idx))
        .size((px(TILE_W), px(TILE_H)))
        .fill(bg)
        .apply(|r| {
            if radii.is_rounded() {
                r.border(
                    px(1.0),
                    if active || hovered {
                        border_col
                    } else {
                        pal.surface0
                    },
                )
                .corner_radius(px(radii.control))
                .clip(true)
            } else {
                r.border_sides(BorderSides::per_side(
                    Border::new(px(1.0), border_col),
                    Border::new(px(1.0), border_col),
                    Border::new(px(1.0), border_col),
                    Border::new(px(2.0), left_bar),
                ))
            }
        })
        .padding((px(0.0), px(7.0)))
        .gap(px(7.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(target))
        .on_leave(QuickMenuMsg::Leave(target))
        .child(icon_badge)
        .child(labels)
        .apply(|tile| {
            if tile_id == POWER_PROFILE_TILE_ID {
                tile.on_click(QuickMenuMsg::QsCyclePowerProfile)
            } else if has_secondary {
                tile.on_pointer_down(move |ev| match ev.button {
                    Some(MouseButton::Left) => Some(QuickMenuMsg::QsTileClick {
                        tile_id,
                        button: MouseButton::Left,
                    }),
                    Some(MouseButton::Right) => Some(QuickMenuMsg::QsTileClick {
                        tile_id,
                        button: MouseButton::Right,
                    }),
                    _ => None,
                })
            } else {
                tile.on_click(QuickMenuMsg::QsTileClick {
                    tile_id,
                    button: MouseButton::Left,
                })
            }
        })
        .into()
}

fn build_scroll_track(
    env: &HostEnv<'_>,
    content_w: f32,
    scroll_x: f32,
    max_scroll: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let thumb_w = ((QS_VIEWPORT_W / content_w.max(1.0)) * QS_VIEWPORT_W).clamp(36.0, QS_VIEWPORT_W);
    let travel = (QS_VIEWPORT_W - thumb_w).max(0.0);
    let thumb_x = if max_scroll > 0.0 {
        (scroll_x / max_scroll).clamp(0.0, 1.0) * travel
    } else {
        0.0
    };

    stack()
        .key("qs-scroll-track")
        .size((px(QS_VIEWPORT_W), px(SCROLL_TRACK_H)))
        .fill(pal.mantle)
        .child(
            container()
                .position(Position::absolute(px(thumb_x), px(0.0)))
                .size((px(thumb_w), px(SCROLL_TRACK_H)))
                .fill(pal.accent),
        )
        .into()
}

fn build_brightness_bar(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let target_info = active_brightness_target(
        widget.brightness.as_ref(),
        widget.state.brightness_target_idx,
    );
    let available = target_info.is_some();
    let dragging = widget.brightness_drag_left_x.is_some();
    let bar_hovered = widget.hovered == QuickMenuHover::QsBrightnessBar || dragging;
    let btn_hovered = widget.hovered == QuickMenuHover::QsBrightnessTarget;

    let (brightness_pct, label, multi_target) = match target_info {
        Some((info, total)) => (info.percent(), info.short_label(total), total > 1),
        None => (0.0, String::from("No display backlight"), false),
    };
    let ratio = (brightness_pct / 100.0).clamp(0.0, 1.0);
    let fill_w = (QS_BRIGHTNESS_TRACK_W * ratio).clamp(0.0, QS_BRIGHTNESS_TRACK_W);

    let radii = env.radii();
    let target_btn = row()
        .key("qs-brightness-target")
        .size((px(BRIGHTNESS_BTN_W), px(BRIGHTNESS_ROW_H)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if multi_target && btn_hovered {
            pal.surface0
        } else {
            pal.mantle
        })
        .border(
            px(1.0),
            if multi_target && btn_hovered {
                pal.peach
            } else {
                pal.surface1
            },
        )
        .corner_radius(px(radii.control))
        .child(
            text("\u{f185}")
                .font(fonts.ui.clone())
                .font_size(px(12.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if available { pal.peach } else { pal.overlay0 }),
        )
        .when(multi_target, |b| {
            b.cursor(CursorShape::Pointer)
                .on_hover(QuickMenuMsg::Hover(QuickMenuHover::QsBrightnessTarget))
                .on_leave(QuickMenuMsg::Leave(QuickMenuHover::QsBrightnessTarget))
                .on_click(QuickMenuMsg::QsBrightnessCycleTarget)
        });

    let track_border = if available && bar_hovered {
        pal.peach
    } else {
        pal.surface1
    };
    let fill_tint = pal
        .peach
        .with_opacity(if bar_hovered { 0.19 } else { 0.125 });

    let track = stack()
        .key("qs-brightness-track")
        .size((px(QS_BRIGHTNESS_TRACK_W), px(BRIGHTNESS_ROW_H)))
        .fill(pal.mantle)
        .border(px(1.0), track_border)
        .corner_radius(px(radii.control))
        .clip(true)
        .when(available && fill_w > 0.5, |t| {
            t.child(
                container()
                    .position(Position::absolute(px(0.0), px(0.0)))
                    .size((px(fill_w), px(BRIGHTNESS_ROW_H)))
                    .fill(fill_tint)
                    .input_enabled(false),
            )
            .child(
                container()
                    .position(Position::absolute(px(0.0), px(BRIGHTNESS_ROW_H - 3.0)))
                    .size((px(fill_w), px(3.0)))
                    .fill(pal.peach)
                    .input_enabled(false),
            )
            .child(
                container()
                    .position(Position::absolute(px((fill_w - 2.0).max(0.0)), px(0.0)))
                    .size((px(2.0), px(BRIGHTNESS_ROW_H)))
                    .fill(pal.peach)
                    .input_enabled(false),
            )
        })
        .child(
            row()
                .size(Size::fill())
                .padding((px(0.0), px(10.0)))
                .align(Align::Center)
                .input_enabled(false)
                .child(
                    text(label)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.5))
                        .color(if available { pal.text } else { pal.overlay0 })
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .when(available, |t| {
            t.cursor(CursorShape::Pointer)
                .on_hover(QuickMenuMsg::Hover(QuickMenuHover::QsBrightnessBar))
                .on_leave(QuickMenuMsg::Leave(QuickMenuHover::QsBrightnessBar))
                .on_pointer_down(|ev| Some(QuickMenuMsg::QsBrightnessPointerDown(ev)))
                .on_scroll(|sc| Some(QuickMenuMsg::QsBrightnessScroll(sc)))
        });

    let readout = row()
        .key("qs-brightness-readout")
        .size((px(BRIGHTNESS_VAL_W), px(BRIGHTNESS_ROW_H)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(pal.mantle)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.control))
        .child(
            text(if available {
                format!("{}%", brightness_pct.round() as u32)
            } else {
                String::from("--")
            })
            .font(fonts.ui_bold.clone())
            .font_size(px(9.5))
            .color(if available { pal.peach } else { pal.overlay0 }),
        );

    row()
        .key("qs-brightness-row")
        .size((px(QS_VIEWPORT_W), px(BRIGHTNESS_ROW_H)))
        .gap(px(BRIGHTNESS_GAP))
        .align(Align::Center)
        .child(target_btn)
        .child(track)
        .child(readout)
        .into()
}
