//! Persistent `[disk]` TOML configuration for removable auto-mount and system partition visibility.

use sina_core::config::TomlDoc;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiskConfig {
    /// Automatically mount newly detected removable/USB filesystems on boot & hotplug.
    pub auto_mount_removable: bool,
    /// Stable filesystem UUIDs (or drive IDs) configured to auto-mount whenever available.
    pub auto_mount_uuids: Vec<String>,
    /// Whether core OS system partitions (`/`, `/boot`, EFI) are shown by default in the popup.
    pub show_system_default: bool,
}

impl DiskConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        Self {
            auto_mount_removable: doc
                .get_bool("disk", "auto_mount_removable")
                .unwrap_or(false),
            auto_mount_uuids: doc
                .get_str("disk", "auto_mount_uuids")
                .map(Self::parse_uuids_toml)
                .unwrap_or_default(),
            show_system_default: doc.get_bool("disk", "show_system_default").unwrap_or(false),
        }
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_bool("disk", "auto_mount_removable", self.auto_mount_removable);
        doc.set_str("disk", "auto_mount_uuids", self.format_uuids_toml());
        doc.set_bool("disk", "show_system_default", self.show_system_default);
    }

    #[must_use]
    pub fn has_auto_mount_id(&self, id: &str) -> bool {
        let needle = id.trim();
        !needle.is_empty()
            && self
                .auto_mount_uuids
                .iter()
                .any(|x| x.eq_ignore_ascii_case(needle))
    }

    pub fn toggle_auto_mount_id(&mut self, id: String) -> bool {
        let trimmed = id.trim().to_owned();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(pos) = self
            .auto_mount_uuids
            .iter()
            .position(|x| x.eq_ignore_ascii_case(&trimmed))
        {
            self.auto_mount_uuids.remove(pos);
            false
        } else {
            self.auto_mount_uuids.push(trimmed);
            true
        }
    }

    #[must_use]
    pub fn format_uuids_toml(&self) -> String {
        self.auto_mount_uuids.join(",")
    }

    #[must_use]
    pub fn parse_uuids_toml(spec: &str) -> Vec<String> {
        let mut out = Vec::new();
        for tok in spec.split(',') {
            let trimmed = tok.trim();
            if !trimmed.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed))
            {
                out.push(trimmed.to_owned());
            }
        }
        out
    }
}
