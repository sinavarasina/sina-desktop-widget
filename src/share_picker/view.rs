//! Minimalist, sharp `0px` Catppuccin Mocha UI for the Hyprland Share Picker.
//!
//! Renders primarily as a non-intrusive popup anchored beneath the bar's Privacy pill
//! (clicking outside hides without cancelling XDPH), and also supports standalone fallback mode.

use waywi::prelude::*;

use crate::app::msg::Msg;
use crate::app::state::State;
use crate::theme::{
    BLUE, CRUST, GREEN, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, RED, SUBTEXT0, SUBTEXT1,
    SURFACE0, SURFACE1, TEAL, TEXT, font_ui, font_ui_bold, font_ui_semibold,
};
use crate::widgets::popup_shell::{PopupShellSpec, build_popup_surface};
use crate::widgets::text::marquee_slice;

use super::preview::PreviewContent;
use super::state::{PickerHover, PickerMsg, PickerTab, SharePickerState};

pub const PICKER_CARD_W: f32 = 496.0;
pub const PICKER_CARD_H: f32 = 336.0;
const HEADER_H: f32 = 30.0;
const TAB_BAR_H: f32 = 26.0;
const FOOTER_H: f32 = 36.0;
const LIST_W: f32 = 204.0;
const ROW_H: f32 = 36.0;
const ROW_GAP: f32 = 4.0;
const VISIBLE_ROWS: usize = 5;

/// Daemon-hosted popup anchored beneath the Privacy pill.
/// Clicking outside or pressing Escape hides the popup without cancelling XDPH.
pub fn build_daemon_popup_surface(state: &State) -> Option<Surface<Msg>> {
    let picker = state.share_picker.session.as_ref()?;
    let card = build_picker_card(picker, Msg::SharePicker);

    let raw_left = if state.share_picker.popup_left_x > 0.0 {
        state.share_picker.popup_left_x - PICKER_CARD_W * 0.5
    } else {
        state.bar_width - PICKER_CARD_W - 220.0
    };
    let left_x = raw_left.clamp(8.0, (state.bar_width - PICKER_CARD_W - 8.0).max(8.0));

    let surface = build_popup_surface(
        state,
        PopupShellSpec::new(
            "bar-share-picker-popup",
            "share-picker-popup-box",
            "share-picker-popup-backdrop",
            Msg::SharePicker(PickerMsg::Hide),
        )
        .left_x(left_x)
        .top_margin(POPUP_TOP_MARGIN)
        .size(PICKER_CARD_W, PICKER_CARD_H)
        .progress(state.share_picker.popup_progress())
        .keyboard(KeyboardInteractivity::OnDemand),
        card,
    )
    .on_key(|ev| {
        if ev.key == Key::Escape {
            Some(Msg::SharePicker(PickerMsg::Hide))
        } else {
            Some(Msg::SharePicker(PickerMsg::Key(ev)))
        }
    });
    Some(surface)
}

/// Daemon-hosted high-FPS interactive region drag surface (mounted only while dragging an area).
pub fn build_daemon_region_surface(state: &State) -> Option<Surface<Msg>> {
    let picker = state.share_picker.session.as_ref()?;
    Some(build_region_selector_surface(picker, Msg::SharePicker))
}

