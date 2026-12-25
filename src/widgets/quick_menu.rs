//! Quick status/settings popup overlay with live clock, uptime/user summary, layered
//! Yuki Nagato witch sprite (`21_witch_profile_right`), expandable Settings drawer,
//! and minimalist icon-only power strip.

pub mod quick_settings;
pub mod settings;

use waywi::prelude::*;

use crate::app::quick_menu::{PowerAction, QuickActionSlot, YukiGaze};
use crate::app::state::{HoverTarget, Msg, State};
use crate::app::toolbox::ToolboxTool;
use crate::theme::{
    CRUST, MANTLE, MAUVE, OVERLAY0, PEACH, POPUP_TOP_MARGIN, RED, SUBTEXT0, SUBTEXT1, SURFACE0,
    SURFACE1, TEXT, font_ui, font_ui_bold, font_ui_semibold,
};
use crate::widgets::text::marquee_slice;

use quick_settings::{build_quick_settings_card, quick_settings_panel_height};
use settings::{build_settings_panel, settings_panel_height};

pub const QUICK_MENU_WIDTH: f32 = 396.0;
const QUICK_CARD_HEIGHT: f32 = 192.0;
const QUICK_PAD: f32 = 10.0;
const QUICK_CARD_GAP: f32 = 6.0;
const POWER_CARD_HEIGHT: f32 = 50.0;
const POWER_BOOT_ROW_EXTRA: f32 = 38.0;
const POWER_BTN_SIZE: f32 = 32.0;

const SPRITE_FRAME_W: f32 = 168.0;
const SPRITE_FRAME_H: f32 = 172.0;

fn power_card_height(state: &State) -> f32 {
    if state.quick_menu.has_boot_loader_entries() {
        POWER_CARD_HEIGHT + POWER_BOOT_ROW_EXTRA
    } else {
        POWER_CARD_HEIGHT
    }
}

