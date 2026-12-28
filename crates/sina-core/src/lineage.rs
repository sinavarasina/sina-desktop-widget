//! Process & cgroup lineage application resolution built on `waywi::system` helpers.
//!
//! Resolves sandboxed, wrapper, or child processes (such as `bwrap`, `wine-preloader`,
//! `Web Content`, `electron`, or `python3`) back to their owning desktop application name and
//! icon using `read_process_lineage`, `read_process_stat`, `compare_pids`, and systemd cgroup
//! unit metadata.

use std::fs;
use std::path::Path;

use waywi::prelude::DesktopEntry;
use waywi::system::{ProcessLineage, read_process_lineage, read_process_stat};

/// Resolved owning desktop application metadata for a process or audio stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProcessApp {
    pub display_name: String,
    pub desktop_id: Option<String>,
    pub icon_name: Option<String>,
}

/// Returns `true` when `raw` looks like a generic runtime, sandbox, browser subprocess, or
/// compatibility wrapper rather than a user-facing application name.
#[must_use]
pub fn is_generic_wrapper_name(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    let base = lower
        .rsplit('/')
        .next()
        .unwrap_or(&lower)
        .trim_end_matches(".exe");
    matches!(
        base,
        "bwrap"
            | "srt-bwrap"
            | "xdg-dbus-proxy"
            | "flatpak-session-helper"
            | "flatpak-spawn"
            | "pressure-vessel"
            | "reaper"
            | "wine"
            | "wine64"
            | "wine-preloader"
            | "wine64-preloader"
            | "wineserver"
            | "proton"
            | "electron"
            | "python"
            | "python3"
            | "node"
            | "nodejs"
            | "java"
            | "javaw"
            | "sh"
            | "bash"
            | "zsh"
            | "dash"
            | "fish"
            | "env"
            | "web content"
            | "isolated web co"
            | "webextensions"
            | "rdd process"
            | "utility process"
            | "gpu-process"
            | "pipewire"
            | "pipewire-pulse"
            | "wireplumber"
            | "systemd"
            | "dbus-daemon"
            | "steamwebhelper"
            | "chrome_crashpad"
            | "zygote"
            | "main"
            | "threadpoolforeg"
    ) || base.starts_with("python3.")
        || base.starts_with("web content")
        || base.starts_with("isolated web")
        || base.starts_with("wine-")
}

/// Extracts an application identifier token from a systemd `.scope` or `.service` cgroup unit
/// name (e.g. `app-flatpak-org.mozilla.firefox-1234.scope` -> `"org.mozilla.firefox"`).
#[must_use]
pub fn extract_app_token_from_systemd_unit(unit: &str) -> Option<String> {
    let trimmed = unit.trim();
    let stem = trimmed
        .strip_suffix(".scope")
        .or_else(|| trimmed.strip_suffix(".service"))?;
    if stem.starts_with("session-") || stem.starts_with("user@") || stem.starts_with("init") {
        return None;
    }
    let body = stem
        .strip_prefix("app-flatpak-")
        .or_else(|| stem.strip_prefix("app-gnome-"))
        .or_else(|| stem.strip_prefix("app-KDE-"))
        .or_else(|| stem.strip_prefix("app-hyprland-"))
        .or_else(|| stem.strip_prefix("app-"))
        .unwrap_or(stem);

    // Strip trailing instance suffix like `-12345` or `@autostart` or `-<hex-uuid>`.
    let without_at = body.split('@').next().unwrap_or(body);
    let cleaned = if let Some((head, tail)) = without_at.rsplit_once('-') {
        let is_instance_id = !tail.is_empty()
            && (tail.chars().all(|c| c.is_ascii_digit())
                || (tail.len() >= 6 && tail.chars().all(|c| c.is_ascii_hexdigit())));
        if is_instance_id && !head.is_empty() {
            head
        } else {
            without_at
        }
    } else {
        without_at
    };

    // Unescape systemd `\x2d` -> `-` sequences common in desktop IDs.
    let unescaped = cleaned.replace("\\x2d", "-");
    if unescaped.is_empty() || is_generic_wrapper_name(&unescaped) {
        None
    } else {
        Some(unescaped)
    }
}

