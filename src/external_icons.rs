//! Explicit, bounded opt-in for beta RPACK icon previews.
//! Native icons remain the default and fallback.
use crate::{file_icons::FileIconKind, fs::PlaceKind, icon_geometry::draw_op, paint::Painter};
use rgui_core::Color;
use rgui_draw::icon::IconOp;
use rgui_icons::{IconPack, PreparedIcon};
use std::{
    cell::RefCell,
    fs, io,
    path::{Path, PathBuf},
};

const FILE_NAMES: [&[&str]; 13] = [
    &["file-archive", "file-earmark-zip"],
    &["file-code", "file-earmark-code"],
    &["file-config", "file-earmark-code"],
    &["file-doc", "file-earmark-word", "file-earmark-text"],
    &["file-docx", "file-earmark-word", "file-earmark-text"],
    &["file-generic", "file-earmark"],
    &["file-pdf", "file-earmark-pdf"],
    &["file-ppt", "file-earmark-ppt"],
    &["file-pptx", "file-earmark-ppt"],
    &["file-txt", "file-earmark-text"],
    &["file-xls", "file-earmark-excel", "file-earmark-spreadsheet"],
    &[
        "file-xlsx",
        "file-earmark-excel",
        "file-earmark-spreadsheet",
    ],
    &["image-x-generic", "file-earmark-image"],
];
const FOLDER_NAME: &str = "folder";
const PLACE_NAMES: [&[&str]; 10] = [
    &["user-home", "house", "house-door"],
    &["user-desktop", "desktop", "display"],
    &["folder-documents", "folder-document", "file-earmark-text"],
    &["folder-download", "folder-downloads", "download"],
    &["folder-pictures", "folder-picture", "image"],
    &["folder-music", "music-note"],
    &["folder-videos", "folder-video", "camera-video", "film"],
    &["user-trash", "trash", "trash3"],
    &["computer", "pc-display"],
    &["drive-harddisk", "hdd", "hdd-network"],
];

fn place_index(kind: PlaceKind) -> usize {
    match kind {
        PlaceKind::Home => 0,
        PlaceKind::Desktop => 1,
        PlaceKind::Documents => 2,
        PlaceKind::Downloads => 3,
        PlaceKind::Pictures => 4,
        PlaceKind::Music => 5,
        PlaceKind::Videos => 6,
        PlaceKind::RecycleBin => 7,
        PlaceKind::ThisPc => 8,
        PlaceKind::Partition => 9,
    }
}

struct Resolved {
    icon: PreparedIcon<'static>,
    view_box: [f32; 4],
    tint: bool,
    single: Option<Color>,
    maps: Vec<(Color,crate::custom_icons::MapTarget)>,
}

