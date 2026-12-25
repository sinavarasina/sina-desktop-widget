//! Minimalist `24px` Powerline top-bar Force-Kill confirmation strip matching `widget-drun`.

use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::separators::{SepShape, separator, slanted_join};
use sina_ui::theme::{BAR_HEIGHT, POPUP_TOP_MARGIN, SEP_WIDTH};
use waywi::prelude::*;

use crate::state::ForceKillState;
use crate::{ForceKillHover, ForceKillMsg};

const ICON_PILL_W: f32 = 28.0;
const APP_ICON_SIZE: f32 = 16.0;
const BTN_W: f32 = 48.0;

pub(crate) fn build_force_kill_dialog_surface(
    state: &ForceKillState,
    hovered: ForceKillHover,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<ForceKillMsg>> {
    let target = state.target.as_ref()?;
    let palette = env.palette;
    let fonts = env.fonts;
    let bar_width = env.viewport.bar_width;
    let ease = state.progress().clamp(0.0, 1.0);
    let animated_h = (BAR_HEIGHT * ease).max(1.0);

    // 6 Powerline separators (left cap, 2 arrows, actions left cap, join, right cap)
    let chrome_w = 6.0 * SEP_WIDTH + ICON_PILL_W + 2.0 * BTN_W;
    let info_w = (bar_width - chrome_w - 32.0).clamp(160.0, 340.0).floor();
    let total_w = (chrome_w + info_w).floor();
    let origin_x = ((bar_width - total_w) * 0.5).max(0.0).floor();

    let confirm_sel = state.selected_confirm;
    let cancel_hov = hovered == ForceKillHover::Cancel;
    let confirm_hov = hovered == ForceKillHover::Confirm;

    let no_active = !confirm_sel || cancel_hov;
    let yes_active = confirm_sel || confirm_hov;
    let no_bg = if no_active {
        palette.surface0
    } else {
        palette.crust
    };
    let yes_bg = if yes_active {
        palette.surface0
    } else {
        palette.crust
    };

    let icon_pill = stack()
        .key("fk-icon-pill")
        .size((px(ICON_PILL_W), px(BAR_HEIGHT)))
        .fill(palette.crust)
        .child(
            text("\u{f071}")
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(palette.red)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        );

    let label = if target.title.eq_ignore_ascii_case(&target.class) || target.title.is_empty() {
        target.class.clone()
    } else {
        format!("{} · {}", target.class, target.title)
    };

    let info_pill = row()
        .key("fk-info-pill")
        .size((px(info_w), px(BAR_HEIGHT)))
        .fill(palette.mantle)
        .padding((px(0.0), px(8.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .maybe_child(target.icon.map(|img| {
            image(img)
                .size((px(APP_ICON_SIZE), px(APP_ICON_SIZE)))
                .fit(ImageFit::Contain)
        }))
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(11.5))
                .line_height(1.2)
                .color(palette.text)
                .ellipsis()
                .max_lines(1)
                .flex(1.0),
        )
        .child(
            text(format!("#{}", target.pid))
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .line_height(1.2)
                .color(palette.overlay0),
        );

    let no_slot = build_action_slot(
        ActionSlotProps {
            key: "fk-no",
            label: "No",
            selected: !confirm_sel,
            active: no_active,
            bg: no_bg,
            fg: if no_active {
                palette.text
            } else {
                palette.subtext1
            },
            accent: palette.accent,
            hover: ForceKillHover::Cancel,
            on_click: ForceKillMsg::Cancel,
        },
        fonts,
    );

    let yes_slot = build_action_slot(
        ActionSlotProps {
            key: "fk-yes",
            label: "Yes",
            selected: confirm_sel,
            active: yes_active,
            bg: yes_bg,
            fg: if yes_active {
                palette.red
            } else {
                palette.subtext1
            },
            accent: palette.red,
            hover: ForceKillHover::Confirm,
            on_click: ForceKillMsg::Confirm,
        },
        fonts,
    );

    let join_stroke = if confirm_sel {
        palette.red
    } else {
        palette.accent
    };

    let strip = row()
        .key("fk-strip-row")
        .size((px(total_w), px(BAR_HEIGHT)))
        .align(Align::Center)
        .child(separator(
            "sep-fk-l",
            SepShape::SlashLInv,
            palette.crust,
            Color::TRANSPARENT,
        ))
        .child(icon_pill)
        .child(separator(
            "sep-fk-icon-r",
            SepShape::ArrowR,
            palette.crust,
            palette.mantle,
        ))
        .child(info_pill)
        .child(separator(
            "sep-fk-info-r",
            SepShape::ArrowR,
            palette.mantle,
            Color::TRANSPARENT,
        ))
        .child(separator(
            "sep-fk-act-l",
            SepShape::SlashLInv,
            no_bg,
            Color::TRANSPARENT,
        ))
        .child(no_slot)
        .child(slanted_join(("sep-fk-join", 0), no_bg, yes_bg, join_stroke))
        .child(yes_slot)
        .child(separator(
            "sep-fk-r",
            SepShape::SlashR,
            yes_bg,
            Color::TRANSPARENT,
        ));

    let animated_strip = stack()
        .key("fk-strip-clip")
        .position(Position::absolute(px(origin_x), px(POPUP_TOP_MARGIN)))
        .size((px(total_w), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(strip);

    let backdrop = stack()
        .key("force-kill-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(ForceKillMsg::Cancel))
        .child(animated_strip);

    Some(
        LayerSurface::floating("screen-force-kill", Output::Primary)
            .layer(Layer::Overlay)
            .ignore_exclusive_zone()
            .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
            .size(env.viewport.surface_size())
            .input_mode(InputMode::Full)
            .keyboard_interactivity(KeyboardInteractivity::Exclusive)
            .background(Color::TRANSPARENT)
            .on_close(ForceKillMsg::Cancel)
            .on_key(|ev| Some(ForceKillMsg::Key(ev)))
            .child(backdrop),
    )
}

struct ActionSlotProps {
    key: &'static str,
    label: &'static str,
    selected: bool,
    active: bool,
    bg: Color,
    fg: Color,
    accent: Color,
    hover: ForceKillHover,
    on_click: ForceKillMsg,
}

fn build_action_slot(props: ActionSlotProps, fonts: &ThemeFonts) -> Element<ForceKillMsg> {
    stack()
        .key(props.key)
        .size((px(BTN_W), px(BAR_HEIGHT)))
        .fill(props.bg)
        .cursor(CursorShape::Pointer)
        .on_hover(ForceKillMsg::Hover(props.hover))
        .on_leave(ForceKillMsg::Leave(props.hover))
        .on_click(props.on_click)
        .child(
            text(props.label)
                .font(if props.active {
                    fonts.ui_semibold.clone()
                } else {
                    fonts.ui.clone()
                })
                .font_size(px(11.5))
                .line_height(1.2)
                .color(props.fg)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .when(props.selected, |s| {
            s.border_sides(BorderSides::per_side(
                Border::NONE,
                Border::NONE,
                Border::new(px(1.5), props.accent),
                Border::NONE,
            ))
        })
        .into()
}
