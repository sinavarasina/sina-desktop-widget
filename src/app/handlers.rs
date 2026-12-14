//! Initialization, subscriptions, and IPC/input event handlers.

mod annotate;
mod audio;
mod bluetooth;
pub mod clipboard;
mod dbus_results;
mod disk;
mod drun;
pub mod events;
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
pub mod wifi;
mod zoom;

pub use init::init_state;
pub use subscriptions::build_subscriptions;
pub use update::update_state;