/// Standalone fallback surfaces used when `--share-picker` runs without an active bar daemon.
pub fn build_standalone_picker_surfaces(state: &SharePickerState) -> Surfaces<PickerMsg> {
    let mut surfaces = Surfaces::new();
    if state.selecting_region {
        surfaces.push(build_region_selector_surface(state, |m| m));
    } else {
        let left_x = (state.viewport_w - PICKER_CARD_W - 200.0)
            .clamp(8.0, (state.viewport_w - PICKER_CARD_W - 8.0).max(8.0));
        let card = build_picker_card(state, |m| m);
        let positioned = stack()
            .key("share-picker-standalone-box")
            .position(Position::absolute(
                left_x.logical_px(),
                POPUP_TOP_MARGIN.logical_px(),
            ))
            .size((PICKER_CARD_W.logical_px(), PICKER_CARD_H.logical_px()))
            .on_pointer_down(|_| None)
            .child(card);

        let backdrop = stack()
            .key("share-picker-backdrop")
            .size(Size::fill())
            .on_pointer_down(|_| Some(PickerMsg::Cancel))
            .child(positioned);

        surfaces.push(
            Surface::floating("sina-share-picker", Output::Primary)
                .layer(Layer::Overlay)
                .ignore_exclusive_zone()
                .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
                .size((state.viewport_w.logical_px(), state.viewport_h.logical_px()))
                .input_mode(InputMode::Full)
                .keyboard_interactivity(KeyboardInteractivity::OnDemand)
                .background(Color::TRANSPARENT)
                .on_close(PickerMsg::Cancel)
                .on_key(|ev| Some(PickerMsg::Key(ev)))
                .child(backdrop),
        );
    }
    surfaces
}

fn build_picker_card<M: Clone + 'static>(
    state: &SharePickerState,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let inner_w = PICKER_CARD_W - 2.0;
    let body_h = PICKER_CARD_H - 2.0 - HEADER_H - TAB_BAR_H - FOOTER_H - 3.0;

    // 1px outer padding keeps all 4 sides of the 1px SURFACE1 border crisp and never covered by fills.
    column()
        .key("share-picker-card")
        .size((PICKER_CARD_W.logical_px(), PICKER_CARD_H.logical_px()))
        .fill(CRUST)
        .border_sides(BorderSides::per_side(
            Border::new(2.logical_px(), MAUVE),
            Border::new(1.logical_px(), SURFACE1),
            Border::new(1.logical_px(), SURFACE1),
            Border::new(1.logical_px(), SURFACE1),
        ))
        .padding(Edges::new(
            2.logical_px(),
            1.logical_px(),
            1.logical_px(),
            1.logical_px(),
        ))
        .on_pointer_down(|_| None)
        .child(build_header(state, inner_w, wrap))
        .child(
            Container::new()
                .size((inner_w.logical_px(), 1.logical_px()))
                .fill(SURFACE1),
        )
        .child(build_tab_bar(state, inner_w, wrap))
        .child(
            Container::new()
                .size((inner_w.logical_px(), 1.logical_px()))
                .fill(SURFACE1),
        )
        .child(
            row()
                .size((inner_w.logical_px(), body_h.logical_px()))
                .child(build_list_pane(state, body_h, wrap))
                .child(
                    Container::new()
                        .size((1.logical_px(), body_h.logical_px()))
                        .fill(SURFACE1),
                )
                .child(build_preview_pane(state, inner_w - LIST_W - 1.0, body_h)),
        )
        .child(
            Container::new()
                .size((inner_w.logical_px(), 1.logical_px()))
                .fill(SURFACE1),
        )
        .child(build_footer(state, inner_w, wrap))
        .into()
}

fn build_header<M: Clone + 'static>(
    state: &SharePickerState,
    inner_w: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let ref_hov = state.hovered == PickerHover::Refresh;
    row()
        .size((inner_w.logical_px(), HEADER_H.logical_px()))
        .fill(MANTLE)
        .padding((0.logical_px(), 10.logical_px()))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            row()
                .size(Size::auto())
                .gap(6.logical_px())
                .align(Align::Center)
                .child(
                    Text::new("\u{f108}")
                        .font(font_ui())
                        .font_size(11.logical_px())
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(MAUVE),
                )
                .child(
                    Text::new("Share")
                        .font(font_ui_bold())
                        .font_size(11.logical_px())
                        .color(TEXT),
                ),
        )
        .child(
            stack()
                .key("picker-refresh-btn")
                .size((22.logical_px(), 20.logical_px()))
                .fill(if ref_hov { SURFACE0 } else { CRUST })
                .border(1.logical_px(), if ref_hov { MAUVE } else { SURFACE1 })
                .cursor(CursorShape::Pointer)
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Refresh)))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Refresh)))
                .on_click(wrap(PickerMsg::RefreshPreview))
                .child(
                    Text::new("\u{f021}")
                        .font(font_ui())
                        .font_size(9.5.logical_px())
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if ref_hov { MAUVE } else { SUBTEXT1 })
                        .position(Position::relative_to_parent(50.percent(), 50.percent()))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .into()
}

