//! UDisks2 disk management popup overlay surface (Mount, Unmount, LUKS Unlock/Lock, Eject,
//! Power Off, and Polkit-backed error feedback). Core OS system partitions (`/`, `/boot`, EFI)
//! are hidden by default and rendered in a separate card when toggled on.

use waywi::dbus::{UDisksBlockDevice, UDisksDrive};
use waywi::prelude::*;

use crate::app::disk::{DiskMenuAction, DiskUiState};
use crate::app::state::{HoverTarget, Msg, State};
use crate::theme::{
    BLUE, CRUST, GREEN, MANTLE, MAUVE, OVERLAY0, POPUP_TOP_MARGIN, RED, SUBTEXT1, SURFACE0,
    SURFACE1, TEAL, TEXT, font_ui, font_ui_bold, font_ui_semibold,
};
use crate::widgets::text::marquee_slice;

pub const DISK_POPUP_WIDTH: f32 = 340.0;
const DISK_HEADER_HEIGHT: f32 = 32.0;
const DISK_SYS_HEADER_HEIGHT: f32 = 22.0;
const DISK_UNLOCK_BAR_HEIGHT: f32 = 32.0;
const DISK_ROW_HEIGHT: f32 = 38.0;
const DISK_ROW_GAP: f32 = 4.0;
const DISK_CARD_GAP: f32 = 6.0;
const DISK_VISIBLE_ROWS: usize = 6;
const DISK_PAD: f32 = 10.0;

