//! Selected rGUI backend re-exported for rfiles modules.
#[cfg(feature = "win32")]
pub use rgui_win32::{App, InputEvent};

#[cfg(all(feature = "x11", not(feature = "win32")))]
pub use rgui_x11::{App, InputEvent, ResizeMode};

#[cfg(all(not(feature = "x11"), not(feature = "win32")))]
pub use rgui_wayland::{App, InputEvent, ResizeMode};
