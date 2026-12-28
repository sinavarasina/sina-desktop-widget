//! UDisks2 theme-aware disk management popup overlay surface (Mount, Unmount, LUKS Unlock/Lock,
//! Eject, Power Off, and Polkit-backed error feedback). Core OS system partitions (`/`, `/boot`,
//! EFI) are hidden by default and rendered in a separate card when toggled on.

use sina_core::palette::ThemePalette;
use sina_core::types::ThemeFonts;
use sina_core::widget::HostEnv;
use sina_ui::text::marquee_slice;
use sina_ui::text_input::{PannedTextFieldSpec, build_panned_text_field, compute_input_pan};
use sina_ui::theme::POPUP_TOP_MARGIN;
use waywi::dbus::{UDisksBlockDevice, UDisksDrive, UDisksSnapshot};
use waywi::prelude::*;

use crate::state::{DiskMenuAction, DiskUiState};
use crate::{DiskMsg, DiskPopupHover, DiskWidget};

pub const DISK_POPUP_WIDTH: f32 = 340.0;
const DISK_HEADER_HEIGHT: f32 = 32.0;
const DISK_SYS_HEADER_HEIGHT: f32 = 22.0;
const DISK_UNLOCK_BAR_HEIGHT: f32 = 32.0;
const DISK_ROW_HEIGHT: f32 = 38.0;
const DISK_ROW_GAP: f32 = 4.0;
const DISK_CARD_GAP: f32 = 6.0;
const DISK_VISIBLE_ROWS: usize = 6;
const DISK_PAD: f32 = 10.0;

