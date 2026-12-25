//! Main MVU shell glue crate registering modular desktop widgets into `waywi`.

pub mod app;
pub mod bar;
pub mod bridge;
pub mod cli;
pub mod ipc;
pub mod registry;

pub use app::{ShellConfig, ShellMsg, ShellState, SinaDesktopWidget};
