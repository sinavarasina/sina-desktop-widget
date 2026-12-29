//! Dynamic data-driven Quick Menu Settings drawer rendering all 6 `SettingsSection` tabs
//! from `env.settings_entries` and supporting every `SettingControl` variant.

use sina_core::config::{MetricPlacement, MetricWidgetId};
use sina_core::settings::{SettingControl, SettingEntry, SettingsSection};
use sina_core::widget::HostEnv;
use sina_ui::scrollbar::build_scrollbar_thumb;
use sina_ui::text::marquee_slice;
use sina_ui::text_input::{PannedTextFieldSpec, build_panned_text_field};
use waywi::prelude::*;

use crate::state::{QUICK_MENU_WIDTH, QuickMenuHover, SettingsUiState};
use crate::{QuickMenuMsg, QuickMenuWidget};

pub(crate) const SETTINGS_RAIL_W: f32 = 50.0;
const SETTINGS_GAP: f32 = 6.0;
const SETTINGS_BODY_W: f32 = QUICK_MENU_WIDTH - SETTINGS_RAIL_W - SETTINGS_GAP;

const RAIL_PAD: f32 = 4.0;
const RAIL_TAB_H: f32 = 48.0;
const RAIL_TAB_GAP: f32 = 4.0;

const BODY_PAD: f32 = 8.0;
const HEADER_H: f32 = 24.0;
const HEADER_GAP: f32 = 8.0;
const LIST_CONTENT_W: f32 = SETTINGS_BODY_W - BODY_PAD * 2.0 - 6.0;

const ROW_H: f32 = 30.0;
const SUBSECTION_H: f32 = 18.0;
const ROW_GAP: f32 = 6.0;
const DROPDOWN_OPT_H: f32 = 24.0;
const DROPDOWN_OPT_GAP: f32 = 3.0;
const DROPDOWN_BOX_W: f32 = 136.0;
const ERROR_LINE_H: f32 = 16.0;

#[must_use]
pub(crate) fn settings_panel_height(env: &HostEnv<'_>) -> f32 {
    env.viewport.layout.settings_panel_height
}

#[must_use]
pub(crate) fn settings_rail_view_h(env: &HostEnv<'_>) -> f32 {
    (settings_panel_height(env) - RAIL_PAD * 2.0).max(48.0)
}

#[must_use]
pub(crate) fn settings_list_view_h(env: &HostEnv<'_>) -> f32 {
    (settings_panel_height(env) - BODY_PAD * 2.0 - HEADER_H - HEADER_GAP).max(64.0)
}

/// Total logical height of all 6 vertical section tabs for rail scroll clamping.
#[must_use]
pub(crate) fn settings_rail_content_height() -> f32 {
    let n = SettingsSection::ALL.len();
    (n as f32) * RAIL_TAB_H + (n.saturating_sub(1) as f32) * RAIL_TAB_GAP
}

/// Deterministic subsection priority within each [`SettingsSection`].
#[must_use]
fn subsection_rank(section: SettingsSection, sub: &str) -> u8 {
    match section {
        SettingsSection::Appearance => match sub {
            "Theme & Shape" => 0,
            "Motion" => 1,
            "Wallpaper" => 2,
            "Desktop Sprite" => 3,
            _ => 50,
        },
        SettingsSection::Bar => match sub {
            "Launcher & Logo" => 0,
            "Clock & Calendar" => 1,
            "Bar Modules" => 2,
            "Right Metrics" => 3,
            _ => 50,
        },
        SettingsSection::Audio => match sub {
            "Event Sounds" | "XDG Event Sounds" => 0,
            "Audio Mixer" | "Mixer" | "Volume" => 1,
            "Media" | "Media (MPRIS)" | "MPRIS" => 2,
            "Audio Visualizer" | "Visualizer" => 3,
            _ => 50,
        },
        SettingsSection::Tools => match sub {
            "Screenshot" => 0,
            "Magnifier" => 1,
            "Annotate" => 2,
            "Color Picker" => 3,
            "Clipboard" => 4,
            _ => 50,
        },
        SettingsSection::Power => match sub {
            "Idle Behavior" => 0,
            "Idle Inhibitors" => 1,
            "Battery & Power" => 2,
            _ => 50,
        },
        SettingsSection::System => match sub {
            "Performance" => 0,
            "Network" | "Wi-Fi" => 1,
            "Storage" | "Disk" | "Disks" => 2,
            "Notifications" => 3,
            "Telemetry Polling" => 4,
            "Startup Backend" => 5,
            "Config" => 6,
            _ => 50,
        },
    }
}

/// Groups settings entries belonging to `section` by `subsection` in deterministic display order.
#[must_use]
pub(crate) fn group_section_entries<'a>(
    entries: &'a [SettingEntry],
    section: SettingsSection,
) -> Vec<(&'static str, Vec<&'a SettingEntry>)> {
    let mut groups: Vec<(&'static str, Vec<&'a SettingEntry>)> = Vec::new();
    for entry in entries.iter().filter(|e| e.section == section) {
        if let Some((_, list)) = groups
            .iter_mut()
            .find(|(sub, _)| sub.eq_ignore_ascii_case(entry.subsection))
        {
            list.push(entry);
        } else {
            groups.push((entry.subsection, vec![entry]));
        }
    }
    groups.sort_by_key(|(sub, _)| subsection_rank(section, sub));
    groups
}

