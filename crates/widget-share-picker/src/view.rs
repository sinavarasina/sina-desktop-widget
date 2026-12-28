//! Theme-aware sharp `0px` UI for the Hyprland Share Picker (daemon Privacy-pill popup
//! and standalone fallback mode).

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::popup_shell::{PopupShellSpec, build_popup_surface};
use sina_ui::text::marquee_slice;
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::prelude::*;

use crate::SharePickerMsg;
use crate::host::SharePickerHost;
use crate::preview::PreviewContent;
use crate::state::{PickerHover, PickerMsg, PickerTab, SharePickerState};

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
pub fn build_daemon_popup_surface(
    host: &SharePickerHost,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<SharePickerMsg>> {
    let picker = host.session.as_ref()?;
    let card = build_picker_card(picker, env.palette, env.fonts, SharePickerMsg::Picker);

    let bar_w = env.viewport.bar_width;
    let raw_left = if host.popup_left_x > 0.0 {
        host.popup_left_x - PICKER_CARD_W * 0.5
    } else {
        bar_w - PICKER_CARD_W - 220.0
    };
    let left_x = raw_left.clamp(8.0, (bar_w - PICKER_CARD_W - 8.0).max(8.0));

    let surface = build_popup_surface(
        env.viewport,
        PopupShellSpec::new(
            "bar-share-picker-popup",
            "share-picker-popup-box",
            "share-picker-popup-backdrop",
            SharePickerMsg::Picker(PickerMsg::Hide),
        )
        .left_x(left_x)
        .top_margin(POPUP_TOP_MARGIN)
        .size(PICKER_CARD_W, PICKER_CARD_H)
        .progress(host.popup_progress())
        .keyboard(KeyboardInteractivity::OnDemand),
        card,
    )
    .on_key(|ev| {
        if ev.key == Key::Escape {
            Some(SharePickerMsg::Picker(PickerMsg::Hide))
        } else {
            Some(SharePickerMsg::Picker(PickerMsg::Key(ev)))
        }
    });
    Some(surface)
}

/// Daemon-hosted interactive region drag surface (mounted only while dragging an area).
pub fn build_daemon_region_surface(
    host: &SharePickerHost,
    env: &HostEnv<'_>,
) -> Option<LayerSurface<SharePickerMsg>> {
    let picker = host.session.as_ref()?;
    Some(build_region_selector_surface(
        picker,
        env.palette,
        env.fonts,
        SharePickerMsg::Picker,
    ))
}

/// Standalone fallback surfaces used when `--share-picker` runs without an active bar daemon.
pub fn build_standalone_picker_surfaces(
    state: &SharePickerState,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Surfaces<PickerMsg> {
    if state.selecting_region {
        return Surfaces::one(build_region_selector_surface(state, palette, fonts, |m| m));
    }

    let left_x = (state.viewport_w - PICKER_CARD_W - 200.0)
        .clamp(8.0, (state.viewport_w - PICKER_CARD_W - 8.0).max(8.0));
    let positioned = stack()
        .key("share-picker-standalone-box")
        .position(Position::absolute(px(left_x), px(POPUP_TOP_MARGIN)))
        .size((px(PICKER_CARD_W), px(PICKER_CARD_H)))
        .on_pointer_down(|_| None)
        .child(build_picker_card(state, palette, fonts, |m| m));

    let backdrop = stack()
        .key("share-picker-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(PickerMsg::Cancel))
        .child(positioned);

    Surfaces::one(
        LayerSurface::floating("sina-share-picker", Output::Primary)
            .layer(Layer::Overlay)
            .ignore_exclusive_zone()
            .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
            .size((px(state.viewport_w), px(state.viewport_h)))
            .input_mode(InputMode::Full)
            .keyboard_interactivity(KeyboardInteractivity::OnDemand)
            .background(Color::TRANSPARENT)
            .on_close(PickerMsg::Cancel)
            .on_key(|ev| Some(PickerMsg::Key(ev)))
            .child(backdrop),
    )
}

fn build_picker_card<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let radii = sina_core::palette::current_edge_radii();
    let inner_w = PICKER_CARD_W - 2.0;
    let body_h = PICKER_CARD_H - 2.0 - HEADER_H - TAB_BAR_H - FOOTER_H - 3.0;

    let card = column()
        .key("share-picker-card")
        .size((px(PICKER_CARD_W), px(PICKER_CARD_H)))
        .fill(p.crust)
        .on_pointer_down(|_| None);

    let card = if radii.is_rounded() {
        card.border(px(1.0), p.surface1)
            .corner_radius(px(radii.card))
            .clip(true)
            .padding(px(1.0))
            .child(container().size((px(inner_w), px(2.0))).fill(p.accent))
    } else {
        card.border_sides(BorderSides::per_side(
            Border::new(px(2.0), p.accent),
            Border::new(px(1.0), p.surface1),
            Border::new(px(1.0), p.surface1),
            Border::new(px(1.0), p.surface1),
        ))
        .padding(Edges::new(px(2.0), px(1.0), px(1.0), px(1.0)))
    };

    card.child(build_header(state, p, fonts, inner_w, wrap))
        .child(container().size((px(inner_w), px(1.0))).fill(p.surface1))
        .child(build_tab_bar(state, p, fonts, inner_w, wrap))
        .child(container().size((px(inner_w), px(1.0))).fill(p.surface1))
        .child(
            row()
                .size((px(inner_w), px(body_h)))
                .child(build_list_pane(state, p, fonts, body_h, wrap))
                .child(container().size((px(1.0), px(body_h))).fill(p.surface1))
                .child(build_preview_pane(
                    state,
                    p,
                    fonts,
                    inner_w - LIST_W - 1.0,
                    body_h,
                )),
        )
        .child(container().size((px(inner_w), px(1.0))).fill(p.surface1))
        .child(build_footer(state, p, fonts, inner_w, wrap))
        .into()
}

fn build_header<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
    inner_w: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let ref_hov = state.hovered == PickerHover::Refresh;
    row()
        .size((px(inner_w), px(HEADER_H)))
        .fill(p.mantle)
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            row()
                .size(Size::auto())
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text("\u{f108}")
                        .font(fonts.ui.clone())
                        .font_size(px(11.0))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(p.accent),
                )
                .child(
                    text("Share")
                        .font(fonts.ui_bold.clone())
                        .font_size(px(11.0))
                        .color(p.text),
                ),
        )
        .child(
            stack()
                .key("picker-refresh-btn")
                .size((px(22.0), px(20.0)))
                .fill(if ref_hov { p.surface0 } else { p.crust })
                .border(px(1.0), if ref_hov { p.accent } else { p.surface1 })
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .cursor(CursorShape::Pointer)
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Refresh)))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Refresh)))
                .on_click(wrap(PickerMsg::RefreshPreview))
                .child(
                    text("\u{f021}")
                        .font(fonts.ui.clone())
                        .font_size(px(9.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(if ref_hov { p.accent } else { p.subtext1 })
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .into()
}

fn build_tab_bar<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
    inner_w: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let tab_w = inner_w / (PickerTab::ALL.len() as f32);
    let tab_el = |(idx, tab): (usize, PickerTab)| {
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
            Border::new(px(1.0), p.surface0)
        } else {
            Border::NONE
        };

        stack()
            .key(("picker-tab", tab.index()))
            .size((px(tab_w), px(TAB_BAR_H)))
            .fill(if active {
                p.crust
            } else if hovered {
                p.surface0
            } else {
                p.mantle
            })
            .border_sides(BorderSides::per_side(
                Border::NONE,
                right_border,
                if active {
                    Border::new(px(2.0), p.accent)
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
                text(label)
                    .font(if active {
                        fonts.ui_bold.clone()
                    } else {
                        fonts.ui_semibold.clone()
                    })
                    .font_size(px(9.5))
                    .color(if active {
                        p.accent
                    } else if hovered {
                        p.text
                    } else {
                        p.subtext1
                    })
                    .ellipsis()
                    .max_lines(1)
                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                    .anchor(ElementAnchor::Center),
            )
    };

    row()
        .size((px(inner_w), px(TAB_BAR_H)))
        .fill(p.mantle)
        .children(PickerTab::ALL.into_iter().enumerate().map(tab_el))
        .into()
}

fn build_list_pane<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
    body_h: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let inner_row_w = LIST_W - 14.0;
    let ti = state.active_tab.index();
    let selected = state.selected_idx[ti];
    let start = state.scroll_offset[ti];

    column()
        .key("picker-list-pane")
        .size((px(LIST_W), px(body_h)))
        .padding(px(7.0))
        .gap(px(ROW_GAP))
        .clip(true)
        .on_scroll(move |sc| Some(wrap(PickerMsg::ListScroll(sc))))
        .apply(|list| match state.active_tab {
            PickerTab::Monitors => {
                if state.monitors.is_empty() {
                    list.child(empty_list_note("No monitors", p, fonts))
                } else {
                    list.children(
                        state
                            .monitors
                            .iter()
                            .enumerate()
                            .skip(start)
                            .take(VISIBLE_ROWS)
                            .map(|(i, m)| {
                                picker_row(
                                    state,
                                    p,
                                    fonts,
                                    inner_row_w,
                                    i,
                                    selected == i,
                                    "\u{f108}",
                                    m.name.clone(),
                                    m.subtitle(),
                                    p.blue,
                                    wrap,
                                )
                            }),
                    )
                }
            }
            PickerTab::Windows => {
                if state.windows.is_empty() {
                    list.child(empty_list_note("No windows", p, fonts))
                } else {
                    list.children(
                        state
                            .windows
                            .iter()
                            .enumerate()
                            .skip(start)
                            .take(VISIBLE_ROWS)
                            .map(|(i, w)| {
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
                                    Some(ws) if !w.class.is_empty() => {
                                        format!("{} · WS {ws}", w.class)
                                    }
                                    _ => w.class.clone(),
                                };
                                picker_row(
                                    state,
                                    p,
                                    fonts,
                                    inner_row_w,
                                    i,
                                    selected == i,
                                    "\u{f2d0}",
                                    title,
                                    sub,
                                    p.accent,
                                    wrap,
                                )
                            }),
                    )
                }
            }
            PickerTab::Workspaces => {
                if state.workspaces.is_empty() {
                    list.child(empty_list_note("No workspaces", p, fonts))
                } else {
                    list.children(
                        state
                            .workspaces
                            .iter()
                            .enumerate()
                            .skip(start)
                            .take(VISIBLE_ROWS)
                            .map(|(i, ws)| {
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
                                picker_row(
                                    state,
                                    p,
                                    fonts,
                                    inner_row_w,
                                    i,
                                    selected == i,
                                    "\u{f009}",
                                    title,
                                    sub,
                                    if ws.active { p.green } else { p.teal },
                                    wrap,
                                )
                            }),
                    )
                }
            }
            PickerTab::Region => {
                let sel_hov = state.hovered == PickerHover::SelectRegionBtn;
                let rst_hov = state.hovered == PickerHover::ResetRegionBtn;
                let has_region = state.selected_region.is_some();

                let actions = row()
                    .size((px(inner_row_w), px(30.0)))
                    .gap(px(4.0))
                    .child(
                        stack()
                            .key("picker-select-region-btn")
                            .size((Length::Fill, px(30.0)))
                            .flex(1.0)
                            .fill(if sel_hov { p.surface0 } else { p.mantle })
                            .border(px(1.0), if sel_hov { p.accent } else { p.surface1 })
                            .corner_radius(px(sina_core::palette::current_edge_radii().control))
                            .clip(true)
                            .cursor(CursorShape::Pointer)
                            .on_hover(wrap(PickerMsg::Hover(PickerHover::SelectRegionBtn)))
                            .on_leave(wrap(PickerMsg::Leave(PickerHover::SelectRegionBtn)))
                            .on_click(wrap(PickerMsg::StartRegionSelect))
                            .child(
                                text(if has_region {
                                    "\u{f125} Reselect"
                                } else {
                                    "\u{f125} Select Area"
                                })
                                .font(fonts.ui_semibold.clone())
                                .font_size(px(10.0))
                                .color(p.accent)
                                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                                .anchor(ElementAnchor::Center),
                            ),
                    )
                    .child_if(has_region, || {
                        stack()
                            .key("picker-reset-region-btn")
                            .size((px(48.0), px(30.0)))
                            .fill(if rst_hov { p.surface0 } else { p.mantle })
                            .border(px(1.0), if rst_hov { p.red } else { p.surface1 })
                            .corner_radius(px(sina_core::palette::current_edge_radii().control))
                            .cursor(CursorShape::Pointer)
                            .on_hover(wrap(PickerMsg::Hover(PickerHover::ResetRegionBtn)))
                            .on_leave(wrap(PickerMsg::Leave(PickerHover::ResetRegionBtn)))
                            .on_click(wrap(PickerMsg::ResetRegion))
                            .child(
                                text("Reset")
                                    .font(fonts.ui_semibold.clone())
                                    .font_size(px(9.5))
                                    .color(if rst_hov { p.red } else { p.subtext1 })
                                    .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                                    .anchor(ElementAnchor::Center),
                            )
                    });

                list.child(actions).apply(|l| {
                    if let Some(ref reg) = state.selected_region {
                        l.child(picker_row(
                            state,
                            p,
                            fonts,
                            inner_row_w,
                            0,
                            true,
                            "\u{f125}",
                            format!("{}×{}", reg.width, reg.height),
                            format!("{} @ {},{}", reg.output_name, reg.x, reg.y),
                            p.accent,
                            wrap,
                        ))
                    } else {
                        l.child(empty_list_note("No area selected", p, fonts))
                    }
                })
            }
        })
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal list row renderer parameterized by palette, fonts, and per-tab row metadata"
)]
fn picker_row<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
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
        p.surface0
    } else if hovered {
        p.mantle
    } else {
        p.crust
    };
    let text_w = (row_w - 36.0).max(48.0);

    let radii = sina_core::palette::current_edge_radii();
    let row_el = row()
        .key(("picker-row", state.active_tab.index(), idx))
        .size((px(row_w), px(ROW_H)))
        .fill(bg)
        .apply(|r| {
            if radii.is_rounded() {
                r.border(px(1.0), if selected { p.accent } else { p.surface0 })
                    .corner_radius(px(radii.control))
            } else {
                r.border_sides(BorderSides::per_side(
                    Border::new(px(1.0), if selected { p.surface1 } else { p.surface0 }),
                    Border::new(px(1.0), if selected { p.surface1 } else { p.surface0 }),
                    Border::new(px(1.0), if selected { p.surface1 } else { p.surface0 }),
                    Border::new(
                        px(if selected { 2.0 } else { 1.0 }),
                        if selected { p.accent } else { p.surface0 },
                    ),
                ))
            }
        });
    row_el
        .padding((px(3.0), px(7.0)))
        .gap(px(7.0))
        .align(Align::Center)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_hover(wrap(PickerMsg::Hover(PickerHover::Row(idx))))
        .on_leave(wrap(PickerMsg::Leave(PickerHover::Row(idx))))
        .on_click(wrap(PickerMsg::SelectIndex(idx)))
        .child(
            text(icon)
                .font(fonts.ui.clone())
                .font_size(px(10.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if selected { accent } else { p.subtext0 }),
        )
        .child(
            column()
                .size((px(text_w), px(28.0)))
                .gap(px(1.0))
                .justify(Justify::Center)
                .clip(true)
                .child(
                    text(title)
                        .font(if selected {
                            fonts.ui_semibold.clone()
                        } else {
                            fonts.ui.clone()
                        })
                        .font_size(px(10.0))
                        .color(p.text)
                        .ellipsis()
                        .max_lines(1),
                )
                .child(
                    text(subtitle)
                        .font(fonts.ui.clone())
                        .font_size(px(8.5))
                        .color(p.subtext0)
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .into()
}

fn empty_list_note<M: Clone + 'static>(
    msg: &'static str,
    p: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<M> {
    row()
        .size((Length::Fill, px(32.0)))
        .padding((px(0.0), px(6.0)))
        .align(Align::Center)
        .clip(true)
        .child(
            text(msg)
                .font(fonts.ui.clone())
                .font_size(px(10.0))
                .color(p.overlay0)
                .ellipsis()
                .max_lines(1),
        )
        .into()
}

fn build_preview_pane<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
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
            text("Loading…")
                .font(fonts.ui.clone())
                .font_size(px(10.0))
                .color(p.overlay0)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center)
                .into(),
            String::from("Preview"),
        ),
        PreviewContent::LiveImage {
            asset,
            width,
            height,
            transport,
        } => {
            let label = match transport {
                CaptureTransport::Dmabuf => format!("Live · DMA-BUF · {width}×{height}"),
                _ => format!("Live · {width}×{height}"),
            };
            (
                image(asset)
                    .size((px(inner_w), px(inner_h)))
                    .fit(ImageFit::Contain)
                    .into(),
                label,
            )
        }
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
                .size((px((inner_w - 16.0).max(40.0)), Length::Auto))
                .gap(px(4.0))
                .align(Align::Center)
                .clip(true)
                .child(
                    text("\u{f2d0}")
                        .font(fonts.ui.clone())
                        .font_size(px(22.0))
                        .color(p.accent),
                )
                .child(
                    text(if title.is_empty() {
                        class.clone()
                    } else {
                        title
                    })
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(10.0))
                    .color(p.text)
                    .ellipsis()
                    .max_lines(1),
                )
                .child(
                    text(format!("{class} · {workspace_label}"))
                        .font(fonts.ui.clone())
                        .font_size(px(9.0))
                        .color(p.subtext1)
                        .ellipsis()
                        .max_lines(1),
                )
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center)
                .into();
            (card, format!("{workspace_label} · {dim_str}"))
        }
        PreviewContent::WorkspaceSchematic {
            windows,
            lead_preview,
            transport,
        } => {
            let count = windows.len();
            let (canvas_el, meta): (Element<M>, String) = if let Some(asset) = lead_preview {
                let tag = match transport {
                    Some(CaptureTransport::Dmabuf) => format!("Live · DMA-BUF · {count} win"),
                    _ => format!("Live · {count} win"),
                };
                (
                    image(asset)
                        .size((px(inner_w), px(inner_h)))
                        .fit(ImageFit::Contain)
                        .into(),
                    tag,
                )
            } else if count == 0 {
                (
                    text("Empty workspace")
                        .font(fonts.ui.clone())
                        .font_size(px(10.0))
                        .color(p.overlay0)
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center)
                        .into(),
                    String::from("Empty · 0 win"),
                )
            } else {
                let win_rects = windows;
                let pal = *p;
                let el: Element<M> = canvas(Size::new(px(inner_w), px(inner_h)), move |painter| {
                    let cpad = 12.0_f32;
                    let cw = (inner_w - cpad * 2.0).max(20.0);
                    let ch = (inner_h - cpad * 2.0).max(20.0);
                    painter.stroke_rect(
                        Bounds::new(px(cpad), px(cpad), px(cw), px(ch)),
                        px(1.0),
                        pal.surface1,
                    );
                    for w in &win_rects {
                        let rx = cpad + w.x_norm * cw;
                        let ry = cpad + w.y_norm * ch;
                        let rw = (w.w_norm * cw).min(cpad + cw - rx).max(8.0);
                        let rh = (w.h_norm * ch).min(cpad + ch - ry).max(8.0);
                        let bounds = Bounds::new(px(rx), px(ry), px(rw), px(rh));
                        painter.fill_rect(bounds, if w.focused { pal.surface0 } else { pal.crust });
                        painter.stroke_rect(
                            bounds,
                            px(1.0),
                            if w.focused { pal.accent } else { pal.blue },
                        );
                    }
                })
                .key("picker-ws-schematic")
                .into();
                (el, format!("Schematic · {count} win"))
            };
            (canvas_el, meta)
        }
        PreviewContent::RegionEmpty => (
            text("Select an area")
                .font(fonts.ui.clone())
                .font_size(px(10.0))
                .color(p.overlay0)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center)
                .into(),
            String::from("Preview"),
        ),
    };

    let radii = sina_core::palette::current_edge_radii();
    let preview_frame = stack()
        .key("picker-preview-stage")
        .size((px(stage_w), px(stage_h)))
        .fill(p.mantle)
        .border(px(1.0), p.surface1)
        .corner_radius(px(radii.panel))
        .clip(radii.is_rounded())
        .child(
            stack()
                .position(Position::absolute(px(1.0), px(1.0)))
                .size((px(inner_w), px(inner_h)))
                .clip(true)
                .child(stage_child),
        );

    column()
        .size((px(pane_w), px(body_h)))
        .padding(px(pad))
        .gap(px(5.0))
        .clip(true)
        .child(preview_frame)
        .child(
            row()
                .size((px(stage_w), px(14.0)))
                .align(Align::Center)
                .clip(true)
                .child(
                    text(meta_line)
                        .font(fonts.ui.clone())
                        .font_size(px(9.0))
                        .color(p.subtext1)
                        .ellipsis()
                        .max_lines(1),
                ),
        )
        .into()
}

