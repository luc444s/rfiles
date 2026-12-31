//! Bounded, fixed-format color overrides. Never read on the drawing path.
use super::Palette;
use rgui_core::Color;
use std::{fs, io, path::Path};

const MAX_BYTES: u64 = 4096;
const MAX_LINES: usize = 64;

pub(crate) fn path() -> io::Result<std::path::PathBuf> {
    crate::sys::config_home()
        .filter(|home| home.is_absolute())
        .map(|home| home.join("rfiles/colors"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME or XDG_CONFIG_HOME is required"))
}

pub(crate) fn parse_hex(text: &str) -> Option<Color> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(Color::rgb((value >> 16) as u8, (value >> 8) as u8, value as u8))
}

pub(crate) fn apply(source: &str, palette: &mut Palette) {
    for line in source.lines().take(MAX_LINES) {
        let Some((role, value)) = line.split_once('=') else { continue };
        if let (Some(index), Some(color)) = (
            Palette::ROLES.iter().position(|name| *name == role),
            parse_hex(value),
        ) {
            palette.set(index, color);
        }
    }
}

pub(crate) fn load_into(palette: &mut Palette) {
    if let Ok(path) = path() {
        load_from(&path,palette);
    }
}

fn load_from(path: &Path,palette: &mut Palette) {
    if let Ok(metadata) = fs::metadata(path) {
        if metadata.len() <= MAX_BYTES {
            if let Ok(source) = fs::read_to_string(path) {
                apply(&source, palette);
            }
        }
    }
}

pub(crate) fn save_to(path: &Path, base: Palette, edited: Palette) -> io::Result<()> {
    let mut source = String::with_capacity(440);
    for (index, role) in Palette::ROLES.iter().enumerate() {
        let color = edited.get(index).unwrap();
        if base.get(index) != Some(color) {
            use std::fmt::Write;
            writeln!(&mut source, "{role}=#{:02x}{:02x}{:02x}", color.r, color.g, color.b).unwrap();
        }
    }
    fs::create_dir_all(path.parent().ok_or_else(|| io::Error::other("invalid colors path"))?)?;
    let temporary = path.with_file_name(format!("colors.tmp.{}", std::process::id()));
    fs::write(&temporary, source)?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn save(base: Palette, edited: Palette) -> io::Result<()> {
    save_to(&path()?, base, edited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    #[test]
    fn ignores_invalid_entries_and_changes_only_named_roles() {
        let mut palette = Theme::Dark.palette();
        let original = palette;
        apply("accent=#123abc\nunknown=#123456\ntext=#nope\nfolder=#abc\n", &mut palette);
        assert_eq!(palette.accent, Color::rgb(18, 58, 188));
        assert_eq!(palette.text, original.text);
        assert_eq!(palette.folder, original.folder);
        assert_eq!(parse_hex("#1234567"), None);
        assert_eq!(parse_hex("#ffffff"), Some(Color::rgb(255, 255, 255)));
    }

    #[test]
    fn roundtrip_writes_only_modified_roles() {
        let base = Theme::Porcelain.palette();
        let mut edited = base;
        edited.set(8, Color::rgb(1, 2, 3));
        let dir = std::env::temp_dir().join(format!("rfiles-colors-{}", std::process::id()));
        let path = dir.join("colors");
        save_to(&path, base, edited).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "accent=#010203\n");
        let mut reloaded = base;
        apply(&fs::read_to_string(&path).unwrap(), &mut reloaded);
        assert_eq!(reloaded.accent, edited.accent);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn oversized_file_is_ignored_without_partial_overrides() {
        let base = Theme::Porcelain.palette();
        let dir = std::env::temp_dir().join(format!("rfiles-oversized-colors-{}",std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("colors");
        fs::write(&path,format!("accent=#000000\n{}", "x".repeat(4096))).unwrap();
        let mut actual = base;
        load_from(&path,&mut actual);
        assert_eq!(actual.accent,base.accent);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
