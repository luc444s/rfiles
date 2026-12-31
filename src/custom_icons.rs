//! On-demand SVG source management. Rendering only ever sees compiled RPACK data.
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) const ROLES: [&str; 24] = [
    "folder",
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
    "user-home",
    "user-desktop",
    "folder-documents",
    "folder-downloads",
    "folder-pictures",
    "folder-music",
    "folder-videos",
    "user-trash",
    "computer",
    "drive-harddisk",
];

pub(crate) fn role_for_path(path: &Path) -> Option<usize> {
    let stem = path.file_stem()?.to_str()?;
    ROLES.iter().position(|role| *role == stem)
}
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        && !matches!(name, "Native" | "RFiles" | "Bootstrap" | "Geometrized")
}
pub(crate) fn source_root() -> Result<PathBuf, String> {
    crate::sys::config_home()
        .filter(|home| home.is_absolute())
        .map(|home| home.join("rfiles/icon-sources"))
        .ok_or_else(|| "HOME or XDG_CONFIG_HOME required".into())
}
pub(crate) fn source_file(name: &str, index: usize) -> Result<PathBuf, String> {
    if !valid_name(name) || index >= ROLES.len() {
        return Err("invalid pack name or icon role".into());
    }
    Ok(source_root()?
        .join(name)
        .join("roles")
        .join(format!("{}.svg", ROLES[index])))
}
pub(crate) fn user_pack(name: &str) -> bool {
    valid_name(name)
        && source_root().ok().is_some_and(|root| {
            let path = root.join(name);
            [path.clone(), path.join("roles"), path.join("meta")]
                .iter()
                .all(|part| {
                    fs::symlink_metadata(part).is_ok_and(|meta| !meta.file_type().is_symlink())
                })
                && path.join("meta").is_file()
                && path.join("roles").is_dir()
        })
}
pub(crate) fn duplicate_to_custom(name: &str, role: usize) -> Result<String, String> {
    if user_pack(name) {
        return Ok(name.into());
    }
    let folder = match name {
        "RFiles" => "rfiles-icons",
        "Geometrized" => "geometrized-icons",
        _ => {
            return Err(
                "This pack has no SVG source; use Replace SVG to create a Custom override".into(),
            )
        }
    };
    if role >= 24 {
        return Err("invalid role".into());
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("themes")
        .join(folder)
        .join(format!("{}.svg", ROLES[role]));
    import("Custom", role, &path, false)?;
    Ok("Custom".into())
}
pub(crate) fn create(name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid pack name".into());
    }
    let root = source_root()?.join(name);
    if root.exists() {
        return Err("pack already exists".into());
    }
    fs::create_dir_all(root.join("roles")).map_err(|err| err.to_string())?;
    fs::write(root.join("meta"), "license=User-provided\n").map_err(|err| err.to_string())
}

fn compile(
    name: &str,
    replacement: Option<(usize, &str)>,
    removed: Option<usize>,
) -> Result<Option<Vec<u8>>, String> {
    let root = source_root()?.join(name).join("roles");
    let mut entries = Vec::new();
    for (index, role) in ROLES.iter().enumerate() {
        if removed == Some(index) {
            continue;
        }
        let source_path = root.join(format!("{role}.svg"));
        if fs::symlink_metadata(&source_path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err("symlink SVG source is not allowed".into());
        }
        let source = if let Some((target, source)) = replacement {
            if target == index { Some(source.to_owned()) } else {
                match fs::read_to_string(&source_path) {
                    Ok(svg) => Some(svg),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                    Err(error) => return Err(format!("cannot read {}: {error}",source_path.display())),
                }
            }
        } else {
            match fs::read_to_string(&source_path) {
                Ok(svg) => Some(svg),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(format!("cannot read {}: {error}",source_path.display())),
            }
        };
        if let Some(svg) = source {
            if svg.len() > 256 * 1024 {
                return Err("SVG exceeds 256 KiB".into());
            }
            entries.push((*role, svg));
        }
    }
    if entries.is_empty() {
        return Ok(None);
    }
    let references: Vec<_> = entries
        .iter()
        .map(|(name, svg)| (*name, svg.as_str()))
        .collect();
    let metadata = rgui_iconc::PackMetadata::new(name, "User-provided")
        .license_text("User-provided icon sources");
    rgui_iconc::compile_pack_with_color(
        &references,
        &[],
        &metadata,
        rgui_core::Color::rgb(88, 166, 224),
    )
    .map(Some)
    .map_err(|err| err.to_string())
}