/// Exact total logical height of the active section's rows, subsections, open dropdowns, and errors.
#[must_use]
pub(crate) fn settings_list_content_height(
    entries: &[SettingEntry],
    settings_ui: &SettingsUiState,
) -> f32 {
    let groups = group_section_entries(entries, settings_ui.active_section);
    if groups.is_empty() {
        return ROW_H;
    }

    let mut total = 0.0_f32;
    let mut item_count = 0usize;

    for (_, rows) in &groups {
        total += SUBSECTION_H;
        item_count += 1;
        for entry in rows {
            total += ROW_H;
            item_count += 1;

            match &entry.control {
                SettingControl::TextInput { error: Some(_), .. } => {
                    total += ERROR_LINE_H;
                    item_count += 1;
                }
                SettingControl::Dropdown { options, .. }
                    if settings_ui.open_dropdown.as_deref() == Some(entry.key)
                        && !options.is_empty() =>
                {
                    let n = options.len();
                    let block_h = (n as f32) * DROPDOWN_OPT_H
                        + (n.saturating_sub(1) as f32) * DROPDOWN_OPT_GAP;
                    total += block_h;
                    item_count += 1;
                }
                _ => {}
            }
        }
    }

    total + (item_count.saturating_sub(1) as f32) * ROW_GAP
}

/// Builds the two-column Settings drawer (left scrollable vertical rail + right scrollable pane).
pub(crate) fn build_settings_panel(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
) -> Element<QuickMenuMsg> {
    let panel_h = settings_panel_height(env);
    row()
        .key("quick-settings-panel")
        .size((px(QUICK_MENU_WIDTH), px(panel_h)))
        .gap(px(SETTINGS_GAP))
        .child(build_section_rail(widget, env, panel_h))
        .child(build_section_body(widget, env, panel_h))
        .into()
}

