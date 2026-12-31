//! User-created themes stored as local JSON files.
use super::{Palette, Theme, CUSTOM_THEMES};
use rgui_core::Color;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MAX_FILE_BYTES: u64 = 16 * 1024;
const MAX_NAME_LEN: usize = 32;

pub(crate) struct LocalTheme {
    pub(crate) name: &'static str,
    pub(crate) palette: Palette,
    pub(crate) path: PathBuf,
}

static LOCAL: OnceLock<Mutex<Vec<LocalTheme>>> = OnceLock::new();

fn dir() -> Result<PathBuf, String> {
    crate::sys::config_home()
        .filter(|home| home.is_absolute())
        .map(|home| home.join("rfiles/themes"))
        .ok_or_else(|| "HOME or XDG_CONFIG_HOME is required".into())
}

fn registry() -> &'static Mutex<Vec<LocalTheme>> {
    LOCAL.get_or_init(|| {
        let themes = dir().map(|dir| load_dir(&dir)).unwrap_or_default();
        Mutex::new(themes)
    })
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= MAX_NAME_LEN
        && !name.chars().any(char::is_control)
}

fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

pub(crate) fn to_json(name: &str, palette: Palette) -> String {
    let encoded_name = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
    let mut out = format!("{{\n  \"name\": {encoded_name},\n  \"colors\": {{\n");
    for (index, role) in Palette::ROLES.iter().enumerate() {
        let comma = if index + 1 == Palette::ROLES.len() { "" } else { "," };
        out.push_str(&format!(
            "    \"{role}\": \"{}\"{comma}\n",
            hex(palette.get(index).unwrap())
        ));
    }
    out.push_str("  }\n}\n");
    out
}

pub(crate) fn parse_json(source: &str) -> Result<(String, Palette), String> {
    if source.len() as u64 > MAX_FILE_BYTES {
        return Err("theme JSON exceeds 16 KiB".into());
    }
    let value: serde_json::Value =
        serde_json::from_str(source).map_err(|error| format!("invalid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "theme JSON must be an object".to_owned())?;
    if let Some(key) = object.keys().find(|key| !matches!(key.as_str(), "name" | "colors")) {
        return Err(format!("unknown theme field: {key}"));
    }
    let name = object
        .get("name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "theme JSON requires a string \"name\"".to_owned())?
        .trim()
        .to_owned();
    if !valid_name(&name) {
        return Err("theme name must be 1-32 characters without control characters".into());
    }
    let colors = object
        .get("colors")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "theme JSON requires a \"colors\" object".to_owned())?;
    if let Some(key) = colors
        .keys()
        .find(|key| !Palette::ROLES.contains(&key.as_str()))
    {
        return Err(format!("unknown color role: {key}"));
    }
    let mut palette = Theme::Porcelain.palette();
    for (index, role) in Palette::ROLES.iter().enumerate() {
        let value = colors
            .get(*role)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("missing color role: {role}"))?;
        let color = crate::theme::colors::parse_hex(value)
            .ok_or_else(|| format!("color {role} must be #RRGGBB"))?;
        palette.set(index, color);
    }
    Ok((name, palette))
}

fn load_dir(dir: &Path) -> Vec<LocalTheme> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    let mut themes = Vec::new();
    for path in paths {
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_FILE_BYTES
        {
            continue;
        }
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok((name, palette)) = parse_json(&source) else {
            continue;
        };
        if builtin_name(&name)
            || themes
                .iter()
                .any(|theme: &LocalTheme| theme.name == name.as_str())
        {
            continue;
        }
        themes.push(LocalTheme {
            name: Box::leak(name.into_boxed_str()),
            palette,
            path,
        });
    }
    themes
}

fn builtin_name(name: &str) -> bool {
    Theme::ALL.iter().any(|theme| theme.label() == name)
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if matches!(ch, '-' | '_') {
            out.push(ch);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "theme".into()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn unique_path(dir: &Path, name: &str, current: Option<&Path>) -> PathBuf {
    let base = slug(name);
    let mut path = dir.join(format!("{base}.json"));
    if current.is_some_and(|current| current == path) || !path.exists() {
        return path;
    }
    for suffix in 2..1000 {
        path = dir.join(format!("{base}-{suffix}.json"));
        if current.is_some_and(|current| current == path) || !path.exists() {
            return path;
        }
    }
    dir.join(format!("{base}-{}.json", std::process::id()))
}

fn write_json(path: &Path, name: &str, palette: Palette) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("invalid theme path")?)
        .map_err(|error| error.to_string())?;
    let temporary = path.with_file_name(format!(
        ".{}.tmp.{}",
        path.file_name().and_then(|name| name.to_str()).unwrap_or("theme"),
        std::process::id()
    ));
    fs::write(&temporary, to_json(name, palette)).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    Ok(())
}