fn recolor(op: IconOp<'_>, color: Color) -> IconOp<'_> {
    match op {
        IconOp::Rect { x, y, w, h, r, .. } => IconOp::Rect {
            x,
            y,
            w,
            h,
            r,
            color,
        },
        IconOp::Circle { x, y, r, .. } => IconOp::Circle { x, y, r, color },
        IconOp::Path {
            edges, fill, width, ..
        } => IconOp::Path {
            edges,
            fill,
            width,
            color,
        },
    }
}

impl Resolved {
    fn from_pack(pack: &IconPack, name: &str, tint: bool,
        maps: &[(Color,crate::custom_icons::MapTarget)], single: Option<Color>) -> Option<Self> {
        let resolved = pack.resolve(name)?;
        let view_box = resolved.view_box();
        Some(Self {
            icon: resolved.prepare_owned(),
            view_box,
            tint: pack.tint() || tint,
            single,
            maps: maps.to_vec(),
        })
    }

    fn draw(&self, p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32) {
        let [view_x, view_y, view_w, view_h] = self.view_box;
        let tint = self.tint.then_some(p.text_color());
        self.icon.visit(|op| {
            let original = match &op {
                IconOp::Rect { color,.. } | IconOp::Circle { color,.. }
                    | IconOp::Path { color,.. } => *color,
            };
            let mapped = self.maps.iter().find(|(source,_)|
                source.r==original.r && source.g==original.g && source.b==original.b)
                .map(|(_,target)|match target {
                    crate::custom_icons::MapTarget::Fixed(color) => *color,
                    crate::custom_icons::MapTarget::Theme(role) => p.palette.get(*role).unwrap(),
                });
            // Per-role overrides win over the pack-wide tint: single color first,
            // then explicit color maps, then the foreground tint.
            let color = self.single.or(mapped).or(tint);
            let op = color.map_or(op, |color| recolor(op,
                Color::rgba(color.r,color.g,color.b,original.a)));
            draw_op(p, x, y, size, view_x, view_y, view_w, view_h, op);
        });
    }
}

struct ExternalIcons {
    path: PathBuf,
    files: [Option<Resolved>; FILE_NAMES.len()],
    folder: Option<Resolved>,
    places: [Option<Resolved>; PLACE_NAMES.len()],
}

impl ExternalIcons {
    fn open(path: &Path) -> Option<Self> {
        let pack = IconPack::open(path).ok()?;
        let tints = path.parent().and_then(|path|path.file_name()).and_then(|name|name.to_str())
            .map(crate::custom_icons::tint_roles).unwrap_or([false;24]);
        let maps = path.parent().and_then(|path|path.file_name()).and_then(|name|name.to_str())
            .map(crate::custom_icons::map_rules).unwrap_or_else(||std::array::from_fn(|_|Vec::new()));
        let singles = path.parent().and_then(|path|path.file_name()).and_then(|name|name.to_str())
            .map(crate::custom_icons::single_colors).unwrap_or([None;24]);
        Some(Self {
            path: path.to_owned(),
            files: std::array::from_fn(|index| {
                FILE_NAMES[index]
                    .iter()
                    .find_map(|name| Resolved::from_pack(&pack, name, tints[index+1],&maps[index+1],singles[index+1]))
            }),
            folder: Resolved::from_pack(&pack, FOLDER_NAME, tints[0],&maps[0],singles[0]),
            places: std::array::from_fn(|index| {
                PLACE_NAMES[index]
                    .iter()
                    .find_map(|name| Resolved::from_pack(&pack, name, tints[index+14],&maps[index+14],singles[index+14]))
            }),
        })
    }
}

thread_local! {
    static SELECTED: RefCell<Option<ExternalIcons>> = RefCell::new(None);
}

fn preference_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("rfiles").join("icon_pack"))
}

fn load_preference_from(path: &Path) -> Option<String> {
    let name = fs::read_to_string(path).ok()?.trim().to_owned();
    (!name.is_empty() && name != "native" && valid_name(&name)).then_some(name)
}

fn save_preference_to(path: &Path, name: Option<&str>) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, format!("{}\n", name.unwrap_or("native")))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

fn save_preference(name: Option<&str>) -> io::Result<()> {
    let path = preference_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "HOME or XDG_CONFIG_HOME is required",
        )
    })?;
    save_preference_to(&path, name)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

pub(crate) fn initialize() -> Option<String> {
    if let Some(path) = std::env::var_os("RFILES_ICON_PACK") {
        return select(Path::new(&path))
            .err()
            .map(|error| format!("RFILES_ICON_PACK: {error}; using Native icons"));
    }
    let name = preference_path().and_then(|path| load_preference_from(&path))?;
    let root = match rgui_iconc::install::default_pack_dir() {
        Ok(root) => root,
        Err(error) => return Some(format!("Icon pack setting: {error}; using Native icons")),
    };
    if select(&root.join(&name).join("icons.rpack")).is_err() {
        return Some(format!(
            "Icon pack {name:?} is unavailable; using Native icons"
        ));
    }
    None
}

