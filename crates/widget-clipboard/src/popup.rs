//! Minimalist floating Clipboard History popup (`Layer::Overlay`).

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::scrollbar::build_scrollbar_thumb;
use sina_ui::theme::{BAR_HEIGHT, NOTIF_CENTER_TOP_MARGIN};
use waywi::prelude::*;

use crate::state::{ClipboardEntry, ClipboardEntryKind, ClipboardPrivacyMode, ClipboardState};
use crate::{ClipboardMsg, ClipboardPopupHover};

const POPUP_WIDTH: f32 = 342.0;
const HEADER_HEIGHT: f32 = 34.0;
const PRIVACY_BANNER_HEIGHT: f32 = 22.0;
const CARD_HEIGHT: f32 = 42.0;
const IMAGE_CARD_HEIGHT: f32 = 48.0;
const CARD_GAP: f32 = 4.0;
const LIST_PAD: f32 = 6.0;
const MAX_VISIBLE_CARDS: usize = 7;
pub(crate) const SCROLL_STEP_PX: f32 = CARD_HEIGHT + CARD_GAP;

#[must_use]
const fn entry_card_height(entry: &ClipboardEntry) -> f32 {
    match entry.kind {
        ClipboardEntryKind::Image { .. } => IMAGE_CARD_HEIGHT,
        ClipboardEntryKind::Text { .. } => CARD_HEIGHT,
    }
}

#[must_use]
fn build_virtual_list(entries: &[ClipboardEntry]) -> VirtualListState {
    let last = entries.len().saturating_sub(1);
    VirtualListState::from_extents(
        entries.iter().enumerate().map(|(idx, e)| {
            let gap = if idx < last { CARD_GAP } else { 0.0 };
            px(entry_card_height(e) + gap)
        }),
        px(CARD_HEIGHT + CARD_GAP),
    )
}

#[must_use]
fn max_list_view_height(max_visible_cards: usize) -> f32 {
    let max_visible = max_visible_cards.clamp(1, MAX_VISIBLE_CARDS);
    (max_visible as f32) * CARD_HEIGHT + (max_visible.saturating_sub(1) as f32) * CARD_GAP
}

/// Maximum valid vertical scroll offset (`px`) for the clipboard popup viewport.
#[must_use]
pub(crate) fn max_clipboard_scroll_y(entries: &[ClipboardEntry], max_visible_cards: usize) -> f32 {
    if entries.is_empty() {
        return 0.0;
    }
    let vlist = build_virtual_list(entries);
    let max_view_h = max_list_view_height(max_visible_cards);
    (vlist.total_extent().get() - max_view_h).max(0.0)
}

struct ActionIconBtnSpec {
    key: (&'static str, u64),
    glyph: &'static str,
    highlighted: bool,
    accent: Color,
    idle_fg: Color,
    target: ClipboardPopupHover,
    on_click: ClipboardMsg,
}

pub(crate) fn build_clipboard_popup_surface(
    state: &ClipboardState,
    hover: ClipboardPopupHover,
    env: &HostEnv<'_>,
) -> LayerSurface<ClipboardMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let bar_width = env.viewport.bar_width;
    let ease = state.popup_progress();
    let max_visible = env
        .viewport
        .layout
        .clipboard_max_cards
        .clamp(1, MAX_VISIBLE_CARDS);
    let max_view_h = max_list_view_height(max_visible);
    let total = state.entries.len();

