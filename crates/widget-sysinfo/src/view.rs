//! Two-line system metadata pill attached to the right of the launcher logo (`Text A` / divider / `Text B`).

use sina_core::types::BarHoverTarget;
use sina_core::widget::HostEnv;
use sina_ui::reel::{ReelAlign, ReelDirection, ReelSlotSpec, build_reel_slot};
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::BAR_HEIGHT;
use waywi::prelude::*;

use crate::SysInfoMsg;
use crate::state::SysInfoState;

const ROW_HEIGHT: f32 = 11.0;
const CHAR_WIDTH_PX: f32 = 5.0;
const MAX_CHARS: usize = 14;
const INNER_PAD_H: f32 = 2.0;

pub(crate) fn build_sysinfo(state: &SysInfoState, env: &HostEnv<'_>) -> Element<SysInfoMsg> {
    let palette = env.palette;
    let bg = if env.is_hovered(BarHoverTarget::SysInfo) {
        palette.surface0
    } else {
        palette.mantle
    };

    let text_a_accents = [palette.accent, palette.blue, palette.green, palette.red];

    let items_a = state.text_a_items();
    let items_b = state.text_b_items(env.snapshots.cpu.as_ref(), env.snapshots.memory.as_ref());

    let max_chars = items_a
        .iter()
        .chain(items_b.iter())
        .map(|s| s.chars().count().min(MAX_CHARS))
        .max()
        .unwrap_or(6);
    let text_w = ((max_chars as f32) * CHAR_WIDTH_PX + 2.0).clamp(36.0, 74.0);
    let body_w = text_w + INNER_PAD_H * 2.0;
    let divider_w = (text_w - 10.0).max(16.0);

    let line_a = build_reel_slot(
        &ReelSlotSpec {
            key: "sysinfo-text-a",
            width: text_w,
            height: ROW_HEIGHT,
            font: env.fonts.ui_semibold.clone(),
            font_size: 8.0,
            color: palette.subtext1,
            first_char_palette: Some(&text_a_accents),
            max_chars: MAX_CHARS,
            align: ReelAlign::Center,
            direction: ReelDirection::SlideUp,
        },
        &items_a,
        &state.reel_a,
    );
    let divider = container()
        .size((px(divider_w), px(1.0)))
        .fill(palette.surface1);
    let line_b = build_reel_slot(
        &ReelSlotSpec {
            key: "sysinfo-text-b",
            width: text_w,
            height: ROW_HEIGHT,
            font: env.fonts.ui.clone(),
            font_size: 8.0,
            color: palette.subtext0,
            first_char_palette: None,
            max_chars: MAX_CHARS,
            align: ReelAlign::Center,
            direction: ReelDirection::SlideUp,
        },
        &items_b,
        &state.reel_b,
    );

    let body = column()
        .key("mod-sysinfo-body")
        .size((px(body_w), px(BAR_HEIGHT)))
        .fill(bg)
        .align(Align::Center)
        .justify(Justify::Center)
        .child(line_a)
        .child(divider)
        .child(line_b);

    row()
        .key("mod-sysinfo")
        .size((Length::Auto, px(BAR_HEIGHT)))
        .align(Align::Center)
        .on_hover(SysInfoMsg::Hover)
        .on_leave(SysInfoMsg::Leave)
        .on_pointer_move(|ev| {
            let left = (ev.position.x.get() - ev.local_position.x.get()).max(8.0);
            Some(SysInfoMsg::HoverAnchorX(left))
        })
        .child(separator("sep-l-1", SepShape::ArrowR, palette.crust, bg))
        .child(body)
        .child(separator(
            "sep-l-sys-r",
            SepShape::ArrowR,
            bg,
            Color::TRANSPARENT,
        ))
        .into()
}