/// Pure sans-IO resolver mapping a [`ProcessLineage`], collected ancestor `comm` names, and
/// [`DesktopEntry`] table to the most specific owning application.
#[must_use]
pub fn resolve_app_from_lineage(
    lineage: &ProcessLineage,
    entries: &[DesktopEntry],
    ancestor_comms: &[String],
) -> Option<ResolvedProcessApp> {
    // 1. Highest precision: owning systemd `.scope`/`.service` unit (Flatpak/desktop launcher).
    if let Some(unit) = lineage
        .cgroup
        .as_ref()
        .and_then(|cg| cg.systemd_unit.as_deref())
        && let Some(token) = extract_app_token_from_systemd_unit(unit)
    {
        if let Some(entry) = match_desktop_entry(entries, &token) {
            return Some(ResolvedProcessApp {
                display_name: entry.name.clone(),
                desktop_id: Some(entry.id.clone()),
                icon_name: entry.icon.clone(),
            });
        }
        // Even without a matching desktop entry, a reverse-DNS Flatpak ID yields a clean label.
        let friendly = token.rsplit('.').next().unwrap_or(&token);
        if !friendly.is_empty() && !is_generic_wrapper_name(friendly) {
            return Some(ResolvedProcessApp {
                display_name: capitalize_label(friendly),
                desktop_id: Some(token.clone()),
                icon_name: Some(token),
            });
        }
    }

    // 2. Walk ancestor command names from closest process upward, skipping generic wrappers.
    for comm in ancestor_comms {
        if is_generic_wrapper_name(comm) {
            continue;
        }
        if let Some(entry) = match_desktop_entry(entries, comm) {
            return Some(ResolvedProcessApp {
                display_name: entry.name.clone(),
                desktop_id: Some(entry.id.clone()),
                icon_name: entry.icon.clone(),
            });
        }
    }

    // 3. Fallback: first non-wrapper ancestor comm name (excluding self if it was a wrapper).
    for comm in ancestor_comms {
        let trimmed = comm.trim();
        if !trimmed.is_empty() && !is_generic_wrapper_name(trimmed) {
            return Some(ResolvedProcessApp {
                display_name: capitalize_label(trimmed),
                desktop_id: None,
                icon_name: Some(trimmed.to_ascii_lowercase()),
            });
        }
    }

    None
}

/// Reads `/proc/<pid>` lineage & ancestor stats and resolves the owning desktop application.
///
/// # Blocking
/// Performs synchronous `/proc` filesystem I/O; call inside `spawn_blocking`.
#[must_use]
pub fn resolve_pid_app_blocking(
    pid: u32,
    entries: &[DesktopEntry],
    window_hints: &[(u32, String)],
) -> Option<ResolvedProcessApp> {
    let lineage = read_process_lineage(pid).ok()?;

    // Check if any known compositor window shares direct ancestry or cgroup scope with `pid`.
    for (win_pid, win_class) in window_hints {
        if *win_pid == 0 || win_class.trim().is_empty() {
            continue;
        }
        if let Ok(win_lineage) = read_process_lineage(*win_pid) {
            let cmp = lineage.compare(&win_lineage);
            if cmp.is_direct_lineage() || cmp.shares_cgroup_scope() {
                if let Some(entry) = match_desktop_entry(entries, win_class) {
                    return Some(ResolvedProcessApp {
                        display_name: entry.name.clone(),
                        desktop_id: Some(entry.id.clone()),
                        icon_name: entry.icon.clone(),
                    });
                }
                if !is_generic_wrapper_name(win_class) {
                    return Some(ResolvedProcessApp {
                        display_name: capitalize_label(win_class),
                        desktop_id: None,
                        icon_name: Some(win_class.to_ascii_lowercase()),
                    });
                }
            }
        }
    }

    let comms = collect_ancestor_comms(&lineage);
    resolve_app_from_lineage(&lineage, entries, &comms)
}

