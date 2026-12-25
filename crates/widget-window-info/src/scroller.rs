//! Active window title marquee scroller.

use sina_ui::theme::MAX_WINDOW_CHARS;

/// Marquee scroller state for the focused window title.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowScroller {
    pub raw_title: String,
    pub raw_class: String,
    pub offset: usize,
    pub pause_ticks: u8,
}

impl WindowScroller {
    pub fn set_window(&mut self, class: String, title: String) {
        let normalized = if !title.trim().is_empty() {
            title
        } else if !class.trim().is_empty() {
            class.clone()
        } else {
            String::new()
        };
        if self.raw_title != normalized || self.raw_class != class {
            self.raw_title = normalized;
            self.raw_class = class;
            self.offset = 0;
            self.pause_ticks = 4;
        }
    }

    #[must_use]
    pub fn needs_scroll(&self) -> bool {
        self.raw_title.chars().count() > MAX_WINDOW_CHARS
    }

    pub fn advance(&mut self) {
        if !self.needs_scroll() {
            self.offset = 0;
            return;
        }
        if self.pause_ticks > 0 {
            self.pause_ticks -= 1;
            return;
        }
        let loop_len = self.raw_title.chars().count() + 5;
        self.offset = (self.offset + 1) % loop_len;
        if self.offset == 0 {
            self.pause_ticks = 6;
        }
    }

    #[must_use]
    pub fn visible_text(&self) -> String {
        self.visible_text_limited(MAX_WINDOW_CHARS)
    }

    #[must_use]
    pub fn visible_text_limited(&self, max_chars: usize) -> String {
        let cap = max_chars.max(4);
        let len = self.raw_title.chars().count();
        if len <= cap {
            return self.raw_title.clone();
        }
        let looped: Vec<char> = format!("{}  \u{2022}  ", self.raw_title).chars().collect();
        let mut out = String::with_capacity(cap * 2);
        for i in 0..cap {
            out.push(looped[(self.offset + i) % looped.len()]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use sina_ui::theme::MAX_WINDOW_CHARS;

    use super::WindowScroller;

    #[test]
    fn window_scroller_truncates_and_scrolls_long_utf8_titles_safely() {
        let mut scroller = WindowScroller::default();
        let long =
            "Firefox \u{2014} Building WayWi Native Compositor Bar with Unicode \u{2728} Icons";
        scroller.set_window("firefox".into(), long.into());
        assert!(scroller.needs_scroll());
        let initial = scroller.visible_text();
        assert_eq!(initial.chars().count(), MAX_WINDOW_CHARS);

        for _ in 0..10 {
            scroller.advance();
        }
        let scrolled = scroller.visible_text();
        assert_eq!(scrolled.chars().count(), MAX_WINDOW_CHARS);
        assert_ne!(scrolled, initial);
    }
}
