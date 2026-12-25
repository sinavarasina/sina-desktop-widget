//! CLI argument parsing and daemon launch entrypoint.

use sina_core::config::{MemoryProfile, RendererMode, TomlDoc};
use waywi::prelude::*;

use crate::app::SinaDesktopWidget;
use crate::ipc::{CLI_HELP_TEXT, CONTROL_SOCKET_NAME};

#[expect(
    clippy::print_stdout,
    reason = "CLI entrypoint prints --help and --version output to stdout"
)]
#[expect(
    clippy::print_stderr,
    reason = "CLI entrypoint reports startup and control socket errors to stderr"
)]
#[expect(
    clippy::exit,
    reason = "CLI entrypoint exits with status 1 on fatal startup or IPC failure"
)]
pub fn run_cli() {
    let argv0_is_picker = std::env::args()
        .next()
        .and_then(|s| {
            std::path::Path::new(&s)
                .file_name()
                .map(|f| f.to_string_lossy().contains("share-picker"))
        })
        .unwrap_or(false);
    let args: Vec<String> = std::env::args().skip(1).collect();

    if argv0_is_picker {
        run_share_picker_cli(&args);
        return;
    }

    if !args.is_empty() {
        let first = args[0].as_str();
        if matches!(first, "help" | "-h" | "--help") {
            println!("{CLI_HELP_TEXT}");
            return;
        }
        if matches!(first, "version" | "-V" | "--version") {
            println!("sina-desktop-widget {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        if matches!(first, "--share-picker" | "share-picker") {
            run_share_picker_cli(&args[1..]);
            return;
        }
        let cmd = args.join(" ");
        if let Err(err) = waywi::control::send_command(CONTROL_SOCKET_NAME, &cmd) {
            eprintln!("sina-desktop-widget control error: {err}");
            std::process::exit(1);
        }
        return;
    }

    let startup_cfg_path = std::env::var_os("SINA_DESKTOP_WIDGET_CONFIG")
        .filter(|v| !v.is_empty())
        .map_or_else(TomlDoc::default_config_path, std::path::PathBuf::from);
    let startup_doc = TomlDoc::load_from_path(&startup_cfg_path);
    let configured_renderer = startup_doc
        .get_str("general", "renderer")
        .and_then(RendererMode::parse)
        .unwrap_or_default();
    let configured_memory = startup_doc
        .get_str("general", "memory_profile")
        .and_then(MemoryProfile::parse)
        .unwrap_or_default();

    let renderer_pref = std::env::var("SINA_RENDERER")
        .ok()
        .and_then(|v| RendererMode::parse(&v))
        .unwrap_or(configured_renderer)
        .to_preference();
    let memory_cfg = std::env::var("SINA_MEMORY")
        .ok()
        .and_then(|v| MemoryProfile::parse(&v))
        .unwrap_or(configured_memory)
        .to_memory_config();

    if let Err(err) = App::new()
        .name("sina-desktop-widget")
        .renderer(renderer_pref)
        .memory(memory_cfg)
        .run::<SinaDesktopWidget>()
    {
        eprintln!("sina-desktop-widget error: {err}");
        std::process::exit(1);
    }
}

#[cfg(feature = "widget-share-picker")]
fn run_share_picker_cli(args: &[String]) {
    widget_share_picker::run_standalone(args);
}

#[cfg(not(feature = "widget-share-picker"))]
#[expect(
    clippy::print_stderr,
    reason = "CLI reports missing optional feature to stderr"
)]
#[expect(
    clippy::exit,
    reason = "CLI exits with status 1 when requested optional feature is not compiled in"
)]
fn run_share_picker_cli(_args: &[String]) {
    eprintln!("sina-desktop-widget: built without `widget-share-picker` feature");
    std::process::exit(1);
}
