//! Pure parser & serializer for `xdg-desktop-portal-hyprland` (XDPH 1.5+) custom share picker
//! environment variables and `[SELECTION]` stdout protocol.

/// A shareable monitor/output entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerMonitor {
    pub name: String,
    pub description: String,
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
}

impl PickerMonitor {
    #[must_use]
    pub fn subtitle(&self) -> String {
        if self.width > 0 && self.height > 0 {
            format!("{}×{} at [{}, {}]", self.width, self.height, self.x, self.y)
        } else {
            self.description.clone()
        }
    }
}

/// A shareable toplevel window entry parsed from `XDPH_WINDOW_SHARING_LIST` or Hyprland IPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerWindow {
    /// Window ID expected by XDPH in `[SELECTION]/window:<id>`.
    pub id: String,
    pub class: String,
    pub title: String,
    /// Optional Hyprland/ext-foreign-toplevel handle/identifier (`[HE>]` field or `stableId`).
    pub handle: Option<String>,
    pub workspace_id: Option<i32>,
    pub workspace_name: Option<String>,
    pub bounds: Option<(i32, i32, i32, i32)>,
}

/// A shareable workspace entry parsed from `XDPH_WORKSPACE_SHARING_LIST_V3` / `V2` or Hyprland IPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerWorkspace {
    /// Exact workspace ID expected by XDPH in `[SELECTION]/workspace-id:<id>`.
    pub id: i64,
    /// Optional matched Hyprland numeric workspace ID for window/schematic correlation.
    pub hypr_id: Option<i32>,
    pub name: String,
    pub monitor: String,
    pub windows: usize,
    pub active: bool,
}

