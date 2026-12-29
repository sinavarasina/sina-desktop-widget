//! Quick Menu popup overlay surface: live clock, uptime/user summary, layered Yuki Nagato
//! witch portrait, Quick Settings deck, dynamic Settings drawer, Power strip, and Toolbox strip.

use sina_core::widget::HostEnv;
use sina_ui::text::{cols_for_width, marquee_slice};
use sina_ui::text_input::compute_input_pan;
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::prelude::*;

use crate::quick_settings::{build_quick_settings_card, quick_settings_panel_height};
use crate::settings::{build_settings_panel, settings_panel_height};
use crate::state::{PowerAction, QUICK_MENU_WIDTH, QuickActionSlot, QuickMenuHover, YukiGaze};
use crate::{QuickMenuMsg, QuickMenuWidget};

const QUICK_CARD_HEIGHT: f32 = 192.0;
const QUICK_PAD: f32 = 10.0;
const QUICK_CARD_GAP: f32 = 6.0;
const POWER_CARD_HEIGHT: f32 = 50.0;
const POWER_BOOT_ROW_EXTRA: f32 = 38.0;
const POWER_BTN_SIZE: f32 = 32.0;
const STRIP_GAP_DEFAULT: f32 = 8.0;

#[must_use]
const fn strip_gap_for(count: usize) -> f32 {
    if count >= 10 { 6.0 } else { STRIP_GAP_DEFAULT }
}

const SPRITE_FRAME_W: f32 = 168.0;
const SPRITE_FRAME_H: f32 = 172.0;

fn power_card_height(widget: &QuickMenuWidget) -> f32 {
    if widget.state.has_boot_loader_entries() {
        POWER_CARD_HEIGHT + POWER_BOOT_ROW_EXTRA
    } else {
        POWER_CARD_HEIGHT
    }
}