pub(crate) fn select(path: &Path) -> Result<(), &'static str> {
    let icons = ExternalIcons::open(path).ok_or("Invalid or unreadable icon pack")?;
    SELECTED.with_borrow_mut(|selected| *selected = Some(icons));
    Ok(())
}

pub(crate) fn select_installed(name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("Invalid icon pack name".into());
    }
    let root = rgui_iconc::install::default_pack_dir().map_err(|error| error.to_string())?;
    select(&root.join(name).join("icons.rpack")).map_err(str::to_owned)?;
    save_preference(Some(name))
        .map_err(|error| format!("Icon pack selected, but could not save setting: {error}"))
}

pub(crate) fn reset() {
    SELECTED.with_borrow_mut(|selected| *selected = None);
}

pub(crate) fn reset_native() -> Result<(), String> {
    reset();
    save_preference(None)
        .map_err(|error| format!("Native icons selected, but could not save setting: {error}"))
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

pub(crate) fn pack_role_colors(name: &str, role: usize) -> Result<Vec<String>, String> {
    let root = rgui_iconc::install::default_pack_dir().map_err(|error| error.to_string())?;
    let pack = IconPack::open(root.join(name).join("icons.rpack"))
        .map_err(|error| error.to_string())?;
    let names: &[&str] = match role {
        0 => &[FOLDER_NAME],
        1..=13 => FILE_NAMES[role - 1],
        14..=23 => PLACE_NAMES[role - 14],
        _ => return Err("invalid icon role".into()),
    };
    let resolved = names
        .iter()
        .find_map(|icon| pack.resolve(icon))
        .ok_or_else(|| "icon not present in pack".to_owned())?;
    let prepared = resolved.prepare_owned();
    let mut unique = Vec::new();
    prepared.visit(|op| {
        let color = match op {
            IconOp::Rect { color, .. }
            | IconOp::Circle { color, .. }
            | IconOp::Path { color, .. } => color,
        };
        let value = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
        if !unique.iter().any(|existing| existing == &value) {
            unique.push(value);
        }
    });
    if unique.len() > 16 {
        return Err("icon has more than 16 colors".into());
    }
    Ok(unique)
}

pub(crate) fn draw_gallery(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32, index: usize) -> bool {
    SELECTED.with_borrow(|selected| {
        let Some(icons) = selected.as_ref() else { return false; };
        let icon = match index {
            0 => icons.folder.as_ref(),
            1..=13 => icons.files[index-1].as_ref(),
            14..=23 => icons.places[index-14].as_ref(),
            _ => None,
        };
        if let Some(icon) = icon {
            icon.draw(p,x,y,size);
            true
        } else { false }
    })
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

pub(crate) fn draw_place(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    size: i32,
    kind: PlaceKind,
) -> bool {
    SELECTED.with_borrow(|selected| {
        let Some(icon) = selected
            .as_ref()
            .and_then(|icons| icons.places[place_index(kind)].as_ref())
        else {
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
        let icon = Resolved::from_pack(&pack, "folder", false,&[],None).unwrap();
        assert!(Resolved::from_pack(&pack, "file-generic", false,&[],None).is_none());
        assert_eq!(icon.view_box, [0.0, 0.0, 24.0, 24.0]);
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
    fn preference_roundtrips_and_ignores_unsafe_or_native_values() {
        let root = std::env::temp_dir().join(format!(
            "rfiles-icon-pref-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("icon_pack");
        save_preference_to(&path, Some("Demo")).unwrap();
        assert_eq!(load_preference_from(&path), Some("Demo".into()));
        save_preference_to(&path, None).unwrap();
        assert_eq!(load_preference_from(&path), None);
        fs::write(&path, "../../escape\n").unwrap();
        assert_eq!(load_preference_from(&path), None);
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn repeated_theme_switches_release_the_previous_selection() {
        let source = r##"<svg><rect width="24" height="24" fill="#112233"/></svg>"##;
        let path = std::env::temp_dir().join(format!(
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