fn publish(name: &str, bytes: Option<&[u8]>) -> Result<(), String> {
    let packs = rgui_iconc::install::default_pack_dir().map_err(|err| err.to_string())?;
    let root = packs.join(name);
    if bytes.is_none() {
        if root.join("icons.rpack").exists() {
            rgui_iconc::install::remove_at(&packs, name).map_err(|err| err.to_string())?;
        }
        return Ok(());
    }
    if !root.exists() {
        fs::create_dir_all(&packs).map_err(|err| err.to_string())?;
        let stamp = std::process::id();
        let pack_file = packs.join(format!(".custom-{stamp}.rpack"));
        let license_file = packs.join(format!(".custom-{stamp}.license"));
        let result = (|| {
            fs::write(&pack_file, bytes.unwrap()).map_err(|err| err.to_string())?;
            fs::write(&license_file, "User-provided icon sources\n")
                .map_err(|err| err.to_string())?;
            rgui_iconc::install::install_at(&packs, name, &pack_file, &license_file)
                .map_err(|err| err.to_string())?;
            Ok(())
        })();
        let _ = fs::remove_file(pack_file);
        let _ = fs::remove_file(license_file);
        return result;
    }
    fs::create_dir_all(root.join("licenses")).map_err(|err| err.to_string())?;
    if let Some(bytes) = bytes {
        let temporary = root.join(format!("icons.rpack.tmp.{}", std::process::id()));
        fs::write(&temporary, bytes).map_err(|err| err.to_string())?;
        if let Err(error) = fs::rename(&temporary, root.join("icons.rpack")) {
            let _ = fs::remove_file(temporary);
            return Err(error.to_string());
        }
        fs::write(
            root.join("licenses/LICENSE"),
            "User-provided icon sources\n",
        )
        .map_err(|err| err.to_string())?;
        let icons = rgui_icons::IconPack::from_bytes(bytes.to_vec())
            .map_err(|err|err.to_string())?.len();
        atomic_text(&root.join("manifest.json"),
            &format!("{{\"name\":\"{name}\",\"format\":\"rpack-v2\",\"icons\":{icons},\"license\":\"licenses/LICENSE\"}}\n"))?;
    }
    Ok(())
}

pub(crate) fn import(name: &str, role: usize, file: &Path, tint: bool) -> Result<(), String> {
    if !valid_name(name) || role >= ROLES.len() {
        return Err("invalid name or role".into());
    }
    if source_root()?.join(name).exists() && !user_pack(name) {
        return Err("unsafe or incomplete source directory".into());
    }
    let metadata = fs::symlink_metadata(file).map_err(|err| err.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 256 * 1024 {
        return Err("SVG must be a regular file up to 256 KiB".into());
    }
    let svg = fs::read_to_string(file).map_err(|err| err.to_string())?;
    let bytes = compile(name, Some((role, &svg)), None)?.ok_or("empty icon pack")?;
    let target = source_file(name, role)?;
    if fs::symlink_metadata(&target).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err("symlink SVG source is not allowed".into());
    }
    if !user_pack(name) {
        create(name)?;
    }
    publish(name, Some(&bytes))?;
    fs::create_dir_all(target.parent().unwrap()).map_err(|err| err.to_string())?;
    let temporary = target.with_extension(format!("svg.tmp.{}", std::process::id()));
    fs::write(&temporary, svg).map_err(|err| err.to_string())?;
    fs::rename(&temporary, target).map_err(|err| err.to_string())?;
    clear_maps(name, role)?;
    set_tint(name, role, tint)?;
    Ok(())
}

