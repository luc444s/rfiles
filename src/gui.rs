//! Selected rGUI backend re-exported for rfiles modules.
#[cfg(feature = "win32")]
pub use rgui_win32::{App, InputEvent};

#[cfg(not(feature = "win32"))]
pub use rgui_wayland::{App, InputEvent};