pub fn build_quick_menu_surface(state: &State) -> LayerSurface<Msg> {
    let ease = state.quick_menu.popup_progress();

    let main_card = build_main_card(state);
    let lower_panel: Option<(Element<Msg>, f32)> = if state.quick_menu.quick_settings_open {
        Some((
            build_quick_settings_card(state),
            quick_settings_panel_height(state),
        ))
    } else if state.quick_menu.settings_open {
        Some((build_settings_panel(state), settings_panel_height(state)))
    } else if state.quick_menu.power_menu_open {
        Some((build_power_card(state), power_card_height(state)))
    } else if state.quick_menu.toolbox_open {
        Some((build_toolbox_card(state), POWER_CARD_HEIGHT))
    } else {
        None
    };

    let full_height = match lower_panel {
        Some((_, extra_h)) => QUICK_CARD_HEIGHT + QUICK_CARD_GAP + extra_h,
        None => QUICK_CARD_HEIGHT,
    };
    let animated_h = (full_height * ease).max(1.0);
    let slide_offset = (1.0 - ease) * -14.0;
    let animated_y = (POPUP_TOP_MARGIN + slide_offset).max(0.0);
    let left_x = (state.bar_width - QUICK_MENU_WIDTH - 8.0).max(8.0);

    let col = column()
        .size((px(QUICK_MENU_WIDTH), px(full_height)))
        .gap(px(QUICK_CARD_GAP))
        .child(main_card)
        .maybe_child(lower_panel.map(|(panel, _)| panel));

    let animated_box = stack()
        .key("quick-menu-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(QUICK_MENU_WIDTH), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(col);

    let backdrop = stack()
        .key("quick-menu-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseQuickMenu))
        .child(animated_box)
        .child_if(state.active_drag.is_some(), || {
            container()
                .key("qs-slider-drag-capture")
                .size(Size::fill())
                .cursor(CursorShape::Grabbing)
                .on_pointer_move(|ev| Some(Msg::SliderDragMove(ev)))
                .on_pointer_up(|ev| Some(Msg::SliderDragEnd(ev)))
        });

    let input_focused = state.quick_menu.settings_open && state.settings_ui.wallpaper_focused;
    LayerSurface::floating("bar-quick-menu", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(if input_focused {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        })
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseQuickMenu)
        .on_key(|ev| Some(Msg::SettingsKey(ev)))
        .on_ime(|ev| Some(Msg::SettingsIme(ev)))
        .when(input_focused, |s| {
            let cursor_rect = Bounds::new(
                px(left_x + 120.0 + state.settings_ui.wallpaper_cursor_x.min(176.0)),
                px(animated_y + QUICK_CARD_HEIGHT + QUICK_CARD_GAP + 76.0),
                px(2.0),
                px(22.0),
            );
            let ime_cfg = ImeConfig::enabled()
                .from_text_input(&state.settings_ui.wallpaper_input)
                .cursor_rect(cursor_rect);
            s.ime(ime_cfg)
        })
        .child(backdrop)
}

fn build_main_card(state: &State) -> Element<Msg> {
    let time_str = state.now.format_hms(state.time_format());
    let date_str = state.now.format_long_date();
    let uptime_str = state
        .sysinfo
        .uptime
        .as_ref()
        .map_or_else(|| String::from("up --"), format_compact_uptime);
    let status_line = format!("{uptime_str} · logged as {}", state.quick_menu.username);

    let left_w = QUICK_MENU_WIDTH - QUICK_PAD * 2.0 - SPRITE_FRAME_W - 10.0;
    let inner_h = QUICK_CARD_HEIGHT - QUICK_PAD * 2.0;

    let indicator_row = build_action_scroll_indicator(state, left_w);
    let visible_slots = state.quick_menu.visible_action_slots();
    let slot_0 = build_action_slot_row(state, visible_slots[0], left_w);
    let slot_1 = build_action_slot_row(state, visible_slots[1], left_w);

    let bottom_stack = column()
        .key("quick-action-rail")
        .size((px(left_w), px(90.0)))
        .gap(px(5.0))
        .align(Align::Start)
        .position(Position::relative_to_parent(pct(0.0), pct(100.0)))
        .anchor(ElementAnchor::BottomLeft)
        .on_scroll(|sc| Some(Msg::QuickMenuActionScroll(sc)))
        .child(indicator_row)
        .child(slot_0)
        .child(slot_1);

    let top_info = column()
        .size((px(left_w), Length::Auto))
        .gap(px(3.0))
        .child(
            text(time_str)
                .font(font_ui_bold())
                .font_size(px(24.0))
                .color(TEXT),
        )
        .child(
            text(date_str)
                .font(font_ui_semibold())
                .font_size(px(11.5))
                .color(MAUVE),
        )
        .child(
            text(marquee_slice(&status_line, 28, 0))
                .font(font_ui())
                .font_size(px(9.5))
                .color(SUBTEXT1),
        );

    let left_col = stack()
        .size((px(left_w), px(inner_h)))
        .child(top_info)
        .child(bottom_stack);

    row()
        .key("quick-main-card")
        .size((px(QUICK_MENU_WIDTH), px(QUICK_CARD_HEIGHT)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .padding(px(QUICK_PAD))
        .gap(px(10.0))
        .align(Align::Center)
        .child(left_col)
        .child(build_sprite_box(state))
        .into()
}

/// Minimalist `34px`-wide scroll indicator above the 2-slot action rail (`^v──` / `v───` / `^───`).
fn build_action_scroll_indicator(state: &State, left_w: f32) -> Element<Msg> {
    let has_above = state.quick_menu.has_actions_above();
    let has_below = state.quick_menu.has_actions_below();
    let hovered = state.hovered == HoverTarget::QuickActionIndicator;
    let col = if hovered { MAUVE } else { SUBTEXT0 };

    let ind_canvas = canvas(Size::new(px(34.0), px(10.0)), move |p| {
        let mut x = 1.0_f32;
        if has_above {
            let mut pb = PathBuilder::new();
            pb.move_to(px(x), px(7.0));
            pb.line_to(px(x + 3.0), px(2.5));
            pb.line_to(px(x + 6.0), px(7.0));
            p.stroke_path(&pb, px(1.4), col);
            x += 8.0;
        }
        if has_below {
            let mut pb = PathBuilder::new();
            pb.move_to(px(x), px(2.5));
            pb.line_to(px(x + 3.0), px(7.0));
            pb.line_to(px(x + 6.0), px(2.5));
            p.stroke_path(&pb, px(1.4), col);
            x += 8.0;
        }
        let line_x = (x + 1.5).min(34.0);
        let line_w = (34.0 - line_x).max(0.0);
        if line_w > 0.5 {
            p.fill_rect(Bounds::new(px(line_x), px(4.5), px(line_w), px(1.4)), col);
        }
    })
    .key("quick-action-indicator-canvas")
    .cache_key(("qm-action-ind", has_above, has_below, hovered))
    .input_enabled(false);

    let indicator_box = stack()
        .key("quick-action-indicator")
        .size((px(34.0), px(10.0)))
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::QuickActionIndicator))
        .on_leave(Msg::Leave(HoverTarget::QuickActionIndicator))
        .on_click(Msg::QuickMenuActionCycle)
        .child(ind_canvas);

    let hint = if hovered {
        if has_above && has_below {
            "Scroll"
        } else if has_below {
            "Toolkit / Config"
        } else {
            "QS / Power"
        }
    } else {
        ""
    };

    row()
        .size((px(left_w), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(indicator_box)
        .child(
            text(hint)
                .font(font_ui())
                .font_size(px(8.5))
                .color(OVERLAY0),
        )
        .into()
}

fn build_action_slot_row(state: &State, slot: QuickActionSlot, left_w: f32) -> Element<Msg> {
    match slot {
        QuickActionSlot::QuickSettings => build_qs_action_row(state, left_w),
        QuickActionSlot::Power => build_power_action_row(state, left_w),
        QuickActionSlot::Toolbox => build_toolbox_action_row(state, left_w),
        QuickActionSlot::Config => build_settings_action_row(state, left_w),
    }
}

fn action_square_btn(
    key: &'static str,
    icon: &'static str,
    active: bool,
    hovered: bool,
    accent: Color,
    target: HoverTarget,
    on_click: Msg,
) -> Element<Msg> {
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let border = if active || hovered { accent } else { SURFACE1 };
    let fg = if active || hovered { accent } else { TEXT };

    row()
        .key(key)
        .size((px(34.0), px(34.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click)
        .child(
            text(icon)
                .font(font_ui())
                .font_size(px(14.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .into()
}

fn build_qs_action_row(state: &State, left_w: f32) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::QuickQsToggle;
    let active = state.quick_menu.quick_settings_open;

    let btn = action_square_btn(
        "quick-qs-toggle",
        "\u{f1de}",
        active,
        hovered,
        MAUVE,
        HoverTarget::QuickQsToggle,
        Msg::QuickMenuToggleQs,
    );

    let hint = if active {
        ("Quick Settings", MAUVE)
    } else if hovered {
        ("Quick Settings", SUBTEXT1)
    } else {
        ("", OVERLAY0)
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(
            text(hint.0)
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(hint.1),
        )
        .into()
}

fn build_settings_action_row(state: &State, left_w: f32) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::QuickSettingsToggle;
    let active = state.quick_menu.settings_open;

    let btn = action_square_btn(
        "quick-settings-toggle",
        "\u{f013}",
        active,
        hovered,
        MAUVE,
        HoverTarget::QuickSettingsToggle,
        Msg::QuickMenuToggleSettings,
    );

    let hint = if active {
        (state.settings_ui.active_section.title(), MAUVE)
    } else if hovered {
        ("Config", SUBTEXT1)
    } else {
        ("", OVERLAY0)
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(
            text(hint.0)
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(hint.1),
        )
        .into()
}

fn build_power_action_row(state: &State, left_w: f32) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::QuickPowerToggle;
    let active = state.quick_menu.power_menu_open;

    let btn = action_square_btn(
        "quick-power-toggle",
        "\u{f011}",
        active,
        hovered,
        RED,
        HoverTarget::QuickPowerToggle,
        Msg::QuickMenuTogglePower,
    );

    let status_slot: Element<Msg> = if let Some(pending) = state.quick_menu.pending_power {
        let cancel_hovered = state.hovered == HoverTarget::QuickPowerCancel;
        let cancel_btn = row()
            .key("quick-power-cancel")
            .size(Size::auto())
            .padding((px(2.0), px(8.0)))
            .align(Align::Center)
            .fill(if cancel_hovered { SURFACE0 } else { MANTLE })
            .border(px(1.0), RED)
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::QuickPowerCancel))
            .on_leave(Msg::Leave(HoverTarget::QuickPowerCancel))
            .on_click(Msg::QuickMenuCancelPower)
            .child(
                text("Cancel")
                    .font(font_ui_semibold())
                    .font_size(px(9.5))
                    .color(RED),
            );

        column()
            .size(Size::auto())
            .gap(px(3.0))
            .align(Align::Start)
            .child(
                text(format!(
                    "{} in {}s",
                    pending.action.label(),
                    pending.seconds_left
                ))
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(pending.action.accent()),
            )
            .child(cancel_btn)
            .into()
    } else {
        let (hint_text, hint_col) = if let Some(ref err) = state.quick_menu.power_error {
            (marquee_slice(err, 22, 0), RED)
        } else if let HoverTarget::QuickPowerAction(action) = state.hovered {
            let support = action.support(&state.quick_menu.logind.power_capabilities);
            let suffix = if support.is_inhibited() {
                " · inhibited"
            } else if support.needs_auth() {
                " · auth"
            } else {
                ""
            };
            (format!("{}{suffix}", action.label()), action.accent())
        } else if hovered {
            (String::from("Power options"), SUBTEXT1)
        } else {
            (String::new(), OVERLAY0)
        };

        text(hint_text)
            .font(font_ui_semibold())
            .font_size(px(10.0))
            .color(hint_col)
            .into()
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(status_slot)
        .into()
}

fn build_toolbox_action_row(state: &State, left_w: f32) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::QuickToolboxToggle;
    let active = state.quick_menu.toolbox_open;

    let btn = action_square_btn(
        "quick-toolbox-toggle",
        "\u{f0ad}",
        active,
        hovered,
        MAUVE,
        HoverTarget::QuickToolboxToggle,
        Msg::QuickMenuToggleToolbox,
    );

    let (hint_text, hint_col) = if let HoverTarget::ToolboxItem(tool) = state.hovered {
        (tool.label(), tool.accent())
    } else if active {
        ("Toolkit", MAUVE)
    } else if hovered {
        ("Toolkit", SUBTEXT1)
    } else {
        ("", OVERLAY0)
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(
            text(hint_text)
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(hint_col),
        )
        .into()
}

fn build_sprite_box(state: &State) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::QuickSprite;
    let border_col = if hovered { MAUVE } else { SURFACE0 };

    stack()
        .key("quick-sprite-box")
        .size((px(SPRITE_FRAME_W), px(SPRITE_FRAME_H)))
        .fill(MANTLE)
        .border(px(1.0), border_col)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::QuickSprite))
        .on_leave(Msg::Leave(HoverTarget::QuickSprite))
        .on_click(Msg::QuickMenuSpriteClick)
        .on_scroll(|sc| Some(Msg::QuickMenuSpriteScroll(sc)))
        .when_some(state.quick_menu.sprite_assets.as_ref(), |frame, assets| {
            let pose_idx = state.quick_menu.sprite_pose_idx;
            let spec = state.quick_menu.current_pose_spec();
            let scale = (SPRITE_FRAME_W / spec.base_w)
                .min(SPRITE_FRAME_H / spec.base_h)
                .min(0.50);
            let base_w = spec.base_w * scale;
            let base_h = spec.base_h * scale;

            let glance = hovered || state.quick_menu.gaze == YukiGaze::SideGlanceViewer;
            let eye_sheet = if glance {
                &assets.eye_glance
            } else {
                &assets.eye_forward
            };
            let eye_key = if glance {
                ("yuki-eye-glance", pose_idx)
            } else {
                ("yuki-eye-forward", pose_idx)
            };
            let mouth_sheet = if glance {
                assets.mouth_alt.as_ref().unwrap_or(&assets.mouth)
            } else {
                &assets.mouth
            };
            let mouth_variant = u8::from(glance && assets.mouth_alt.is_some());

            let mouth_el = if state.quick_menu.mouth_reacting {
                sprite(mouth_sheet)
                    .key(("yuki-mouth-react", pose_idx, mouth_variant))
                    .playing("react")
                    .on_animation_end(Msg::QuickMenuSpriteReactEnd)
                    .filter(ImageFilter::Bicubic)
                    .position(Position::absolute(
                        px(spec.mouth_x * scale),
                        px(spec.mouth_y * scale),
                    ))
                    .size((px(spec.mouth_w * scale), px(spec.mouth_h * scale)))
            } else {
                sprite(mouth_sheet)
                    .key(("yuki-mouth-idle", pose_idx, mouth_variant))
                    .frame(0)
                    .filter(ImageFilter::Bicubic)
                    .position(Position::absolute(
                        px(spec.mouth_x * scale),
                        px(spec.mouth_y * scale),
                    ))
                    .size((px(spec.mouth_w * scale), px(spec.mouth_h * scale)))
            };

            let layered = stack()
                .key(("yuki-pose-layer", pose_idx))
                .size((px(base_w), px(base_h)))
                .position(Position::relative_to_parent(pct(50.0), pct(100.0)))
                .anchor(ElementAnchor::BottomCenter)
                .child(
                    image(assets.base)
                        .size((px(base_w), px(base_h)))
                        .filter(ImageFilter::Bicubic),
                )
                .child(
                    sprite(eye_sheet)
                        .key(eye_key)
                        .playing("blink")
                        .filter(ImageFilter::Bicubic)
                        .position(Position::absolute(
                            px(spec.eye_x * scale),
                            px(spec.eye_y * scale),
                        ))
                        .size((px(spec.eye_w * scale), px(spec.eye_h * scale))),
                )
                .child(mouth_el);

            frame.child(layered)
        })
        .into()
}

/// Minimalist icon-only power strip dynamically populated from `LogindPowerCapabilities`,
/// plus an optional UAPI one-shot Next-Boot Entry selector when `boot_loader_entries` exist.
fn build_power_card(state: &State) -> Element<Msg> {
    let actions = state.quick_menu.supported_power_actions();
    let strip = row()
        .key("quick-power-strip")
        .size((Length::Fill, px(POWER_CARD_HEIGHT)))
        .gap(px(6.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .children(
            actions
                .into_iter()
                .enumerate()
                .map(|(idx, (action, _support))| power_icon_btn(state, action, idx)),
        );

    if !state.quick_menu.has_boot_loader_entries() {
        return stack()
            .key("quick-power-card")
            .size((px(QUICK_MENU_WIDTH), px(POWER_CARD_HEIGHT)))
            .fill(CRUST)
            .border(px(1.0), SURFACE1)
            .child(strip)
            .into();
    }

    let selected = state.quick_menu.selected_boot_entry().unwrap_or("");
    let armed = state
        .quick_menu
        .logind
        .reboot_to_boot_loader_entry
        .as_deref();
    let is_armed_here = armed == Some(selected) && !selected.is_empty();
    let multi = state.quick_menu.logind.boot_loader_entries.len() > 1;

    let prev_hov = state.hovered == HoverTarget::QuickPowerBootPrev;
    let next_hov = state.hovered == HoverTarget::QuickPowerBootNext;
    let arm_hov = state.hovered == HoverTarget::QuickPowerBootArm;
    let clr_hov = state.hovered == HoverTarget::QuickPowerBootClear;
    let boot_hov = state.hovered == HoverTarget::QuickPowerBootNow;

    let small_nav = |key: &'static str,
                     glyph: &'static str,
                     hov: bool,
                     target: HoverTarget,
                     delta: i32| {
        row()
            .key(key)
            .size((px(20.0), px(22.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(if multi && hov { SURFACE0 } else { MANTLE })
            .border(px(1.0), if multi && hov { MAUVE } else { SURFACE1 })
            .child(
                text(glyph)
                    .font(font_ui())
                    .font_size(px(8.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if !multi {
                        SURFACE1
                    } else if hov {
                        MAUVE
                    } else {
                        SUBTEXT1
                    }),
            )
            .when(multi, |b| {
                b.cursor(CursorShape::Pointer)
                    .on_hover(Msg::Hover(target))
                    .on_leave(Msg::Leave(target))
                    .on_click(Msg::QuickMenuBootEntryCycle(delta))
            })
    };

    let tick = state.quick_menu.boot_marquee_tick;
    let entry_label = if is_armed_here {
        format!("● {}", marquee_slice(selected, 36, tick))
    } else {
        marquee_slice(selected, 38, tick)
    };

    let entry_chip = row()
        .size((Length::Fill, px(22.0)))
        .flex(1.0)
        .fill(MANTLE)
        .border(px(1.0), if is_armed_here { MAUVE } else { SURFACE0 })
        .padding((px(0.0), px(6.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(
            text("\u{f109}")
                .font(font_ui())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if is_armed_here { MAUVE } else { SUBTEXT0 }),
        )
        .child(
            text(entry_label)
                .font(font_ui_semibold())
                .font_size(px(9.0))
                .color(if is_armed_here { MAUVE } else { TEXT })
                .ellipsis()
                .max_lines(1),
        );

    let arm_or_clear = if is_armed_here {
        row()
            .key("quick-power-boot-clear")
            .size((Length::Auto, px(22.0)))
            .padding((px(0.0), px(7.0)))
            .align(Align::Center)
            .fill(if clr_hov { SURFACE0 } else { MANTLE })
            .border(px(1.0), if clr_hov { RED } else { SURFACE1 })
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::QuickPowerBootClear))
            .on_leave(Msg::Leave(HoverTarget::QuickPowerBootClear))
            .on_click(Msg::QuickMenuBootEntryClear)
            .child(
                text("Clear")
                    .font(font_ui_semibold())
                    .font_size(px(9.0))
                    .color(RED),
            )
    } else {
        row()
            .key("quick-power-boot-arm")
            .size((Length::Auto, px(22.0)))
            .padding((px(0.0), px(7.0)))
            .align(Align::Center)
            .fill(if arm_hov { SURFACE0 } else { MANTLE })
            .border(px(1.0), if arm_hov { PEACH } else { SURFACE1 })
            .cursor(CursorShape::Pointer)
            .on_hover(Msg::Hover(HoverTarget::QuickPowerBootArm))
            .on_leave(Msg::Leave(HoverTarget::QuickPowerBootArm))
            .on_click(Msg::QuickMenuBootEntryArm)
            .child(
                text("Next")
                    .font(font_ui_semibold())
                    .font_size(px(9.0))
                    .color(if arm_hov { PEACH } else { SUBTEXT1 }),
            )
    };

    let boot_now = row()
        .key("quick-power-boot-now")
        .size((Length::Auto, px(22.0)))
        .padding((px(0.0), px(7.0)))
        .align(Align::Center)
        .fill(if boot_hov { SURFACE0 } else { MANTLE })
        .border(px(1.0), if boot_hov { MAUVE } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::QuickPowerBootNow))
        .on_leave(Msg::Leave(HoverTarget::QuickPowerBootNow))
        .on_click(Msg::QuickMenuPowerAction(PowerAction::RebootToEntry))
        .child(
            text("Boot")
                .font(font_ui_semibold())
                .font_size(px(9.0))
                .color(MAUVE),
        );

    let boot_row = row()
        .key("quick-power-boot-row")
        .size((Length::Fill, px(POWER_BOOT_ROW_EXTRA - 1.0)))
        .padding((px(0.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(small_nav(
            "quick-power-boot-prev",
            "\u{f053}",
            prev_hov,
            HoverTarget::QuickPowerBootPrev,
            -1,
        ))
        .child(entry_chip)
        .child(small_nav(
            "quick-power-boot-next",
            "\u{f054}",
            next_hov,
            HoverTarget::QuickPowerBootNext,
            1,
        ))
        .child(arm_or_clear)
        .child(boot_now);

    column()
        .key("quick-power-card")
        .size((px(QUICK_MENU_WIDTH), px(power_card_height(state))))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .child(strip)
        .child(container().size((Length::Fill, px(1.0))).fill(SURFACE0))
        .child(boot_row)
        .into()
}

/// Minimalist icon-only Toolbox strip (Annotate, Magnifier, Color Picker, Screenshot).
fn build_toolbox_card(state: &State) -> Element<Msg> {
    let ws = state.active_workspace_key();
    row()
        .key("quick-toolbox-card")
        .size((px(QUICK_MENU_WIDTH), px(POWER_CARD_HEIGHT)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .gap(px(8.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .children(ToolboxTool::ALL.into_iter().enumerate().map(|(idx, tool)| {
            let target = HoverTarget::ToolboxItem(tool);
            let hovered = state.hovered == target;
            let active = match tool {
                ToolboxTool::Annotate => {
                    state.annotate.is_active()
                        || (state.annotate.pinned_visible && state.annotate.has_strokes(&ws))
                }
                ToolboxTool::Zoom => state.zoom.is_open_or_capturing(),
                ToolboxTool::ColorPicker => state.color_picker.is_open_or_capturing(),
                ToolboxTool::Screenshot => state.screenshot.is_open_or_capturing(),
            };
            let accent = if tool == ToolboxTool::Annotate
                && !state.annotate.is_active()
                && state.annotate.pinned_visible
                && state.annotate.has_strokes(&ws)
            {
                PEACH
            } else {
                tool.accent()
            };
            let bg = if active {
                SURFACE1
            } else if hovered {
                SURFACE0
            } else {
                MANTLE
            };
            let border = if active || hovered { accent } else { SURFACE1 };
            let fg = if active || hovered { accent } else { SUBTEXT1 };

            row()
                .key(("quick-toolbox-btn", idx))
                .size((px(POWER_BTN_SIZE), px(POWER_BTN_SIZE)))
                .align(Align::Center)
                .justify(Justify::Center)
                .fill(bg)
                .border(px(1.0), border)
                .cursor(CursorShape::Pointer)
                .on_hover(Msg::Hover(target))
                .on_leave(Msg::Leave(target))
                .on_click(Msg::ToolboxLaunch(tool))
                .child(
                    text(tool.icon())
                        .font(font_ui())
                        .font_size(px(13.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(fg),
                )
        }))
        .into()
}

fn power_icon_btn(state: &State, action: PowerAction, idx: usize) -> Element<Msg> {
    let target = HoverTarget::QuickPowerAction(action);
    let hovered = state.hovered == target;
    let accent = action.accent();
    let bg = if hovered { SURFACE0 } else { MANTLE };
    let border = if hovered { accent } else { SURFACE1 };
    let fg = if hovered { accent } else { SUBTEXT1 };

    row()
        .key(("quick-power-btn", idx))
        .size((px(POWER_BTN_SIZE), px(POWER_BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(Msg::QuickMenuPowerAction(action))
        .child(
            text(action.icon())
                .font(font_ui())
                .font_size(px(13.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .into()
}

fn format_compact_uptime(snap: &waywi::system::UptimeSnapshot) -> String {
    let total_mins = snap.uptime.as_secs() / 60;
    let days = total_mins / (60 * 24);
    let hours = (total_mins / 60) % 24;
    let mins = total_mins % 60;
    if days > 0 {
        format!("up {days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("up {hours}h {mins}m")
    } else {
        format!("up {mins}m")
    }
}