fn build_tab_bar<M: Clone + 'static>(
    state: &SharePickerState,
    inner_w: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let mut tabs = row()
        .size((inner_w.logical_px(), TAB_BAR_H.logical_px()))
        .fill(MANTLE);

    let tab_w = inner_w / (PickerTab::ALL.len() as f32);
    for (idx, tab) in PickerTab::ALL.into_iter().enumerate() {
        let active = state.active_tab == tab;
        let hovered = state.hovered == PickerHover::Tab(tab);
        let count = match tab {
            PickerTab::Monitors => Some(state.monitors.len()),
            PickerTab::Windows => Some(state.windows.len()),
            PickerTab::Workspaces => Some(state.workspaces.len()),
            PickerTab::Region => None,
        };
        let label = match count {
            Some(n) => format!("{} {} ({n})", tab.icon(), tab.label()),
            None => format!("{} {}", tab.icon(), tab.label()),
        };

        let right_border = if idx + 1 < PickerTab::ALL.len() {
            Border::new(1.logical_px(), SURFACE0)
        } else {
            Border::NONE
        };

        tabs = tabs.child(
            stack()
                .key(("picker-tab", tab.index()))
                .size((tab_w.logical_px(), TAB_BAR_H.logical_px()))
                .fill(if active {
                    CRUST
                } else if hovered {
                    SURFACE0
                } else {
                    MANTLE
                })
                .border_sides(BorderSides::per_side(
                    Border::NONE,
                    right_border,
                    if active {
                        Border::new(2.logical_px(), MAUVE)
                    } else {
                        Border::NONE
                    },
                    Border::NONE,
                ))
                .clip(true)
                .cursor(CursorShape::Pointer)
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Tab(tab))))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Tab(tab))))
                .on_click(wrap(PickerMsg::SelectTab(tab)))
                .child(
                    Text::new(label)
                        .font(if active {
                            font_ui_bold()
                        } else {
                            font_ui_semibold()
                        })
                        .font_size(9.5.logical_px())
                        .color(if active {
                            MAUVE
                        } else if hovered {
                            TEXT
                        } else {
                            SUBTEXT1
                        })
                        .ellipsis()
                        .max_lines(1)
                        .position(Position::relative_to_parent(50.percent(), 50.percent()))
                        .anchor(ElementAnchor::Center),
                ),
        );
    }

    tabs.into()
}

