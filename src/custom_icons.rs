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
fn safe_pack_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
pub(crate) fn valid_name(name: &str) -> bool {
    safe_pack_name(name) && !matches!(name, "Native" | "RFiles" | "Bootstrap" | "Geometrized")
}
/// Whether a pack can store per-role color overrides in place.
pub(crate) fn override_pack(name: &str) -> bool {
    safe_pack_name(name)
        && name != "Native"
        && (user_pack(name)
            || rgui_iconc::install::default_pack_dir()
                .ok()
                .is_some_and(|root| root.join(name).join("icons.rpack").is_file()))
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
fn hex(color: rgui_core::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn native_place_svg(role: &str, palette: &crate::theme::Palette) -> Option<String> {
    let accent = hex(palette.accent);
    let paper = hex(palette.paper_edge);
    let cut = hex(palette.surface);
    let folder = hex(palette.folder);
    let folder_tab = hex(palette.folder_tab);
    let svg = match role {
        "folder" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="4" y="6" width="34" height="20" fill="{folder_tab}"/><rect x="0" y="16" width="64" height="44" fill="{folder}"/><rect x="8" y="18" width="48" height="2" fill="{folder_tab}"/></svg>"##
        ),
        "user-home" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><polygon points="8,1 15.5,9 0.5,9" fill="{accent}"/><rect x="3" y="7" width="10" height="8" fill="{accent}"/><rect x="7" y="10" width="2" height="5" fill="{cut}"/></svg>"##
        ),
        "user-desktop" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="1" y="1" width="14" height="14" fill="#4884d6"/><rect x="2" y="2" width="12" height="3" fill="#282c36"/><circle cx="4" cy="4" r="1" fill="#f5f6fa"/><rect x="10" y="3" width="3" height="1" fill="#dce1eb"/></svg>"##
        ),
        "folder-documents" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="3" y="1" width="10" height="14" fill="{paper}"/><rect x="5" y="5" width="6" height="1" fill="{cut}"/><rect x="5" y="8" width="6" height="1" fill="{cut}"/><rect x="5" y="11" width="4" height="1" fill="{cut}"/></svg>"##
        ),
        "folder-downloads" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="7" y="1" width="2" height="7" fill="#3ea577"/><polygon points="3.5,7 12.5,7 8,12" fill="#3ea577"/><rect x="1" y="11" width="2" height="4" fill="#3ea577"/><rect x="13" y="11" width="2" height="4" fill="#3ea577"/><rect x="2" y="14" width="12" height="2" fill="#3ea577"/><rect x="3" y="12" width="10" height="2" fill="#3ea577"/></svg>"##
        ),
        "folder-pictures" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="1" y="2" width="14" height="12" fill="{accent}"/><circle cx="6.5" cy="5.5" r="1.5" fill="{cut}"/><polygon points="8,6 14,13 2,13" fill="{cut}"/><polygon points="5,9 8.5,13 1.5,13" fill="{cut}"/></svg>"##
        ),
        "folder-music" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="2" y="10" width="5" height="4" fill="#e18b43"/><rect x="9" y="9" width="5" height="4" fill="#e18b43"/><rect x="6" y="4" width="1" height="8" fill="#e18b43"/><rect x="13" y="3" width="1" height="8" fill="#e18b43"/><rect x="6" y="3" width="8" height="2" fill="#e18b43"/></svg>"##
        ),
        "folder-videos" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="1" y="2" width="14" height="12" fill="#9571d5"/><polygon points="5,5 8,5 11,8 8,11 5,11" fill="{cut}"/></svg>"##
        ),
        "user-trash" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="6" y="1" width="4" height="2" fill="{paper}"/><rect x="2" y="3" width="12" height="2" fill="{paper}"/><rect x="3" y="5" width="10" height="9" fill="{paper}"/><rect x="6" y="7" width="1" height="5" fill="{cut}"/><rect x="9" y="7" width="1" height="5" fill="{cut}"/></svg>"##
        ),
        "computer" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="1" y="1" width="14" height="10" fill="#0f71b8"/><rect x="2" y="2" width="12" height="8" fill="#1a9dd7"/><rect x="3" y="3" width="5" height="4" fill="#44d3eb"/><rect x="7" y="6" width="6" height="3" fill="#1284c9"/><rect x="7" y="11" width="2" height="2" fill="#b0b8be"/><rect x="4" y="13" width="8" height="2" fill="#96a1ab"/></svg>"##
        ),
        "drive-harddisk" => format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="1" y="4" width="14" height="9" fill="{paper}"/><rect x="3" y="8" width="6" height="1" fill="{cut}"/><circle cx="12.5" cy="8.5" r="1.5" fill="{cut}"/></svg>"##
        ),
        _ => return None,
    };
    Some(svg)
}