    let (view_h, content_h, scroll_y, visible_items): (f32, f32, f32, Vec<(usize, f32)>) =
        if total == 0 {
            (44.0, 44.0, 0.0, Vec::new())
        } else {
            let vlist = build_virtual_list(&state.entries);
            let total_h = vlist.total_extent().get();
            let vh = total_h.min(max_view_h).max(CARD_HEIGHT);
            let max_scroll = (total_h - vh).max(0.0);
            let sy = state.scroll_y.clamp(0.0, max_scroll);
            let mut scroll = ScrollState::new(px(vh), vlist.total_extent());
            scroll.set_offset(px(sy));
            let range = vlist.visible_range(&scroll, 1);
            let items = (range.start..range.end.min(total))
                .map(|idx| {
                    let y = vlist.item_offset(idx).map_or(0.0, LogicalPx::get) - sy;
                    (idx, y.round())
                })
                .collect();
            (vh, total_h, sy, items)
        };
    let has_scrollbar = content_h > view_h + 0.5;
    let body_h = LIST_PAD * 2.0 + view_h;
    let inner_card_w =
        (POPUP_WIDTH - 2.0 - LIST_PAD * 2.0 - if has_scrollbar { 6.0 } else { 0.0 }).max(120.0);

    let show_privacy_banner = state.incognito
        || state.privacy_mode != ClipboardPrivacyMode::Masked
        || state.blocked_sensitive_count > 0;
    let banner_h = if show_privacy_banner {
        PRIVACY_BANNER_HEIGHT + 1.0
    } else {
        0.0
    };
    let full_h = HEADER_HEIGHT + 1.0 + banner_h + body_h;
    let animated_h = (full_h * (0.28 + 0.72 * ease)).max(1.0);
    let animated_y = (BAR_HEIGHT - 6.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);

    let fallback_left = (bar_width - POPUP_WIDTH - 360.0).max(8.0);
    let left_x = if state.popup_left_x > 0.0 {
        state.popup_left_x
    } else {
        fallback_left
    }
    .clamp(8.0, (bar_width - POPUP_WIDTH - 8.0).max(8.0));

    let list_body = stack()
        .key("clipboard-list-body")
        .size((Length::Fill, px(body_h)))
        .on_scroll(|sc| Some(ClipboardMsg::PopupScroll(sc)))
        .child(
            stack()
                .key("clipboard-list-viewport")
                .position(Position::absolute(px(LIST_PAD), px(LIST_PAD)))
                .size((px(inner_card_w), px(view_h)))
                .clip(true)
                .apply(|viewport| {
                    if visible_items.is_empty() {
                        viewport.child(
                            row()
                                .size((px(inner_card_w), px(44.0)))
                                .padding((px(0.0), px(10.0)))
                                .align(Align::Center)
                                .child(
                                    text("Clipboard is empty")
                                        .font(fonts.ui.clone())
                                        .font_size(px(11.0))
                                        .color(pal.overlay0),
                                ),
                        )
                    } else {
                        viewport.children(visible_items.into_iter().map(|(idx, y)| {
                            build_entry_card(
                                state,
                                &state.entries[idx],
                                hover,
                                pal,
                                fonts,
                                inner_card_w,
                                y,
                            )
                        }))
                    }
                }),
        )
        .child_if(has_scrollbar, || {
            build_scrollbar_thumb(
                pal,
                POPUP_WIDTH - 2.0 - 5.0,
                LIST_PAD,
                view_h,
                content_h,
                scroll_y,
            )
        });