fn build_footer<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
    inner_w: f32,
    wrap: fn(PickerMsg) -> M,
) -> Element<M> {
    let left: Element<M> = if state.allow_token {
        let hov = state.hovered == PickerHover::Remember;
        let checked = state.remember_choice;
        row()
            .key("picker-remember-toggle")
            .size(Size::auto())
            .gap(px(6.0))
            .align(Align::Center)
            .cursor(CursorShape::Pointer)
            .on_hover(wrap(PickerMsg::Hover(PickerHover::Remember)))
            .on_leave(wrap(PickerMsg::Leave(PickerHover::Remember)))
            .on_click(wrap(PickerMsg::ToggleRemember))
            .child(
                stack()
                    .size((px(13.0), px(13.0)))
                    .fill(if checked { p.accent } else { p.crust })
                    .border(px(1.0), if checked || hov { p.accent } else { p.surface1 })
                    .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                    .child(
                        text(if checked { "\u{2713}" } else { "" })
                            .font(fonts.ui_bold.clone())
                            .font_size(px(9.5))
                            .color(p.crust)
                            .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                            .anchor(ElementAnchor::Center),
                    ),
            )
            .child(
                text("Remember")
                    .font(fonts.ui.clone())
                    .font_size(px(9.5))
                    .color(if hov || checked { p.text } else { p.subtext1 }),
            )
            .into()
    } else {
        container().size((px(1.0), px(1.0))).into()
    };

    let cancel_hov = state.hovered == PickerHover::Cancel;
    let share_hov = state.hovered == PickerHover::Share;
    let can_share = state.can_confirm();

    let buttons = row()
        .size(Size::auto())
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            stack()
                .key("picker-cancel-btn")
                .size((px(64.0), px(24.0)))
                .fill(if cancel_hov { p.surface0 } else { p.crust })
                .border(px(1.0), if cancel_hov { p.red } else { p.surface1 })
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .cursor(CursorShape::Pointer)
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Cancel)))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Cancel)))
                .on_click(wrap(PickerMsg::Cancel))
                .child(
                    text("Cancel")
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(9.5))
                        .color(if cancel_hov { p.red } else { p.text })
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                ),
        )
        .child(
            stack()
                .key("picker-share-btn")
                .size((px(66.0), px(24.0)))
                .fill(if !can_share {
                    p.surface0
                } else if share_hov {
                    p.text
                } else {
                    p.accent
                })
                .border(px(1.0), if can_share { p.accent } else { p.surface1 })
                .corner_radius(px(sina_core::palette::current_edge_radii().control))
                .cursor(if can_share {
                    CursorShape::Pointer
                } else {
                    CursorShape::Default
                })
                .on_hover(wrap(PickerMsg::Hover(PickerHover::Share)))
                .on_leave(wrap(PickerMsg::Leave(PickerHover::Share)))
                .on_click(wrap(PickerMsg::Confirm))
                .child(
                    text("Share")
                        .font(fonts.ui_bold.clone())
                        .font_size(px(9.5))
                        .color(if can_share { p.crust } else { p.overlay0 })
                        .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                        .anchor(ElementAnchor::Center),
                ),
        );

    row()
        .size((px(inner_w), px(FOOTER_H)))
        .fill(p.mantle)
        .padding((px(0.0), px(10.0)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(left)
        .child(buttons)
        .into()
}

fn build_region_selector_surface<M: Clone + 'static>(
    state: &SharePickerState,
    p: &ThemePalette,
    fonts: &ThemeFonts,
    wrap: fn(PickerMsg) -> M,
) -> LayerSurface<M> {
    let w = state.viewport_w.max(320.0);
    let h = state.viewport_h.max(240.0);
    let dim = p.crust.with_opacity(0.46);

    let stage = stack()
        .key("picker-region-stage")
        .size(Size::fill())
        .cursor(CursorShape::Crosshair)
        .on_pointer_down(move |ev| Some(wrap(PickerMsg::RegionPointerDown(ev))))
        .on_pointer_up(move |ev| Some(wrap(PickerMsg::RegionPointerUp(ev))))
        .when(state.region_drag_start.is_some(), |s| {
            s.on_pointer_move(move |ev| Some(wrap(PickerMsg::RegionPointerMove(ev))))
        })
        .when_some(state.region_bg_asset, |s, bg| {
            s.child(
                image(bg)
                    .size((px(w), px(h)))
                    .fit(ImageFit::Fill)
                    .filter(ImageFilter::Nearest)
                    .input_enabled(false),
            )
        })
        .apply(|s| {
            if let Some((rx, ry, rw, rh)) = state.active_region_rect() {
                let rx = rx.clamp(0.0, w);
                let ry = ry.clamp(0.0, h);
                let rw = rw.clamp(0.0, (w - rx).max(0.0));
                let rh = rh.clamp(0.0, (h - ry).max(0.0));
                let bottom_y = ry + rh;
                let right_x = rx + rw;
                s.child_if(ry > 0.0, || {
                    container()
                        .position(Position::absolute(px(0.0), px(0.0)))
                        .size((px(w), px(ry)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child_if(bottom_y < h, || {
                    container()
                        .position(Position::absolute(px(0.0), px(bottom_y)))
                        .size((px(w), px(h - bottom_y)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child_if(rx > 0.0 && rh > 0.0, || {
                    container()
                        .position(Position::absolute(px(0.0), px(ry)))
                        .size((px(rx), px(rh)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child_if(right_x < w && rh > 0.0, || {
                    container()
                        .position(Position::absolute(px(right_x), px(ry)))
                        .size((px(w - right_x), px(rh)))
                        .fill(dim)
                        .input_enabled(false)
                })
                .child(
                    container()
                        .position(Position::absolute(px(rx), px(ry)))
                        .size((px(rw), px(rh)))
                        .border(px(1.5), p.accent)
                        .input_enabled(false),
                )
            } else {
                s.child(
                    container()
                        .size(Size::fill())
                        .fill(dim)
                        .input_enabled(false),
                )
            }
        })
        .child(
            row()
                .position(
                    Position::relative_to_parent(pct(50.0), pct(0.0))
                        .with_offset(px(0.0), px(16.0)),
                )
                .anchor(ElementAnchor::TopCenter)
                .size(Size::auto())
                .fill(p.crust)
                .border(px(1.0), p.surface1)
                .corner_radius(px(sina_core::palette::current_edge_radii().chip))
                .padding((px(5.0), px(10.0)))
                .child(
                    text("Drag area · Esc cancel")
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(10.0))
                        .color(p.text),
                ),
        );

    LayerSurface::floating("sina-share-region", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size((px(w), px(h)))
        .input_mode(InputMode::Full)
        .keyboard_interactivity(KeyboardInteractivity::Exclusive)
        .background(Color::TRANSPARENT)
        .on_close(wrap(PickerMsg::RegionCancel))
        .on_key(move |ev| (ev.key == Key::Escape).then(|| wrap(PickerMsg::RegionCancel)))
        .child(stage)
}
