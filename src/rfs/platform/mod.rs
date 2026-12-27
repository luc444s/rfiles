#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::rename_no_replace;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::rename_no_replace;