pub(crate) fn duplicate_to_custom(
    name: &str,
    role: usize,
    palette: &crate::theme::Palette,
) -> Result<String, String> {
    if role >= 24 {
        return Err("invalid role".into());
    }
    if user_pack(name) && source_file(name, role)?.is_file() {
        return Ok(name.into());
    }
    let pack_folder = match name {
        "Geometrized" => Some("geometrized-icons"),
        "RFiles" => Some("rfiles-icons"),
        _ => None,
    };
    if !user_pack(name) && pack_folder.is_none() && name != "Custom" {
        return Err(
            "This pack has no SVG source; use Single color or Map colors instead".into(),
        );
    }
    let target = if user_pack(name) { name } else { "Custom" };
    if let Some(folder) = pack_folder {
        let source_name = match ROLES[role] {
            "user-home" => "house",
            other => other,
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("themes")
            .join(folder)
            .join(format!("{source_name}.svg"));
        import(target, role, &path, false)?;
        return Ok(target.into());
    }
    if let Some(svg) = native_place_svg(ROLES[role], palette) {
        import_svg(target, role, &svg, false)?;
        return Ok(target.into());
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("themes")
        .join("rfiles-icons")
        .join(format!("{}.svg", ROLES[role]));
    import(target, role, &path, false)?;
    Ok(target.into())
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
    entries.sort_by(|left, right| left.0.cmp(right.0));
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
    import_svg(name, role, &svg, tint)
}

fn import_svg(name: &str, role: usize, svg: &str, tint: bool) -> Result<(), String> {
    if svg.len() > 256 * 1024 {
        return Err("SVG exceeds 256 KiB".into());
    }
    let bytes = compile(name, Some((role, svg)), None)?.ok_or("empty icon pack")?;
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
    fs::write(&temporary, svg.as_bytes()).map_err(|err| err.to_string())?;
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
        if !override_pack(name) {
            return Err("bundled packs are read-only".into());
        }
        return clear_role_overrides(name, role);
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
    if !safe_pack_name(name) || name == "Native" {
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
    if !safe_pack_name(name) || name == "Native" {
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

pub(crate) fn single_colors(name: &str) -> [Option<rgui_core::Color>; 24] {
    let mut singles = [None; 24];
    if !safe_pack_name(name) || name == "Native" {
        return singles;
    }
    let Some(path) = source_root()
        .ok()
        .map(|root| root.join(name).join("overrides"))
    else {
        return singles;
    };
    if !fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() <= 8192) {
        return singles;
    }
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines().take(128) {
            let Some((role, entry)) = line.split_once(' ') else {
                continue;
            };
            let Some(index) = ROLES.iter().position(|name| *name == role) else {
                continue;
            };
            if let Some(color) = entry
                .strip_prefix("single=")
                .and_then(crate::theme::colors::parse_hex)
            {
                singles[index] = Some(color);
            }
        }
    }
    singles
}

#[derive(Clone, Copy)]
pub(crate) enum MapTarget {
    Fixed(rgui_core::Color),
    Theme(usize),
}

fn override_text(name: &str) -> String {
    source_root()
        .ok()
        .and_then(|root| fs::read_to_string(root.join(name).join("overrides")).ok())
        .unwrap_or_default()
}

fn write_overrides(name: &str, text: &str) -> Result<(), String> {
    if text.len() > 8192 {
        return Err("too many override rules".into());
    }
    let dir = source_root()?.join(name);
    if fs::symlink_metadata(&dir).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err("symlink icon override directory is not allowed".into());
    }
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    atomic_text(&dir.join("overrides"), text)
}

fn role_prefix(role: usize) -> String {
    format!("{} ", ROLES[role])
}

pub(crate) fn set_map(name: &str, role: usize, source: &str, target: &str) -> Result<(), String> {
    if !override_pack(name) || role >= 24 {
        return Err("invalid editable pack or role".into());
    }
    if !colors(name, role)?.iter().any(|color| color == source) {
        return Err("source color not present".into());
    }
    if crate::theme::colors::parse_hex(target).is_none()
        && !crate::theme::Palette::ROLES.contains(&target)
    {
        return Err("destination must be #RRGGBB or theme role".into());
    }
    let contents = override_text(name);
    let prefix = format!("{} map={source}>", ROLES[role]);
    let mut lines: Vec<String> = contents
        .lines()
        .filter(|line| !line.starts_with(&prefix) && !line.starts_with(&format!("{} single=", ROLES[role])))
        .map(str::to_owned)
        .collect();
    lines.push(format!("{} map={source}>{target}", ROLES[role]));
    write_overrides(name, &(lines.join("\n") + "\n"))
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
    if !override_pack(name) || role >= 24 {
        return Err("invalid editable pack or role".into());
    }
    let previous = override_text(name);
    let mut text = String::new();
    let tint_line = format!("{} tint=foreground", ROLES[role]);
    let single_prefix = format!("{} single=", ROLES[role]);
    for line in previous
        .lines()
        .filter(|line| *line != tint_line && (!enabled || !line.starts_with(&single_prefix)))
    {
        text.push_str(line);
        text.push('\n');
    }
    if enabled {
        text.push_str(&tint_line);
        text.push('\n');
    }
    write_overrides(name, &text)
}

pub(crate) fn set_single(
    name: &str,
    role: usize,
    color: Option<rgui_core::Color>,
) -> Result<(), String> {
    if !override_pack(name) || role >= 24 {
        return Err("invalid editable pack or role".into());
    }
    let previous = override_text(name);
    let prefix = format!("{} single=", ROLES[role]);
    let tint_line = format!("{} tint=foreground", ROLES[role]);
    let mut text = String::new();
    for line in previous
        .lines()
        .filter(|line| !line.starts_with(&prefix) && (color.is_none() || *line != tint_line))
    {
        text.push_str(line);
        text.push('\n');
    }
    if let Some(color) = color {
        text.push_str(&prefix);
        text.push_str(&hex(color));
        text.push('\n');
    }
    write_overrides(name, &text)
}

fn clear_role_overrides(name: &str, role: usize) -> Result<(), String> {
    let prefix = role_prefix(role);
    let previous = override_text(name);
    let mut text = String::new();
    for line in previous.lines().filter(|line| !line.starts_with(&prefix)) {
        text.push_str(line);
        text.push('\n');
    }
    write_overrides(name, &text)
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
    if let Ok(file) = source_file(name, role) {
        if file.is_file() {
            let source = fs::read_to_string(&file).map_err(|err| err.to_string())?;
            let svg = rgui_iconc::geometrize_svg(&source, Default::default())
                .map_err(|err| err.to_string())?;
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
            return Ok(unique);
        }
    }
    crate::external_icons::pack_role_colors(name, role)
}

pub(crate) fn recolor(
    name: &str,
    role: usize,
    single: Option<rgui_core::Color>,
    mapping: Option<(&str, &str)>,
) -> Result<(), String> {
    if single.is_some() && !source_file(name, role).is_ok_and(|file| file.is_file()) {
        return set_single(name, role, single);
    }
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
        let palette = crate::theme::Theme::Porcelain.palette();
        assert!(import("Custom", 0, &first, false).is_ok());
        assert!(user_pack("Custom"));
        assert_eq!(duplicate_to_custom("Custom", 18, &palette).unwrap(), "Custom");
        assert!(source_file("Custom", 18).unwrap().is_file());
        assert!(!colors("Custom", 18).unwrap().is_empty());
        restore("Custom", 18).unwrap();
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

    #[test]
    fn all_roles_can_be_customized_and_restored() {
        if std::env::var_os("RFILES_ALL_ROLES_TEST").is_none() {
            let root = std::env::temp_dir()
                .join(format!("rfiles-all-roles-test-{}", std::process::id()));
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--exact")
                .arg("custom_icons::tests::all_roles_can_be_customized_and_restored")
                .env("RFILES_ALL_ROLES_TEST", "1")
                .env("XDG_CONFIG_HOME", root.join("config"))
                .env("XDG_DATA_HOME", root.join("data"))
                .status()
                .unwrap();
            assert!(result.success());
            let _ = fs::remove_dir_all(root);
            return;
        }
        let palette = crate::theme::Theme::Porcelain.palette();
        for role in 0..ROLES.len() {
            assert_eq!(
                duplicate_to_custom("Custom", role, &palette)
                    .unwrap_or_else(|error| panic!("{}: {error}", ROLES[role])),
                "Custom"
            );
            assert!(source_file("Custom", role).unwrap().is_file());
        }
        for role in 0..ROLES.len() {
            assert!(!colors("Custom", role).unwrap().is_empty(), "{}", ROLES[role]);
            recolor(
                "Custom",
                role,
                Some(rgui_core::Color::rgb(200, 100, 50)),
                None,
            )
            .unwrap_or_else(|error| panic!("{}: {error}", ROLES[role]));
            assert!(!colors("Custom", role).unwrap().is_empty());
            geometrize("Custom", role).unwrap_or_else(|error| panic!("{}: {error}", ROLES[role]));
            restore("Custom", role).unwrap();
            assert!(!source_file("Custom", role).unwrap().exists());
        }
    }
    #[test]
    fn bootstrap_color_overrides_stay_in_pack() {
        if std::env::var_os("RFILES_BOOTSTRAP_OVERRIDE_TEST").is_none() {
            let root = std::env::temp_dir()
                .join(format!("rfiles-bootstrap-override-test-{}", std::process::id()));
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--exact")
                .arg("custom_icons::tests::bootstrap_color_overrides_stay_in_pack")
                .env("RFILES_BOOTSTRAP_OVERRIDE_TEST", "1")
                .env("XDG_CONFIG_HOME", root.join("config"))
                .env("XDG_DATA_HOME", root.join("data"))
                .status()
                .unwrap();
            assert!(result.success());
            let _ = fs::remove_dir_all(root);
            return;
        }
        let packs = rgui_iconc::install::default_pack_dir().unwrap();
        fs::create_dir_all(packs.join("Bootstrap")).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("themes/rfiles.rpack"),
            packs.join("Bootstrap/icons.rpack"),
        )
        .unwrap();
        let palette = crate::theme::Theme::Porcelain.palette();
        assert!(duplicate_to_custom("Bootstrap", 0, &palette).is_err());
        assert!(override_pack("Bootstrap"));
        let color = rgui_core::Color::rgb(200, 100, 50);
        set_single("Bootstrap", 0, Some(color)).unwrap();
        assert_eq!(single_colors("Bootstrap")[0].map(|c| (c.r, c.g, c.b)), Some((200, 100, 50)));
        set_tint("Bootstrap", 0, true).unwrap();
        assert_eq!(single_colors("Bootstrap")[0], None);
        assert!(tint_roles("Bootstrap")[0]);
        let source = colors("Bootstrap", 0).unwrap();
        assert!(!source.is_empty());
        set_map("Bootstrap", 0, &source[0], "#112233").unwrap();
        assert_eq!(map_rules("Bootstrap")[0].len(), 1);
        set_single("Bootstrap", 0, Some(color)).unwrap();
        assert_eq!(single_colors("Bootstrap")[0].map(|c| (c.r, c.g, c.b)), Some((200, 100, 50)));
        restore("Bootstrap", 0).unwrap();
        assert_eq!(single_colors("Bootstrap")[0], None);
        assert!(!tint_roles("Bootstrap")[0]);
        assert!(map_rules("Bootstrap")[0].is_empty());
    }

}
