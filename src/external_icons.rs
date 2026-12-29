//! Explicit, bounded opt-in for provisional RPACK icon previews.
//! Native icons remain the default and fallback.
use crate::{file_icons::FileIconKind, icon_geometry::draw_op, paint::Painter};
use rgui_draw::icon::IconOp;
use rgui_icons::{IconPack, PreparedIcon};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

const FILE_NAMES: [&str; 13] = [
    "file-archive",
    "file-code",
    "file-config",
    "file-doc",
    "file-docx",
    "file-generic",
    "file-pdf",
    "file-ppt",
    "file-pptx",
    "file-txt",
    "file-xls",
    "file-xlsx",
    "image-x-generic",
];
const FOLDER_NAME: &str = "folder";

struct Resolved {
    icon: PreparedIcon<'static>,
    view_w: f32,
    view_h: f32,
}

impl Resolved {
    fn from_pack(pack: &IconPack, name: &str) -> Option<Self> {
        let icon = pack.resolve(name)?.prepare_owned();
        let (mut width, mut height) = (0.0f32, 0.0f32);
        icon.visit(|op| match op {
            IconOp::Rect { x, y, w, h, .. } => {
                width = width.max(x + w);
                height = height.max(y + h);
            }
            IconOp::Circle { x, y, r, .. } => {
                width = width.max(x + r);
                height = height.max(y + r);
            }
            IconOp::Path { edges, .. } => {
                for &(ax, ay, bx, by) in edges {
                    width = width.max(ax).max(bx);
                    height = height.max(ay).max(by);
                }
            }
        });
        Some(Self {
            icon,
            view_w: width.max(1.0),
            view_h: height.max(1.0),
        })
    }

    fn draw(&self, p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32) {
        self.icon
            .visit(|op| draw_op(p, x, y, size, self.view_w, self.view_h, op));
    }
}

struct ExternalIcons {
    path: PathBuf,
    files: [Option<Resolved>; FILE_NAMES.len()],
    folder: Option<Resolved>,
}

impl ExternalIcons {
    fn open(path: &Path) -> Option<Self> {
        let pack = IconPack::open(path).ok()?;
        Some(Self {
            path: path.to_owned(),
            files: std::array::from_fn(|index| Resolved::from_pack(&pack, FILE_NAMES[index])),
            folder: Resolved::from_pack(&pack, FOLDER_NAME),
        })
    }
}

thread_local! {
    static SELECTED: RefCell<Option<ExternalIcons>> = RefCell::new(
        std::env::var_os("RFILES_ICON_PACK")
            .and_then(|path| ExternalIcons::open(Path::new(&path)))
    );
}

pub(crate) fn select(path: &Path) -> Result<(), &'static str> {
    let icons = ExternalIcons::open(path).ok_or("Invalid or unreadable icon pack")?;
    SELECTED.with_borrow_mut(|selected| *selected = Some(icons));
    Ok(())
}

pub(crate) fn reset() {
    SELECTED.with_borrow_mut(|selected| *selected = None);
}

pub(crate) fn reload() -> Result<(), &'static str> {
    let path = SELECTED
        .with_borrow(|selected| selected.as_ref().map(|icons| icons.path.clone()))
        .ok_or("No icon pack selected")?;
    select(&path)
}

pub(crate) fn current() -> Option<PathBuf> {
    SELECTED.with_borrow(|selected| selected.as_ref().map(|icons| icons.path.clone()))
}

pub(crate) fn draw_file(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    size: i32,
    kind: FileIconKind,
) -> bool {
    SELECTED.with_borrow(|selected| {
        let Some(icon) = selected
            .as_ref()
            .and_then(|icons| icons.files[kind as usize].as_ref())
        else {
            return false;
        };
        icon.draw(p, x, y, size);
        true
    })
}

pub(crate) fn draw_folder(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32) -> bool {
    SELECTED.with_borrow(|selected| {
        let Some(icon) = selected.as_ref().and_then(|icons| icons.folder.as_ref()) else {
            return false;
        };
        icon.draw(p, x, y, size);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgui_core::Color;

    #[test]
    fn external_geometry_resolves_and_missing_icons_keep_native_fallback() {
        let source = r##"<svg><rect x="0" y="0" width="24" height="24" fill="#112233"/></svg>"##;
        let pack =
            IconPack::from_bytes(rgui_iconc::compile_pack(&[("folder", source)]).unwrap()).unwrap();
        let icon = Resolved::from_pack(&pack, "folder").unwrap();
        assert!(Resolved::from_pack(&pack, "file-generic").is_none());
        assert_eq!((icon.view_w, icon.view_h), (24.0, 24.0));
        let mut seen = false;
        icon.icon.visit(|op| {
            if let IconOp::Rect { color, .. } = op {
                assert_eq!(color, Color::rgb(17, 34, 51));
                seen = true;
            }
        });
        assert!(seen);
    }

    #[test]
    fn repeated_theme_switches_release_the_previous_selection() {
        let source = r##"<svg><rect width="24" height="24" fill="#112233"/></svg>"##;
        let path = std::path::PathBuf::from("/tmp/opencode").join(format!(
            "rfiles-icon-switch-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            rgui_iconc::compile_pack(&[("folder", source)]).unwrap(),
        )
        .unwrap();
        for _ in 0..100 {
            select(&path).unwrap();
            assert_eq!(current(), Some(path.clone()));
            reload().unwrap();
            reset();
            assert!(current().is_none());
        }
        std::fs::remove_file(path).unwrap();
    }
}