pub(crate) fn build_quick_menu_surface(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<QuickMenuMsg> {
    let ease = widget.state.popup_progress();

    let main_card = build_main_card(widget, env);
    let lower_panel: Option<(Element<QuickMenuMsg>, f32)> = if widget.state.quick_settings_open {
        Some((
            build_quick_settings_card(widget, env),
            quick_settings_panel_height(widget, env),
        ))
    } else if widget.state.settings_open {
        Some((
            build_settings_panel(widget, env),
            settings_panel_height(env),
        ))
    } else if widget.state.power_menu_open {
        Some((build_power_card(widget, env), power_card_height(widget)))
    } else if widget.state.toolbox_open {
        Some((build_toolbox_card(widget, env), POWER_CARD_HEIGHT))
    } else {
        None
    };

    let radii = env.radii();
    let full_height = match lower_panel {
        Some((_, extra_h)) => QUICK_CARD_HEIGHT + QUICK_CARD_GAP + extra_h,
        None => QUICK_CARD_HEIGHT,
    };
    let animated_h = (full_height * (0.28 + 0.72 * ease)).max(1.0);
    let slide_offset = (1.0 - ease) * -10.0;
    let scale_val = 0.975 + 0.025 * ease;
    let animated_y = (POPUP_TOP_MARGIN + slide_offset).max(0.0);
    let left_x = (env.viewport.bar_width - QUICK_MENU_WIDTH - 8.0).max(8.0);

    let col = column()
        .size((px(QUICK_MENU_WIDTH), px(full_height)))
        .gap(px(QUICK_CARD_GAP))
        .child(main_card)
        .maybe_child(lower_panel.map(|(panel, _)| panel));

    let animated_box = stack()
        .key("quick-menu-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(QUICK_MENU_WIDTH), px(animated_h)))
        .corner_radius(px(radii.card))
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(ease < 0.99)
        .on_pointer_down(|_| None)
        .child(col);

    let backdrop = stack()
        .key("quick-menu-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(QuickMenuMsg::ClosePopup))
        .child(animated_box)
        .child_if(widget.brightness_drag_left_x.is_some(), || {
            container()
                .key("qs-slider-drag-capture")
                .size(Size::fill())
                .cursor(CursorShape::Grabbing)
                .on_pointer_move(|ev| Some(QuickMenuMsg::BrightnessDragMove(ev)))
                .on_pointer_up(|ev| Some(QuickMenuMsg::BrightnessDragEnd(ev)))
        });

    let active_input = widget
        .state
        .settings_open
        .then_some(widget.settings_ui.active_text_input.as_ref())
        .flatten();
    let input_focused = active_input.is_some();

    LayerSurface::floating("bar-quick-menu", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(if input_focused {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        })
        .background(Color::TRANSPARENT)
        .on_close(QuickMenuMsg::ClosePopup)
        .on_key(|ev| Some(QuickMenuMsg::SettingsKey(Box::new(ev))))
        .on_ime(|ev| Some(QuickMenuMsg::SettingsIme(Box::new(ev))))
        .when_some(active_input, |s, active| {
            let (_, caret_x) = compute_input_pan(active.cursor_x, 156.0);
            let cursor_rect = Bounds::new(
                px(left_x + 120.0 + caret_x),
                px(animated_y + QUICK_CARD_HEIGHT + QUICK_CARD_GAP + 76.0),
                px(2.0),
                px(22.0),
            );
            let ime_cfg = ImeConfig::enabled()
                .from_text_input(&active.input)
                .cursor_rect(cursor_rect);
            s.ime(ime_cfg)
        })
        .child(backdrop)
}

fn build_main_card(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let time_str = env.snapshots.now.format_hms(env.time_format());
    let date_str = env.snapshots.now.format_long_date();
    let uptime_str = env
        .snapshots
        .uptime
        .as_ref()
        .map_or_else(|| String::from("up --"), format_compact_uptime);
    let status_line = format!("{uptime_str} · logged as {}", widget.state.username);

    let left_w = QUICK_MENU_WIDTH - QUICK_PAD * 2.0 - SPRITE_FRAME_W - 10.0;
    let inner_h = QUICK_CARD_HEIGHT - QUICK_PAD * 2.0;

    let indicator_row = build_action_scroll_indicator(widget, env, left_w);
    let visible_slots = widget.state.visible_action_slots();
    let slot_0 = build_action_slot_row(widget, env, visible_slots[0], left_w);
    let slot_1 = build_action_slot_row(widget, env, visible_slots[1], left_w);

    let bottom_stack = column()
        .key("quick-action-rail")
        .size((px(left_w), px(90.0)))
        .gap(px(5.0))
        .align(Align::Start)
        .position(Position::relative_to_parent(pct(0.0), pct(100.0)))
        .anchor(ElementAnchor::BottomLeft)
        .on_scroll(|sc| Some(QuickMenuMsg::ActionScroll(sc)))
        .child(indicator_row)
        .child(slot_0)
        .child(slot_1);

    let top_info = column()
        .size((px(left_w), Length::Auto))
        .gap(px(3.0))
        .child(
            text(time_str)
                .font(fonts.ui_bold.clone())
                .font_size(px(24.0))
                .color(pal.text),
        )
        .child(
            text(date_str)
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.5))
                .color(pal.accent),
        )
        .child(
            stack().size((px(left_w), px(14.0))).clip(true).child(
                text(marquee_slice(&status_line, cols_for_width(left_w, 9.5), 0))
                    .font(fonts.ui.clone())
                    .font_size(px(9.5))
                    .color(pal.subtext1)
                    .ellipsis()
                    .max_lines(1),
            ),
        );

    let left_col = stack()
        .size((px(left_w), px(inner_h)))
        .child(top_info)
        .child(bottom_stack);

    let radii = env.radii();
    row()
        .key("quick-main-card")
        .size((px(QUICK_MENU_WIDTH), px(QUICK_CARD_HEIGHT)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .padding(px(QUICK_PAD))
        .gap(px(10.0))
        .align(Align::Center)
        .child(left_col)
        .child(build_sprite_box(widget, env))
        .into()
}

/// Minimalist `34px`-wide scroll indicator above the 2-slot action rail, keyed on `palette.id`.
fn build_action_scroll_indicator(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    left_w: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let has_above = widget.state.has_actions_above();
    let has_below = widget.state.has_actions_below();
    let hovered = widget.hovered == QuickMenuHover::ActionIndicator;
    let col = if hovered { pal.accent } else { pal.subtext0 };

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
    .cache_key((
        "qm-action-ind",
        pal.cache_key_u8(),
        has_above,
        has_below,
        hovered,
    ))
    .input_enabled(false);

    let indicator_box = stack()
        .key("quick-action-indicator")
        .size((px(34.0), px(10.0)))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(QuickMenuHover::ActionIndicator))
        .on_leave(QuickMenuMsg::Leave(QuickMenuHover::ActionIndicator))
        .on_click(QuickMenuMsg::ActionCycle)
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
                .font(fonts.ui.clone())
                .font_size(px(8.5))
                .color(pal.overlay0),
        )
        .into()
}

fn build_action_slot_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    slot: QuickActionSlot,
    left_w: f32,
) -> Element<QuickMenuMsg> {
    match slot {
        QuickActionSlot::QuickSettings => build_qs_action_row(widget, env, left_w),
        QuickActionSlot::Power => build_power_action_row(widget, env, left_w),
        QuickActionSlot::Toolbox => build_toolbox_action_row(widget, env, left_w),
        QuickActionSlot::Config => build_settings_action_row(widget, env, left_w),
    }
}

struct ActionSquareSpec {
    key: &'static str,
    icon: &'static str,
    active: bool,
    hovered: bool,
    accent: Color,
    target: QuickMenuHover,
    on_click: QuickMenuMsg,
}

fn action_square_btn(env: &HostEnv<'_>, spec: ActionSquareSpec) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let bg = if spec.active {
        pal.surface1
    } else if spec.hovered {
        pal.surface0
    } else {
        pal.mantle
    };
    let border = if spec.active || spec.hovered {
        spec.accent
    } else {
        pal.surface1
    };
    let fg = if spec.active || spec.hovered {
        spec.accent
    } else {
        pal.text
    };

    let radii = sina_core::palette::current_edge_radii();
    row()
        .key(spec.key)
        .size((px(34.0), px(34.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(spec.target))
        .on_leave(QuickMenuMsg::Leave(spec.target))
        .on_click(spec.on_click)
        .child(
            text(spec.icon)
                .font(fonts.ui.clone())
                .font_size(px(14.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(fg),
        )
        .into()
}

fn build_qs_action_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    left_w: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let hovered = widget.hovered == QuickMenuHover::QsToggle;
    let active = widget.state.quick_settings_open;

    let btn = action_square_btn(
        env,
        ActionSquareSpec {
            key: "quick-qs-toggle",
            icon: "\u{f1de}",
            active,
            hovered,
            accent: pal.accent,
            target: QuickMenuHover::QsToggle,
            on_click: QuickMenuMsg::ToggleQs,
        },
    );

    let hint = if active {
        ("Quick Settings", pal.accent)
    } else if hovered {
        ("Quick Settings", pal.subtext1)
    } else {
        ("", pal.overlay0)
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(
            text(hint.0)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(hint.1),
        )
        .into()
}

fn build_settings_action_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    left_w: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let hovered = widget.hovered == QuickMenuHover::SettingsToggle;
    let active = widget.state.settings_open;

    let btn = action_square_btn(
        env,
        ActionSquareSpec {
            key: "quick-settings-toggle",
            icon: "\u{f013}",
            active,
            hovered,
            accent: pal.accent,
            target: QuickMenuHover::SettingsToggle,
            on_click: QuickMenuMsg::ToggleSettings,
        },
    );

    let hint = if active {
        (widget.settings_ui.active_section.title(), pal.accent)
    } else if hovered {
        ("Config", pal.subtext1)
    } else {
        ("", pal.overlay0)
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(
            text(hint.0)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(hint.1),
        )
        .into()
}

fn build_power_action_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    left_w: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let hovered = widget.hovered == QuickMenuHover::PowerToggle;
    let active = widget.state.power_menu_open;

    let btn = action_square_btn(
        env,
        ActionSquareSpec {
            key: "quick-power-toggle",
            icon: "\u{f011}",
            active,
            hovered,
            accent: pal.red,
            target: QuickMenuHover::PowerToggle,
            on_click: QuickMenuMsg::TogglePower,
        },
    );

    let status_slot: Element<QuickMenuMsg> = if let Some(pending) = widget.state.pending_power {
        let cancel_hovered = widget.hovered == QuickMenuHover::PowerCancel;
        let cancel_btn = row()
            .key("quick-power-cancel")
            .size(Size::auto())
            .padding((px(2.0), px(8.0)))
            .align(Align::Center)
            .fill(if cancel_hovered {
                pal.surface0
            } else {
                pal.mantle
            })
            .border(px(1.0), pal.red)
            .corner_radius(px(env.radii().control))
            .cursor(CursorShape::Pointer)
            .on_hover(QuickMenuMsg::Hover(QuickMenuHover::PowerCancel))
            .on_leave(QuickMenuMsg::Leave(QuickMenuHover::PowerCancel))
            .on_click(QuickMenuMsg::CancelPower)
            .child(
                text("Cancel")
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(9.5))
                    .color(pal.red),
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
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(pending.action.accent(pal)),
            )
            .child(cancel_btn)
            .into()
    } else {
        let (hint_text, hint_col) = if let Some(ref err) = widget.state.power_error {
            (marquee_slice(err, 22, 0), pal.red)
        } else if let QuickMenuHover::PowerAction(action) = widget.hovered {
            let support = action.support(&widget.state.logind.power_capabilities);
            let suffix = if support.is_inhibited() {
                " · inhibited"
            } else if support.needs_auth() {
                " · auth"
            } else {
                ""
            };
            (format!("{}{suffix}", action.label()), action.accent(pal))
        } else if hovered {
            (String::from("Power Options"), pal.subtext1)
        } else {
            (String::new(), pal.overlay0)
        };

        text(hint_text)
            .font(fonts.ui_semibold.clone())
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

fn build_toolbox_action_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    left_w: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let hovered = widget.hovered == QuickMenuHover::ToolboxToggle;
    let active = widget.state.toolbox_open;

    let btn = action_square_btn(
        env,
        ActionSquareSpec {
            key: "quick-toolbox-toggle",
            icon: "\u{f0ad}",
            active,
            hovered,
            accent: pal.accent,
            target: QuickMenuHover::ToolboxToggle,
            on_click: QuickMenuMsg::ToggleToolbox,
        },
    );

    let (hint_text, hint_col) = if let QuickMenuHover::ToolboxItem(idx) = widget.hovered
        && let Some(entry) = env.toolbox_entries.get(idx)
    {
        (entry.label, pal.role(entry.accent))
    } else if active {
        ("Toolkit", pal.accent)
    } else if hovered {
        ("Toolkit", pal.subtext1)
    } else {
        ("", pal.overlay0)
    };

    row()
        .size((px(left_w), px(34.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .child(btn)
        .child(
            text(hint_text)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(hint_col),
        )
        .into()
}

fn build_sprite_box(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let hovered = widget.hovered == QuickMenuHover::Sprite;
    let border_col = if hovered { pal.accent } else { pal.surface0 };

    let radii = env.radii();
    stack()
        .key("quick-sprite-box")
        .size((px(SPRITE_FRAME_W), px(SPRITE_FRAME_H)))
        .fill(pal.mantle)
        .border(px(1.0), border_col)
        .corner_radius(px(radii.panel))
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(QuickMenuHover::Sprite))
        .on_leave(QuickMenuMsg::Leave(QuickMenuHover::Sprite))
        .on_click(QuickMenuMsg::SpriteClick)
        .on_scroll(|sc| Some(QuickMenuMsg::SpriteScroll(sc)))
        .when_some(widget.state.sprite_assets.as_ref(), |frame, assets| {
            let pose_idx = widget.state.sprite_pose_idx;
            let spec = widget.state.current_pose_spec();
            let scale = (SPRITE_FRAME_W / spec.base_w)
                .min(SPRITE_FRAME_H / spec.base_h)
                .min(0.50);
            let base_w = spec.base_w * scale;
            let base_h = spec.base_h * scale;

            let glance = hovered || widget.state.gaze == YukiGaze::SideGlanceViewer;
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

            let mouth_el = if widget.state.mouth_reacting {
                sprite(mouth_sheet)
                    .key(("yuki-mouth-react", pose_idx, mouth_variant))
                    .playing("react")
                    .on_animation_end(QuickMenuMsg::SpriteReactEnd)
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
fn build_power_card(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let actions = widget.state.supported_power_actions();
    let gap = strip_gap_for(actions.len());
    let strip = row()
        .key("quick-power-strip")
        .size((Length::Fill, px(POWER_CARD_HEIGHT)))
        .padding((px(0.0), px(QUICK_PAD)))
        .gap(px(gap))
        .align(Align::Center)
        .justify(Justify::Center)
        .children(
            actions
                .into_iter()
                .enumerate()
                .map(|(idx, (action, _support))| power_icon_btn(widget, env, action, idx)),
        );

    let radii = env.radii();
    if !widget.state.has_boot_loader_entries() {
        return stack()
            .key("quick-power-card")
            .size((px(QUICK_MENU_WIDTH), px(POWER_CARD_HEIGHT)))
            .fill(pal.crust)
            .border(px(1.0), pal.surface1)
            .corner_radius(px(radii.card))
            .shadow(sina_ui::popup_shell::popup_drop_shadow())
            .clip(radii.is_rounded())
            .child(strip)
            .into();
    }

    let selected = widget.state.selected_boot_entry().unwrap_or("");
    let armed = widget.state.logind.reboot_to_boot_loader_entry.as_deref();
    let is_armed_here = armed == Some(selected) && !selected.is_empty();
    let multi = widget.state.logind.boot_loader_entries.len() > 1;

    let prev_hov = widget.hovered == QuickMenuHover::PowerBootPrev;
    let next_hov = widget.hovered == QuickMenuHover::PowerBootNext;
    let arm_hov = widget.hovered == QuickMenuHover::PowerBootArm;
    let clr_hov = widget.hovered == QuickMenuHover::PowerBootClear;
    let boot_hov = widget.hovered == QuickMenuHover::PowerBootNow;

    let small_nav =
        |key: &'static str, glyph: &'static str, hov: bool, target: QuickMenuHover, delta: i32| {
            row()
                .key(key)
                .size((px(20.0), px(22.0)))
                .align(Align::Center)
                .justify(Justify::Center)
                .fill(if multi && hov {
                    pal.surface0
                } else {
                    pal.mantle
                })
                .border(
                    px(1.0),
                    if multi && hov {
                        pal.accent
                    } else {
                        pal.surface1
                    },
                )
                .corner_radius(px(radii.control))
                .child(
                    text(glyph)
                        .font(fonts.ui.clone())
                        .font_size(px(8.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if !multi {
                            pal.surface1
                        } else if hov {
                            pal.accent
                        } else {
                            pal.subtext1
                        }),
                )
                .when(multi, |b| {
                    b.cursor(CursorShape::Pointer)
                        .on_hover(QuickMenuMsg::Hover(target))
                        .on_leave(QuickMenuMsg::Leave(target))
                        .on_click(QuickMenuMsg::BootEntryCycle(delta))
                })
        };

    let tick = widget.state.boot_marquee_tick;
    let boot_text_w = QUICK_MENU_WIDTH - 16.0 - 20.0 * 2.0 - 44.0 - 38.0 - 16.0 - 26.0;
    let boot_cols = cols_for_width(boot_text_w, 9.0);
    let entry_label = if is_armed_here {
        format!(
            "\u{25cf} {}",
            marquee_slice(selected, boot_cols.saturating_sub(2), tick)
        )
    } else {
        marquee_slice(selected, boot_cols, tick)
    };

    let entry_chip = row()
        .size((Length::Fill, px(22.0)))
        .flex(1.0)
        .clip(true)
        .fill(pal.mantle)
        .border(
            px(1.0),
            if is_armed_here {
                pal.accent
            } else {
                pal.surface0
            },
        )
        .corner_radius(px(radii.control))
        .padding((px(0.0), px(6.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .child(
            text("\u{f109}")
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if is_armed_here {
                    pal.accent
                } else {
                    pal.subtext0
                }),
        )
        .child(
            stack()
                .size((Length::Fill, px(14.0)))
                .flex(1.0)
                .clip(true)
                .child(
                    text(entry_label)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.0))
                        .color(if is_armed_here { pal.accent } else { pal.text })
                        .max_lines(1)
                        .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
                        .anchor(ElementAnchor::CenterLeft),
                ),
        );

    let arm_or_clear = if is_armed_here {
        row()
            .key("quick-power-boot-clear")
            .size((Length::Auto, px(22.0)))
            .padding((px(0.0), px(7.0)))
            .align(Align::Center)
            .fill(if clr_hov { pal.surface0 } else { pal.mantle })
            .border(px(1.0), if clr_hov { pal.red } else { pal.surface1 })
            .corner_radius(px(radii.control))
            .cursor(CursorShape::Pointer)
            .on_hover(QuickMenuMsg::Hover(QuickMenuHover::PowerBootClear))
            .on_leave(QuickMenuMsg::Leave(QuickMenuHover::PowerBootClear))
            .on_click(QuickMenuMsg::BootEntryClear)
            .child(
                text("Clear")
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(9.0))
                    .color(pal.red),
            )
    } else {
        row()
            .key("quick-power-boot-arm")
            .size((Length::Auto, px(22.0)))
            .padding((px(0.0), px(7.0)))
            .align(Align::Center)
            .fill(if arm_hov { pal.surface0 } else { pal.mantle })
            .border(px(1.0), if arm_hov { pal.peach } else { pal.surface1 })
            .corner_radius(px(radii.control))
            .cursor(CursorShape::Pointer)
            .on_hover(QuickMenuMsg::Hover(QuickMenuHover::PowerBootArm))
            .on_leave(QuickMenuMsg::Leave(QuickMenuHover::PowerBootArm))
            .on_click(QuickMenuMsg::BootEntryArm)
            .child(
                text("Next")
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(9.0))
                    .color(if arm_hov { pal.peach } else { pal.subtext1 }),
            )
    };

    let boot_now = row()
        .key("quick-power-boot-now")
        .size((Length::Auto, px(22.0)))
        .padding((px(0.0), px(7.0)))
        .align(Align::Center)
        .fill(if boot_hov { pal.surface0 } else { pal.mantle })
        .border(px(1.0), if boot_hov { pal.accent } else { pal.surface1 })
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(QuickMenuHover::PowerBootNow))
        .on_leave(QuickMenuMsg::Leave(QuickMenuHover::PowerBootNow))
        .on_click(QuickMenuMsg::PowerAction(PowerAction::RebootToEntry))
        .child(
            text("Boot")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(pal.accent),
        );

    let boot_row = row()
        .key("quick-power-boot-row")
        .size((Length::Fill, px(POWER_BOOT_ROW_EXTRA - 1.0)))
        .padding((px(0.0), px(QUICK_PAD)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(small_nav(
            "quick-power-boot-prev",
            "\u{f053}",
            prev_hov,
            QuickMenuHover::PowerBootPrev,
            -1,
        ))
        .child(entry_chip)
        .child(small_nav(
            "quick-power-boot-next",
            "\u{f054}",
            next_hov,
            QuickMenuHover::PowerBootNext,
            1,
        ))
        .child(arm_or_clear)
        .child(boot_now);

    column()
        .key("quick-power-card")
        .size((px(QUICK_MENU_WIDTH), px(power_card_height(widget))))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .child(strip)
        .child(container().size((Length::Fill, px(1.0))).fill(pal.surface0))
        .child(boot_row)
        .into()
}

/// Minimalist icon-only Toolbox strip populated dynamically from `env.toolbox_entries`.
fn build_toolbox_card(widget: &QuickMenuWidget, env: &HostEnv<'_>) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;

    let radii = env.radii();
    if env.toolbox_entries.is_empty() {
        return row()
            .key("quick-toolbox-card")
            .size((px(QUICK_MENU_WIDTH), px(POWER_CARD_HEIGHT)))
            .padding((px(0.0), px(QUICK_PAD)))
            .fill(pal.crust)
            .border(px(1.0), pal.surface1)
            .corner_radius(px(radii.card))
            .shadow(sina_ui::popup_shell::popup_drop_shadow())
            .clip(radii.is_rounded())
            .align(Align::Center)
            .justify(Justify::Center)
            .child(
                text("No tools available")
                    .font(fonts.ui.clone())
                    .font_size(px(9.5))
                    .color(pal.overlay0),
            )
            .into();
    }

    let gap = strip_gap_for(env.toolbox_entries.len());
    row()
        .key("quick-toolbox-card")
        .size((px(QUICK_MENU_WIDTH), px(POWER_CARD_HEIGHT)))
        .padding((px(0.0), px(QUICK_PAD)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .gap(px(gap))
        .align(Align::Center)
        .justify(Justify::Center)
        .children(env.toolbox_entries.iter().enumerate().map(|(idx, entry)| {
            let target = QuickMenuHover::ToolboxItem(idx);
            let hovered = widget.hovered == target;
            let accent = pal.role(entry.accent);
            let bg = if hovered { pal.surface0 } else { pal.mantle };
            let border = if hovered { accent } else { pal.surface1 };
            let fg = if hovered { accent } else { pal.subtext1 };

            row()
                .key(("quick-toolbox-btn", idx))
                .size((px(POWER_BTN_SIZE), px(POWER_BTN_SIZE)))
                .align(Align::Center)
                .justify(Justify::Center)
                .fill(bg)
                .border(px(1.0), border)
                .corner_radius(px(radii.control))
                .cursor(CursorShape::Pointer)
                .on_hover(QuickMenuMsg::Hover(target))
                .on_leave(QuickMenuMsg::Leave(target))
                .on_click(QuickMenuMsg::ToolboxLaunch(entry.ipc_target))
                .child(
                    text(entry.icon)
                        .font(fonts.ui.clone())
                        .font_size(px(13.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(fg),
                )
        }))
        .into()
}

fn power_icon_btn(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    action: PowerAction,
    idx: usize,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let target = QuickMenuHover::PowerAction(action);
    let hovered = widget.hovered == target;
    let accent = action.accent(pal);
    let bg = if hovered { pal.surface0 } else { pal.mantle };
    let border = if hovered { accent } else { pal.surface1 };
    let fg = if hovered { accent } else { pal.subtext1 };

    let radii = env.radii();
    row()
        .key(("quick-power-btn", idx))
        .size((px(POWER_BTN_SIZE), px(POWER_BTN_SIZE)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(target))
        .on_leave(QuickMenuMsg::Leave(target))
        .on_click(QuickMenuMsg::PowerAction(action))
        .child(
            text(action.icon())
                .font(fonts.ui.clone())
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
