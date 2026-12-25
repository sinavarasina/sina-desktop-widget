//! Responsive layout breakpoints and cached viewport geometry for primary-output surfaces.

use waywi::prelude::*;

/// Coarse horizontal density tier based on logical bar width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutTier {
    /// `>= 1500px` logical (1080p@1x, 1440p@1x/1.5x, 4K@2x, ultrawide).
    Full,
    /// `1180..1500px` logical (1080p@1.5x = 1280, 720p@1x = 1280, 1440p@2x = 1280).
    Compact,
    /// `860..1180px` logical (1080p@2x = 960, portrait 1080p = 1080, 1024x768).
    Tight,
    /// `< 860px` logical (1080p@2.5x = 768, portrait 720p = 720, narrow split).
    Minimal,
}

/// Computed bar and popup sizing constraints for the current logical output viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResponsiveLayout {
    pub tier: LayoutTier,
    pub show_sysinfo: bool,
    pub show_window_title: bool,
    pub show_window_category: bool,
    pub max_window_chars: usize,
    pub max_notif_icons: usize,
    pub notif_ticker_width: f32,
    pub show_mpris_text: bool,
    pub mpris_bar_text_width: f32,
    pub show_visualizer: bool,
    pub visualizer_width: f32,
    pub max_bar_metrics: usize,
    pub settings_panel_height: f32,
    pub clipboard_max_cards: usize,
}

impl ResponsiveLayout {
    #[must_use]
    pub fn for_viewport(bar_width: f32, screen_height: f32) -> Self {
        let w = bar_width.max(320.0);
        let h = screen_height.max(240.0);

        let settings_panel_height = (h - 236.0).clamp(150.0, 278.0);
        let clipboard_max_cards = ((h - 104.0) / 46.0).floor().clamp(3.0, 7.0) as usize;

        if w >= 1500.0 {
            Self {
                tier: LayoutTier::Full,
                show_sysinfo: true,
                show_window_title: true,
                show_window_category: true,
                max_window_chars: 24,
                max_notif_icons: 4,
                notif_ticker_width: 240.0,
                show_mpris_text: true,
                mpris_bar_text_width: 128.0,
                show_visualizer: true,
                visualizer_width: 108.0,
                max_bar_metrics: usize::MAX,
                settings_panel_height,
                clipboard_max_cards,
            }
        } else if w >= 1180.0 {
            Self {
                tier: LayoutTier::Compact,
                show_sysinfo: true,
                show_window_title: true,
                show_window_category: false,
                max_window_chars: 16,
                max_notif_icons: 3,
                notif_ticker_width: 180.0,
                show_mpris_text: true,
                mpris_bar_text_width: 100.0,
                show_visualizer: true,
                visualizer_width: 84.0,
                max_bar_metrics: usize::MAX,
                settings_panel_height,
                clipboard_max_cards,
            }
        } else if w >= 860.0 {
            Self {
                tier: LayoutTier::Tight,
                show_sysinfo: false,
                show_window_title: w >= 1040.0,
                show_window_category: false,
                max_window_chars: 12,
                max_notif_icons: 2,
                notif_ticker_width: 132.0,
                show_mpris_text: true,
                mpris_bar_text_width: 84.0,
                show_visualizer: false,
                visualizer_width: 72.0,
                max_bar_metrics: if w >= 940.0 { 4 } else { 2 },
                settings_panel_height,
                clipboard_max_cards,
            }
        } else {
            Self {
                tier: LayoutTier::Minimal,
                show_sysinfo: false,
                show_window_title: false,
                show_window_category: false,
                max_window_chars: 10,
                max_notif_icons: 1,
                notif_ticker_width: 104.0,
                show_mpris_text: false,
                mpris_bar_text_width: 72.0,
                show_visualizer: false,
                visualizer_width: 64.0,
                max_bar_metrics: 1,
                settings_panel_height,
                clipboard_max_cards,
            }
        }
    }

    #[must_use]
    pub fn mpris_bar_text_inner_w(&self) -> f32 {
        (self.mpris_bar_text_width - 8.0).max(40.0)
    }
}

/// Cached logical viewport dimensions and derived [`ResponsiveLayout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub bar_width: f32,
    pub screen_height: f32,
    pub layout: ResponsiveLayout,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new(1920.0, 1080.0)
    }
}

impl Viewport {
    #[must_use]
    pub fn new(bar_width: f32, screen_height: f32) -> Self {
        let w = bar_width.max(320.0);
        let h = screen_height.max(240.0);
        Self {
            bar_width: w,
            screen_height: h,
            layout: ResponsiveLayout::for_viewport(w, h),
        }
    }

    /// Updates dimensions and recomputes [`ResponsiveLayout`] only when size changes by `> 0.5px`.
    /// Returns `true` when the viewport changed.
    pub fn sync(&mut self, bar_width: f32, screen_height: f32) -> bool {
        let mut changed = false;
        if bar_width >= 320.0 && (self.bar_width - bar_width).abs() > 0.5 {
            self.bar_width = bar_width;
            changed = true;
        }
        if screen_height >= 240.0 && (self.screen_height - screen_height).abs() > 0.5 {
            self.screen_height = screen_height;
            changed = true;
        }
        if changed {
            self.layout = ResponsiveLayout::for_viewport(self.bar_width, self.screen_height);
        }
        changed
    }

    #[must_use]
    pub fn surface_size(&self) -> Size {
        Size::new(px(self.bar_width), px(self.screen_height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn responsive_tiers_cover_scales_and_narrow_viewports() {
        let full = ResponsiveLayout::for_viewport(1920.0, 1080.0);
        assert_eq!(full.tier, LayoutTier::Full);
        assert!(full.show_sysinfo && full.show_window_title && full.show_window_category);

        let compact = ResponsiveLayout::for_viewport(1280.0, 720.0);
        assert_eq!(compact.tier, LayoutTier::Compact);
        assert!(!compact.show_window_category);

        let tight = ResponsiveLayout::for_viewport(960.0, 540.0);
        assert_eq!(tight.tier, LayoutTier::Tight);
        assert_eq!(tight.max_bar_metrics, 4);

        let minimal = ResponsiveLayout::for_viewport(720.0, 480.0);
        assert_eq!(minimal.tier, LayoutTier::Minimal);
        assert!(!minimal.show_mpris_text);
        assert_eq!(minimal.max_bar_metrics, 1);
    }
}
