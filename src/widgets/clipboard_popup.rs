//! Minimalist floating Clipboard History + Caffeine toggle popup (`Layer::Overlay`).

use waywi::prelude::*;

use crate::app::clipboard::{ClipboardEntry, ClipboardEntryKind, ClipboardPrivacyMode};
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BAR_HEIGHT, BLUE, CRUST, GREEN, MANTLE, MAUVE, NOTIF_CENTER_TOP_MARGIN, OVERLAY0, PEACH, RED,
    SUBTEXT0, SUBTEXT1, SURFACE0, SURFACE1, TEAL, TEXT, font_ui, font_ui_semibold,
};

const POPUP_WIDTH: f32 = 342.0;
const HEADER_HEIGHT: f32 = 34.0;
const PRIVACY_BANNER_HEIGHT: f32 = 22.0;
const CARD_HEIGHT: f32 = 42.0;
const CARD_GAP: f32 = 4.0;
const LIST_PAD: f32 = 6.0;
const MAX_VISIBLE_CARDS: usize = 7;

pub fn build_clipboard_popup_surface(state: &State) -> LayerSurface<Msg> {
    let ease = state.clipboard.popup_progress();
    let max_visible = state.layout().clipboard_max_cards.min(MAX_VISIBLE_CARDS);
    let total = state.clipboard.entries.len();
    let max_start = total.saturating_sub(max_visible);
    let start = state.clipboard.scroll_index.min(max_start);
    let end = (start + max_visible).min(total);
    let visible = &state.clipboard.entries[start..end];

    let body_h = if visible.is_empty() {
        56.0
    } else {
        let n = visible.len() as f32;
        LIST_PAD * 2.0 + n * CARD_HEIGHT + (n - 1.0).max(0.0) * CARD_GAP
    };
    let show_privacy_banner = state.clipboard.incognito
        || state.clipboard.privacy_mode != ClipboardPrivacyMode::Masked
        || state.clipboard.blocked_sensitive_count > 0;
    let banner_h = if show_privacy_banner {
        PRIVACY_BANNER_HEIGHT + 1.0
    } else {
        0.0
    };
    let full_h = HEADER_HEIGHT + 1.0 + banner_h + body_h;
    let animated_h = (full_h * ease).max(1.0);
    let animated_y = (BAR_HEIGHT - 8.0).lerp(&NOTIF_CENTER_TOP_MARGIN, ease);

    let fallback_left = (state.bar_width - POPUP_WIDTH - 360.0).max(8.0);
    let left_x = if state.clipboard.popup_left_x > 0.0 {
        state.clipboard.popup_left_x
    } else {
        fallback_left
    }
    .clamp(8.0, (state.bar_width - POPUP_WIDTH - 8.0).max(8.0));

    let list_body = column()
        .size((Length::Fill, px(body_h)))
        .gap(px(CARD_GAP))
        .padding(px(LIST_PAD))
        .on_scroll(|sc| Some(Msg::ClipboardPopupScroll(sc)))
        .apply(|body| {
            if visible.is_empty() {
                body.child(
                    row()
                        .size((Length::Fill, px(44.0)))
                        .padding((px(0.0), px(10.0)))
                        .align(Align::Center)
                        .child(
                            text("Clipboard is empty")
                                .font(font_ui())
                                .font_size(px(11.0))
                                .color(OVERLAY0),
                        ),
                )
            } else {
                body.children(visible.iter().map(|entry| build_entry_card(state, entry)))
            }
        });

    let card_inner = column()
        .size((px(POPUP_WIDTH), px(full_h)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .child(build_header(state))
        .child(container().size((Length::Fill, px(1.0))).fill(SURFACE1))
        .child_if(show_privacy_banner, || {
            let (banner_icon, banner_text, banner_col) = if state.clipboard.incognito
                || state.clipboard.privacy_mode == ClipboardPrivacyMode::Paused
            {
                (
                    "\u{f023}",
                    String::from("Private mode: clipboard recording paused"),
                    MAUVE,
                )
            } else if state.clipboard.privacy_mode == ClipboardPrivacyMode::NoSecrets {
                (
                    "\u{f132}",
                    String::from("No Secrets: credentials not saved in RAM"),
                    TEAL,
                )
            } else {
                let n = state.clipboard.blocked_sensitive_count;
                let suffix = if n == 1 { "copy" } else { "copies" };
                (
                    "\u{f132}",
                    format!("Privacy shield: {n} password-manager {suffix} skipped"),
                    TEAL,
                )
            };
            row()
                .key("clipboard-privacy-banner")
                .size((Length::Fill, px(PRIVACY_BANNER_HEIGHT + 1.0)))
                .fill(MANTLE)
                .border_sides(BorderSides::per_side(
                    Border::NONE,
                    Border::new(px(1.0), SURFACE1),
                    Border::new(px(1.0), SURFACE0),
                    Border::new(px(1.0), SURFACE1),
                ))
                .padding((px(0.0), px(10.0)))
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text(banner_icon)
                        .font(font_ui())
                        .font_size(px(9.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(banner_col),
                )
                .child(
                    text(banner_text)
                        .font(font_ui_semibold())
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
        .clip(true)
        .on_pointer_down(|_| None)
        .child(card_inner);

    let backdrop = stack()
        .key("clipboard-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseClipboardPopup))
        .child(animated_box);

    LayerSurface::floating("bar-clipboard-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::OnDemand)
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseClipboardPopup)
        .on_key(|ev| (ev.key == Key::Escape).then_some(Msg::CloseClipboardPopup))
        .child(backdrop)
}

fn build_header(state: &State) -> Element<Msg> {
    let count = state.clipboard.entries.len();
    let priv_on = state.clipboard.incognito;
    let priv_hov = state.hovered == HoverTarget::ClipboardIncognitoToggle;
    let clear_hov = state.hovered == HoverTarget::ClipboardClear;

    let priv_btn = row()
        .key("clipboard-private-btn")
        .size((Length::Auto, px(22.0)))
        .fill(if priv_on {
            SURFACE1
        } else if priv_hov {
            SURFACE0
        } else {
            MANTLE
        })
        .border(px(1.0), if priv_on || priv_hov { MAUVE } else { SURFACE1 })
        .padding((px(0.0), px(6.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::ClipboardIncognitoToggle))
        .on_leave(Msg::Leave(HoverTarget::ClipboardIncognitoToggle))
        .on_click(Msg::ClipboardToggleIncognito)
        .child(
            text(if priv_on { "\u{f023}" } else { "\u{f132}" })
                .font(font_ui())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if priv_on || priv_hov { MAUVE } else { SUBTEXT1 }),
        )
        .child(
            text("Private")
                .font(font_ui_semibold())
                .font_size(px(9.0))
                .color(if priv_on || priv_hov { MAUVE } else { SUBTEXT1 }),
        );

    let clear_btn = row()
        .key("clipboard-clear-btn")
        .size((Length::Auto, px(22.0)))
        .fill(if clear_hov { SURFACE0 } else { MANTLE })
        .border(px(1.0), if clear_hov { RED } else { SURFACE1 })
        .padding((px(0.0), px(7.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::ClipboardClear))
        .on_leave(Msg::Leave(HoverTarget::ClipboardClear))
        .on_click(Msg::ClipboardClearUnpinned)
        .child(
            text("Clear")
                .font(font_ui_semibold())
                .font_size(px(9.5))
                .color(if clear_hov { RED } else { SUBTEXT1 }),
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
                        .font(font_ui())
                        .font_size(px(11.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(MAUVE),
                )
                .child(
                    text(format!("Clipboard ({count})"))
                        .font(font_ui_semibold())
                        .font_size(px(11.0))
                        .color(MAUVE),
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

fn build_entry_card(state: &State, entry: &ClipboardEntry) -> Element<Msg> {
    let id = entry.id;
    let is_sensitive = entry.is_sensitive();
    let is_masked = entry.is_masked();
    let is_auth_pending = state
        .clipboard
        .pending_auth
        .as_ref()
        .is_some_and(|p| p.id == id);
    let can_open = entry.can_open();
    let hovered = state.hovered == HoverTarget::ClipboardItem(id)
        || state.hovered == HoverTarget::ClipboardOpen(id)
        || state.hovered == HoverTarget::ClipboardReveal(id)
        || state.hovered == HoverTarget::ClipboardPin(id)
        || state.hovered == HoverTarget::ClipboardDelete(id);
    let open_hov = state.hovered == HoverTarget::ClipboardOpen(id);
    let rev_hov = state.hovered == HoverTarget::ClipboardReveal(id);
    let pin_hov = state.hovered == HoverTarget::ClipboardPin(id);
    let del_hov = state.hovered == HoverTarget::ClipboardDelete(id);

    let bg = if hovered { SURFACE0 } else { MANTLE };
    let border = if is_auth_pending {
        MAUVE
    } else if entry.pinned {
        PEACH
    } else if is_sensitive && !is_masked {
        GREEN
    } else if hovered {
        MAUVE
    } else if is_sensitive {
        PEACH.with_opacity(0.65)
    } else {
        SURFACE1
    };

    let lead: Element<Msg> = match &entry.kind {
        ClipboardEntryKind::Image {
            thumb: Some(asset), ..
        } => stack()
            .size((px(36.0), px(28.0)))
            .fill(CRUST)
            .border(px(1.0), SURFACE1)
            .child(
                image(*asset)
                    .position(Position::absolute(px(1.0), px(1.0)))
                    .size((px(34.0), px(26.0)))
                    .fit(ImageFit::Contain),
            )
            .into(),
        ClipboardEntryKind::Image { thumb: None, .. } => stack()
            .size((px(36.0), px(28.0)))
            .fill(CRUST)
            .border(px(1.0), SURFACE1)
            .child(
                text("\u{f03e}")
                    .font(font_ui())
                    .font_size(px(12.0))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(SUBTEXT0)
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
            .into(),
        ClipboardEntryKind::Text {
            sensitive_reason: Some(_),
            revealed,
            ..
        } => text(if *revealed { "\u{f09c}" } else { "\u{f023}" })
            .font(font_ui())
            .font_size(px(11.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if *revealed { GREEN } else { PEACH })
            .into(),
        ClipboardEntryKind::Text {
            hex_color: Some(col),
            ..
        } => container()
            .size((px(20.0), px(20.0)))
            .fill(*col)
            .border(px(1.0), SURFACE1)
            .into(),
        ClipboardEntryKind::Text {
            hex_color: None, ..
        } => text("\u{f15c}")
            .font(font_ui())
            .font_size(px(11.0))
            .bounds_mode(TextBoundsMode::Optical)
            .color(if hovered { MAUVE } else { OVERLAY0 })
            .into(),
    };

    let preview = entry.preview_line();

    let pin_btn = action_icon_btn(
        ("clip-pin", id),
        "\u{f08d}",
        pin_hov,
        entry.pinned || pin_hov,
        PEACH,
        OVERLAY0,
        HoverTarget::ClipboardPin(id),
        Msg::ClipboardPinEntry(id),
    );
    let del_btn = action_icon_btn(
        ("clip-del", id),
        "\u{f1f8}",
        del_hov,
        del_hov,
        RED,
        OVERLAY0,
        HoverTarget::ClipboardDelete(id),
        Msg::ClipboardDeleteEntry(id),
    );

    let right_actions = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .apply(|r| {
            if is_sensitive {
                let rev_accent = if is_auth_pending {
                    MAUVE
                } else if is_masked {
                    PEACH
                } else {
                    GREEN
                };
                r.child(action_icon_btn(
                    ("clip-reveal", id),
                    if is_masked { "\u{f06e}" } else { "\u{f070}" },
                    rev_hov,
                    rev_hov || !is_masked || is_auth_pending,
                    rev_accent,
                    PEACH,
                    HoverTarget::ClipboardReveal(id),
                    Msg::ClipboardRequestReveal(id),
                ))
            } else if can_open {
                r.child(action_icon_btn(
                    ("clip-open", id),
                    "\u{f08e}",
                    open_hov,
                    open_hov,
                    BLUE,
                    SUBTEXT1,
                    HoverTarget::ClipboardOpen(id),
                    Msg::ClipboardOpenEntry(id),
                ))
            } else {
                r
            }
        })
        .child(pin_btn)
        .child(del_btn);

    let text_el = text(preview)
        .font(font_ui())
        .font_size(px(10.5))
        .color(if is_masked {
            PEACH
        } else if hovered {
            TEXT
        } else {
            SUBTEXT1
        })
        .ellipsis()
        .max_lines(1)
        .flex(1.0);

    row()
        .key(("clip-card", id))
        .size((Length::Fill, px(CARD_HEIGHT)))
        .fill(bg)
        .border(px(1.0), border)
        .padding((px(0.0), px(8.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::ClipboardItem(id)))
        .on_leave(Msg::Leave(HoverTarget::ClipboardItem(id)))
        .on_click(Msg::ClipboardCopyEntry(id))
        .on_scroll(|sc| Some(Msg::ClipboardPopupScroll(sc)))
        .child(lead)
        .child(text_el)
        .child(right_actions)
        .into()
}

#[allow(clippy::too_many_arguments)]
fn action_icon_btn(
    key: (&'static str, u64),
    glyph: &'static str,
    hovered: bool,
    highlighted: bool,
    accent: Color,
    idle_fg: Color,
    hover_target: HoverTarget,
    on_click: Msg,
) -> Element<Msg> {
    stack()
        .key(key)
        .size((px(22.0), px(22.0)))
        .fill(if hovered { SURFACE1 } else { CRUST })
        .border(px(1.0), if highlighted { accent } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(hover_target))
        .on_leave(Msg::Leave(hover_target))
        .on_click(on_click)
        .child(
            text(glyph)
                .font(font_ui())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if highlighted { accent } else { idle_fg })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}
