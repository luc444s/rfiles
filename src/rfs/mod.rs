//! Filesystem primitives independent of the graphical interface.
pub mod identity;
#[cfg(unix)]
pub mod history;
#[cfg(windows)]
#[path = "history_windows.rs"]
pub mod history;
pub mod batch;
pub mod operations;
pub mod platform;