fn clear_maps(name: &str, role: usize) -> Result<(), String> {
    let path = source_root()?.join(name).join("overrides");
    let previous = fs::read_to_string(&path).unwrap_or_default();
    let prefix = format!("{} map=", ROLES[role]);
    let mut text = String::new();
    for line in previous.lines().filter(|line| !line.starts_with(&prefix)) {
        text.push_str(line);
        text.push('\n');
    }
    atomic_text(&path, &text)
}

pub(crate) fn restore(name: &str, role: usize) -> Result<(), String> {
    if !user_pack(name) {
        return Err("bundled packs are read-only".into());
    }
    let bytes = compile(name, None, Some(role))?;
    publish(name, bytes.as_deref())?;
    let file = source_file(name, role)?;
    if file.exists() {
        fs::remove_file(file).map_err(|err| err.to_string())?;
    }
    set_tint(name, role, false)?;
    clear_maps(name, role)?;
    Ok(())
}

pub(crate) fn tint_roles(name: &str) -> [bool; 24] {
    let mut bits = [false; 24];
    if !valid_name(name) {
        return bits;
    }
    let Some(path) = source_root()
        .ok()
        .map(|root| root.join(name).join("overrides"))
    else {
        return bits;
    };
    if !fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() <= 8192) {
        return bits;
    }
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines().take(64) {
            if let Some((role, "tint=foreground")) = line.split_once(' ') {
                if let Some(index) = ROLES.iter().position(|name| *name == role) {
                    bits[index] = true;
                }
            }
        }
    }
    bits
}

pub(crate) fn map_rules(name: &str) -> [Vec<(rgui_core::Color, MapTarget)>; 24] {
    let mut rules: [Vec<_>; 24] = std::array::from_fn(|_| Vec::new());
    if !valid_name(name) {
        return rules;
    }
    let Some(path) = source_root()
        .ok()
        .map(|root| root.join(name).join("overrides"))
    else {
        return rules;
    };
    if !fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() <= 8192) {
        return rules;
    }
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines().take(128) {
            let Some((role, entry)) = line.split_once(' ') else {
                continue;
            };
            let Some(index) = ROLES.iter().position(|name| *name == role) else {
                continue;
            };
            let Some((source, target)) = entry
                .strip_prefix("map=")
                .and_then(|entry| entry.split_once('>'))
            else {
                continue;
            };
            let Some(source) = crate::theme::colors::parse_hex(source) else {
                continue;
            };
            let target = if let Some(color) = crate::theme::colors::parse_hex(target) {
                MapTarget::Fixed(color)
            } else if let Some(role) = crate::theme::Palette::ROLES
                .iter()
                .position(|name| *name == target)
            {
                MapTarget::Theme(role)
            } else {
                continue;
            };
            if rules[index].len() < 16 {
                rules[index].push((source, target));
            }
        }
    }
    rules
}

#[derive(Clone, Copy)]
pub(crate) enum MapTarget {
    Fixed(rgui_core::Color),
    Theme(usize),
}

pub(crate) fn set_map(name: &str, role: usize, source: &str, target: &str) -> Result<(), String> {
    if !user_pack(name) || role >= 24 {
        return Err("bundled packs are read-only".into());
    }
    if !colors(name, role)?.iter().any(|color| color == source) {
        return Err("source color not present".into());
    }
    if crate::theme::colors::parse_hex(target).is_none()
        && !crate::theme::Palette::ROLES.contains(&target)
    {
        return Err("destination must be #RRGGBB or theme role".into());
    }
    let path = source_root()?.join(name).join("overrides");
    let contents = fs::read_to_string(&path).unwrap_or_default();
    let prefix = format!("{} map={source}>", ROLES[role]);
    let mut lines: Vec<String> = contents
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .map(str::to_owned)
        .collect();
    lines.push(format!("{} map={source}>{target}", ROLES[role]));
    let text = lines.join("\n") + "\n";
    if text.len() > 8192 {
        return Err("too many override rules".into());
    }
    atomic_text(&path, &text)
}

fn atomic_text(path: &Path, text: &str) -> Result<(), String> {
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temp, text).map_err(|err| err.to_string())?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(temp);
        return Err(error.to_string());
    }
    Ok(())
}