fn build_section_rail(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    panel_h: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let tab_w = SETTINGS_RAIL_W - RAIL_PAD * 2.0;
    let rail_view_h = settings_rail_view_h(env);
    let content_h = settings_rail_content_height();
    let max_scroll = (content_h - rail_view_h).max(0.0);
    let scroll_y = widget.settings_ui.rail_scroll_y.clamp(0.0, max_scroll);

    let tabs = SettingsSection::ALL.into_iter().map(|section| {
        let idx = section.index();
        let active = widget.settings_ui.active_section == section;
        let hovered = widget.hovered == QuickMenuHover::SettingsTab(idx);
        let bg = if active {
            pal.mantle
        } else if hovered {
            pal.surface0
        } else {
            Color::TRANSPARENT
        };
        let border = if active {
            pal.surface1
        } else if hovered {
            pal.surface0
        } else {
            Color::TRANSPARENT
        };
        let icon_col = if active {
            pal.accent
        } else if hovered {
            pal.text
        } else {
            pal.subtext1
        };
        let label_col = if active || hovered {
            pal.text
        } else {
            pal.overlay0
        };

        let radii = env.radii();
        column()
            .key(("settings-tab", idx))
            .size((px(tab_w), px(RAIL_TAB_H)))
            .gap(px(3.0))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(bg)
            .border_sides(if active {
                let side = Border::new(px(1.0), border);
                BorderSides::per_side(side, side, side, Border::new(px(2.0), pal.accent))
            } else {
                BorderSides::all(Border::new(px(1.0), border))
            })
            .corner_radius(px(radii.control))
            .outline(if active {
                Outline::new(px(1.0), pal.accent.with_opacity(0.45)).offset(px(1.0))
            } else {
                Outline::NONE
            })
            .transition_outline(sina_ui::popup_shell::focus_outline_transition())
            .cursor(CursorShape::Pointer)
            .on_hover(QuickMenuMsg::Hover(QuickMenuHover::SettingsTab(idx)))
            .on_leave(QuickMenuMsg::Leave(QuickMenuHover::SettingsTab(idx)))
            .on_click(QuickMenuMsg::SettingsSelectSection(section))
            .child(
                text(section.icon())
                    .font(fonts.ui.clone())
                    .font_size(px(12.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(icon_col),
            )
            .child(
                text(section.short_label())
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(8.5))
                    .color(label_col),
            )
    });

    let tab_col = column()
        .size((px(tab_w), px(content_h)))
        .gap(px(RAIL_TAB_GAP))
        .position(Position::absolute(px(0.0), px(-scroll_y)))
        .children(tabs);

    let viewport = stack()
        .size((px(tab_w), px(rail_view_h)))
        .position(Position::absolute(px(RAIL_PAD), px(RAIL_PAD)))
        .clip(true)
        .on_scroll(|sc| Some(QuickMenuMsg::SettingsRailScroll(sc)))
        .child(tab_col);

    let radii = env.radii();
    stack()
        .key("settings-section-rail")
        .size((px(SETTINGS_RAIL_W), px(panel_h)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .child(viewport)
        .child_if(max_scroll > 0.5, || {
            build_scrollbar_thumb(
                pal,
                SETTINGS_RAIL_W - 3.0,
                RAIL_PAD,
                rail_view_h,
                content_h,
                scroll_y,
            )
        })
        .into()
}

fn build_section_body(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    panel_h: f32,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let section = widget.settings_ui.active_section;
    let inner_w = SETTINGS_BODY_W - BODY_PAD * 2.0;
    let list_view_h = settings_list_view_h(env);

    let banner = build_notched_section_banner(section.title(), inner_w, env);
    let content_h = settings_list_content_height(env.settings_entries, &widget.settings_ui);
    let max_scroll = (content_h - list_view_h).max(0.0);
    let scroll_y = widget.settings_ui.list_scroll_y.clamp(0.0, max_scroll);

    let rows = build_dynamic_section_rows(widget, env, section);

    let list_col = column()
        .size((px(LIST_CONTENT_W), px(content_h)))
        .gap(px(ROW_GAP))
        .position(Position::absolute(px(0.0), px(-scroll_y)))
        .children(rows);

    let viewport_group = stack()
        .size((px(inner_w), px(list_view_h)))
        .child(
            stack()
                .size((px(LIST_CONTENT_W), px(list_view_h)))
                .clip(true)
                .on_scroll(|sc| Some(QuickMenuMsg::SettingsListScroll(sc)))
                .child(list_col),
        )
        .child_if(max_scroll > 0.5, || {
            build_scrollbar_thumb(pal, inner_w - 2.0, 0.0, list_view_h, content_h, scroll_y)
        });

    let radii = env.radii();
    column()
        .key("settings-section-body")
        .size((px(SETTINGS_BODY_W), px(panel_h)))
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .padding(px(BODY_PAD))
        .gap(px(HEADER_GAP))
        .child(banner)
        .child(viewport_group)
        .into()
}

/// Powerline-notched section title banner (`>  Section  <`) keyed on `palette.id` and `edge_style`.
fn build_notched_section_banner(
    title: &'static str,
    width: f32,
    env: &HostEnv<'_>,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let surface0 = pal.surface0;
    let surface1 = pal.surface1;
    let accent = pal.accent;
    let edge_style = sina_core::palette::current_edge_style();
    let fillet = sina_core::palette::current_edge_radii().sep_fillet;
    let rounded = fillet > 0.05;

    let ribbon_canvas = canvas(Size::new(px(width), px(HEADER_H)), move |p| {
        let notch = 9.0_f32;
        let mid_y = HEADER_H * 0.5;
        let mut pb = PathBuilder::new();
        if rounded {
            let scale = (fillet / 4.6).clamp(0.25, 2.0);
            let r_outer = (4.0 * scale).min(8.0);
            let r_inner = (3.2 * scale).min(6.4);
            let verts = [
                (0.5, 0.5),
                (width - 0.5, 0.5),
                (width - notch, mid_y),
                (width - 0.5, HEADER_H - 0.5),
                (0.5, HEADER_H - 0.5),
                (notch, mid_y),
            ];
            let radii = [r_outer, r_outer, r_inner, r_outer, r_outer, r_inner];
            let n = verts.len();
            for i in 0..n {
                let prev = verts[(i + n - 1) % n];
                let cur = verts[i];
                let next = verts[(i + 1) % n];
                let in_dx = prev.0 - cur.0;
                let in_dy = prev.1 - cur.1;
                let in_len = (in_dx * in_dx + in_dy * in_dy).sqrt().max(0.001);
                let out_dx = next.0 - cur.0;
                let out_dy = next.1 - cur.1;
                let out_len = (out_dx * out_dx + out_dy * out_dy).sqrt().max(0.001);
                let r = radii[i].min(in_len * 0.42).min(out_len * 0.42);
                let p_in = (cur.0 + in_dx * (r / in_len), cur.1 + in_dy * (r / in_len));
                let p_out = (
                    cur.0 + out_dx * (r / out_len),
                    cur.1 + out_dy * (r / out_len),
                );
                if i == 0 {
                    pb.move_to(px(p_in.0), px(p_in.1));
                } else {
                    pb.line_to(px(p_in.0), px(p_in.1));
                }
                pb.quad_to(px(cur.0), px(cur.1), px(p_out.0), px(p_out.1));
            }
            pb.close();
            p.fill_path(&pb, surface0);
            p.stroke_path(&pb, px(1.0), surface1);

            let d = (3.0 * scale).min(5.2);
            let mut left_accent = PathBuilder::new();
            left_accent
                .move_to(px(3.2), px(2.2))
                .line_to(px(notch + 1.5 - d * 0.65), px(mid_y - d))
                .quad_to(
                    px(notch + 1.5),
                    px(mid_y),
                    px(notch + 1.5 - d * 0.65),
                    px(mid_y + d),
                )
                .line_to(px(3.2), px(HEADER_H - 2.2));
            p.stroke_path(&left_accent, px(1.2), accent);

            let mut right_accent = PathBuilder::new();
            right_accent
                .move_to(px(width - 3.2), px(2.2))
                .line_to(px(width - notch - 1.5 + d * 0.65), px(mid_y - d))
                .quad_to(
                    px(width - notch - 1.5),
                    px(mid_y),
                    px(width - notch - 1.5 + d * 0.65),
                    px(mid_y + d),
                )
                .line_to(px(width - 3.2), px(HEADER_H - 2.2));
            p.stroke_path(&right_accent, px(1.2), accent);
        } else {
            pb.move_to(px(0.5), px(0.5))
                .line_to(px(width - 0.5), px(0.5))
                .line_to(px(width - notch), px(mid_y))
                .line_to(px(width - 0.5), px(HEADER_H - 0.5))
                .line_to(px(0.5), px(HEADER_H - 0.5))
                .line_to(px(notch), px(mid_y))
                .close();
            p.fill_path(&pb, surface0);
            p.stroke_path(&pb, px(1.0), surface1);

            let mut left_accent = PathBuilder::new();
            left_accent
                .move_to(px(2.0), px(1.5))
                .line_to(px(notch + 1.5), px(mid_y))
                .line_to(px(2.0), px(HEADER_H - 1.5));
            p.stroke_path(&left_accent, px(1.2), accent);

            let mut right_accent = PathBuilder::new();
            right_accent
                .move_to(px(width - 2.0), px(1.5))
                .line_to(px(width - notch - 1.5), px(mid_y))
                .line_to(px(width - 2.0), px(HEADER_H - 1.5));
            p.stroke_path(&right_accent, px(1.2), accent);
        }
    })
    .cache_key((
        "settings-banner",
        pal.cache_key_u8(),
        edge_style.id_u8(),
        sina_core::palette::current_rounded_strength(),
        title,
        width.to_bits(),
    ))
    .key("settings-banner-bg");

    stack()
        .key(("settings-header", title))
        .size((px(width), px(HEADER_H)))
        .child(ribbon_canvas)
        .child(
            text(title)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.5))
                .color(pal.text)
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        )
        .into()
}

fn subsection_header(
    sub_idx: usize,
    title: &'static str,
    env: &HostEnv<'_>,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    row()
        .key(("settings-sub", sub_idx, title))
        .size((px(LIST_CONTENT_W), px(SUBSECTION_H)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(container().size((px(2.0), px(10.0))).fill(pal.accent))
        .child(
            text(title.to_ascii_uppercase())
                .font(fonts.ui_semibold.clone())
                .font_size(px(8.5))
                .color(pal.accent),
        )
        .child(container().size((Length::Fill, px(1.0))).fill(pal.surface0))
        .into()
}

fn build_dynamic_section_rows(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    section: SettingsSection,
) -> Vec<Element<QuickMenuMsg>> {
    let groups = group_section_entries(env.settings_entries, section);
    if groups.is_empty() {
        return vec![
            row()
                .key(("settings-empty", section.index()))
                .size((px(LIST_CONTENT_W), px(ROW_H)))
                .align(Align::Center)
                .justify(Justify::Center)
                .child(
                    text("No settings registered in this section")
                        .font(env.fonts.ui.clone())
                        .font_size(px(9.5))
                        .color(env.palette.overlay0),
                )
                .into(),
        ];
    }

    let mut rows = Vec::new();
    let mut row_id = 0usize;

    for (sub_idx, (subsection, entries)) in groups.into_iter().enumerate() {
        rows.push(subsection_header(sub_idx, subsection, env));
        for entry in entries {
            let cur_id = row_id;
            row_id += 1;

            match &entry.control {
                SettingControl::Toggle(checked) => {
                    rows.push(toggle_row(widget, env, cur_id, entry, *checked));
                }
                SettingControl::Stepper {
                    value, min, suffix, ..
                } => {
                    let value_label = if *value == 0 && *min == 0 && *suffix == "s" {
                        String::from("Off")
                    } else {
                        format!("{value}{suffix}")
                    };
                    rows.push(stepper_row(widget, env, cur_id, entry, &value_label));
                }
                SettingControl::Dropdown { selected, options } => {
                    let current_value = options.get(*selected).map_or("", String::as_str);
                    let is_open = widget.settings_ui.open_dropdown.as_deref() == Some(entry.key);
                    rows.push(dropdown_row(
                        widget,
                        env,
                        cur_id,
                        entry,
                        current_value,
                        is_open,
                    ));
                    if is_open && !options.is_empty() {
                        rows.push(dropdown_options_block(
                            widget, env, cur_id, entry.key, options, *selected,
                        ));
                    }
                }
                SettingControl::TextInput {
                    value,
                    placeholder,
                    error,
                } => {
                    rows.push(text_input_row(
                        widget,
                        env,
                        cur_id,
                        entry,
                        value,
                        placeholder,
                    ));
                    if let Some(err) = error {
                        rows.push(
                            row()
                                .key(("settings-text-err", cur_id))
                                .size((px(LIST_CONTENT_W), px(ERROR_LINE_H)))
                                .padding((px(0.0), px(6.0)))
                                .align(Align::Center)
                                .child(
                                    text(marquee_slice(err, 44, 0))
                                        .font(env.fonts.ui.clone())
                                        .font_size(px(9.0))
                                        .color(env.palette.red),
                                )
                                .into(),
                        );
                    }
                }
                SettingControl::Action { button_label } => {
                    let accent = if entry.key.contains("reset") {
                        env.palette.red
                    } else {
                        env.palette.accent
                    };
                    rows.push(action_row(widget, env, cur_id, entry, button_label, accent));
                }
                SettingControl::Info(status) => {
                    rows.push(info_row(env, cur_id, entry, status));
                }
                SettingControl::MetricSlot {
                    id,
                    placement,
                    can_move_up,
                    can_move_down,
                } => {
                    rows.push(metric_slot_row(
                        widget,
                        env,
                        cur_id,
                        entry,
                        MetricSlotView {
                            id: *id,
                            placement: *placement,
                            can_move_up: *can_move_up,
                            can_move_down: *can_move_down,
                        },
                    ));
                }
                _ => {}
            }
        }
    }

    rows
}

struct MetricSlotView {
    id: MetricWidgetId,
    placement: MetricPlacement,
    can_move_up: bool,
    can_move_down: bool,
}

// --- Shared Sharp Control Primitives ---

fn row_shell(
    env: &HostEnv<'_>,
    row_id: usize,
    hovered: bool,
    border_override: Option<Color>,
) -> Container<QuickMenuMsg> {
    let pal = env.palette;
    let radii = env.radii();
    let border = border_override.unwrap_or(if hovered { pal.surface1 } else { pal.surface0 });
    stack()
        .key(("settings-row", row_id))
        .size((px(LIST_CONTENT_W), px(ROW_H)))
        .fill(pal.mantle)
        .border(px(1.0), border)
        .corner_radius(px(radii.control))
}

fn row_label_bounded(
    env: &HostEnv<'_>,
    label: &str,
    color: Color,
    max_w: f32,
) -> Element<QuickMenuMsg> {
    text(label.to_owned())
        .font(env.fonts.ui.clone())
        .font_size(px(10.5))
        .color(color)
        .size((px(max_w.max(40.0)), Length::Auto))
        .max_lines(1)
        .overflow(TextOverflow::EllipsisEnd)
        .position(Position::absolute(px(8.0), px(ROW_H * 0.5)))
        .anchor(ElementAnchor::CenterLeft)
        .into()
}

fn toggle_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    checked: bool,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let target = QuickMenuHover::SettingsRow(row_id);
    let hovered = widget.hovered == target;

    let track_w = 34.0_f32;
    let track_h = 16.0_f32;
    let thumb_w = 12.0_f32;
    let thumb_h = 10.0_f32;
    let thumb_x = if checked {
        track_w - thumb_w - 3.0
    } else {
        3.0
    };
    let track_border = if checked { pal.accent } else { pal.surface1 };
    let thumb_col = if checked { pal.accent } else { pal.overlay0 };

    let radii = env.radii();
    let switch_spec =
        TransitionSpec::tween(std::time::Duration::from_millis(140), Easing::CubicOut);
    let switch = stack()
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .size((px(track_w), px(track_h)))
        .fill(pal.crust)
        .border(px(1.0), track_border)
        .corner_radius(px(radii.chip))
        .child(
            container()
                .key(("settings-switch-thumb", row_id))
                .position(Position::absolute(px(3.0), px(3.0)))
                .transform(Transform::identity().translate(px(thumb_x - 3.0), px(0.0)))
                .transition_transform(switch_spec)
                .size((px(thumb_w), px(thumb_h)))
                .corner_radius(px((radii.chip - 1.0).max(0.0)))
                .fill(thumb_col)
                .transition_fill(switch_spec),
        );

    row_shell(env, row_id, hovered, None)
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(target))
        .on_leave(QuickMenuMsg::Leave(target))
        .on_click(QuickMenuMsg::SettingToggle { key: entry.key })
        .child(row_label_bounded(
            env,
            &entry.label,
            if hovered { pal.text } else { pal.subtext1 },
            LIST_CONTENT_W - track_w - 24.0,
        ))
        .child(switch)
        .into()
}

fn text_input_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    value: &str,
    placeholder: &'static str,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let active = widget
        .settings_ui
        .active_text_input
        .as_ref()
        .filter(|a| a.key == entry.key);
    let focused = active.is_some();
    let display = active.map_or_else(|| value.to_owned(), |a| a.input.display_text());
    let is_empty = display.is_empty();

    let input_w = 136.0_f32;
    let input_h = 22.0_f32;
    let inner_w = input_w - 10.0;
    let cursor_x = active.map_or(0.0, |a| a.cursor_x);

    let field = build_panned_text_field(PannedTextFieldSpec {
        display_text: if is_empty { "" } else { &display },
        placeholder,
        font: fonts.ui.clone(),
        font_size: 9.5,
        text_color: pal.text,
        placeholder_color: pal.overlay0,
        caret_color: pal.accent,
        inner_width: inner_w,
        height: input_h - 2.0,
        cursor_x,
        focused,
    });

    let radii = env.radii();
    let input_box = row()
        .key(("settings-text-input", row_id))
        .size((px(input_w), px(input_h)))
        .padding((px(0.0), px(5.0)))
        .align(Align::Center)
        .fill(pal.crust)
        .border(px(1.0), if focused { pal.accent } else { pal.surface1 })
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Text)
        .on_click(QuickMenuMsg::SettingTextFocus {
            key: entry.key,
            initial: value.to_owned(),
        })
        .child(field);

    let apply_target = QuickMenuHover::SettingsTextApply(row_id);
    let apply_hovered = widget.hovered == apply_target;
    let apply_btn = row()
        .key(("settings-text-apply", row_id))
        .size((px(22.0), px(input_h)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if apply_hovered {
            pal.surface0
        } else {
            pal.crust
        })
        .border(
            px(1.0),
            if apply_hovered {
                pal.green
            } else {
                pal.surface1
            },
        )
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(apply_target))
        .on_leave(QuickMenuMsg::Leave(apply_target))
        .on_click(QuickMenuMsg::SettingTextApply { key: entry.key })
        .child(
            text("\u{f00c}")
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if apply_hovered {
                    pal.green
                } else {
                    pal.subtext1
                }),
        );

    let clear_target = QuickMenuHover::SettingsTextClear(row_id);
    let clear_hovered = widget.hovered == clear_target;
    let clear_btn = row()
        .key(("settings-text-clear", row_id))
        .size((px(22.0), px(input_h)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if clear_hovered {
            pal.surface0
        } else {
            pal.crust
        })
        .border(px(1.0), if clear_hovered { pal.red } else { pal.surface1 })
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(clear_target))
        .on_leave(QuickMenuMsg::Leave(clear_target))
        .on_click(QuickMenuMsg::SettingTextClear { key: entry.key })
        .child(
            text("\u{f00d}")
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if clear_hovered { pal.red } else { pal.subtext1 }),
        );

    let controls_w = input_w + 4.0 + 22.0 + 4.0 + 22.0;
    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(input_box)
        .child(apply_btn)
        .child(clear_btn);

    row_shell(env, row_id, focused, focused.then_some(pal.accent))
        .child(row_label_bounded(
            env,
            &entry.label,
            if focused { pal.text } else { pal.subtext1 },
            LIST_CONTENT_W - controls_w - 22.0,
        ))
        .child(controls)
        .into()
}