fn build_list_pane<M: Clone + 'static>(
    state: &SharePickerState,
    body_h: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let inner_row_w = LIST_W - 14.0;
    let mut list = column()
        .key("picker-list-pane")
        .size((LIST_W.logical_px(), body_h.logical_px()))
        .padding(7.logical_px())
        .gap(ROW_GAP.logical_px())
        .clip(true)
        .on_scroll(move |sc| Some(wrap(PickerMsg::ListScroll(sc))));

    let ti = state.active_tab.index();
    let selected = state.selected_idx[ti];
    let start = state.scroll_offset[ti];

    match state.active_tab {
        PickerTab::Monitors => {
            if state.monitors.is_empty() {
                list = list.child(empty_list_note("No monitors"));
            } else {
                for (i, m) in state.monitors.iter().enumerate().skip(start).take(VISIBLE_ROWS) {
                    list = list.child(picker_row(
                        state,
                        inner_row_w,
                        i,
                        selected == i,
                        "\u{f108}",
                        m.name.clone(),
                        m.subtitle(),
                        BLUE,
                        wrap,
                    ));
                }
            }
        }
        PickerTab::Windows => {
            if state.windows.is_empty() {
                list = list.child(empty_list_note("No windows"));
            } else {
                for (i, w) in state.windows.iter().enumerate().skip(start).take(VISIBLE_ROWS) {
                    let raw_title = if w.title.is_empty() {
                        w.class.clone()
                    } else {
                        w.title.clone()
                    };
                    let title = if selected == i {
                        marquee_slice(&raw_title, 20, state.marquee_tick)
                    } else {
                        raw_title
                    };
                    let sub = match &w.workspace_name {
                        Some(ws) if !w.class.is_empty() => format!("{} · WS {ws}", w.class),
                        _ => w.class.clone(),
                    };
                    list = list.child(picker_row(
                        state,
                        inner_row_w,
                        i,
                        selected == i,
                        "\u{f2d0}",
                        title,
                        sub,
                        MAUVE,
                        wrap,
                    ));
                }
            }
        }
        PickerTab::Workspaces => {
            if state.workspaces.is_empty() {
                list = list.child(empty_list_note("No workspaces"));
            } else {
                for (i, ws) in state.workspaces.iter().enumerate().skip(start).take(VISIBLE_ROWS) {
                    let title = if ws.active {
                        format!("WS {} · Active", ws.name)
                    } else {
                        format!("WS {}", ws.name)
                    };
                    let sub = if ws.monitor.is_empty() {
                        format!("{} win", ws.windows)
                    } else {
                        format!("{} · {} win", ws.monitor, ws.windows)
                    };
                    list = list.child(picker_row(
                        state,
                        inner_row_w,
                        i,
                        selected == i,
                        "\u{f009}",
                        title,
                        sub,
                        if ws.active { GREEN } else { TEAL },
                        wrap,
                    ));
                }
            }
        }
        PickerTab::Region => {
            let sel_hov = state.hovered == PickerHover::SelectRegionBtn;
            let rst_hov = state.hovered == PickerHover::ResetRegionBtn;
            let has_region = state.selected_region.is_some();

            let mut actions = row()
                .size((inner_row_w.logical_px(), 30.logical_px()))
                .gap(4.logical_px());

            actions = actions.child(
                stack()
                    .key("picker-select-region-btn")
                    .size((Length::Fill, 30.logical_px()))
                    .flex(1.0)
                    .fill(if sel_hov { SURFACE0 } else { MANTLE })
                    .border(1.logical_px(), if sel_hov { MAUVE } else { SURFACE1 })
                    .clip(true)
                    .cursor(CursorShape::Pointer)
                    .on_hover(wrap(PickerMsg::Hover(PickerHover::SelectRegionBtn)))
                    .on_leave(wrap(PickerMsg::Leave(PickerHover::SelectRegionBtn)))
                    .on_click(wrap(PickerMsg::StartRegionSelect))
                    .child(
                        Text::new(if has_region { "\u{f125} Reselect" } else { "\u{f125} Select Area" })
                            .font(font_ui_semibold())
                            .font_size(10.logical_px())
                            .color(MAUVE)
                            .position(Position::relative_to_parent(50.percent(), 50.percent()))
                            .anchor(ElementAnchor::Center),
                    ),
            );

            if has_region {
                actions = actions.child(
                    stack()
                        .key("picker-reset-region-btn")
                        .size((48.logical_px(), 30.logical_px()))
                        .fill(if rst_hov { SURFACE0 } else { MANTLE })
                        .border(1.logical_px(), if rst_hov { RED } else { SURFACE1 })
                        .cursor(CursorShape::Pointer)
                        .on_hover(wrap(PickerMsg::Hover(PickerHover::ResetRegionBtn)))
                        .on_leave(wrap(PickerMsg::Leave(PickerHover::ResetRegionBtn)))
                        .on_click(wrap(PickerMsg::ResetRegion))
                        .child(
                            Text::new("Reset")
                                .font(font_ui_semibold())
                                .font_size(9.5.logical_px())
                                .color(if rst_hov { RED } else { SUBTEXT1 })
                                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                                .anchor(ElementAnchor::Center),
                        ),
                );
            }
            list = list.child(actions);

            if let Some(ref reg) = state.selected_region {
                list = list.child(picker_row(
                    state,
                    inner_row_w,
                    0,
                    true,
                    "\u{f125}",
                    format!("{}×{}", reg.width, reg.height),
                    format!("{} @ {},{}", reg.output_name, reg.x, reg.y),
                    MAUVE,
                    wrap,
                ));
            } else {
                list = list.child(empty_list_note("No area selected"));
            }
        }
    }

    list.into()
}