pub(crate) fn len() -> usize {
    registry().lock().map(|themes| themes.len()).unwrap_or(0)
}

pub(crate) fn name(index: usize) -> Option<&'static str> {
    registry()
        .lock()
        .ok()
        .and_then(|themes| themes.get(index).map(|theme| theme.name))
}

pub(crate) fn palette(index: usize) -> Option<Palette> {
    registry()
        .lock()
        .ok()
        .and_then(|themes| themes.get(index).map(|theme| theme.palette))
}

pub(crate) fn theme_index(theme: Theme) -> Option<usize> {
    match theme {
        Theme::Custom(index) if index >= CUSTOM_THEMES.len() => Some(index - CUSTOM_THEMES.len()),
        _ => None,
    }
}

pub(crate) fn local_index(theme: Theme) -> Option<usize> {
    theme_index(theme)
}

pub(crate) fn ensure_name_free(name: &str, except: Option<usize>) -> Result<(), String> {
    if !valid_name(name) {
        return Err("theme name must be 1-32 characters without control characters".into());
    }
    if builtin_name(name) {
        return Err(format!("theme name is reserved: {name}"));
    }
    let themes = registry().lock().map_err(|_| "theme registry unavailable".to_owned())?;
    if themes
        .iter()
        .enumerate()
        .any(|(index, theme)| Some(index) != except && theme.name == name)
    {
        return Err(format!("a theme named {name} already exists"));
    }
    Ok(())
}

pub(crate) fn fresh_name(base: &str) -> String {
    if ensure_name_free(base, None).is_ok() {
        return base.to_owned();
    }
    for suffix in 2..1000 {
        let candidate = format!("{base} {suffix}");
        if ensure_name_free(&candidate, None).is_ok() {
            return candidate;
        }
    }
    format!("{base} {}", std::process::id())
}

pub(crate) fn create(name: &str, palette: Palette) -> Result<Theme, String> {
    ensure_name_free(name, None)?;
    let dir = dir()?;
    let path = unique_path(&dir, name, None);
    write_json(&path, name, palette)?;
    let mut themes = registry().lock().map_err(|_| "theme registry unavailable".to_owned())?;
    themes.push(LocalTheme {
        name: Box::leak(name.to_owned().into_boxed_str()),
        palette,
        path,
    });
    let local_index = themes.len() - 1;
    Ok(Theme::Custom(CUSTOM_THEMES.len() + local_index))
}

pub(crate) fn update(
    theme: Theme,
    name: &str,
    palette: Palette,
) -> Result<Theme, String> {
    let Some(index) = theme_index(theme) else {
        return create(name, palette);
    };
    ensure_name_free(name, Some(index))?;
    let dir = dir()?;
    let mut themes = registry().lock().map_err(|_| "theme registry unavailable".to_owned())?;
    let current_path = themes
        .get(index)
        .map(|theme| theme.path.clone())
        .ok_or_else(|| "theme no longer exists".to_owned())?;
    let path = unique_path(&dir, name, Some(&current_path));
    write_json(&path, name, palette)?;
    if path != current_path {
        let _ = fs::remove_file(&current_path);
    }
    let entry = themes.get_mut(index).ok_or_else(|| "theme no longer exists".to_owned())?;
    entry.name = Box::leak(name.to_owned().into_boxed_str());
    entry.palette = palette;
    entry.path = path;
    Ok(Theme::Custom(CUSTOM_THEMES.len() + index))
}

pub(crate) fn save_palette(theme: Theme, palette: Palette) -> Result<(), String> {
    let Some(index) = theme_index(theme) else {
        return Err("not a local theme".into());
    };
    let mut themes = registry().lock().map_err(|_| "theme registry unavailable".to_owned())?;
    let entry = themes.get_mut(index).ok_or("theme no longer exists")?;
    write_json(&entry.path, entry.name, palette)?;
    entry.palette = palette;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip_preserves_name_and_all_colors() {
        let palette = Theme::Dark.palette();
        let text = to_json("My Theme", palette);
        let (name, parsed) = parse_json(&text).unwrap();
        assert_eq!(name, "My Theme");
        for index in 0..Palette::ROLES.len() {
            assert_eq!(parsed.get(index), palette.get(index));
        }
    }

    #[test]
    fn invalid_theme_json_is_rejected() {
        assert!(parse_json("{}").is_err());
        assert!(parse_json("{\"name\":\"X\",\"colors\":{}}").is_err());
        let valid = to_json("Valid", Theme::Dark.palette());
        assert!(parse_json(&valid.replace("\"#", "\"#zz")).is_err());
        assert!(parse_json(&valid.replace("Valid", "")).is_err());
    }
}
