//! Native SVG geometry compiler used by rGUI applications at build/import time.
//! The supported SVG subset is deliberately limited; unsupported resources
//! must not be presented as successfully imported external icon themes.
mod compiler;
pub mod freedesktop;
pub mod importer;
mod geometrize;
pub mod install;
mod rpack;
mod svg;

pub use compiler::{
    compile_directory, compile_file, compile_with, compile_with_color, svg_view_box,
};
pub use rpack::{compile_pack, compile_pack_with, compile_pack_with_color, PackMetadata};
pub use svg::{parse_path, parse_path_checked, SvgIcon};
pub use geometrize::{geometrize_svg, GeometrizeOptions};