#[allow(clippy::too_many_arguments)]
fn picker_row<M: Clone + 'static>(
    state: &SharePickerState,
    row_w: f32,
    idx: usize,
    selected: bool,
    icon: &'static str,
    title: String,
    subtitle: String,
    accent: Color,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let hovered = state.hovered == PickerHover::Row(idx);
    let bg = if selected {
        SURFACE0
    } else if hovered {
        MANTLE
    } else {
        CRUST
    };
    let text_w = (row_w - 36.0).max(48.0);

    row()
        .key(("picker-row", state.active_tab.index(), idx))
        .size((row_w.logical_px(), ROW_H.logical_px()))
        .fill(bg)
        .border_sides(BorderSides::per_side(
            Border::new(1.logical_px(), if selected { SURFACE1 } else { SURFACE0 }),
            Border::new(1.logical_px(), if selected { SURFACE1 } else { SURFACE0 }),
            Border::new(1.logical_px(), if selected { SURFACE1 } else { SURFACE0 }),
            Border::new(
                if selected { 2.0 } else { 1.0 }.logical_px(),
                if selected { MAUVE } else { SURFACE0 },
            ),
        ))
        .padding((3.logical_px(), 7.logical_px()))
        .gap(7.logical_px())
        .align(Align::Center)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_hover(wrap(PickerMsg::Hover(PickerHover::Row(idx))))
        .on_leave(wrap(PickerMsg::Leave(PickerHover::Row(idx))))
        .on_click(wrap(PickerMsg::SelectIndex(idx)))
        .child(
            Text::new(icon)
                .font(font_ui())
                .font_size(10.5.logical_px())
                .bounds_mode(TextBoundsMode::Optical)
                .color(if selected { accent } else { SUBTEXT0 }),
        )
        .child(
            column()
                .size((text_w.logical_px(), 28.logical_px()))
                .gap(1.logical_px())
                .justify(Justify::Center)
                .clip(true)
                .child(
                    Text::new(title)
                        .font(if selected {
                            font_ui_semibold()
                        } else {
                            font_ui()
                        })
                        .font_size(10.logical_px())
                        .color(TEXT)
                        .ellipsis()
                        .max_lines(1),
                )
                .child(
                    Text::new(subtitle)
                        .font(font_ui())
                        .font_size(8.5.logical_px())
                        .color(SUBTEXT0)
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .into()
}

fn empty_list_note<M: Clone + 'static>(msg: &'static str) -> Element<M> {
    row()
        .size((Length::Fill, 32.logical_px()))
        .padding((0.logical_px(), 6.logical_px()))
        .align(Align::Center)
        .clip(true)
        .child(
            Text::new(msg)
                .font(font_ui())
                .font_size(10.logical_px())
                .color(OVERLAY0)
                .ellipsis()
                .max_lines(1),
        )
        .into()
}

