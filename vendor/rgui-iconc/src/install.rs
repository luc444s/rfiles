//! On-demand, per-user pack installation. No daemon or global theme changes.
use rgui_icons::IconPack;
use std::{
    env,
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn default_pack_dir() -> Result<PathBuf> {
    #[cfg(windows)]
    {
        let local = env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
        return Ok(PathBuf::from(local).join("rgui").join("icon-packs"));
    }
    #[cfg(not(windows))]
    {
        let home = env::var_os("HOME").map(PathBuf::from);
        let data = env::var_os("XDG_DATA_HOME")
            .filter(|path| Path::new(path).is_absolute())
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join(".local/share")))
            .ok_or("HOME is not set")?;
        Ok(data.join("rgui").join("icon-packs"))
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        && name != "."
        && name != ".."
}

fn json_string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(target_os = "linux")]
fn publish(stage: &Path, target: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(stage.as_os_str().as_bytes())?;
    let to = CString::new(target.as_os_str().as_bytes())?;
    // RENAME_NOREPLACE atomically refuses even an empty existing directory.
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn publish(stage: &Path, target: &Path) -> io::Result<()> {
    fs::rename(stage, target)
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn publish(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "atomic no-replace install unavailable",
    ))
}

/// Read a UTF-8 license file bounded to the format's embedded-text limit.
pub fn read_license_text(path: &Path) -> Result<String> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > rgui_icons::MAX_TEXT as u64 {
        return Err("missing or oversized license text".into());
    }
    let text = fs::read_to_string(path)?;
    if text.contains('\0') {
        return Err("license text contains NUL".into());
    }
    Ok(text)
}

/// Publish a verified pack with its original license in a private staging
/// directory. Refuses an existing installation instead of replacing it.
pub fn install_at(
    root: &Path,
    name: &str,
    pack_file: &Path,
    license_file: &Path,
) -> Result<PathBuf> {
    if !valid_name(name) {
        return Err("invalid pack name".into());
    }
    let pack = IconPack::open(pack_file)?;
    if pack.is_empty() {
        return Err("empty icon pack".into());
    }
    if pack.license() == "Unspecified"
        || pack
            .license_text()
            .is_none_or(|text| text.trim().is_empty())
    {
        return Err("pack lacks embedded license metadata".into());
    }
    let license_meta = fs::metadata(license_file)?;
    if !license_meta.is_file() || license_meta.len() == 0 || license_meta.len() > 2 * 1024 * 1024 {
        return Err("missing or oversized license".into());
    }
    fs::create_dir_all(root)?;
    let target = root.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err("pack already installed".into());
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let stage = root.join(format!(".staging-{}-{stamp}", std::process::id()));
    fs::create_dir(&stage)?;
    let result = (|| -> Result<()> {
        let license_dir = stage.join("licenses");
        fs::create_dir(&license_dir)?;
        fs::copy(pack_file, stage.join("icons.rpack"))?;
        // Verify the staged bytes too: the source might change while copying.
        let staged_pack = IconPack::open(stage.join("icons.rpack"))?;
        fs::copy(license_file, license_dir.join("LICENSE"))?;
        if fs::metadata(license_dir.join("LICENSE"))?.len() > 2 * 1024 * 1024 {
            return Err("license changed while copying".into());
        }
        let manifest = format!(
            "{{\"name\":{},\"format\":\"rpack-v2\",\"icons\":{},\"license\":\"licenses/LICENSE\"}}\n",
            json_string(name), staged_pack.len()
        );
        let mut file = fs::File::create(stage.join("manifest.json"))?;
        file.write_all(manifest.as_bytes())?;
        file.sync_all()?;
        // No replacing an old pack: an interrupted import leaves it intact.
        if fs::symlink_metadata(&target).is_ok() {
            return Err("pack already installed".into());
        }
        publish(&stage, &target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result?;
    Ok(target)
}

pub fn installed_at(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut packs = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(packs),
        Err(error) => return Err(error),
    };
    for entry in entries.take(4096) {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        if !valid_name(&name.to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        if path.join("icons.rpack").is_file()
            && path.join("manifest.json").is_file()
            && path.join("licenses/LICENSE").is_file()
        {
            packs.push(path);
        }
    }
    packs.sort();
    Ok(packs)
}

/// Remove only the three expected files from an installed package. Refuse
/// unexpected contents rather than recursively deleting user-owned data.
pub fn remove_at(root: &Path, name: &str) -> Result<()> {
    if !valid_name(name) {
        return Err("invalid pack name".into());
    }
    let dir = root.join(name);
    if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
        return Err("pack path is not a directory".into());
    }
    let expected = ["icons.rpack", "manifest.json", "licenses"];
    let entries: Vec<_> = fs::read_dir(&dir)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<io::Result<_>>()?;
    if entries.len() != expected.len()
        || entries
            .iter()
            .any(|entry| !expected.iter().any(|name| entry == name))
    {
        return Err("pack contains unexpected files; refusing removal".into());
    }
    for file in ["icons.rpack", "manifest.json", "licenses/LICENSE"] {
        let path = dir.join(file);
        if !fs::symlink_metadata(&path)?.file_type().is_file() {
            return Err("pack contains a non-regular file".into());
        }
    }
    if !fs::symlink_metadata(dir.join("licenses"))?
        .file_type()
        .is_dir()
        || fs::read_dir(dir.join("licenses"))?.count() != 1
    {
        return Err("license directory contains unexpected files".into());
    }
    IconPack::open(dir.join("icons.rpack"))?;
    fs::remove_file(dir.join("icons.rpack"))?;
    fs::remove_file(dir.join("manifest.json"))?;
    fs::remove_file(dir.join("licenses/LICENSE"))?;
    fs::remove_dir(dir.join("licenses"))?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compile_pack_with, PackMetadata};

    #[test]
    fn installs_once_atomically_and_preserves_license() {
        let root = PathBuf::from("/tmp/opencode").join(format!(
            "rgui-install-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let pack_path = root.join("input.rpack");
        let license = root.join("COPYING");
        fs::write(
            &pack_path,
            compile_pack_with(
                &[(
                    "folder",
                    r##"<svg><rect width="2" height="2" fill="#123456"/></svg>"##,
                )],
                &[],
                &PackMetadata::new("Example", "CC0-1.0").license_text("Example license"),
            )
            .unwrap(),
        )
        .unwrap();
        fs::write(&license, "Example license").unwrap();
        let installed = install_at(&root, "Example", &pack_path, &license).unwrap();
        assert_eq!(
            fs::read_to_string(installed.join("licenses/LICENSE")).unwrap(),
            "Example license"
        );
        assert_eq!(installed_at(&root).unwrap(), [installed.clone()]);
        assert!(install_at(&root, "Example", &pack_path, &license).is_err());
        assert!(install_at(&root, "../escape", &pack_path, &license).is_err());
        fs::write(&pack_path, "corrupt").unwrap();
        assert!(install_at(&root, "New", &pack_path, &license).is_err());
        assert!(!root.join("New").exists());
        fs::write(installed.join("notes.txt"), "user content").unwrap();
        assert!(remove_at(&root, "Example").is_err());
        fs::remove_file(installed.join("notes.txt")).unwrap();
        remove_at(&root, "Example").unwrap();
        assert!(!installed.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
