//! Initialization, subscriptions, and IPC/input event handlers.

mod annotate;
mod audio;
mod bluetooth;
mod disk;
mod drun;
mod events;
mod force_kill;
mod init;
mod ipc;
mod mpris;
mod notifications;
mod polkit;
mod quick_menu;
pub mod quick_settings;
mod settings;
mod subscriptions;
mod tools;
mod update;
mod zoom;

pub use init::init_state;
pub use subscriptions::build_subscriptions;
pub use update::update_state;