pub fn build_disk_popup_surface(state: &State) -> LayerSurface<Msg> {
    let ease = state.disk_ui.popup_progress();

    let user_blocks = DiskUiState::user_blocks(&state.udisks);
    let sys_blocks = DiskUiState::system_blocks(&state.udisks);
    let show_sys_card = state.disk_ui.show_system && !sys_blocks.is_empty();

    let (main_card, main_h) = build_main_card(state, &user_blocks, sys_blocks.len());
    let (sys_card, sys_h) = if show_sys_card {
        let (card, h) = build_system_card(state, &sys_blocks);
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

    let max_left = (state.bar_width - DISK_POPUP_WIDTH - 8.0).max(8.0);
    let left_x = state.disk_ui.popup_left_x.clamp(8.0, max_left);

    let popup_col = column()
        .size((px(DISK_POPUP_WIDTH), px(full_height)))
        .gap(px(DISK_CARD_GAP))
        .child(main_card)
        .maybe_child(sys_card);

    let animated_box = stack()
        .key("disk-popup-box")
        .position(Position::absolute(px(left_x), px(animated_y)))
        .size((px(DISK_POPUP_WIDTH), px(animated_h)))
        .clip(true)
        .on_pointer_down(|_| None)
        .child(popup_col);

    let backdrop = stack()
        .key("disk-popup-backdrop")
        .size(Size::fill())
        .on_pointer_down(|_| Some(Msg::CloseDiskPopup))
        .child(animated_box);

    LayerSurface::floating("bar-disk-popup", Output::Primary)
        .layer(Layer::Overlay)
        .ignore_exclusive_zone()
        .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
        .size(state.viewport_size())
        .input_mode(InputMode::Full)
        .keyboard_interactivity(if state.disk_ui.unlock_target.is_some() {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        })
        .background(Color::TRANSPARENT)
        .on_close(Msg::CloseDiskPopup)
        .on_key(|ev| Some(Msg::DiskUnlockKey(ev)))
        .on_ime(|ev| Some(Msg::DiskUnlockIme(ev)))
        .when(state.disk_ui.unlock_target.is_some(), |s| {
            let cursor_rect = Bounds::new(
                px(left_x + DISK_PAD + 24.0 + state.disk_ui.unlock_cursor_x),
                px(animated_y + DISK_PAD + DISK_HEADER_HEIGHT + 6.0),
                px(2.0),
                px(DISK_UNLOCK_BAR_HEIGHT),
            );
            let ime_cfg = ImeConfig::enabled()
                .from_text_input(&state.disk_ui.unlock_input)
                .cursor_rect(cursor_rect);
            s.ime(ime_cfg)
        })
        .child(backdrop)
}

fn build_main_card(
    state: &State,
    user_blocks: &[&UDisksBlockDevice],
    sys_count: usize,
) -> (Element<Msg>, f32) {
    let visible_count = user_blocks.len().clamp(1, DISK_VISIBLE_ROWS);
    let body_height = if user_blocks.is_empty() {
        40.0
    } else {
        (visible_count as f32) * DISK_ROW_HEIGHT
            + (visible_count.saturating_sub(1) as f32) * DISK_ROW_GAP
    };
    let unlock_extra = if state.disk_ui.unlock_target.is_some() {
        DISK_UNLOCK_BAR_HEIGHT + 6.0
    } else {
        0.0
    };
    let err_extra = if state.disk_ui.last_error.is_some() {
        24.0
    } else {
        0.0
    };
    let card_h = DISK_PAD * 2.0 + DISK_HEADER_HEIGHT + 6.0 + unlock_extra + err_extra + body_height;

    let list_col = column()
        .size((Length::Fill, px(body_height)))
        .gap(px(DISK_ROW_GAP))
        .clip(true)
        .on_scroll(|sc| Some(Msg::DiskPopupScroll(sc)))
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
                                .font(font_ui())
                                .font_size(px(11.0))
                                .color(OVERLAY0),
                        ),
                )
            } else {
                let max_start = user_blocks.len().saturating_sub(DISK_VISIBLE_ROWS);
                let start = state.disk_ui.scroll_index.min(max_start);
                col.children(
                    user_blocks
                        .iter()
                        .skip(start)
                        .take(DISK_VISIBLE_ROWS)
                        .enumerate()
                        .map(|(offset, block)| {
                            let idx = start + offset;
                            if state.disk_ui.menu_path.as_deref() == Some(block.object_path.as_str())
                            {
                                build_device_menu(state, block, idx)
                            } else {
                                build_device_row(state, block, idx)
                            }
                        }),
                )
            }
        });

    let card = column()
        .key("disk-main-card")
        .size((px(DISK_POPUP_WIDTH), px(card_h)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .padding(px(DISK_PAD))
        .gap(px(6.0))
        .child(build_header(state, user_blocks, sys_count))
        .child_if(state.disk_ui.unlock_target.is_some(), || {
            build_unlock_bar(state)
        })
        .when_some(state.disk_ui.last_error.as_ref(), |c, err| {
            c.child(
                row()
                    .key("disk-err-banner")
                    .size((Length::Fill, px(18.0)))
                    .align(Align::Center)
                    .child(
                        text(marquee_slice(err, 42, state.disk_ui.marquee_tick))
                            .font(font_ui())
                            .font_size(px(10.0))
                            .color(RED),
                    ),
            )
        })
        .child(list_col)
        .into();

    (card, card_h)
}

/// Separate card for core OS system partitions (`/`, `/boot`, EFI).
fn build_system_card(state: &State, sys_blocks: &[&UDisksBlockDevice]) -> (Element<Msg>, f32) {
    let count = sys_blocks.len();
    let list_h = (count as f32) * DISK_ROW_HEIGHT + (count.saturating_sub(1) as f32) * DISK_ROW_GAP;
    let card_h = DISK_PAD * 2.0 + DISK_SYS_HEADER_HEIGHT + 6.0 + list_h;

    let list_col = column()
        .size((Length::Fill, px(list_h)))
        .gap(px(DISK_ROW_GAP))
        .children(sys_blocks.iter().enumerate().map(|(i, block)| {
            let hover_idx = 1000 + i;
            if state.disk_ui.menu_path.as_deref() == Some(block.object_path.as_str()) {
                build_device_menu(state, block, hover_idx)
            } else {
                build_device_row(state, block, hover_idx)
            }
        }));

    let card = column()
        .key("disk-system-card")
        .size((px(DISK_POPUP_WIDTH), px(card_h)))
        .fill(CRUST)
        .border(px(1.0), SURFACE1)
        .padding(px(DISK_PAD))
        .gap(px(6.0))
        .child(
            row()
                .size((Length::Fill, px(DISK_SYS_HEADER_HEIGHT)))
                .gap(px(6.0))
                .align(Align::Center)
                .child(
                    text("\u{f071}")
                        .font(font_ui())
                        .font_size(px(10.5))
                        .bounds_mode(TextBoundsMode::Optical)
                        .color(RED),
                )
                .child(
                    text(format!("System Partitions ({count})"))
                        .font(font_ui_semibold())
                        .font_size(px(10.5))
                        .color(SUBTEXT1),
                ),
        )
        .child(list_col)
        .into();

    (card, card_h)
}

fn build_header(
    state: &State,
    user_blocks: &[&UDisksBlockDevice],
    sys_count: usize,
) -> Element<Msg> {
    let mounted_cnt = user_blocks.iter().filter(|b| b.is_mounted()).count();

    let refresh_hovered = state.hovered == HoverTarget::DiskRefresh;
    let refresh_btn = stack()
        .key("disk-refresh-btn")
        .size((px(24.0), px(24.0)))
        .fill(if refresh_hovered { SURFACE0 } else { MANTLE })
        .border(px(1.0), if refresh_hovered { MAUVE } else { SURFACE1 })
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::DiskRefresh))
        .on_leave(Msg::Leave(HoverTarget::DiskRefresh))
        .on_click(Msg::DiskRefresh)
        .child(
            text("\u{f021}")
                .font(font_ui())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if refresh_hovered { MAUVE } else { SUBTEXT1 })
                .position(Position::relative_to_parent(pct(50.0), pct(50.0)))
                .anchor(ElementAnchor::Center),
        );

    let left_row = row()
        .size((Length::Auto, px(DISK_HEADER_HEIGHT)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text(format!(
                "\u{f0a0} Disks ({mounted_cnt}/{})",
                user_blocks.len()
            ))
            .font(font_ui_bold())
            .font_size(px(12.0))
            .color(MAUVE),
        )
        .child(header_btn(
            "disk-auto-toggle-btn",
            "Auto",
            HoverTarget::DiskAutoMountToggle,
            state.hovered == HoverTarget::DiskAutoMountToggle,
            state.config.disk.auto_mount_removable,
            TEAL,
            Msg::DiskToggleAutoMount,
        ))
        .child_if(sys_count > 0, || {
            header_btn(
                "disk-sys-toggle-btn",
                "System",
                HoverTarget::DiskSystemToggle,
                state.hovered == HoverTarget::DiskSystemToggle,
                state.disk_ui.show_system,
                RED,
                Msg::DiskToggleSystem,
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

fn build_unlock_bar(state: &State) -> Element<Msg> {
    let masked = state.disk_ui.masked_unlock_text();
    let placeholder = format!("LUKS passphrase for {}...", state.disk_ui.unlock_label);
    let is_empty = state.disk_ui.unlock_input.display_text().is_empty();

    let unlock_btn = menu_btn(
        "disk-unlock-submit",
        "Unlock",
        HoverTarget::DiskUnlockSubmit,
        state.hovered == HoverTarget::DiskUnlockSubmit,
        GREEN,
        Msg::DiskUnlockSubmit,
    );
    let cancel_btn = menu_btn(
        "disk-unlock-cancel",
        "Cancel",
        HoverTarget::DiskUnlockCancel,
        state.hovered == HoverTarget::DiskUnlockCancel,
        RED,
        Msg::DiskUnlockCancel,
    );

    row()
        .key("disk-unlock-bar")
        .size((Length::Fill, px(DISK_UNLOCK_BAR_HEIGHT)))
        .fill(MANTLE)
        .border(px(1.0), MAUVE)
        .padding((px(0.0), px(8.0)))
        .gap(px(6.0))
        .align(Align::Center)
        .child(
            text("\u{f023}")
                .font(font_ui())
                .font_size(px(11.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(MAUVE),
        )
        .child(
            stack()
                .size((Length::Fill, px(18.0)))
                .flex(1.0)
                .cursor(CursorShape::Text)
                .child(
                    text(if is_empty {
                        marquee_slice(&placeholder, 24, state.disk_ui.marquee_tick)
                    } else {
                        masked
                    })
                    .font(font_ui())
                    .font_size(px(10.5))
                    .color(if is_empty { OVERLAY0 } else { TEXT })
                    .position(Position::relative_to_parent(pct(0.0), pct(50.0)))
                    .anchor(ElementAnchor::CenterLeft),
                )
                .child(
                    container()
                        .position(Position::absolute(px(state.disk_ui.unlock_cursor_x), px(3.0)))
                        .size((px(1.5), px(12.0)))
                        .fill(MAUVE),
                ),
        )
        .child(unlock_btn)
        .child(cancel_btn)
        .into()
}

fn header_btn(
    key: &'static str,
    label: &'static str,
    target: HoverTarget,
    hovered: bool,
    active: bool,
    active_col: Color,
    on_click: Msg,
) -> Element<Msg> {
    let bg = if active {
        SURFACE1
    } else if hovered {
        SURFACE0
    } else {
        MANTLE
    };
    let fg = if active { active_col } else { SUBTEXT1 };
    let border_col = if active { active_col } else { SURFACE1 };

    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), border_col)
        .padding((px(3.0), px(8.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click)
        .child(
            text(label)
                .font(font_ui_semibold())
                .font_size(px(10.5))
                .color(fg),
        )
        .into()
}

fn menu_btn(
    key: &'static str,
    label: &'static str,
    target: HoverTarget,
    hovered: bool,
    accent: Color,
    on_click: Msg,
) -> Element<Msg> {
    let bg = if hovered { SURFACE0 } else { MANTLE };

    row()
        .key(key)
        .size(Size::auto())
        .fill(bg)
        .border(px(1.0), accent)
        .padding((px(2.0), px(6.0)))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(target))
        .on_leave(Msg::Leave(target))
        .on_click(on_click)
        .on_scroll(|sc| Some(Msg::DiskPopupScroll(sc)))
        .child(
            text(label)
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(accent),
        )
        .into()
}

fn resolve_pending<'a>(state: &'a State, block: &UDisksBlockDevice) -> Option<&'a str> {
    if let Some(op) = state.disk_ui.pending_ops.get(&block.object_path) {
        return Some(*op);
    }
    if let Some(ref backing) = block.crypto_backing_device
        && let Some(op) = state.disk_ui.pending_ops.get(backing)
    {
        return Some(*op);
    }
    if let Some(drive) = state.udisks.drive_for_block(block)
        && let Some(op) = state.disk_ui.pending_ops.get(&drive.object_path)
    {
        return Some(*op);
    }
    None
}

fn build_device_row(state: &State, block: &UDisksBlockDevice, idx: usize) -> Element<Msg> {
    let hovered = state.hovered == HoverTarget::DiskDevice(idx);
    let pending_op = resolve_pending(state, block);
    let drive = state.udisks.drive_for_block(block);
    let is_removable = drive.is_some_and(|d| d.removable || d.is_usb());

    let bg = if hovered { SURFACE0 } else { MANTLE };
    let border_col = if pending_op.is_some() {
        MAUVE
    } else if block.is_mounted() {
        BLUE
    } else if is_removable {
        SURFACE1
    } else {
        SURFACE0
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
    let name_text = marquee_slice(&title_raw, 20, state.disk_ui.marquee_tick);

    let (status_text, status_col) = if let Some(op) = pending_op {
        (format!("{op}{}", state.disk_ui.pending_dots()), MAUVE)
    } else if block.is_mounted() {
        let mp = block.mount_points.first().map_or("/", String::as_str);
        let mp_short = if mp == "/" {
            String::from("mounted /")
        } else {
            let tail = mp.rsplit('/').next().unwrap_or(mp);
            format!("@/{}", marquee_slice(tail, 10, state.disk_ui.marquee_tick))
        };
        (mp_short, GREEN)
    } else if block.is_encrypted && !block.is_unlocked() {
        (String::from("locked"), MAUVE)
    } else {
        (String::from("mount"), SUBTEXT1)
    };

    let path = block.object_path.clone();
    row()
        .key(("disk-dev", idx))
        .size((Length::Fill, px(DISK_ROW_HEIGHT)))
        .fill(bg)
        .border(px(1.0), border_col)
        .padding((px(0.0), px(10.0)))
        .gap(px(8.0))
        .align(Align::Center)
        .cursor(CursorShape::Pointer)
        .on_hover(Msg::Hover(HoverTarget::DiskDevice(idx)))
        .on_leave(Msg::Leave(HoverTarget::DiskDevice(idx)))
        .on_pointer_down(move |ev| {
            Some(Msg::DiskDevicePointerDown {
                path: path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(Msg::DiskPopupScroll(sc)))
        .child(
            text(icon)
                .font(font_ui())
                .font_size(px(12.0))
                .bounds_mode(TextBoundsMode::Optical)
                .color(if block.is_mounted() || is_removable {
                    MAUVE
                } else {
                    OVERLAY0
                }),
        )
        .child(
            stack()
                .size((px(184.0), px(16.0)))
                .clip(true)
                .child(
                    text(name_text)
                        .font(font_ui_semibold())
                        .font_size(px(11.0))
                        .color(TEXT),
                ),
        )
        .child(
            text(status_text)
                .font(font_ui_semibold())
                .font_size(px(10.0))
                .color(status_col),
        )
        .into()
}

fn build_device_menu(state: &State, block: &UDisksBlockDevice, idx: usize) -> Element<Msg> {
    let drive = state.udisks.drive_for_block(block);
    let can_eject = drive.is_some_and(|d| d.ejectable || d.removable);
    let can_power_off = drive.is_some_and(|d| d.can_power_off);
    let has_crypto = block.is_encrypted || block.crypto_backing_device.is_some();

    let dev_short = block
        .device
        .strip_prefix("/dev/")
        .unwrap_or(block.device.as_str());
    let name_text = marquee_slice(dev_short, 8, state.disk_ui.marquee_tick);

    let toggle_path = block.object_path.clone();
    let border_col = if block.is_mounted() { BLUE } else { SURFACE1 };

    row()
        .key(("disk-dev-menu", idx))
        .size((Length::Fill, px(DISK_ROW_HEIGHT)))
        .fill(MANTLE)
        .border(px(1.0), border_col)
        .padding((px(0.0), px(8.0)))
        .gap(px(4.0))
        .align(Align::Center)
        .on_hover(Msg::Hover(HoverTarget::DiskDevice(idx)))
        .on_leave(Msg::Leave(HoverTarget::DiskDevice(idx)))
        .on_pointer_down(move |ev| {
            (ev.button == Some(MouseButton::Right)).then(|| Msg::DiskDevicePointerDown {
                path: toggle_path.clone(),
                ev,
            })
        })
        .on_scroll(|sc| Some(Msg::DiskPopupScroll(sc)))
        .child(
            stack()
                .size((px(58.0), px(16.0)))
                .clip(true)
                .child(
                    text(name_text)
                        .font(font_ui_semibold())
                        .font_size(px(10.5))
                        .color(TEXT),
                ),
        )
        .when(block.has_filesystem, |r| {
            let (label, accent, action) = if block.is_mounted() {
                ("Unmount", GREEN, DiskMenuAction::Unmount { force: false })
            } else {
                ("Mount", GREEN, DiskMenuAction::Mount)
            };
            r.child(menu_btn(
                "disk-menu-mount",
                label,
                HoverTarget::DiskMenuMount,
                state.hovered == HoverTarget::DiskMenuMount,
                accent,
                Msg::DiskDeviceMenuAction {
                    path: block.object_path.clone(),
                    action,
                },
            ))
            .child_if(block.is_mounted(), || {
                menu_btn(
                    "disk-menu-force-unmount",
                    "Force",
                    HoverTarget::DiskMenuForceUnmount,
                    state.hovered == HoverTarget::DiskMenuForceUnmount,
                    RED,
                    Msg::DiskDeviceMenuAction {
                        path: block.object_path.clone(),
                        action: DiskMenuAction::Unmount { force: true },
                    },
                )
            })
            .when_some(
                DiskUiState::block_auto_mount_id(&state.udisks, block),
                |r, stable_id| {
                    let is_auto = state.config.disk.has_auto_mount_id(&stable_id);
                    r.child(menu_btn(
                        "disk-menu-auto-mount",
                        if is_auto { "Auto*" } else { "Auto" },
                        HoverTarget::DiskMenuAutoMount,
                        state.hovered == HoverTarget::DiskMenuAutoMount,
                        if is_auto { TEAL } else { SUBTEXT1 },
                        Msg::DiskDeviceMenuAction {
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
                "disk-menu-crypt",
                label,
                HoverTarget::DiskMenuCrypt,
                state.hovered == HoverTarget::DiskMenuCrypt,
                MAUVE,
                Msg::DiskDeviceMenuAction {
                    path: block.object_path.clone(),
                    action,
                },
            )
        })
        .child_if(can_eject, || {
            menu_btn(
                "disk-menu-eject",
                "Eject",
                HoverTarget::DiskMenuEject,
                state.hovered == HoverTarget::DiskMenuEject,
                MAUVE,
                Msg::DiskDeviceMenuAction {
                    path: block.object_path.clone(),
                    action: DiskMenuAction::Eject,
                },
            )
        })
        .child_if(can_power_off, || {
            menu_btn(
                "disk-menu-poweroff",
                "PowerOff",
                HoverTarget::DiskMenuPowerOff,
                state.hovered == HoverTarget::DiskMenuPowerOff,
                RED,
                Msg::DiskDeviceMenuAction {
                    path: block.object_path.clone(),
                    action: DiskMenuAction::PowerOff,
                },
            )
        })
        .into()
}