    let radii = env.radii();
    let scale_val = 0.975 + 0.025 * ease;
    let card_inner = column()
        .size((px(POPUP_WIDTH), px(full_h)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .clip(radii.is_rounded())
        .child(build_header(state, hover, pal, fonts))
        .child(container().size((Length::Fill, px(1.0))).fill(pal.surface1))
        .child_if(show_privacy_banner, || {
            let (banner_icon, banner_text, banner_col) =
                if state.incognito || state.privacy_mode == ClipboardPrivacyMode::Paused {
                    (
                        "\u{f023}",
                        String::from("Private mode: clipboard recording paused"),
                        pal.accent,
                    )
                } else if state.privacy_mode == ClipboardPrivacyMode::NoSecrets {
                    (
                        "\u{f132}",
                        String::from("No Secrets: credentials not saved in RAM"),
                        pal.teal,
                    )
                } else {
                    let n = state.blocked_sensitive_count;
                    let suffix = if n == 1 { "copy" } else { "copies" };
                    (
                        "\u{f132}",
                        format!("Privacy shield: {n} password-manager {suffix} skipped"),
                        pal.teal,
                    )
                };
            row()
                .key("clipboard-privacy-banner")
                .size((Length::Fill, px(PRIVACY_BANNER_HEIGHT + 1.0)))
                .fill(pal.mantle)
                .border_sides(BorderSides::per_side(
                    Border::NONE,
                    Border::new(px(1.0), pal.surface1),
                    Border::new(px(1.0), pal.surface0),
                    Border::new(px(1.0), pal.surface1),
                ))
                .padding((px(0.0), px(10.0)))
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text(banner_icon)
                        .font(fonts.ui.clone())
                        .font_size(px(9.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(banner_col),
                )
                .child(
                    text(banner_text)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.0))
                        .color(banner_col)
                        .ellipsis()
                        .max_lines(1)
                        .flex(1.0),
                )
        })
        .child(list_body);

    let animated_box = stack()
        .key("clipboard-popup-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(POPUP_WIDTH), px(animated_h)))
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .opacity(ease)
        .transform(Transform::identity().scale(scale_val).pivot(0.5, 0.0))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(card_inner);

    let backdrop = stack()
        .key("clipboard-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(ClipboardMsg::ClosePopup))
        .child(animated_box);

    LayerSurface::floating("bar-clipboard-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(ClipboardMsg::ClosePopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(ClipboardMsg::ClosePopup))
        .child(backdrop)
}

fn build_header(
    state: &ClipboardState,
    hover: ClipboardPopupHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ClipboardMsg> {
    let priv_on = state.incognito;
    let priv_hov = hover == ClipboardPopupHover::IncognitoToggle;
    let clear_hov = hover == ClipboardPopupHover::Clear;

    let priv_btn = row()
        .key("clipboard-private-btn")
        .size((Length::Auto, px(22.0)))
        .fill(if priv_on {
            pal.surface1
        } else if priv_hov {
            pal.surface0
        } else {
            pal.mantle
        })
        .border(
            px(1.0),
            if priv_on || priv_hov {
                pal.accent
            } else {
                pal.surface1
            },
        )
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(6.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(ClipboardMsg::PopupHover(
            ClipboardPopupHover::IncognitoToggle,
        ))
        .on_leave(ClipboardMsg::PopupLeave(
            ClipboardPopupHover::IncognitoToggle,
        ))
        .on_click(ClipboardMsg::ToggleIncognito)
        .child(
            text(if priv_on { "\u{f023}" } else { "\u{f132}" })
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if priv_on || priv_hov {
                    pal.accent
                } else {
                    pal.subtext1
                }),
        )
        .child(
            text("Private")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.0))
                .color(if priv_on || priv_hov {
                    pal.accent
                } else {
                    pal.subtext1
                }),
        );

    let clear_btn = row()
        .key("clipboard-clear-btn")
        .size((Length::Auto, px(22.0)))
        .fill(if clear_hov { pal.surface0 } else { pal.mantle })
        .border(px(1.0), if clear_hov { pal.red } else { pal.surface1 })
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(7.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(ClipboardMsg::PopupHover(ClipboardPopupHover::Clear))
        .on_leave(ClipboardMsg::PopupLeave(ClipboardPopupHover::Clear))
        .on_click(ClipboardMsg::ClearUnpinned)
        .child(
            text("Clear")
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(if clear_hov { pal.red } else { pal.subtext1 }),
        );

    row()
        .size((Length::Fill, px(HEADER_HEIGHT)))
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            row()
                .size(Size::auto())
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text("\u{f0ea}")
                        .font(fonts.ui.clone())
                        .font_size(px(11.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(pal.accent),
                )
                .child(
                    text("Clipboard")
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(11.0))
                        .color(pal.accent),
                ),
        )
        .child(
            row()
                .size(Size::auto())
                .gap(px(5.0))
                .align(Align::Center)
                .child(priv_btn)
                .child(clear_btn),
        )
        .into()
}

fn build_entry_card(
    state: &ClipboardState,
    entry: &ClipboardEntry,
    hover: ClipboardPopupHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
    card_w: f32,
    y: f32,
) -> Element<ClipboardMsg> {
    let id = entry.id;
    let is_sensitive = entry.is_sensitive();
    let is_masked = entry.is_masked();
    let is_auth_pending = state.pending_auth.as_ref().is_some_and(|p| p.id == id);
    let can_open = entry.can_open();
    let hovered = hover == ClipboardPopupHover::Item(id)
        || hover == ClipboardPopupHover::Open(id)
        || hover == ClipboardPopupHover::Reveal(id)
        || hover == ClipboardPopupHover::Pin(id)
        || hover == ClipboardPopupHover::Delete(id);
    let open_hov = hover == ClipboardPopupHover::Open(id);
    let rev_hov = hover == ClipboardPopupHover::Reveal(id);
    let pin_hov = hover == ClipboardPopupHover::Pin(id);
    let del_hov = hover == ClipboardPopupHover::Delete(id);

    let bg = if hovered { pal.surface0 } else { pal.mantle };
    let border = if is_auth_pending {
        pal.accent
    } else if entry.pinned {
        pal.peach
    } else if is_sensitive && !is_masked {
        pal.green
    } else if hovered {
        pal.accent
    } else if is_sensitive {
        pal.peach.with_opacity(0.65)
    } else {
        pal.surface1
    };

    let lead: Element<ClipboardMsg> = match &entry.kind {
        ClipboardEntryKind::Image {
            thumb: Some(asset), ..
        } => stack()
            .size((px(36.0), px(28.0)))
            .fill(pal.crust)
            .border(px(1.0), pal.surface1)
            .corner_radius(px(sina_core::palette::current_edge_radii().chip))
            .clip(sina_core::palette::current_edge_radii().is_rounded())
            .child(
                image(*asset)
                    .position(Position::absolute(px(1.0), px(1.0)))
                    .size((px(34.0), px(26.0)))
                    .fit(ImageFit::Contain),
            )
            .into(),
        ClipboardEntryKind::Image { thumb: None, .. } => stack()
            .size((px(36.0), px(28.0)))
            .fill(pal.crust)
            .border(px(1.0), pal.surface1)
            .corner_radius(px(sina_core::palette::current_edge_radii().chip))
            .child(
                text("\u{f03e}")
                    .font(fonts.ui.clone())
                    .font_size(px(12.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(pal.subtext0)
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
            .into(),
        ClipboardEntryKind::Text {
            sensitive_reason: Some(_),
            revealed,
            ..
        } => text(if *revealed { "\u{f09c}" } else { "\u{f023}" })
            .font(fonts.ui.clone())
            .font_size(px(11.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if *revealed { pal.green } else { pal.peach })
            .into(),
        ClipboardEntryKind::Text {
            hex_color: Some(col),
            ..
        } => container()
            .size((px(20.0), px(20.0)))
            .fill(*col)
            .border(px(1.0), pal.surface1)
            .corner_radius(px(sina_core::palette::current_edge_radii().chip))
            .into(),
        ClipboardEntryKind::Text {
            hex_color: None, ..
        } => text("\u{f15c}")
            .font(fonts.ui.clone())
            .font_size(px(11.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if hovered { pal.accent } else { pal.overlay0 })
            .into(),
    };

    let preview = entry.preview_line();

    let pin_btn = action_icon_btn(
        &ActionIconBtnSpec {
            key: ("clip-pin", id),
            glyph: "\u{f08d}",
            highlighted: entry.pinned || pin_hov,
            accent: pal.peach,
            idle_fg: pal.overlay0,
            target: ClipboardPopupHover::Pin(id),
            on_click: ClipboardMsg::PinEntry(id),
        },
        hover,
        pal,
        fonts,
    );
    let del_btn = action_icon_btn(
        &ActionIconBtnSpec {
            key: ("clip-del", id),
            glyph: "\u{f1f8}",
            highlighted: del_hov,
            accent: pal.red,
            idle_fg: pal.overlay0,
            target: ClipboardPopupHover::Delete(id),
            on_click: ClipboardMsg::DeleteEntry(id),
        },
        hover,
        pal,
        fonts,
    );

    let right_actions = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .apply(|r| {
            if is_sensitive {
                let rev_accent = if is_auth_pending {
                    pal.accent
                } else if is_masked {
                    pal.peach
                } else {
                    pal.green
                };
                r.child(action_icon_btn(
                    &ActionIconBtnSpec {
                        key: ("clip-reveal", id),
                        glyph: if is_masked { "\u{f06e}" } else { "\u{f070}" },
                        highlighted: rev_hov || !is_masked || is_auth_pending,
                        accent: rev_accent,
                        idle_fg: pal.peach,
                        target: ClipboardPopupHover::Reveal(id),
                        on_click: ClipboardMsg::RequestReveal(id),
                    },
                    hover,
                    pal,
                    fonts,
                ))
            } else if can_open {
                r.child(action_icon_btn(
                    &ActionIconBtnSpec {
                        key: ("clip-open", id),
                        glyph: "\u{f08e}",
                        highlighted: open_hov,
                        accent: pal.blue,
                        idle_fg: pal.subtext1,
                        target: ClipboardPopupHover::Open(id),
                        on_click: ClipboardMsg::OpenEntry(id),
                    },
                    hover,
                    pal,
                    fonts,
                ))
            } else {
                r
            }
        })
        .child(pin_btn)
        .child(del_btn);

    let text_el = text(preview)
        .font(fonts.ui.clone())
        .font_size(px(10.5))
        .color(if is_masked {
            pal.peach
        } else if hovered {
            pal.text
        } else {
            pal.subtext1
        })
        .ellipsis()
        .max_lines(1)
        .flex(1.0);

    let card_h = entry_card_height(entry);
    row()
        .key(("clip-card", id))
        .position(Position::absolute(px(0.0), px(y)))
        .size((px(card_w), px(card_h)))
        .fill(bg)
        .border(px(1.0), border)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(8.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(ClipboardMsg::PopupHover(ClipboardPopupHover::Item(id)))
        .on_leave(ClipboardMsg::PopupLeave(ClipboardPopupHover::Item(id)))
        .on_click(ClipboardMsg::CopyEntry(id))
        .on_scroll(|sc| Some(ClipboardMsg::PopupScroll(sc)))
        .child(lead)
        .child(text_el)
        .child(right_actions)
        .into()
}

fn action_icon_btn(
    spec: &ActionIconBtnSpec,
    hover: ClipboardPopupHover,
    pal: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<ClipboardMsg> {
    let hovered = hover == spec.target;
    stack()
        .key(spec.key)
        .size((px(22.0), px(22.0)))
        .fill(if hovered { pal.surface1 } else { pal.crust })
        .border(
            px(1.0),
            if spec.highlighted {
                spec.accent
            } else {
                pal.surface1
            },
        )
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .cursor(CursorShape::Pointer)
        .on_hover(ClipboardMsg::PopupHover(spec.target))
        .on_leave(ClipboardMsg::PopupLeave(spec.target))
        .on_click(spec.on_click.clone())
        .on_scroll(|sc| Some(ClipboardMsg::PopupScroll(sc)))
        .child(
            text(spec.glyph)
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if spec.highlighted {
                    spec.accent
                } else {
                    spec.idle_fg
                })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}