fn build_preview_pane<M: Clone + 'static>(
    state: &SharePickerState,
    pane_w: f32,
    body_h: f32,
) -> Element<M> {
    let preview = state.current_preview();
    let pad = 8.0_f32;
    let stage_w = (pane_w - pad * 2.0).max(80.0);
    let stage_h = (body_h - pad * 2.0 - 20.0).max(110.0);
    let inner_w = (stage_w - 2.0).max(40.0);
    let inner_h = (stage_h - 2.0).max(40.0);

    let (stage_child, meta_line): (Element<M>, String) = match preview {
        PreviewContent::Loading => (
            Text::new("Loading…")
                .font(font_ui())
                .font_size(10.logical_px())
                .color(OVERLAY0)
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center)
                .into(),
            String::from("Preview"),
        ),
        PreviewContent::LiveImage {
            asset,
            width,
            height,
            source_label,
        } => (
            Image::new(asset)
                .size((inner_w.logical_px(), inner_h.logical_px()))
                .fit(ImageFit::Contain)
                .into(),
            format!("{source_label} · {width}×{height}"),
        ),
        PreviewContent::WindowFallback {
            class,
            title,
            workspace_label,
            dims,
        } => {
            let dim_str = dims
                .map(|(w, h)| format!("{w}×{h}"))
                .unwrap_or_else(|| String::from("Window"));
            let card = column()
                .size(((inner_w - 16.0).max(40.0).logical_px(), Length::Auto))
                .gap(4.logical_px())
                .align(Align::Center)
                .clip(true)
                .child(
                    Text::new("\u{f2d0}")
                        .font(font_ui())
                        .font_size(22.logical_px())
                        .color(MAUVE),
                )
                .child(
                    Text::new(if title.is_empty() { class.clone() } else { title })
                        .font(font_ui_semibold())
                        .font_size(10.logical_px())
                        .color(TEXT)
                        .ellipsis()
                        .max_lines(1),
                )
                .child(
                    Text::new(format!("{class} · {workspace_label}"))
                        .font(font_ui())
                        .font_size(9.logical_px())
                        .color(SUBTEXT1)
                        .ellipsis()
                        .max_lines(1),
                )
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center)
                .into();
            (card, format!("{workspace_label} · {dim_str}"))
        }
        PreviewContent::WorkspaceSchematic {
            windows,
            lead_preview,
        } => {
            let count = windows.len();
            let canvas_el: Element<M> = if let Some(asset) = lead_preview {
                Image::new(asset)
                    .size((inner_w.logical_px(), inner_h.logical_px()))
                    .fit(ImageFit::Contain)
                    .into()
            } else {
                let win_rects = windows;
                Canvas::new(
                    Size::new(inner_w.logical_px(), inner_h.logical_px()),
                    move |p| {
                        let cpad = 12.0_f32;
                        let cw = (inner_w - cpad * 2.0).max(20.0);
                        let ch = (inner_h - cpad * 2.0).max(20.0);
                        p.stroke_rect(
                            Bounds::new(
                                cpad.logical_px(),
                                cpad.logical_px(),
                                cw.logical_px(),
                                ch.logical_px(),
                            ),
                            1.logical_px(),
                            SURFACE1,
                        );
                        for w in &win_rects {
                            let rx = cpad + w.x_norm * cw;
                            let ry = cpad + w.y_norm * ch;
                            let rw = (w.w_norm * cw).min(cpad + cw - rx).max(8.0);
                            let rh = (w.h_norm * ch).min(cpad + ch - ry).max(8.0);
                            let bounds = Bounds::new(
                                rx.logical_px(),
                                ry.logical_px(),
                                rw.logical_px(),
                                rh.logical_px(),
                            );
                            p.fill_rect(bounds, if w.focused { SURFACE0 } else { CRUST });
                            p.stroke_rect(
                                bounds,
                                1.logical_px(),
                                if w.focused { MAUVE } else { BLUE },
                            );
                        }
                    },
                )
                .key("picker-ws-schematic")
                .into()
            };
            (canvas_el, format!("Preview · {count} win"))
        }
        PreviewContent::RegionEmpty => (
            Text::new("Select an area")
                .font(font_ui())
                .font_size(10.logical_px())
                .color(OVERLAY0)
                .position(Position::relative_to_parent(50.percent(), 50.percent()))
                .anchor(ElementAnchor::Center)
                .into(),
            String::from("Preview"),
        ),
    };

    // Inner clipped inset `(1px, 1px)` guarantees the preview image never paints over the 1px border.
    let preview_frame = stack()
        .key("picker-preview-stage")
        .size((stage_w.logical_px(), stage_h.logical_px()))
        .fill(MANTLE)
        .border(1.logical_px(), SURFACE1)
        .child(
            stack()
                .position(Position::absolute(1.logical_px(), 1.logical_px()))
                .size((inner_w.logical_px(), inner_h.logical_px()))
                .clip(true)
                .child(stage_child),
        );

    column()
        .size((pane_w.logical_px(), body_h.logical_px()))
        .padding(pad.logical_px())
        .gap(5.logical_px())
        .clip(true)
        .child(preview_frame)
        .child(
            row()
                .size((stage_w.logical_px(), 14.logical_px()))
                .align(Align::Center)
                .clip(true)
                .child(
                    Text::new(meta_line)
                        .font(font_ui())
                        .font_size(9.logical_px())
                        .color(SUBTEXT1)
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .into()
}

fn build_footer<M: Clone + 'static>(
    state: &SharePickerState,
    inner_w: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let left: Element<M> = if state.allow_token {
        let hov = state.hovered == PickerHover::Remember;
        let checked = state.remember_choice;
        row()
            .key("picker-remember-toggle")
            .size(Size::auto())
            .gap(6.logical_px())
            .align(Align::Center)
            .cursor(CursorShape::Pointer)
            .on_hover(wrap(PickerMsg::Hover(PickerHover::Remember)))
            .on_leave(wrap(PickerMsg::Leave(PickerHover::Remember)))
            .on_click(wrap(PickerMsg::ToggleRemember))
            .child(
                stack()
                    .size((13.logical_px(), 13.logical_px()))
                    .fill(if checked { MAUVE } else { CRUST })
                    .border(
                        1.logical_px(),
                        if checked || hov { MAUVE } else { SURFACE1 },
                    )
                    .child(
                        Text::new(if checked { "\u{2713}" } else { "" })
                            .font(font_ui_bold())
                            .font_size(9.5.logical_px())
                            .color(CRUST)
                            .position(Position::relative_to_parent(50.percent(), 50.percent()))
                            .anchor(ElementAnchor::Center),
                    ),
            )
            .child(
                Text::new("Remember")
                    .font(font_ui())
                    .font_size(9.5.logical_px())
                    .color(if hov || checked { TEXT } else { SUBTEXT1 }),
            )
            .into()
    } else {
        Container::new().size((1.logical_px(), 1.logical_px())).into()
    };

    let cancel_hov = state.hovered == PickerHover::Cancel;
    let share_hov = state.hovered == PickerHover::Share;
    let can_share = state.can_confirm();

    let buttons = row()
        .size(Size::auto())
        .gap(6.logical_px())
        .align(Align::Center)
        .child(
            stack()
                .key("picker-cancel-btn")
                .size((64.logical_px(), 24.logical_px()))
                .fill(if cancel_hov { SURFACE0 } else { CRUST })
                .border(1.logical_px(), if cancel_hov { RED } else { SURFACE1 })
                .cursor(CursorShape::Pointer)
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Cancel)))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Cancel)))
                .on_click(wrap(PickerMsg::Cancel))
                .child(
                    Text::new("Cancel")
                        .font(font_ui_semibold())
                        .font_size(9.5.logical_px())
                        .color(if cancel_hov { RED } else { TEXT })
                        .position(Position::relative_to_parent(50.percent(), 50.percent()))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .child(
            stack()
                .key("picker-share-btn")
                .size((66.logical_px(), 24.logical_px()))
                .fill(if !can_share {
                    SURFACE0
                } else if share_hov {
                    TEXT
                } else {
                    MAUVE
                })
                .border(1.logical_px(), if can_share { MAUVE } else { SURFACE1 })
                .cursor(if can_share {
                    CursorShape::Pointer
                } else {
                    CursorShape::Default
                })
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Share)))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Share)))
                .on_click(wrap(PickerMsg::Confirm))
                .child(
                    Text::new("Share")
                        .font(font_ui_bold())
                        .font_size(9.5.logical_px())
                        .color(if can_share { CRUST } else { OVERLAY0 })
                        .position(Position::relative_to_parent(50.percent(), 50.percent()))
                        .anchor(ElementAnchor::Center),
                ),
        );

    row()
        .size((inner_w.logical_px(), FOOTER_H.logical_px()))
        .fill(MANTLE)
        .padding((0.logical_px(), 10.logical_px()))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(left)
        .child(buttons)
        .into()
}

