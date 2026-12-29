//! Folder shortcuts compiled from assets/icons/folders/*.svg to static geometry.
use crate::fs::PlaceKind;
use crate::icon_geometry::{draw_geometry, IconOp};
use crate::paint::Painter;

#[path = "folder_icon_data.rs"]
mod data;

fn geometry(kind: PlaceKind) -> Option<&'static [IconOp]> {
    Some(match kind {
        PlaceKind::Desktop => data::DESKTOP,
        PlaceKind::Documents => data::DOCUMENTS,
        PlaceKind::Downloads => data::DOWNLOADS,
        PlaceKind::Pictures => data::PICTURES,
        PlaceKind::Music => data::MUSIC,
        PlaceKind::Videos => data::VIDEOS,
        _ => return None,
    })
}

pub(crate) fn draw(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32, kind: PlaceKind) -> bool {
    let Some(ops) = geometry(kind) else {
        return false;
    };
    if crate::external_icons::draw_folder(p, x, y, size) {
        return true;
    }
    draw_geometry(p, x, y, size, 64.0, 64.0, ops);
    true
}
