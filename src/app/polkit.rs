//! Native PolicyKit1 authentication agent UI state (drop-in replacement for `hyprpolkitagent`).

use std::collections::VecDeque;
use std::time::Instant;

use waywi::prelude::*;

use crate::theme::font_ui;

use super::anim::RevealAnim;

/// Active interactive Polkit authentication challenge shown in `screen-polkit-dialog`.
pub struct PolkitChallenge {
    pub request: PolkitAuthRequest,
    pub selected_identity_idx: usize,
    pub input: TextInputState,
    pub cursor_x: f32,
    pub prompt_label: String,
    /// Whether PAM explicitly allows echoing input (e.g. OTP/username prompts).
    pub echo: bool,
    /// User toggle to temporarily show password characters.
    pub show_password: bool,
    /// True while `polkit-agent-helper-1` is authenticating the submitted response.
    pub in_flight: bool,
    /// True when PAM emitted `HelperPrompt` and expects `PolkitClient::submit_response`.
    pub waiting_for_prompt: bool,
    pub info_message: Option<String>,
    pub error_message: Option<String>,
    pub details_expanded: bool,
}

impl PolkitChallenge {
    #[must_use]
    pub fn from_request(request: PolkitAuthRequest) -> Self {
        let current_user = std::env::var("USER").ok();
        let selected_identity_idx = current_user
            .as_deref()
            .and_then(|me| {
                request
                    .identities
                    .iter()
                    .position(|id| id.user_name.as_deref() == Some(me))
            })
            .unwrap_or(0);
        Self {
            request,
            selected_identity_idx,
            input: TextInputState::new(),
            cursor_x: 0.0,
            prompt_label: String::from("Password"),
            echo: false,
            show_password: false,
            in_flight: false,
            waiting_for_prompt: false,
            info_message: None,
            error_message: None,
            details_expanded: false,
        }
    }

    #[must_use]
    pub fn selected_identity(&self) -> Option<&PolkitIdentity> {
        self.request
            .identities
            .get(self.selected_identity_idx)
            .or_else(|| self.request.identities.first())
    }

    /// Resolves the username passed to `polkit-agent-helper-1`.
    #[must_use]
    pub fn target_username(&self) -> String {
        if let Some(id) = self.selected_identity() {
            if let Some(name) = id.user_name.as_deref()
                && !name.is_empty()
            {
                return name.to_owned();
            }
            if let Some(uid) = id.uid {
                return uid.to_string();
            }
            if let Some(name) = id.display_name()
                && !name.is_empty()
            {
                return name.to_owned();
            }
        }
        std::env::var("USER").unwrap_or_else(|_| String::from("root"))
    }

    /// Short identity name for the compact top-bar strip (`root`, `sina`, `uid 0`).
    #[must_use]
    pub fn short_identity(&self) -> String {
        match self.selected_identity() {
            Some(id) => {
                if let Some(name) = id.display_name()
                    && !name.is_empty()
                {
                    return name.to_owned();
                }
                if let Some(uid) = id.uid {
                    return format!("uid {uid}");
                }
                if let Some(gid) = id.gid {
                    return format!("gid {gid}");
                }
                id.kind.clone()
            }
            None => std::env::var("USER").unwrap_or_else(|_| String::from("root")),
        }
    }

    pub fn cycle_identity(&mut self) {
        if self.request.identities.len() > 1 && !self.in_flight {
            self.selected_identity_idx =
                (self.selected_identity_idx + 1) % self.request.identities.len();
            self.error_message = None;
        }
    }

    pub fn clear_input(&mut self) {
        self.input = TextInputState::new();
        self.cursor_x = 0.0;
    }

    #[must_use]
    pub fn visible_text(&self) -> String {
        if self.echo || self.show_password {
            self.input.display_text()
        } else {
            "•".repeat(self.input.display_text().chars().count())
        }
    }

    pub fn remeasure_cursor(&mut self, ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) {
        let display = self.visible_text();
        let cursor_byte = if self.echo || self.show_password {
            self.input.display_cursor_bytes()
        } else {
            let prefix_chars = self
                .input
                .display_text()
                .get(..self.input.display_cursor_bytes())
                .map_or(0, |s| s.chars().count());
            prefix_chars * "•".len()
        };
        let metrics = ctx.measure_text_cursor(&display, &font_ui(), 11.5.logical_px(), cursor_byte);
        self.cursor_x = metrics.cursor_x.get();
    }
}

#[derive(Default)]
pub struct PolkitUiState {
    pub active: Option<PolkitChallenge>,
    pub queue: VecDeque<PolkitAuthRequest>,
    pub anim: RevealAnim,
    pub marquee_tick: u32,
    pub agent_ready: bool,
    pub agent_error: Option<String>,
}

impl PolkitUiState {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.active.is_some() && self.anim.is_visible()
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.anim.is_animating()
    }

    #[must_use]
    pub fn progress(&self) -> f32 {
        self.anim.progress()
    }

    pub fn advance_animation(&mut self, now: Instant) {
        self.anim.advance(now);
    }

    pub fn push_request(&mut self, req: PolkitAuthRequest) {
        // Deduplicate by cookie in case polkitd replays a pending challenge.
        if self
            .active
            .as_ref()
            .is_some_and(|c| c.request.cookie == req.cookie)
        {
            return;
        }
        if self.queue.iter().any(|r| r.cookie == req.cookie) {
            return;
        }
        if self.active.is_none() {
            self.active = Some(PolkitChallenge::from_request(req));
            self.marquee_tick = 0;
            self.anim.set_open(true);
        } else {
            self.queue.push_back(req);
        }
    }

    /// Removes a challenge by `cookie` (from either `active` or `queue`) and promotes the next
    /// queued challenge if one is waiting.
    pub fn finish_cookie(&mut self, cookie: &str) -> bool {
        if self
            .active
            .as_ref()
            .is_some_and(|c| c.request.cookie == cookie)
        {
            if let Some(mut old) = self.active.take() {
                old.clear_input();
            }
            self.marquee_tick = 0;
            if let Some(next) = self.queue.pop_front() {
                self.active = Some(PolkitChallenge::from_request(next));
                self.anim.set_open(true);
            } else {
                self.anim.set_open(false);
            }
            return true;
        }
        let before = self.queue.len();
        self.queue.retain(|r| r.cookie != cookie);
        self.queue.len() != before
    }
}