fn action_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    button_label: &'static str,
    accent: Color,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let target = QuickMenuHover::SettingsAction(row_id);
    let hovered = widget.hovered == target;

    let radii = env.radii();
    let btn = row()
        .key(("settings-action", row_id))
        .size((px(92.0), px(20.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if hovered { pal.surface0 } else { pal.crust })
        .border(px(1.0), if hovered { accent } else { pal.surface1 })
        .corner_radius(px(radii.control))
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(target))
        .on_leave(QuickMenuMsg::Leave(target))
        .on_click(QuickMenuMsg::SettingAction { key: entry.key })
        .child(
            text(button_label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(if hovered { accent } else { pal.text }),
        );

    row_shell(env, row_id, hovered, None)
        .child(row_label_bounded(
            env,
            &entry.label,
            if hovered { pal.text } else { pal.subtext1 },
            LIST_CONTENT_W - 92.0 - 24.0,
        ))
        .child(btn)
        .into()
}

fn info_row(
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    status: &str,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let badge = row()
        .key(("settings-info-badge", row_id))
        .size((Length::Auto, px(20.0)))
        .padding((px(0.0), px(8.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(pal.crust)
        .border(px(1.0), pal.surface0)
        .corner_radius(px(env.radii().control))
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(
            text(status.to_owned())
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .color(pal.overlay0),
        );

    row_shell(env, row_id, false, None)
        .child(row_label_bounded(
            env,
            &entry.label,
            pal.overlay0,
            LIST_CONTENT_W - 130.0,
        ))
        .child(badge)
        .into()
}

fn dropdown_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    current_value: &str,
    is_open: bool,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let target = QuickMenuHover::SettingsRow(row_id);
    let hovered = widget.hovered == target;
    let caret = if is_open { "\u{f0d8}" } else { "\u{f0d7}" };

    let radii = env.radii();
    let trigger = stack()
        .size((px(DROPDOWN_BOX_W), px(22.0)))
        .fill(if is_open || hovered {
            pal.surface0
        } else {
            pal.crust
        })
        .border(px(1.0), if is_open { pal.accent } else { pal.surface1 })
        .corner_radius(px(radii.control))
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(
            text(current_value.to_owned())
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(if is_open { pal.accent } else { pal.text })
                .size((px(DROPDOWN_BOX_W - 24.0), Length::Auto))
                .max_lines(1)
                .overflow(TextOverflow::EllipsisEnd)
                .position(Position::absolute(px(8.0), px(11.0)))
                .anchor(ElementAnchor::CenterLeft),
        )
        .child(
            text(caret)
                .font(fonts.ui.clone())
                .font_size(px(9.5))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if is_open { pal.accent } else { pal.subtext1 })
                .position(Position::absolute(px(DROPDOWN_BOX_W - 8.0), px(11.0)))
                .anchor(ElementAnchor::CenterRight),
        );

    row_shell(env, row_id, hovered, is_open.then_some(pal.accent))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(target))
        .on_leave(QuickMenuMsg::Leave(target))
        .on_click(QuickMenuMsg::SettingToggleDropdown { key: entry.key })
        .child(row_label_bounded(
            env,
            &entry.label,
            if is_open || hovered {
                pal.text
            } else {
                pal.subtext1
            },
            LIST_CONTENT_W - DROPDOWN_BOX_W - 24.0,
        ))
        .child(trigger)
        .into()
}

fn dropdown_options_block(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    key: &'static str,
    options: &[String],
    active_index: usize,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let block_h = (options.len() as f32) * DROPDOWN_OPT_H
        + (options.len().saturating_sub(1) as f32) * DROPDOWN_OPT_GAP;

    let radii = env.radii();
    let opts = options.iter().enumerate().map(|(idx, opt_label)| {
        let target = QuickMenuHover::SettingsDropdownOpt(row_id, idx);
        let hovered = widget.hovered == target;
        let selected = idx == active_index;
        let bg = if selected || hovered {
            pal.surface0
        } else {
            pal.crust
        };
        let border = if selected {
            pal.accent
        } else if hovered {
            pal.surface1
        } else {
            pal.surface0
        };
        let fg = if selected {
            pal.accent
        } else if hovered {
            pal.text
        } else {
            pal.subtext1
        };

        row()
            .key(("settings-dd-opt", row_id, idx))
            .size((px(DROPDOWN_BOX_W), px(DROPDOWN_OPT_H)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(bg)
            .border(px(1.0), border)
            .corner_radius(px(radii.control))
            .outline(if selected {
                Outline::new(px(1.0), pal.accent.with_opacity(0.45)).offset(px(1.0))
            } else {
                Outline::NONE
            })
            .transition_outline(sina_ui::popup_shell::focus_outline_transition())
            .cursor(CursorShape::Pointer)
            .on_hover(QuickMenuMsg::Hover(target))
            .on_leave(QuickMenuMsg::Leave(target))
            .on_click(QuickMenuMsg::SettingSelectDropdown { key, index: idx })
            .child(
                text(opt_label.clone())
                    .font(if selected {
                        fonts.ui_semibold.clone()
                    } else {
                        fonts.ui.clone()
                    })
                    .font_size(px(9.5))
                    .color(fg),
            )
    });

    let opt_col = column()
        .size((px(DROPDOWN_BOX_W), px(block_h)))
        .gap(px(DROPDOWN_OPT_GAP))
        .position(Position::absolute(px(LIST_CONTENT_W - 8.0), px(0.0)))
        .anchor(ElementAnchor::TopRight)
        .children(opts);

    stack()
        .key(("settings-dd-block", row_id))
        .size((px(LIST_CONTENT_W), px(block_h)))
        .child(opt_col)
        .into()
}

fn stepper_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    value_label: &str,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let minus_target = QuickMenuHover::SettingsStepperMinus(row_id);
    let plus_target = QuickMenuHover::SettingsStepperPlus(row_id);
    let minus_hovered = widget.hovered == minus_target;
    let plus_hovered = widget.hovered == plus_target;
    let key = entry.key;

    let step_btn = |key_tag: &'static str,
                    glyph: &'static str,
                    target: QuickMenuHover,
                    hovered: bool,
                    delta: i32| {
        row()
            .key((key_tag, row_id))
            .size((px(22.0), px(22.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(if hovered { pal.surface0 } else { pal.crust })
            .border(px(1.0), if hovered { pal.accent } else { pal.surface1 })
            .corner_radius(px(env.radii().control))
            .cursor(CursorShape::Pointer)
            .on_hover(QuickMenuMsg::Hover(target))
            .on_leave(QuickMenuMsg::Leave(target))
            .on_click(QuickMenuMsg::SettingStep { key, delta })
            .child(
                text(glyph)
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(11.0))
                    .color(if hovered { pal.accent } else { pal.text }),
            )
    };

    let val_box = row()
        .size((px(58.0), px(22.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(pal.crust)
        .border(px(1.0), pal.surface1)
        .corner_radius(px(env.radii().control))
        .child(
            text(value_label.to_owned())
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(pal.text),
        );

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(step_btn(
            "settings-step-m",
            "-",
            minus_target,
            minus_hovered,
            -1,
        ))
        .child(val_box)
        .child(step_btn(
            "settings-step-p",
            "+",
            plus_target,
            plus_hovered,
            1,
        ));

    row_shell(env, row_id, minus_hovered || plus_hovered, None)
        .child(row_label_bounded(
            env,
            &entry.label,
            if minus_hovered || plus_hovered {
                pal.text
            } else {
                pal.subtext1
            },
            LIST_CONTENT_W - 110.0 - 24.0,
        ))
        .child(controls)
        .into()
}

/// Unified reorderable metric row: `[ Label ]  [ Bar | Drawer | Off ]  [ up ] [ down ]`.
fn metric_slot_row(
    widget: &QuickMenuWidget,
    env: &HostEnv<'_>,
    row_id: usize,
    entry: &SettingEntry,
    slot: MetricSlotView,
) -> Element<QuickMenuMsg> {
    let pal = env.palette;
    let fonts = env.fonts;
    let place_target = QuickMenuHover::SettingsMetricPlace(row_id);
    let up_target = QuickMenuHover::SettingsMetricUp(row_id);
    let down_target = QuickMenuHover::SettingsMetricDown(row_id);
    let place_hovered = widget.hovered == place_target;
    let up_hovered = widget.hovered == up_target;
    let down_hovered = widget.hovered == down_target;
    let key = entry.key;

    let (place_accent, place_border) = match slot.placement {
        MetricPlacement::Bar => (pal.accent, pal.accent),
        MetricPlacement::Drawer => (pal.blue, pal.blue),
        MetricPlacement::Hidden => (pal.overlay0, pal.surface1),
    };

    let radii = env.radii();
    let place_btn = row()
        .key(("settings-metric-place", slot.id as usize))
        .size((px(56.0), px(22.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .fill(if place_hovered {
            pal.surface0
        } else {
            pal.crust
        })
        .border(px(1.0), place_border)
        .corner_radius(px(radii.control))
        .cursor(CursorShape::Pointer)
        .on_hover(QuickMenuMsg::Hover(place_target))
        .on_leave(QuickMenuMsg::Leave(place_target))
        .on_click(QuickMenuMsg::SettingCycleMetric { key, id: slot.id })
        .child(
            text(slot.placement.label())
                .font(fonts.ui_semibold.clone())
                .font_size(px(9.5))
                .color(place_accent),
        );

    let arrow_btn = |key_tag: &'static str,
                     glyph: &'static str,
                     target: QuickMenuHover,
                     hovered: bool,
                     enabled: bool,
                     delta: i32| {
        row()
            .key((key_tag, slot.id as usize))
            .size((px(20.0), px(22.0)))
            .align(Align::Center)
            .justify(Justify::Center)
            .fill(if enabled && hovered {
                pal.surface0
            } else {
                pal.crust
            })
            .border(
                px(1.0),
                if enabled && hovered {
                    pal.accent
                } else if enabled {
                    pal.surface1
                } else {
                    pal.surface0
                },
            )
            .corner_radius(px(radii.control))
            .child(
                text(glyph)
                    .font(fonts.ui.clone())
                    .font_size(px(9.5))
                    .bounds_mode(TextBoundsMode::Optical)
                    .color(if !enabled {
                        pal.surface1
                    } else if hovered {
                        pal.accent
                    } else {
                        pal.subtext1
                    }),
            )
            .when(enabled, |btn| {
                btn.cursor(CursorShape::Pointer)
                    .on_hover(QuickMenuMsg::Hover(target))
                    .on_leave(QuickMenuMsg::Leave(target))
                    .on_click(QuickMenuMsg::SettingMoveMetric {
                        key,
                        id: slot.id,
                        delta,
                    })
            })
    };

    let controls = row()
        .size(Size::auto())
        .gap(px(4.0))
        .align(Align::Center)
        .position(Position::absolute(
            px(LIST_CONTENT_W - 8.0),
            px(ROW_H * 0.5),
        ))
        .anchor(ElementAnchor::CenterRight)
        .child(place_btn)
        .child(arrow_btn(
            "settings-metric-up",
            "\u{f0d8}",
            up_target,
            up_hovered,
            slot.can_move_up,
            -1,
        ))
        .child(arrow_btn(
            "settings-metric-dn",
            "\u{f0d7}",
            down_target,
            down_hovered,
            slot.can_move_down,
            1,
        ));

    let any_hover =
        place_hovered || (slot.can_move_up && up_hovered) || (slot.can_move_down && down_hovered);
    let label_col = if slot.placement == MetricPlacement::Hidden {
        pal.overlay0
    } else if any_hover {
        pal.text
    } else {
        pal.subtext1
    };

    row_shell(env, row_id, any_hover, None)
        .child(row_label_bounded(
            env,
            &entry.label,
            label_col,
            LIST_CONTENT_W - 140.0,
        ))
        .child(controls)
        .into()
}