pub(crate) fn build_disk_popup_surface(
    widget: &DiskWidget,
    env: &HostEnv<'_>,
) -> LayerSurface<DiskMsg> {
    let palette = env.palette;
    let fonts = env.fonts;
    let udisks = widget.effective_udisks(env);
    let ease = widget.ui.popup_progress();

    let user_blocks = DiskUiState::user_blocks(udisks);
    let sys_blocks = DiskUiState::system_blocks(udisks);
    let show_sys_card = widget.ui.show_system && !sys_blocks.is_empty();

    let (main_card, main_h) = build_main_card(
        widget,
        palette,
        fonts,
        udisks,
        &user_blocks,
        sys_blocks.len(),
    );
    let (sys_card, sys_h) = if show_sys_card {
        let (card, h) = build_system_card(widget, palette, fonts, udisks, &sys_blocks);
        (Some(card), h)
    } else {
        (None, 0.0)
    };

    let full_height = if sys_card.is_some() {
        main_h + DISK_CARD_GAP + sys_h
    } else {
        main_h
    };
    let animated_h = (full_height * ease).max(1.0);
    let slide_offset = (1.0 - ease) * -14.0;
    let animated_y = (POPUP_TOP_MARGIN + slide_offset).max(0.0);

    let max_left = (env.viewport.bar_width - DISK_POPUP_WIDTH - 8.0).max(8.0);
    let left_x = widget.ui.popup_left_x.clamp(8.0, max_left);

    let popup_col = column()
        .size((px(DISK_POPUP_WIDTH), px(full_height)))
        .gap(px(DISK_CARD_GAP))
        .child(main_card)
        .maybe_child(sys_card);

    let animated_box = stack()
        .key("disk-popup-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(DISK_POPUP_WIDTH), px(animated_h)))
        .clip(ease < 0.99)
        .on_pointer_down(|_| None)
        .child(popup_col);

    let backdrop = stack()
        .key("disk-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(DiskMsg::ClosePopup))
        .child(animated_box);

    LayerSurface::floating("bar-disk-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(env.viewport.surface_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(if widget.ui.unlock_target.is_some() {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        })
        .background(Color::TRANSPARENT)
        .on_close(DiskMsg::ClosePopup)
        .on_key(|ev| Some(DiskMsg::UnlockKey(ev)))
        .on_ime(|ev| Some(DiskMsg::UnlockIme(ev)))
        .when(widget.ui.unlock_target.is_some(), |s| {
            let (_, caret_x) = compute_input_pan(widget.ui.unlock_cursor_x, 160.0);
            let cursor_rect = Bounds::new(
                px(left_x + DISK_PAD + 24.0 + caret_x),
                px(animated_y + DISK_PAD + DISK_HEADER_HEIGHT + 6.0),
                px(2.0),
                px(DISK_UNLOCK_BAR_HEIGHT),
            );
            let ime_cfg = ImeConfig::enabled()
                .from_text_input(&widget.ui.unlock_input)
                .cursor_rect(cursor_rect);
            s.ime(ime_cfg)
        })
        .child(backdrop)
}

fn build_main_card(
    widget: &DiskWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    udisks: &UDisksSnapshot,
    user_blocks: &[&UDisksBlockDevice],
    sys_count: usize,
) -> (Element<DiskMsg>, f32) {
    let visible_count = user_blocks.len().clamp(1, DISK_VISIBLE_ROWS);
    let body_height = if user_blocks.is_empty() {
        40.0
    } else {
        (visible_count as f32) * DISK_ROW_HEIGHT
            + (visible_count.saturating_sub(1) as f32) * DISK_ROW_GAP
    };
    let unlock_extra = if widget.ui.unlock_target.is_some() {
        DISK_UNLOCK_BAR_HEIGHT + 6.0
    } else {
        0.0
    };
    let err_extra = if widget.ui.last_error.is_some() {
        24.0
    } else {
        0.0
    };
    let card_h = DISK_PAD * 2.0 + DISK_HEADER_HEIGHT + 6.0 + unlock_extra + err_extra + body_height;

    let list_col = column()
        .size((Length::Fill, px(body_height)))
        .gap(px(DISK_ROW_GAP))
        .clip(true)
        .on_scroll(|sc| Some(DiskMsg::PopupScroll(sc)))
        .apply(|col| {
            if user_blocks.is_empty() {
                col.child(
                    row()
                        .key("disk-empty")
                        .size((Length::Fill, px(36.0)))
                        .padding((px(0.0), px(8.0)))
                        .align(Align::Center)
                        .child(
                            text("No removable or data drives")
                                .font(fonts.ui.clone())
                                .font_size(px(11.0))
                                .color(palette.overlay0),
                        ),
                )
            } else {
                let max_start = user_blocks.len().saturating_sub(DISK_VISIBLE_ROWS);
                let start = widget.ui.scroll_index.min(max_start);
                col.children(
                    user_blocks
                        .iter()
                        .skip(start)
                        .take(DISK_VISIBLE_ROWS)
                        .enumerate()
                        .map(|(offset, block)| {
                            let idx = start + offset;
                            if widget.ui.menu_path.as_deref() == Some(block.object_path.as_str()) {
                                build_device_menu(widget, palette, fonts, udisks, block, idx)
                            } else {
                                build_device_row(widget, palette, fonts, udisks, block, idx)
                            }
                        }),
                )
            }
        });

    let radii = sina_core::palette::current_edge_radii();
    let card = column()
        .key("disk-main-card")
        .size((px(DISK_POPUP_WIDTH), px(card_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .padding(px(DISK_PAD))
        .gap(px(6.0))
        .child(build_header(widget, palette, fonts, sys_count))
        .child_if(widget.ui.unlock_target.is_some(), || {
            build_unlock_bar(widget, palette, fonts)
        })
        .when_some(widget.ui.last_error.as_ref(), |c, err| {
            c.child(
                row()
                    .key("disk-err-banner")
                    .size((Length::Fill, px(18.0)))
                    .align(Align::Center)
                    .clip(true)
                    .child(
                        text(err.clone())
                            .font(fonts.ui.clone())
                            .font_size(px(10.0))
                            .color(palette.red)
                            .ellipsis()
                            .max_lines(1),
                    ),
            )
        })
        .child(list_col)
        .into();

    (card, card_h)
}

/// Separate card for core OS system partitions (`/`, `/boot`, EFI).
fn build_system_card(
    widget: &DiskWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    udisks: &UDisksSnapshot,
    sys_blocks: &[&UDisksBlockDevice],
) -> (Element<DiskMsg>, f32) {
    let count = sys_blocks.len();
    let list_h = (count as f32) * DISK_ROW_HEIGHT + (count.saturating_sub(1) as f32) * DISK_ROW_GAP;
    let card_h = DISK_PAD * 2.0 + DISK_SYS_HEADER_HEIGHT + 6.0 + list_h;

    let list_col = column()
        .size((Length::Fill, px(list_h)))
        .gap(px(DISK_ROW_GAP))
        .children(sys_blocks.iter().enumerate().map(|(i, block)| {
            let hover_idx = 1000 + i;
            if widget.ui.menu_path.as_deref() == Some(block.object_path.as_str()) {
                build_device_menu(widget, palette, fonts, udisks, block, hover_idx)
            } else {
                build_device_row(widget, palette, fonts, udisks, block, hover_idx)
            }
        }));

    let radii = sina_core::palette::current_edge_radii();
    let card = column()
        .key("disk-system-card")
        .size((px(DISK_POPUP_WIDTH), px(card_h)))
        .fill(palette.crust)
        .border(px(1.0), palette.surface1)
        .corner_radius(px(radii.card))
        .shadow(sina_ui::popup_shell::popup_drop_shadow())
        .clip(radii.is_rounded())
        .padding(px(DISK_PAD))
        .gap(px(6.0))
        .child(
            row()
                .size((Length::Fill, px(DISK_SYS_HEADER_HEIGHT)))
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text("\u{f071}")
                        .font(fonts.ui.clone())
                        .font_size(px(10.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(palette.red),
                )
                .child(
                    text("System Partitions")
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(10.5))
                        .color(palette.subtext1),
                ),
        )
        .child(list_col)
        .into();

    (card, card_h)
}

fn build_header(
    widget: &DiskWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    sys_count: usize,
) -> Element<DiskMsg> {
    let refresh_hovered = widget.hover == DiskPopupHover::Refresh;
    let refresh_btn = stack()
        .key("disk-refresh-btn")
        .size((px(24.0), px(24.0)))
        .fill(if refresh_hovered {
            palette.surface0
        } else {
            palette.mantle
        })
        .border(
            px(1.0),
            if refresh_hovered {
                palette.accent
            } else {
                palette.surface1
            },
        )
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .cursor(CursorShape::Pointer)
        .on_hover(DiskMsg::PopupHover(DiskPopupHover::Refresh))
        .on_leave(DiskMsg::PopupLeave(DiskPopupHover::Refresh))
        .on_click(DiskMsg::Refresh)
        .child(
            text("\u{f021}")
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if refresh_hovered {
                    palette.accent
                } else {
                    palette.subtext1
                })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        );

    let left_row = row()
        .size((Length::Auto, px(DISK_HEADER_HEIGHT)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text("\u{f0a0} Disks")
                .font(fonts.ui_bold.clone())
                .font_size(px(12.0))
                .color(palette.accent),
        )
        .child(header_btn(
            palette,
            fonts,
            "disk-auto-toggle-btn",
            "Auto",
            DiskPopupHover::AutoMountToggle,
            widget.hover == DiskPopupHover::AutoMountToggle,
            widget.config.auto_mount_removable,
            palette.teal,
            DiskMsg::ToggleAutoMount,
        ))
        .child_if(sys_count > 0, || {
            header_btn(
                palette,
                fonts,
                "disk-sys-toggle-btn",
                "System",
                DiskPopupHover::SystemToggle,
                widget.hover == DiskPopupHover::SystemToggle,
                widget.ui.show_system,
                palette.red,
                DiskMsg::ToggleSystem,
            )
        });

    row()
        .size((Length::Fill, px(DISK_HEADER_HEIGHT)))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(left_row)
        .child(refresh_btn)
        .into()
}

fn build_unlock_bar(
    widget: &DiskWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
) -> Element<DiskMsg> {
    let masked = widget.ui.masked_unlock_text();
    let placeholder = format!("LUKS passphrase for {}...", widget.ui.unlock_label);
    let is_empty = masked.is_empty();

    let unlock_btn = menu_btn(
        palette,
        fonts,
        "disk-unlock-submit",
        "Unlock",
        DiskPopupHover::UnlockSubmit,
        widget.hover == DiskPopupHover::UnlockSubmit,
        palette.green,
        DiskMsg::UnlockSubmit,
    );
    let cancel_btn = menu_btn(
        palette,
        fonts,
        "disk-unlock-cancel",
        "Cancel",
        DiskPopupHover::UnlockCancel,
        widget.hover == DiskPopupHover::UnlockCancel,
        palette.red,
        DiskMsg::UnlockCancel,
    );

    row()
        .key("disk-unlock-bar")
        .size((Length::Fill, px(DISK_UNLOCK_BAR_HEIGHT)))
        .fill(palette.mantle)
        .border(px(1.0), palette.accent)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .shadow(sina_ui::popup_shell::input_inset_shadow())
        .outline(Outline::new(px(1.0), palette.accent.with_opacity(0.45)).offset(px(1.0)))
        .transition_outline(sina_ui::popup_shell::focus_outline_transition())
        .padding((px(0.0), px(8.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text("\u{f023}")
                .font(fonts.ui.clone())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(palette.accent),
        )
        .child(build_panned_text_field(PannedTextFieldSpec {
            display_text: if is_empty { "" } else { &masked },
            placeholder: &placeholder,
            font: fonts.ui.clone(),
            font_size: 10.5,
            text_color: palette.text,
            placeholder_color: palette.overlay0,
            caret_color: palette.accent,
            inner_width: 160.0,
            height: 18.0,
            cursor_x: widget.ui.unlock_cursor_x,
            focused: true,
        }))
        .child(unlock_btn)
        .child(cancel_btn)
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "Header toggle button builder takes palette, fonts, hover target, active flag, accent, and click msg"
)]
fn header_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: DiskPopupHover,
    hovered: bool,
    active: bool,
    active_col: Color,
    on_click: DiskMsg,
) -> Element<DiskMsg> {
    let bg = if active {
        palette.surface1
    } else if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let fg = if active { active_col } else { palette.subtext1 };
    let border_col = if active { active_col } else { palette.surface1 };

    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), border_col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(3.0), px(8.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(DiskMsg::PopupHover(target))
        .on_leave(DiskMsg::PopupLeave(target))
        .on_click(on_click)
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.5))
                .color(fg),
        )
        .into()
}

#[expect(
    clippy::too_many_arguments,
    reason = "Context menu button builder takes palette, fonts, hover target, accent, and click msg"
)]
fn menu_btn(
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    key: &'static str,
    label: &'static str,
    target: DiskPopupHover,
    hovered: bool,
    accent: Color,
    on_click: DiskMsg,
) -> Element<DiskMsg> {
    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };

    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), accent)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(2.0), px(6.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(DiskMsg::PopupHover(target))
        .on_leave(DiskMsg::PopupLeave(target))
        .on_click(on_click)
        .on_scroll(|sc| Some(DiskMsg::PopupScroll(sc)))
        .child(
            text(label)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(accent),
        )
        .into()
}