pub(crate) fn set_tint(name: &str, role: usize, enabled: bool) -> Result<(), String> {
    if !user_pack(name) || role >= 24 {
        return Err("invalid editable pack or role".into());
    }
    let path = source_root()?.join(name).join("overrides");
    let previous = fs::read_to_string(&path).unwrap_or_default();
    let mut text = String::new();
    for line in previous
        .lines()
        .filter(|line| *line != format!("{} tint=foreground", ROLES[role]))
    {
        text.push_str(line);
        text.push('\n');
    }
    if enabled {
        text.push_str(ROLES[role]);
        text.push_str(" tint=foreground\n");
    }
    let path = source_root()?.join(name).join("overrides");
    if text.len() > 8192 {
        return Err("too many overrides".into());
    }
    atomic_text(&path, &text)
}

pub(crate) fn geometrize(name: &str, role: usize) -> Result<(), String> {
    let file = source_file(name, role)?;
    let source = fs::read_to_string(&file).map_err(|err| err.to_string())?;
    let output =
        rgui_iconc::geometrize_svg(&source, Default::default()).map_err(|err| err.to_string())?;
    let temporary = source_root()?.join(format!("geometrized-{}-{}.svg", std::process::id(), role));
    fs::write(&temporary, output).map_err(|err| err.to_string())?;
    let result = import(name, role, &temporary, false);
    let _ = fs::remove_file(temporary);
    result
}

pub(crate) fn colors(name: &str, role: usize) -> Result<Vec<String>, String> {
    let source = fs::read_to_string(source_file(name, role)?).map_err(|err| err.to_string())?;
    let svg =
        rgui_iconc::geometrize_svg(&source, Default::default()).map_err(|err| err.to_string())?;
    let mut unique = Vec::new();
    for fragment in svg.split('"').skip(1).step_by(2) {
        if fragment.len() == 7
            && fragment.starts_with('#')
            && !unique.iter().any(|color| color == fragment)
        {
            unique.push(fragment.to_owned());
            if unique.len() > 16 {
                return Err("SVG has more than 16 colors".into());
            }
        }
    }
    Ok(unique)
}

pub(crate) fn recolor(
    name: &str,
    role: usize,
    single: Option<rgui_core::Color>,
    mapping: Option<(&str, &str)>,
) -> Result<(), String> {
    let source = fs::read_to_string(source_file(name, role)?).map_err(|err| err.to_string())?;
    let options = rgui_iconc::GeometrizeOptions {
        tint: single,
        ..Default::default()
    };
    let mut svg = rgui_iconc::geometrize_svg(&source, options).map_err(|err| err.to_string())?;
    if let Some((from, to)) = mapping {
        if crate::theme::colors::parse_hex(from).is_none()
            || crate::theme::colors::parse_hex(to).is_none()
        {
            return Err("map colors must use #RRGGBB".into());
        }
        svg = svg.replace(from, to);
    }
    let temporary = source_root()?.join(format!("recolored-{}-{role}.svg", std::process::id()));
    fs::write(&temporary, svg).map_err(|err| err.to_string())?;
    let result = import(name, role, &temporary, false);
    let _ = fs::remove_file(temporary);
    result
}

