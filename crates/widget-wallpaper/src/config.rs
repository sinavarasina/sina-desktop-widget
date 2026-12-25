//! Persistent `[wallpaper]` configuration and scaling mode.

use sina_core::config::TomlDoc;
use waywi::prelude::ImageFit;

/// Wallpaper scaling mode mapped directly to `waywi::ImageFit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WallpaperFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

impl WallpaperFit {
    pub const ALL: [Self; 3] = [Self::Cover, Self::Contain, Self::Fill];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
            Self::Fill => "fill",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cover => "Cover",
            Self::Contain => "Contain",
            Self::Fill => "Fill",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cover" => Some(Self::Cover),
            "contain" => Some(Self::Contain),
            "fill" => Some(Self::Fill),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_image_fit(self) -> ImageFit {
        match self {
            Self::Cover => ImageFit::Cover,
            Self::Contain => ImageFit::Contain,
            Self::Fill => ImageFit::Fill,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Cover => 0,
            Self::Contain => 1,
            Self::Fill => 2,
        }
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Contain,
            2 => Self::Fill,
            _ => Self::Cover,
        }
    }
}

/// Persistent settings stored under `[wallpaper]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperConfig {
    pub enabled: bool,
    /// Empty path leaves wallpaper unloaded unless the `embedded-wallpaper` feature is enabled.
    pub path: String,
    pub fit: WallpaperFit,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            path: String::new(),
            fit: WallpaperFit::Cover,
        }
    }
}

impl WallpaperConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(enabled) = doc.get_bool("wallpaper", "enabled") {
            cfg.enabled = enabled;
        }
        if let Some(path) = doc.get_str("wallpaper", "path") {
            cfg.path = path.to_owned();
        }
        if let Some(fit_str) = doc.get_str("wallpaper", "fit")
            && let Some(fit) = WallpaperFit::parse(fit_str)
        {
            cfg.fit = fit;
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_bool("wallpaper", "enabled", self.enabled);
        doc.set_str("wallpaper", "path", &self.path);
        doc.set_str("wallpaper", "fit", self.fit.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_fit_round_trips_strings_and_indices() {
        for fit in WallpaperFit::ALL {
            assert_eq!(WallpaperFit::from_index(fit.index()), fit);
            assert_eq!(WallpaperFit::parse(fit.as_str()), Some(fit));
        }
        assert_eq!(WallpaperFit::parse("invalid"), None);
        assert_eq!(WallpaperFit::Cover.to_image_fit(), ImageFit::Cover);
        assert_eq!(WallpaperFit::Contain.to_image_fit(), ImageFit::Contain);
        assert_eq!(WallpaperFit::Fill.to_image_fit(), ImageFit::Fill);
    }

    #[test]
    fn wallpaper_config_round_trips_toml_doc() {
        let cfg = WallpaperConfig {
            enabled: false,
            path: String::from(r#"/home/sina/Pictures/yuki "night" #1\wall.png"#),
            fit: WallpaperFit::Contain,
        };
        let mut doc = TomlDoc::new();
        cfg.write_to_doc(&mut doc);
        let reparsed = TomlDoc::parse(&doc.to_toml());
        assert_eq!(WallpaperConfig::from_doc(&reparsed), cfg);
    }
}
