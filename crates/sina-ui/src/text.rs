//! Shared text formatting and visual-column-aware marquee helpers.

use waywi::prelude::MprisSnapshot;

/// Formats `"artist - album"` (or whichever part exists, falling back to player identity).
#[must_use]
pub fn format_artist_album(p: &MprisSnapshot) -> String {
    let artist = p.artist.as_deref().unwrap_or("").trim();
    let album = p.album.as_deref().unwrap_or("").trim();
    match (!artist.is_empty(), !album.is_empty()) {
        (true, true) => format!("{artist} - {album}"),
        (true, false) => artist.to_owned(),
        (false, true) => album.to_owned(),
        (false, false) => p.identity.as_deref().unwrap_or("Media").trim().to_owned(),
    }
}

/// Truncates `text` to `max_chars` Unicode scalar values, appending `…` when trimmed.
#[must_use]
pub fn truncate_compact(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 2 {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('\u{2026}');
    out
}

/// Computes a proportional visual-column budget for [`marquee_slice`] from a container's actual
/// logical width and font size so text uses the full available width before scrolling.
#[must_use]
pub fn cols_for_width(width_px: f32, font_size_px: f32) -> usize {
    let char_px = (font_size_px * 0.58).max(4.0);
    ((width_px.max(0.0) / char_px).floor() as usize).max(4)
}

/// Visual-column-aware marquee slicer (CJK / fullwidth chars count as ~1.5x ASCII width).
#[must_use]
pub fn marquee_slice(input: &str, max_cols: usize, tick: u32) -> String {
    let clean = input.trim();
    let budget_half_cols = max_cols.saturating_mul(2);
    let total_half_cols: usize = clean.chars().map(char_half_cols).sum();
    if total_half_cols <= budget_half_cols {
        return clean.to_owned();
    }
    let looped: Vec<char> = format!("{clean}   \u{2022}   ").chars().collect();
    if looped.is_empty() {
        return String::new();
    }
    let pause = 5usize;
    let cycle = looped.len() + pause;
    let step = (tick as usize) % cycle;
    let offset = step.saturating_sub(pause) % looped.len();
    let mut out = String::with_capacity(budget_half_cols);
    let mut used = 0usize;
    let mut idx = 0usize;
    while used < budget_half_cols {
        let ch = looped[(offset + idx) % looped.len()];
        let w = char_half_cols(ch);
        if used + w > budget_half_cols {
            break;
        }
        out.push(ch);
        used += w;
        idx += 1;
    }
    out
}

#[must_use]
const fn char_half_cols(c: char) -> usize {
    let u = c as u32;
    if (u >= 0x1100 && u <= 0x115F)
        || (u >= 0x2E80 && u <= 0xA4CF)
        || (u >= 0xAC00 && u <= 0xD7A3)
        || (u >= 0xF900 && u <= 0xFAFF)
        || (u >= 0xFE10 && u <= 0xFE6F)
        || (u >= 0xFF00 && u <= 0xFF60)
        || (u >= 0x1F300 && u <= 0x1FAFF)
    {
        3
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::{cols_for_width, marquee_slice};

    #[test]
    fn cols_for_width_scales_with_container_width_and_avoids_premature_marquee() {
        let cols = cols_for_width(212.0, 11.0);
        assert!(
            cols >= 30,
            "212px at 11px font should fit >= 30 cols, got {cols}"
        );
        let disk_label = "data (nvme0n1p4 · 236.1G)";
        assert_eq!(marquee_slice(disk_label, cols, 12), disk_label);
    }
}
