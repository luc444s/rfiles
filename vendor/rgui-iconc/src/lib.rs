//! Native SVG geometry compiler used by rGUI applications at build/import time.
//! The supported SVG subset is deliberately limited; unsupported resources
//! must not be presented as successfully imported external icon themes.
mod compiler;
mod svg;

pub use compiler::{compile_file, compile_directory};
pub use svg::{parse_path, parse_path_checked, SvgIcon};
