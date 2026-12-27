//! Daemon-hosted Share Picker lifecycle wrapper anchoring the picker beneath the bar's
//! Privacy pill (hide-on-outside-click without cancelling XDPH until explicit Share or Cancel).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use sina_core::anim::RevealAnim;
use sina_core::widget::WidgetCtx;

use crate::SharePickerMsg;
use crate::bridge::{PickerBridgeRequest, send_bridge_reply};
use crate::state::{PickerMsg, SharePickerState};

#[derive(Debug)]
pub struct SharePickerHost {
    pub session: Option<SharePickerState>,
    pub reply_sock: Option<String>,
    pub popup_anim: RevealAnim,
    pub popup_left_x: f32,
}

impl Default for SharePickerHost {
    fn default() -> Self {
        Self {
            session: None,
            reply_sock: None,
            popup_anim: RevealAnim::popup(),
            popup_left_x: 0.0,
        }
    }
}

impl Drop for SharePickerHost {
    fn drop(&mut self) {
        if let Some(sock) = self.reply_sock.take() {
            send_bridge_reply(&sock, None);
        }
    }
}

impl SharePickerHost {
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.session.is_some()
    }

    #[must_use]
    pub fn is_popup_open(&self) -> bool {
        self.session.is_some() && self.popup_anim.is_open()
    }

    #[must_use]
    pub fn is_popup_visible(&self) -> bool {
        self.session.is_some() && self.popup_anim.is_visible()
    }

    #[must_use]
    pub fn is_animating_popup(&self) -> bool {
        self.session.is_some() && self.popup_anim.is_animating()
    }

    #[must_use]
    pub fn popup_progress(&self) -> f32 {
        self.popup_anim.progress()
    }

    #[must_use]
    pub fn is_selecting_region(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.selecting_region)
    }

    pub fn advance_popup_animation(&mut self, now: Instant) {
        self.popup_anim.advance(now);
    }

    pub fn begin_request(
        &mut self,
        req: PickerBridgeRequest,
        anchor_x: f32,
        ctx: &mut WidgetCtx<'_, SharePickerMsg>,
    ) {
        if let Some(old_sock) = self.reply_sock.take() {
            send_bridge_reply(&old_sock, None);
        }
        if let Some(mut old_session) = self.session.take() {
            old_session.cleanup_assets(ctx);
        }

        let out_slot = Arc::new(Mutex::new(None));
        let picker = SharePickerState::init_with_raw_lists(
            req.allow_token,
            &req.env_outputs,
            &req.env_windows,
            &req.env_workspaces,
            out_slot,
            ctx,
        );
        self.session = Some(picker);
        self.reply_sock = Some(req.reply_sock);
        self.popup_left_x = anchor_x;
        self.popup_anim.set_open(true);
    }

    /// Hides the popup without cancelling the pending XDPH request.
    pub fn hide_popup(&mut self) {
        if self.popup_anim.is_open() {
            self.popup_anim.set_open(false);
        }
        if let Some(s) = self.session.as_mut() {
            s.reset_live_preview();
        }
    }

    /// Toggles showing/hiding the active Share Picker popup.
    pub fn toggle_popup(
        &mut self,
        anchor_x: Option<f32>,
        ctx: &mut WidgetCtx<'_, SharePickerMsg>,
    ) -> bool {
        if self.session.is_none() {
            return false;
        }
        if let Some(x) = anchor_x {
            self.popup_left_x = x;
        }
        let next = !self.popup_anim.is_open();
        self.popup_anim.set_open(next);
        if let Some(s) = self.session.as_mut() {
            s.reset_live_preview();
            if next {
                s.request_async_hyprland_refresh(ctx);
            }
        }
        next
    }

    /// Dispatches a `PickerMsg` to the active session; returns `Some(confirmed)` when terminated.
    pub fn handle_msg(
        &mut self,
        msg: PickerMsg,
        ctx: &mut WidgetCtx<'_, SharePickerMsg>,
    ) -> Option<bool> {
        match msg {
            PickerMsg::Hide => {
                self.hide_popup();
                None
            }
            PickerMsg::Confirm => {
                let selection = self.session.as_ref().and_then(|s| s.formatted_selection());
                if let Some(line) = selection {
                    if let Some(sock) = self.reply_sock.take() {
                        send_bridge_reply(&sock, Some(&line));
                    }
                    self.clear_session(ctx);
                    Some(true)
                } else {
                    None
                }
            }
            PickerMsg::Cancel => {
                if let Some(s) = self.session.as_mut()
                    && s.selecting_region
                {
                    s.cancel_region_selection(ctx);
                    return None;
                }
                if let Some(sock) = self.reply_sock.take() {
                    send_bridge_reply(&sock, None);
                }
                self.clear_session(ctx);
                Some(false)
            }
            other => {
                if let Some(s) = self.session.as_mut() {
                    s.update(other, ctx, false);
                }
                None
            }
        }
    }

    fn clear_session(&mut self, ctx: &mut WidgetCtx<'_, SharePickerMsg>) {
        if let Some(mut s) = self.session.take() {
            s.cleanup_assets(ctx);
        }
        self.popup_anim.snap_closed();
    }
}