fn build_region_selector_surface<M: Clone + 'static>(
    state: &SharePickerState,
    wrap: fn(PickerMsg) -> M,
) -> Surface<M> {
    let w = state.viewport_w.max(320.0);
    let h = state.viewport_h.max(240.0);
    let dim = CRUST.with_opacity(0.46);

    let mut stage = stack()
        .key("picker-region-stage")
        .size(Size::fill())
        .cursor(CursorShape::Crosshair)
        .on_pointer_down(move |ev| Some(wrap(PickerMsg::RegionPointerDown(ev))))
        .on_pointer_up(move |ev| Some(wrap(PickerMsg::RegionPointerUp(ev))));

    if state.region_drag_start.is_some() {
        stage = stage.on_pointer_move(move |ev| Some(wrap(PickerMsg::RegionPointerMove(ev))));
    }
    if let Some(bg) = state.region_bg_asset {
        stage = stage.child(
            Image::new(bg)
                .size((w.logical_px(), h.logical_px()))
                .fit(ImageFit::Fill)
                .filter(ImageFilter::Nearest)
                .input_enabled(false),
        );
    }

    if let Some((rx, ry, rw, rh)) = state.active_region_rect() {
        let rx = rx.clamp(0.0, w);
        let ry = ry.clamp(0.0, h);
        let rw = rw.clamp(0.0, (w - rx).max(0.0));
        let rh = rh.clamp(0.0, (h - ry).max(0.0));
        if ry > 0.0 {
            stage = stage.child(
                Container::new()
                    .position(Position::absolute(0.logical_px(), 0.logical_px()))
                    .size((w.logical_px(), ry.logical_px()))
                    .fill(dim)
                    .input_enabled(false),
            );
        }
        let bottom_y = ry + rh;
        if bottom_y < h {
            stage = stage.child(
                Container::new()
                    .position(Position::absolute(0.logical_px(), bottom_y.logical_px()))
                    .size((w.logical_px(), (h - bottom_y).logical_px()))
                    .fill(dim)
                    .input_enabled(false),
            );
        }
        if rx > 0.0 && rh > 0.0 {
            stage = stage.child(
                Container::new()
                    .position(Position::absolute(0.logical_px(), ry.logical_px()))
                    .size((rx.logical_px(), rh.logical_px()))
                    .fill(dim)
                    .input_enabled(false),
            );
        }
        let right_x = rx + rw;
        if right_x < w && rh > 0.0 {
            stage = stage.child(
                Container::new()
                    .position(Position::absolute(right_x.logical_px(), ry.logical_px()))
                    .size(((w - right_x).logical_px(), rh.logical_px()))
                    .fill(dim)
                    .input_enabled(false),
            );
        }
        stage = stage.child(
            Container::new()
                .position(Position::absolute(rx.logical_px(), ry.logical_px()))
                .size((rw.logical_px(), rh.logical_px()))
                .border(1.5.logical_px(), MAUVE)
                .input_enabled(false),
        );
    } else {
        stage = stage.child(
            Container::new()
                .size(Size::fill())
                .fill(dim)
                .input_enabled(false),
        );
    }

    stage = stage.child(
        row()
            .position(
                Position::relative_to_parent(50.percent(), 0.percent())
                    .with_offset(0.logical_px(), 16.logical_px()),
            )
            .anchor(ElementAnchor::TopCenter)
            .size(Size::auto())
            .fill(CRUST)
            .border(1.logical_px(), SURFACE1)
            .padding((5.logical_px(), 10.logical_px()))
            .child(
                Text::new("Drag area · Esc cancel")
                    .font(font_ui_semibold())
                    .font_size(10.logical_px())
                    .color(TEXT),
            ),
    );

    Surface::floating("sina-share-region", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size((w.logical_px(), h.logical_px()))
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(Color::TRANSPARENT)
        .on_close(wrap(PickerMsg::RegionCancel))
        .on_key(move |ev| {
            (ev.key == Key::Escape).then(|| wrap(PickerMsg::RegionCancel))
        })
        .child(stage)
}