fn resolve_pending<'a>(
    ui: &'a DiskUiState,
    udisks: &UDisksSnapshot,
    block: &UDisksBlockDevice,
) -> Option<&'a str> {
    if let Some(op) = ui.pending_ops.get(&block.object_path) {
        return Some(*op);
    }
    if let Some(ref backing) = block.crypto_backing_device
        && let Some(op) = ui.pending_ops.get(backing)
    {
        return Some(*op);
    }
    if let Some(drive) = udisks.drive_for_block(block)
        && let Some(op) = ui.pending_ops.get(&drive.object_path)
    {
        return Some(*op);
    }
    None
}

fn build_device_row(
    widget: &DiskWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    udisks: &UDisksSnapshot,
    block: &UDisksBlockDevice,
    idx: usize,
) -> Element<DiskMsg> {
    let hovered = widget.hover == DiskPopupHover::Device(idx);
    let pending_op = resolve_pending(&widget.ui, udisks, block);
    let drive = udisks.drive_for_block(block);
    let is_removable = drive.is_some_and(|d| d.removable || d.is_usb());

    let bg = if hovered {
        palette.surface0
    } else {
        palette.mantle
    };
    let border_col = if pending_op.is_some() {
        palette.accent
    } else if block.is_mounted() {
        palette.blue
    } else if is_removable {
        palette.surface1
    } else {
        palette.surface0
    };

    let icon = if block.is_encrypted && !block.is_unlocked() {
        "\u{f023}"
    } else if drive.is_some_and(UDisksDrive::is_usb) {
        "\u{f287}"
    } else if is_removable {
        "\u{f07c}"
    } else {
        "\u{f0a0}"
    };

    let dev_short = block
        .device
        .strip_prefix("/dev/")
        .unwrap_or(block.device.as_str());
    let size_gb = block.size_bytes as f64 / 1_000_000_000.0;
    let label = block.display_label();
    let title_raw = if label != block.device && label != block.preferred_device {
        format!("{label} ({dev_short} · {size_gb:.1}G)")
    } else if let Some(d) = drive
        && !d.display_name().is_empty()
    {
        format!("{} ({dev_short} · {size_gb:.1}G)", d.display_name())
    } else {
        format!("{dev_short} ({size_gb:.1}G {})", block.id_type)
    };
    let (status_text, status_col) = if let Some(op) = pending_op {
        let label = match op {
            "mounting" => "Mounting",
            "unmounting" => "Unmounting",
            "unlocking" => "Unlocking",
            "locking" => "Locking",
            "ejecting" => "Ejecting",
            "powering off" => "Powering Off",
            other => other,
        };
        (
            format!("{label}{}", widget.ui.pending_dots()),
            palette.accent,
        )
    } else if block.is_mounted() {
        let mp = block.mount_points.first().map_or("/", String::as_str);
        let mp_short = if mp == "/" {
            String::from("Mounted /")
        } else {
            let tail = mp.rsplit('/').next().unwrap_or(mp);
            let compact: String = if tail.chars().count() > 11 {
                let prefix: String = tail.chars().take(10).collect();
                format!("{prefix}\u{2026}")
            } else {
                tail.to_owned()
            };
            format!("/{compact}")
        };
        (mp_short, palette.green)
    } else if block.is_encrypted && !block.is_unlocked() {
        (String::from("Locked"), palette.accent)
    } else {
        (String::from("Mount"), palette.subtext1)
    };

    let path = block.object_path.clone();
    let radii = sina_core::palette::current_edge_radii();
    row()
        .key(("disk-dev", idx))
        .size((Length::Fill, px(DISK_ROW_HEIGHT)))
        .fill(bg)
        .border(px(1.0), border_col)
        .corner_radius(px(radii.control))
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .clip(true)
        .cursor(CursorShape::Pointer)
        .on_hover(DiskMsg::PopupHover(DiskPopupHover::Device(idx)))
        .on_leave(DiskMsg::PopupLeave(DiskPopupHover::Device(idx)))
        .on_pointer_down(move |ev| {
            Some(DiskMsg::DevicePointerDown {
                path: path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(DiskMsg::PopupScroll(sc)))
        .child(
            text(icon)
                .font(fonts.ui.clone())
                .font_size(px(12.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if block.is_mounted() || is_removable {
                    palette.accent
                } else {
                    palette.overlay0
                }),
        )
        .child(
            stack()
                .size((Length::Fill, px(16.0)))
                .flex(1.0)
                .clip(true)
                .child(
                    text(title_raw)
                        .font(fonts.ui_semibold.clone())
                        .font_size(px(11.0))
                        .color(palette.text)
                        .ellipsis()
                        .max_lines(1)
                        .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
                        .anchor(ElementAnchor::CenterLeft),
                ),
        )
        .child(
            text(status_text)
                .font(fonts.ui_semibold.clone())
                .font_size(px(10.0))
                .color(status_col)
                .max_lines(1),
        )
        .into()
}

fn build_device_menu(
    widget: &DiskWidget,
    palette: &ThemePalette,
    fonts: &ThemeFonts,
    udisks: &UDisksSnapshot,
    block: &UDisksBlockDevice,
    idx: usize,
) -> Element<DiskMsg> {
    let drive = udisks.drive_for_block(block);
    let can_eject = drive.is_some_and(|d| d.ejectable || d.removable);
    let can_power_off = drive.is_some_and(|d| d.can_power_off);
    let has_crypto = block.is_encrypted || block.crypto_backing_device.is_some();

    let dev_short = block
        .device
        .strip_prefix("/dev/")
        .unwrap_or(block.device.as_str());
    let name_text = marquee_slice(dev_short, 8, widget.ui.marquee_tick);

    let toggle_path = block.object_path.clone();
    let border_col = if block.is_mounted() {
        palette.blue
    } else {
        palette.surface1
    };

    row()
        .key(("disk-dev-menu", idx))
        .size((Length::Fill, px(DISK_ROW_HEIGHT)))
        .fill(palette.mantle)
        .border(px(1.0), border_col)
        .corner_radius(px(sina_core::palette::current_edge_radii().control))
        .padding((px(0.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .on_hover(DiskMsg::PopupHover(DiskPopupHover::Device(idx)))
        .on_leave(DiskMsg::PopupLeave(DiskPopupHover::Device(idx)))
        .on_pointer_down(move |ev| {
            (ev.button == Some(MouseButton::Right)).then(|| DiskMsg::DevicePointerDown {
                path: toggle_path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(DiskMsg::PopupScroll(sc)))
        .child(
            stack().size((px(58.0), px(16.0))).clip(true).child(
                text(name_text)
                    .font(fonts.ui_semibold.clone())
                    .font_size(px(10.5))
                    .color(palette.text),
            ),
        )
        .when(block.has_filesystem, |r| {
            let (label, accent, action) = if block.is_mounted() {
                (
                    "Unmount",
                    palette.green,
                    DiskMenuAction::Unmount { force: false },
                )
            } else {
                ("Mount", palette.green, DiskMenuAction::Mount)
            };
            r.child(menu_btn(
                palette,
                fonts,
                "disk-menu-mount",
                label,
                DiskPopupHover::MenuMount,
                widget.hover == DiskPopupHover::MenuMount,
                accent,
                DiskMsg::DeviceMenuAction {
                    path: block.object_path.clone(),
                    action,
                },
            ))
            .child_if(block.is_mounted(), || {
                menu_btn(
                    palette,
                    fonts,
                    "disk-menu-force-unmount",
                    "Force",
                    DiskPopupHover::MenuForceUnmount,
                    widget.hover == DiskPopupHover::MenuForceUnmount,
                    palette.red,
                    DiskMsg::DeviceMenuAction {
                        path: block.object_path.clone(),
                        action: DiskMenuAction::Unmount { force: true },
                    },
                )
            })
            .when_some(
                DiskUiState::block_auto_mount_id(udisks, block),
                |r, stable_id| {
                    let is_auto = widget.config.has_auto_mount_id(&stable_id);
                    r.child(menu_btn(
                        palette,
                        fonts,
                        "disk-menu-auto-mount",
                        if is_auto { "Auto*" } else { "Auto" },
                        DiskPopupHover::MenuAutoMount,
                        widget.hover == DiskPopupHover::MenuAutoMount,
                        if is_auto {
                            palette.teal
                        } else {
                            palette.subtext1
                        },
                        DiskMsg::DeviceMenuAction {
                            path: block.object_path.clone(),
                            action: DiskMenuAction::ToggleAutoMount,
                        },
                    ))
                },
            )
        })
        .child_if(has_crypto && !block.is_mounted(), || {
            let is_locked = block.is_encrypted && !block.is_unlocked();
            let (label, action) = if is_locked {
                ("Unlock", DiskMenuAction::UnlockPrompt)
            } else {
                ("Lock", DiskMenuAction::Lock)
            };
            menu_btn(
                palette,
                fonts,
                "disk-menu-crypt",
                label,
                DiskPopupHover::MenuCrypt,
                widget.hover == DiskPopupHover::MenuCrypt,
                palette.accent,
                DiskMsg::DeviceMenuAction {
                    path: block.object_path.clone(),
                    action,
                },
            )
        })
        .child_if(can_eject, || {
            menu_btn(
                palette,
                fonts,
                "disk-menu-eject",
                "Eject",
                DiskPopupHover::MenuEject,
                widget.hover == DiskPopupHover::MenuEject,
                palette.accent,
                DiskMsg::DeviceMenuAction {
                    path: block.object_path.clone(),
                    action: DiskMenuAction::Eject,
                },
            )
        })
        .child_if(can_power_off, || {
            menu_btn(
                palette,
                fonts,
                "disk-menu-poweroff",
                "Power Off",
                DiskPopupHover::MenuPowerOff,
                widget.hover == DiskPopupHover::MenuPowerOff,
                palette.red,
                DiskMsg::DeviceMenuAction {
                    path: block.object_path.clone(),
                    action: DiskMenuAction::PowerOff,
                },
            )
        })
        .into()
}