/// Scans `/proc` for a live process whose `comm` matches `wrapper_binary` and resolves its owning
/// parent application via process/cgroup lineage (useful for PipeWire streams that only report a
/// wrapper binary such as `bwrap`, `wine-preloader`, `Web Content`, or `electron`).
///
/// # Blocking
/// Performs bounded synchronous `/proc` filesystem I/O; call inside `spawn_blocking`.
#[must_use]
pub fn resolve_wrapper_binary_app_blocking(
    wrapper_binary: &str,
    entries: &[DesktopEntry],
    window_hints: &[(u32, String)],
) -> Option<ResolvedProcessApp> {
    let target = wrapper_binary
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if target.is_empty() {
        return None;
    }

    let proc_dir = fs::read_dir(Path::new("/proc")).ok()?;
    for entry in proc_dir.flatten() {
        let name = entry.file_name();
        let Some(pid_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let Ok(stat) = read_process_stat(pid) else {
            continue;
        };
        let comm_lower = stat.comm.to_ascii_lowercase();
        if (comm_lower == target || (target.starts_with(&comm_lower) && comm_lower.len() >= 6))
            && let Some(resolved) = resolve_pid_app_blocking(pid, entries, window_hints)
        {
            return Some(resolved);
        }
    }
    None
}

fn collect_ancestor_comms(lineage: &ProcessLineage) -> Vec<String> {
    let mut comms = Vec::with_capacity(lineage.ancestry.len().min(12));
    if let Some(stat) = &lineage.stat {
        comms.push(stat.comm.clone());
    }
    for &anc_pid in lineage.ancestry.iter().skip(1).take(10) {
        if anc_pid <= 1 {
            break;
        }
        if let Ok(stat) = read_process_stat(anc_pid) {
            comms.push(stat.comm);
        }
    }
    comms
}

fn match_desktop_entry<'a>(entries: &'a [DesktopEntry], token: &str) -> Option<&'a DesktopEntry> {
    let needle = token.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    let needle_no_ext = needle.strip_suffix(".desktop").unwrap_or(&needle);
    let needle_tail = needle_no_ext.rsplit('.').next().unwrap_or(needle_no_ext);

    entries.iter().find(|entry| {
        let id_low = entry.id.to_ascii_lowercase();
        let id_stem = id_low.strip_suffix(".desktop").unwrap_or(&id_low);
        if id_low == needle || id_stem == needle_no_ext {
            return true;
        }
        if entry
            .startup_wm_class
            .as_deref()
            .is_some_and(|wm| wm.eq_ignore_ascii_case(needle_no_ext))
        {
            return true;
        }
        if entry.name.eq_ignore_ascii_case(needle_no_ext) {
            return true;
        }
        let id_tail = id_stem.rsplit('.').next().unwrap_or(id_stem);
        if !needle_tail.is_empty() && needle_tail.len() >= 3 && id_tail == needle_tail {
            return true;
        }
        entry
            .exec
            .as_deref()
            .and_then(|e| e.split_whitespace().next())
            .and_then(|bin| Path::new(bin).file_name().and_then(|s| s.to_str()))
            .is_some_and(|bin| bin.eq_ignore_ascii_case(needle_no_ext))
    })
}

fn capitalize_label(raw: &str) -> String {
    let mut chars = raw.trim().chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(raw.len());
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use waywi::system::parse_process_cgroup;

    use super::*;

    fn sample_entry(id: &str, name: &str, icon: &str, wm_class: Option<&str>) -> DesktopEntry {
        DesktopEntry {
            id: id.to_owned(),
            path: PathBuf::from(format!("/usr/share/applications/{id}")),
            name: name.to_owned(),
            generic_name: None,
            comment: None,
            icon: Some(icon.to_owned()),
            exec: Some(format!("/usr/bin/{icon}")),
            try_exec: None,
            working_dir: None,
            terminal: false,
            no_display: false,
            hidden: false,
            dbus_activatable: false,
            startup_wm_class: wm_class.map(ToOwned::to_owned),
            categories: Vec::new(),
            keywords: Vec::new(),
            mime_types: Vec::new(),
            only_show_in: Vec::new(),
            not_show_in: Vec::new(),
            actions: Vec::new(),
        }
    }

    #[test]
    fn extracts_app_tokens_from_flatpak_and_systemd_scopes() {
        assert_eq!(
            extract_app_token_from_systemd_unit("app-flatpak-org.mozilla.firefox-42195.scope")
                .as_deref(),
            Some("org.mozilla.firefox")
        );
        assert_eq!(
            extract_app_token_from_systemd_unit("app-gnome-discord-9912.scope").as_deref(),
            Some("discord")
        );
        assert_eq!(extract_app_token_from_systemd_unit("session-2.scope"), None);
    }

    #[test]
    fn resolves_sandboxed_child_via_cgroup_unit_and_ancestor_comms() {
        let entries = vec![
            sample_entry(
                "org.obsproject.Studio.desktop",
                "OBS Studio",
                "com.obsproject.Studio",
                Some("obs"),
            ),
            sample_entry("firefox.desktop", "Firefox", "firefox", Some("firefox")),
        ];

        let cg = parse_process_cgroup(
            500,
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-org.obsproject.Studio-400.scope/sandbox\n",
        )
        .expect("parse cgroup");
        let lineage = ProcessLineage::from_parts(500, vec![500, 450, 400, 1], None, Some(cg));
        let resolved = resolve_app_from_lineage(
            &lineage,
            &entries,
            &[String::from("bwrap"), String::from("pipewire")],
        )
        .expect("resolved from flatpak scope");
        assert_eq!(resolved.display_name, "OBS Studio");
        assert_eq!(resolved.icon_name.as_deref(), Some("com.obsproject.Studio"));

        // Without cgroup unit, walks past "Web Content" wrapper to "firefox" ancestor.
        let no_cg = ProcessLineage::from_parts(600, vec![600, 550, 1], None, None);
        let resolved_ff = resolve_app_from_lineage(
            &no_cg,
            &entries,
            &[String::from("Web Content"), String::from("firefox")],
        )
        .expect("resolved via ancestor comm");
        assert_eq!(resolved_ff.display_name, "Firefox");
        assert_eq!(resolved_ff.icon_name.as_deref(), Some("firefox"));
    }
}
