//! Explicit directory import. Archive extraction remains a separate phase.
use crate::{
    freedesktop::{compile_theme, ThemeIndex},
    install,
};
use std::{
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Locate index.theme files at bounded depth; never descend into symlinks.
pub fn discover_themes(root: &Path) -> Result<Vec<PathBuf>> {
    let root = root.canonicalize()?;
    let mut pending = vec![(root.clone(), 0u8)];
    let mut found = Vec::new();
    let mut visited = 0usize;
    while let Some((dir, depth)) = pending.pop() {
        visited += 1;
        if visited > 4096 {
            return Err("theme archive has too many directories".into());
        }
        let index = dir.join("index.theme");
        if fs::symlink_metadata(&index).is_ok_and(|meta| meta.file_type().is_file()) {
            let meta = fs::metadata(&index)?;
            if meta.len() <= 256 * 1024 && ThemeIndex::parse(&fs::read_to_string(&index)?).is_ok() {
                found.push(dir.clone());
            }
        }
        if depth >= 4 {
            continue;
        }
        for (n, entry) in fs::read_dir(&dir)?.enumerate() {
            if n >= 4096 {
                return Err("theme directory has too many entries".into());
            }
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                let path = entry.path();
                if path.starts_with(&root) {
                    pending.push((path, depth + 1));
                }
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Choose one theme; never silently merge different bundled variants.
pub fn choose_theme(roots: &[PathBuf], choice: Option<&str>) -> Result<PathBuf> {
    let matches: Vec<_> = roots
        .iter()
        .filter(|root| choice.is_none_or(|name| root.file_name().is_some_and(|part| part == name)))
        .collect();
    match matches.as_slice() {
        [root] => Ok((*root).clone()),
        [] => Err("no matching FreeDesktop theme found".into()),
        _ => Err("multiple themes found; specify --theme NAME".into()),
    }
}

/// Compile requested geometry and install with an explicit license; no scripts.
pub fn import_directory(
    source: &Path,
    theme: Option<&str>,
    license: &Path,
    license_id: Option<&str>,
    size: u32,
    scale: u32,
    target_root: &Path,
) -> Result<PathBuf> {
    let root = choose_theme(&discover_themes(source)?, theme)?;
    let name = root
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or("invalid theme name")?;
    if name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err("invalid installable theme name".into());
    }
    let license_text = install::read_license_text(license)?;
    let license_id = license_id.map(str::to_owned).or_else(|| {
        license
            .file_name()
            .and_then(|part| part.to_str())
            .map(str::to_owned)
    });
    let license_id = license_id.ok_or("invalid license identifier")?;
    let bytes = compile_theme(&root, size, scale, &license_id, &license_text)?;
    fs::create_dir_all(target_root)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let pending = target_root.join(format!(".import-{}-{stamp}.rpack", std::process::id()));
    let result = (|| -> Result<PathBuf> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&pending)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        install::install_at(target_root, name, &pending, license)
    })();
    let _ = fs::remove_file(&pending);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_theme_discovery_requires_explicit_variant() {
        let root = PathBuf::from("/tmp/opencode").join(format!(
            "rgui-import-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for name in ["light", "dark"] {
            let folder = root.join(name).join("48x48/apps");
            fs::create_dir_all(&folder).unwrap();
            fs::write(root.join(name).join("index.theme"),
                "[Icon Theme]\nName=Example\nDirectories=48x48/apps\n[48x48/apps]\nSize=48\nType=Fixed\n").unwrap();
            fs::write(
                folder.join("folder.svg"),
                r##"<svg><rect width="48" height="48" fill="#112233"/></svg>"##,
            )
            .unwrap();
        }
        let discovered = discover_themes(&root).unwrap();
        assert_eq!(discovered.len(), 2);
        assert!(choose_theme(&discovered, None).is_err());
        assert_eq!(
            choose_theme(&discovered, Some("dark")).unwrap(),
            root.join("dark")
        );
        let license = root.join("LICENSE");
        fs::write(&license, "License for both variants").unwrap();
        let installed = import_directory(
            &root,
            Some("dark"),
            &license,
            Some("CC0-1.0"),
            48,
            1,
            &root.join("installed"),
        )
        .unwrap();
        let pack = rgui_icons::IconPack::open(installed.join("icons.rpack")).unwrap();
        assert_eq!(pack.len(), 1);
        assert_eq!(pack.title(), "Example");
        assert_eq!(pack.license(), "CC0-1.0");
        assert_eq!(pack.license_text(), Some("License for both variants"));
        assert!(!root.join("installed").join("light").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