/// A user-selected screen sub-region on a specific output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRegion {
    pub output_name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Final confirmed selection emitted to `xdg-desktop-portal-hyprland` via stdout (no trailing `\n`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareSelection {
    Monitor(String),
    Window(String),
    Workspace(i64),
    Region(PickerRegion),
}

/// Formats a [`ShareSelection`] into the exact XDPH 1.5 `[SELECTION]` stdout protocol line.
#[must_use]
pub fn format_selection(sel: &ShareSelection, allow_token: bool, remember: bool) -> String {
    let flags = if allow_token && remember { "r" } else { "" };
    match sel {
        ShareSelection::Monitor(output) => format!("[SELECTION]{flags}/screen:{output}"),
        ShareSelection::Window(id) => format!("[SELECTION]{flags}/window:{id}"),
        ShareSelection::Workspace(id) => format!("[SELECTION]{flags}/workspace-id:{id}"),
        ShareSelection::Region(r) => format!(
            "[SELECTION]{flags}/region:{}@{},{},{},{}",
            r.output_name, r.x, r.y, r.width, r.height
        ),
    }
}

/// Parses `XDPH_WINDOW_SHARING_LIST` supporting both XDPH 1.5 (`{id}[HC>]{class}[HT>]{title}[HE>]{handle}[HA>]`)
/// and older `{id}[HC>]{class}[HT>]{title}[HA>]` formats.
#[must_use]
pub fn parse_window_list(raw: &str) -> Vec<PickerWindow> {
    let mut out = Vec::new();
    for entry in raw.split("[HA>]") {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((id_part, rest)) = entry.split_once("[HC>]") else {
            continue;
        };
        let Some((class_part, rest)) = rest.split_once("[HT>]") else {
            continue;
        };
        let (title_part, handle) = match rest.split_once("[HE>]") {
            Some((t, h)) => {
                let h_trim = h.trim();
                (t, (!h_trim.is_empty()).then(|| h_trim.to_owned()))
            }
            None => (rest, None),
        };
        let id = id_part.trim();
        if id.is_empty() {
            continue;
        }
        out.push(PickerWindow {
            id: id.to_owned(),
            class: class_part.trim().to_owned(),
            title: title_part.trim().to_owned(),
            handle,
            workspace_id: None,
            workspace_name: None,
            bounds: None,
        });
    }
    out
}

/// Consumes a `<byte_len>:<bytes>` length-prefixed field used by XDPH 1.5+.
fn take_len_prefixed(input: &str) -> Option<(&str, &str)> {
    let (len_str, rest) = input.split_once(':')?;
    if len_str.is_empty() || !len_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let len: usize = len_str.parse().ok()?;
    if rest.len() < len || !rest.is_char_boundary(len) {
        return None;
    }
    Some((&rest[..len], &rest[len..]))
}

/// Parses `XDPH_WORKSPACE_SHARING_LIST_V3` / `V2` / `V1` entries.
///
/// Exact XDPH 1.5 V3 wire format:
/// `{id}[HN>]{name_len}:{name}[HM>]{mon_len}:{monitor}[HE>]`
/// (with clean fallback for V2 `{id}[HN>]{name}[HE>]` or `{id}:{name}`).
#[must_use]
pub fn parse_workspace_list(raw: &str) -> Vec<PickerWorkspace> {
    let mut out = Vec::new();
    let mut cursor = raw.trim();

    if cursor.contains("[HN>]") {
        while !cursor.is_empty() {
            let Some((id_str, after_hn)) = cursor.split_once("[HN>]") else {
                break;
            };
            let Ok(id) = id_str.trim().parse::<i64>() else {
                // Skip malformed prefix until next `[HE>]`.
                match after_hn.split_once("[HE>]") {
                    Some((_, next)) => {
                        cursor = next.trim_start();
                        continue;
                    }
                    None => break,
                }
            };

            // XDPH V3 length-prefixed name: `{name_len}:{name}[HM>]{mon_len}:{monitor}[HE>]`
            if let Some((name, after_name)) = take_len_prefixed(after_hn) {
                let (monitor, next_cursor) = if let Some(after_hm) = after_name.strip_prefix("[HM>]")
                {
                    if let Some((mon, after_mon)) = take_len_prefixed(after_hm) {
                        let rest = after_mon
                            .strip_prefix("[HE>]")
                            .or_else(|| after_mon.split_once("[HE>]").map(|(_, r)| r))
                            .unwrap_or(after_mon);
                        (mon.trim().to_owned(), rest)
                    } else if let Some((mon, rest)) = after_hm.split_once("[HE>]") {
                        (mon.trim().to_owned(), rest)
                    } else {
                        (after_hm.trim().to_owned(), "")
                    }
                } else if let Some((_, rest)) = after_name.split_once("[HE>]") {
                    (String::new(), rest)
                } else {
                    (String::new(), "")
                };
                out.push(PickerWorkspace {
                    id,
                    hypr_id: None,
                    name: if name.trim().is_empty() {
                        id.to_string()
                    } else {
                        name.trim().to_owned()
                    },
                    monitor,
                    windows: 0,
                    active: false,
                });
                cursor = next_cursor.trim_start();
                continue;
            }

            // Fallback: V2 `{id}[HN>]{name}[HE>]`
            let (rec_body, rest) = after_hn.split_once("[HE>]").unwrap_or((after_hn, ""));
            let (name_part, mon_part) = rec_body.split_once("[HM>]").unwrap_or((rec_body, ""));
            let name = name_part.trim();
            out.push(PickerWorkspace {
                id,
                hypr_id: None,
                name: if name.is_empty() {
                    id.to_string()
                } else {
                    name.to_owned()
                },
                monitor: mon_part.trim().to_owned(),
                windows: 0,
                active: false,
            });
            cursor = rest.trim_start();
        }
        return out;
    }

    // Legacy line/delimiter fallback (`{id}:{name}`).
    let delimiter = if raw.contains("[HE>]") { "[HE>]" } else { "\n" };
    for record in raw.split(delimiter) {
        let rec = record.trim();
        if rec.is_empty() {
            continue;
        }
        let (id_str, name) = rec.split_once(':').unwrap_or((rec, rec));
        let Ok(id) = id_str.trim().parse::<i64>() else {
            continue;
        };
        let name = name.trim();
        out.push(PickerWorkspace {
            id,
            hypr_id: None,
            name: if name.is_empty() {
                id.to_string()
            } else {
                name.to_owned()
            },
            monitor: String::new(),
            windows: 0,
            active: false,
        });
    }
    out
}

/// Parses `XDPH_OUTPUT_SHARING_LIST` output names.
///
/// Exact XDPH 1.5 wire format: `{name_len}:{name}:{x}:{y}:{w}:{h};` repeated per output
/// (e.g. `4:DP-1:0:0:1920:1080;`). Also falls back cleanly to `[HE>]`, newline, or comma lists.
#[must_use]
pub fn parse_output_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return out;
    }

    // XDPH 1.5 length-prefixed format: `{len}:{name}:{f1}:{f2}:{f3}:{f4};`
    if take_len_prefixed(trimmed).is_some() {
        let mut cursor = trimmed;
        while !cursor.is_empty() {
            let Some((name, after_name)) = take_len_prefixed(cursor) else {
                break;
            };
            let clean = name.trim();
            if !clean.is_empty() && !out.iter().any(|existing| existing == clean) {
                out.push(clean.to_owned());
            }
            match after_name.split_once(';') {
                Some((_, rest)) => cursor = rest.trim_start(),
                None => break,
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // Legacy fallback (`DP-1[HE>]HDMI-A-1[HE>]` or newline/comma-separated).
    let chunks: Vec<&str> = if trimmed.contains("[HE>]") {
        trimmed.split("[HE>]").collect()
    } else if trimmed.contains('\n') {
        trimmed.lines().collect()
    } else {
        trimmed.split(',').collect()
    };
    for part in chunks {
        let name = part.split(':').next().unwrap_or(part).trim();
        if !name.is_empty() && !out.iter().any(|existing| existing == name) {
            out.push(name.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xdph_v1_5_window_workspace_output_lists_and_formats_selections() {
        let wins = parse_window_list(
            "42[HC>]firefox[HT>]GitHub — Mozilla Firefox[HE>]18000006[HA>]99[HC>]footclient[HT>]foot[HA>]",
        );
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].id, "42");
        assert_eq!(wins[0].class, "firefox");
        assert_eq!(wins[0].title, "GitHub — Mozilla Firefox");
        assert_eq!(wins[0].handle.as_deref(), Some("18000006"));
        assert_eq!(wins[1].id, "99");
        assert_eq!(wins[1].handle, None);

        // Exact XDPH 1.5 V3 length-prefixed workspace list
        let wss = parse_workspace_list(
            "101[HN>]1:1[HM>]4:DP-1[HE>]102[HN>]1:3[HM>]4:DP-1[HE>]103[HN>]4:code[HM>]8:HDMI-A-1[HE>]",
        );
        assert_eq!(wss.len(), 3);
        assert_eq!(wss[0].id, 101);
        assert_eq!(wss[0].name, "1");
        assert_eq!(wss[0].monitor, "DP-1");
        assert_eq!(wss[1].id, 102);
        assert_eq!(wss[1].name, "3");
        assert_eq!(wss[1].monitor, "DP-1");
        assert_eq!(wss[2].id, 103);
        assert_eq!(wss[2].name, "code");
        assert_eq!(wss[2].monitor, "HDMI-A-1");

        // Exact XDPH 1.5 length-prefixed output list
        let outs = parse_output_list("4:DP-1:0:0:1920:1080;8:HDMI-A-1:1920:0:1920:1080;");
        assert_eq!(outs, vec!["DP-1", "HDMI-A-1"]);

        // Legacy fallback output list
        let legacy_outs = parse_output_list("DP-1[HE>]HDMI-A-1[HE>]");
        assert_eq!(legacy_outs, vec!["DP-1", "HDMI-A-1"]);

        assert_eq!(
            format_selection(&ShareSelection::Monitor("DP-1".into()), true, true),
            "[SELECTION]r/screen:DP-1"
        );
        assert_eq!(
            format_selection(&ShareSelection::Window("42".into()), true, false),
            "[SELECTION]/window:42"
        );
        assert_eq!(
            format_selection(&ShareSelection::Workspace(102), true, true),
            "[SELECTION]r/workspace-id:102"
        );
        assert_eq!(
            format_selection(
                &ShareSelection::Region(PickerRegion {
                    output_name: "DP-1".into(),
                    x: 10,
                    y: 20,
                    width: 800,
                    height: 600,
                }),
                false,
                true,
            ),
            "[SELECTION]/region:DP-1@10,20,800,600"
        );
    }
}
