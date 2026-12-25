//! Zero-thread Unix socket handoff between `sina-desktop-widget --share-picker` (spawned by XDPH)
//! and the running `sina-desktop-widget` daemon so the share picker appears as a non-intrusive
//! popup anchored beneath the bar's Privacy pill.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Control socket name shared with the running `sina-desktop-widget` daemon.
pub const CONTROL_SOCKET_NAME: &str = "sina-desktop-widget";

/// IPC command prefix accepted by the running daemon on [`CONTROL_SOCKET_NAME`].
pub const SHARE_PICKER_IPC_PREFIX: &str = "share-picker-req ";

/// Serialized XDPH request payload passed from `--share-picker` to the running daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerBridgeRequest {
    pub reply_sock: String,
    pub allow_token: bool,
    pub env_outputs: String,
    pub env_windows: String,
    pub env_workspaces: String,
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn encode_field(out: &mut String, val: &str) {
    out.push_str(&val.len().to_string());
    out.push(':');
    out.push_str(val);
    out.push('\n');
}

fn decode_field(cursor: &mut &str) -> Option<String> {
    let (len_str, rest) = cursor.split_once(':')?;
    let len: usize = len_str.trim().parse().ok()?;
    if rest.len() < len || !rest.is_char_boundary(len) {
        return None;
    }
    let val = rest[..len].to_owned();
    let after = &rest[len..];
    *cursor = after.strip_prefix('\n').unwrap_or(after);
    Some(val)
}

#[must_use]
pub fn serialize_request(req: &PickerBridgeRequest) -> String {
    let mut buf = String::new();
    encode_field(&mut buf, &req.reply_sock);
    encode_field(&mut buf, if req.allow_token { "1" } else { "0" });
    encode_field(&mut buf, &req.env_outputs);
    encode_field(&mut buf, &req.env_windows);
    encode_field(&mut buf, &req.env_workspaces);
    buf
}

#[must_use]
pub fn deserialize_request(raw: &str) -> Option<PickerBridgeRequest> {
    let mut cur = raw;
    let reply_sock = decode_field(&mut cur)?;
    let allow_token = decode_field(&mut cur)? == "1";
    let env_outputs = decode_field(&mut cur)?;
    let env_windows = decode_field(&mut cur)?;
    let env_workspaces = decode_field(&mut cur)?;
    Some(PickerBridgeRequest {
        reply_sock,
        allow_token,
        env_outputs,
        env_windows,
        env_workspaces,
    })
}

/// Attempts to delegate a `--share-picker` invocation to the already-running `sina-desktop-widget`
/// daemon.
///
/// - Returns `None` if no daemon is listening (caller should fall back to standalone window mode).
/// - Returns `Some(Some(selection))` when the user confirms a share selection.
/// - Returns `Some(None)` when the user explicitly cancels or closes the picker session.
pub fn try_delegate_to_daemon(allow_token: bool) -> Option<Option<String>> {
    let dir = runtime_dir();
    let pid = std::process::id();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let sock_path = dir.join(format!("sina-picker-reply-{pid}-{nonce}.sock"));
    let req_path = dir.join(format!("sina-picker-req-{pid}-{nonce}.dat"));

    // Clean any stale socket path with the same nonce before binding.
    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).ok()?;
    // Best-effort owner-only permissions on user runtime socket.
    let _ = fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o600));

    let req = PickerBridgeRequest {
        reply_sock: sock_path.to_string_lossy().into_owned(),
        allow_token,
        env_outputs: std::env::var("XDPH_OUTPUT_SHARING_LIST").unwrap_or_default(),
        env_windows: std::env::var("XDPH_WINDOW_SHARING_LIST").unwrap_or_default(),
        env_workspaces: std::env::var("XDPH_WORKSPACE_SHARING_LIST_V3")
            .or_else(|_| std::env::var("XDPH_WORKSPACE_SHARING_LIST_V2"))
            .or_else(|_| std::env::var("XDPH_WORKSPACE_SHARING_LIST"))
            .unwrap_or_default(),
    };

    if fs::write(&req_path, serialize_request(&req)).is_err() {
        // Best-effort cleanup on request write failure before standalone fallback.
        let _ = fs::remove_file(&sock_path);
        return None;
    }
    // Best-effort owner-only permissions on serialized request payload.
    let _ = fs::set_permissions(&req_path, fs::Permissions::from_mode(0o600));

    let cmd = format!("{SHARE_PICKER_IPC_PREFIX}{}", req_path.display());
    if waywi::control::send_command(CONTROL_SOCKET_NAME, &cmd).is_err() {
        // Daemon not running; remove temp handoff files before standalone fallback.
        let _ = fs::remove_file(&req_path);
        let _ = fs::remove_file(&sock_path);
        return None;
    }

    // Wait cleanly for the daemon to write the final `[SELECTION]...` payload (or EOF on cancel).
    let result = match listener.accept() {
        Ok((mut stream, _)) => {
            // Bounded read timeout prevents hanging if daemon exits mid-write.
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut resp = String::new();
            // Partial or EOF reads resolve cleanly via the empty check below.
            let _ = stream.read_to_string(&mut resp);
            if resp.is_empty() { None } else { Some(resp) }
        }
        Err(_) => None,
    };

    // Best-effort cleanup of ephemeral handoff files after completion.
    let _ = fs::remove_file(&req_path);
    let _ = fs::remove_file(&sock_path);
    Some(result)
}

/// Reads and deletes a serialized request payload file created by `--share-picker`.
#[must_use]
pub fn read_request_file(path: &str) -> Option<PickerBridgeRequest> {
    let p = Path::new(path.trim());
    let raw = fs::read_to_string(p).ok()?;
    // Best-effort removal of ephemeral request file once read into memory.
    let _ = fs::remove_file(p);
    deserialize_request(&raw)
}

/// Sends the final raw `[SELECTION]...` line (or immediate EOF on `None`) back to `--share-picker`.
pub fn send_bridge_reply(reply_sock: &str, selection: Option<&str>) {
    if reply_sock.trim().is_empty() {
        return;
    }
    if let Ok(mut stream) = UnixStream::connect(reply_sock) {
        // Bounded write timeout prevents blocking the daemon if the client already exited.
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        if let Some(sel) = selection {
            // Best-effort reply write; client disappearance is non-fatal to the daemon.
            let _ = stream.write_all(sel.as_bytes());
            // Best-effort flush before closing the reply socket.
            let _ = stream.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_bridge_request_with_arbitrary_newlines_and_delimiters() {
        let req = PickerBridgeRequest {
            reply_sock: String::from("/run/user/1000/sina-picker-reply-1.sock"),
            allow_token: true,
            env_outputs: String::from("4:DP-1:0:0:1920:1080;"),
            env_windows: String::from("42[HC>]foot[HT>]line1\nline2[HE>]18000006[HA>]"),
            env_workspaces: String::from("1[HN>]1:1[HM>]4:DP-1[HE>]"),
        };
        let wire = serialize_request(&req);
        let parsed = deserialize_request(&wire).expect("valid wire format");
        assert_eq!(parsed, req);
    }
}
