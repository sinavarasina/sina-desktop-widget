//! Clipped pause-and-slide rotating text slot primitive backed by `ReelState`.

use waywi::prelude::*;

use crate::app::reel::ReelState;
use crate::app::state::Msg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReelAlign {
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReelDirection {
    SlideUp,
    SlideLeft,
}

/// Renders a single clipped line that holds on the active item and smoothly slides to the next
/// item (upward or right-to-left) whenever `reel.is_animating()` is true.
#[allow(clippy::too_many_arguments)]
pub fn build_reel_slot(
    key: &'static str,
    width: f32,
    height: f32,
    items: &[String],
    reel: &ReelState,
    font: Font,
    font_size: f32,
    color: Color,
    max_chars: usize,
    align: ReelAlign,
    direction: ReelDirection,
) -> Element<Msg> {
    build_reel_slot_accented(
        key,
        width,
        height,
        items,
        reel,
        font,
        font_size,
        color,
        None,
        max_chars,
        align,
        direction,
    )
}

/// Like [`build_reel_slot`], optionally coloring the first character of each item with a rotating
/// palette indexed by item position (e.g. `G`entoo, `H`ypr, `v`arasina).
#[allow(clippy::too_many_arguments)]
pub fn build_reel_slot_accented(
    key: &'static str,
    width: f32,
    height: f32,
    items: &[String],
    reel: &ReelState,
    font: Font,
    font_size: f32,
    color: Color,
    first_char_palette: Option<&[Color]>,
    max_chars: usize,
    align: ReelAlign,
    direction: ReelDirection,
) -> Element<Msg> {
    let slot = stack()
        .key(key)
        .size((px(width), px(height)))
        .clip(true);

    if items.is_empty() {
        return slot.into();
    }

    let (x_pct, anchor) = match align {
        ReelAlign::Center => (pct(50.0), ElementAnchor::Center),
        ReelAlign::Left => (pct(0.0), ElementAnchor::CenterLeft),
    };

    let idx = reel.index % items.len();
    let current = truncate_compact(&items[idx], max_chars);
    let cur_accent = first_char_palette
        .filter(|pal| !pal.is_empty())
        .map(|pal| pal[idx % pal.len()]);

    slot.apply(|slot| {
        if !reel.is_animating() || items.len() <= 1 {
            slot.child(build_reel_line(
                &current,
                font,
                font_size,
                color,
                cur_accent,
                1.0,
                Position::relative_to_parent(x_pct, pct(50.0)),
                anchor,
            ))
        } else {
            let next_idx = (idx + 1) % items.len();
            let next = truncate_compact(&items[next_idx], max_chars);
            let next_accent = first_char_palette
                .filter(|pal| !pal.is_empty())
                .map(|pal| pal[next_idx % pal.len()]);
            let ease = reel.progress();
            let (cur_dx, cur_dy, next_dx, next_dy) = match direction {
                ReelDirection::SlideUp => (0.0, -ease * height, 0.0, (1.0 - ease) * height),
                ReelDirection::SlideLeft => (-ease * width, 0.0, (1.0 - ease) * width, 0.0),
            };
            let cur_alpha = 1.0_f32.lerp(&0.45, ease).clamp(0.0, 1.0);
            let next_alpha = 0.45_f32.lerp(&1.0, ease).clamp(0.0, 1.0);

            slot.child(build_reel_line(
                &current,
                font.clone(),
                font_size,
                color,
                cur_accent,
                cur_alpha,
                Position::relative_to_parent(x_pct, pct(50.0)).with_offset(px(cur_dx), px(cur_dy)),
                anchor,
            ))
            .child(build_reel_line(
                &next,
                font,
                font_size,
                color,
                next_accent,
                next_alpha,
                Position::relative_to_parent(x_pct, pct(50.0))
                    .with_offset(px(next_dx), px(next_dy)),
                anchor,
            ))
        }
    })
    .into()
}

#[allow(clippy::too_many_arguments)]
fn build_reel_line(
    content: &str,
    font: Font,
    font_size: f32,
    color: Color,
    first_char_accent: Option<Color>,
    alpha: f32,
    position: Position,
    anchor: ElementAnchor,
) -> Element<Msg> {
    if let Some(accent) = first_char_accent {
        let mut chars = content.chars();
        if let Some(first) = chars.next() {
            let rest = chars.as_str();
            return row()
                .size(Size::auto())
                .align(Align::Center)
                .position(position)
                .anchor(anchor)
                .child(
                    text(first.to_string())
                        .font(font.clone())
                        .font_size(px(font_size))
                        .line_height(1.0)
                        .color(accent.with_opacity(alpha)),
                )
                .child_if(!rest.is_empty(), || {
                    text(rest.to_owned())
                        .font(font)
                        .font_size(px(font_size))
                        .line_height(1.0)
                        .color(color.with_opacity(alpha))
                })
                .into();
        }
    }

    text(content.to_owned())
        .font(font)
        .font_size(px(font_size))
        .line_height(1.0)
        .color(color.with_opacity(alpha))
        .position(position)
        .anchor(anchor)
        .into()
}

fn truncate_compact(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 2 {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('\u{2026}');
    out
}