pub(crate) fn delete(name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("bundled packs are read-only or name is unsafe".into());
    }
    if !user_pack(name) {
        let root = rgui_iconc::install::default_pack_dir().map_err(|err|err.to_string())?;
        return rgui_iconc::install::remove_at(&root,name).map_err(|err|err.to_string());
    }
    let source = source_root()?.join(name);
    for entry in fs::read_dir(source.join("roles")).map_err(|err| err.to_string())? {
        let path = entry.map_err(|err| err.to_string())?.path();
        if !path.is_file()
            || !ROLES.iter().any(|role| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy() == format!("{role}.svg"))
            })
        {
            return Err("unexpected source file; refusing delete".into());
        }
    }
    for entry in fs::read_dir(&source).map_err(|err|err.to_string())? {
        let entry = entry.map_err(|err|err.to_string())?;
        if !["roles","meta","overrides"].iter().any(|part|entry.file_name()==*part) {
            return Err("unexpected source file; refusing delete".into());
        }
    }
    let root = rgui_iconc::install::default_pack_dir().map_err(|err| err.to_string())?;
    if root.join(name).join("icons.rpack").exists() {
        rgui_iconc::install::remove_at(&root, name).map_err(|err| err.to_string())?;
    }
    for entry in fs::read_dir(source.join("roles")).map_err(|err| err.to_string())? {
        fs::remove_file(entry.map_err(|err| err.to_string())?.path())
            .map_err(|err| err.to_string())?;
    }
    fs::remove_dir(source.join("roles")).map_err(|err| err.to_string())?;
    fs::remove_file(source.join("meta")).map_err(|err| err.to_string())?;
    if source.join("overrides").exists() {
        fs::remove_file(source.join("overrides")).map_err(|err|err.to_string())?;
    }
    fs::remove_dir(source).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsafe_names_and_roles_are_rejected() {
        for name in ["", "../foo", "a/b", "Native", "RFiles"] {
            assert!(!valid_name(name));
        }
        assert_eq!(role_for_path(Path::new("folder-downloads.svg")), Some(17));
        assert_eq!(ROLES.len(), 24);
    }

    #[test]
    fn import_replace_recolor_geometrize_and_restore_roundtrip() {
        if std::env::var_os("RFILES_CUSTOM_ICONS_TEST_CHILD").is_none() {
            let root = std::env::temp_dir()
                .join(format!("rfiles-custom-icon-test-{}", std::process::id()));
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--exact")
                .arg("custom_icons::tests::import_replace_recolor_geometrize_and_restore_roundtrip")
                .env("RFILES_CUSTOM_ICONS_TEST_CHILD", "1")
                .env("XDG_CONFIG_HOME", root.join("config"))
                .env("XDG_DATA_HOME", root.join("data"))
                .status()
                .unwrap();
            assert!(result.success());
            let _ = fs::remove_dir_all(root);
            return;
        }
        let svg = r##"<svg viewBox="0 0 20 20"><rect x="1" y="1" width="18" height="18" fill="#112233"/></svg>"##;
        let first = source_root().unwrap().join("first.svg");
        fs::create_dir_all(first.parent().unwrap()).unwrap();
        fs::write(&first, svg).unwrap();
        assert!(import("Custom", 0, &first, false).is_ok());
        assert!(user_pack("Custom"));
        let installed = rgui_iconc::install::default_pack_dir()
            .unwrap()
            .join("Custom/icons.rpack");
        assert_eq!(rgui_icons::IconPack::open(&installed).unwrap().len(), 1);
        assert_eq!(colors("Custom", 0).unwrap(), vec!["#112233"]);
        set_map("Custom", 0, "#112233", "accent").unwrap();
        let rules = map_rules("Custom");
        assert_eq!(rules[0].len(), 1);
        assert!(matches!(rules[0][0].1, MapTarget::Theme(8)));
        set_tint("Custom", 0, true).unwrap();
        assert!(tint_roles("Custom")[0]);
        assert_eq!(map_rules("Custom")[0].len(), 1);
        recolor("Custom", 0, Some(rgui_core::Color::rgb(7, 8, 9)), None).unwrap();
        assert_eq!(colors("Custom", 0).unwrap(), vec!["#070809"]);
        geometrize("Custom", 0).unwrap();
        assert_eq!(rgui_icons::IconPack::open(&installed).unwrap().len(), 1);
        let invalid = source_root().unwrap().join("invalid.svg");
        fs::write(&invalid, "<svg><script/></svg>").unwrap();
        assert!(import("Custom", 0, &invalid, false).is_err());
        assert_eq!(colors("Custom", 0).unwrap(), vec!["#070809"]);
        restore("Custom", 0).unwrap();
        assert!(!source_file("Custom", 0).unwrap().exists());
        assert!(!installed.exists());
        delete("Custom").unwrap();
        assert!(!user_pack("Custom"));
    }
}
