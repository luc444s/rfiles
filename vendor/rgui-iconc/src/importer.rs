//! Explicit directory import. Archive extraction remains a separate phase.
use crate::{
    freedesktop::{compile_theme, ThemeIndex},
    install,
};
use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    io::{self, Cursor, Read, Write},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 8192;
const MAX_EXTRACTED: u64 = 64 * 1024 * 1024;
const MAX_PATH: usize = 1024;
const MAX_DEPTH: usize = 8;

struct Limits {
    entries: usize,
    bytes: u64,
    paths: BTreeSet<String>,
}

impl Limits {
    fn new() -> Self {
        Self {
            entries: 0,
            bytes: 0,
            paths: BTreeSet::new(),
        }
    }
    fn begin(&mut self, raw: &str, is_dir: bool) -> Result<Option<PathBuf>> {
        if raw.is_empty() || raw.len() > MAX_PATH || raw.contains('\0') || raw.contains('\\') {
            return Err("unsafe archive path".into());
        }
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err("archive has too many entries".into());
        }
        let mut clean = PathBuf::new();
        let mut depth = 0usize;
        for component in Path::new(raw).components() {
            match component {
                Component::Normal(part) => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err("archive path exceeds depth limit".into());
                    }
                    clean.push(part);
                }
                Component::CurDir => {}
                _ => return Err("unsafe archive path".into()),
            }
        }
        if clean.as_os_str().is_empty() {
            if is_dir {
                return Ok(None);
            }
            return Err("empty archive file path".into());
        }
        let key = clean.to_string_lossy().to_ascii_lowercase();
        if !self.paths.insert(key) {
            return Err("duplicate or colliding archive path".into());
        }
        Ok(Some(clean))
    }
    fn account(&mut self, declared: u64) -> Result<()> {
        if declared > MAX_EXTRACTED.saturating_sub(self.bytes) {
            return Err("archive expands beyond size limit".into());
        }
        self.bytes = self.bytes.checked_add(declared).ok_or("size overflow")?;
        Ok(())
    }
}

fn directory(root: &Path, rel: &Path) -> Result<()> {
    fs::create_dir_all(root.join(rel))?;
    Ok(())
}

fn write_entry(root: &Path, rel: &Path, declared: u64, reader: &mut impl Read) -> Result<()> {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let copied = io::copy(&mut reader.take(declared), &mut file)?;
    if copied != declared {
        return Err("truncated archive entry".into());
    }
    file.sync_all()?;
    Ok(())
}

fn extract_tar<R: Read>(reader: R, root: &Path) -> Result<()> {
    let mut archive = tar::Archive::new(reader);
    let mut limits = Limits::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        let is_dir = entry.header().entry_type().is_dir();
        if !is_dir && !entry.header().entry_type().is_file() {
            return Err("archive contains a link or special file".into());
        }
        let raw = std::str::from_utf8(&entry.path_bytes())
            .map_err(|_| "archive path is not UTF-8")?
            .to_owned();
        let Some(rel) = limits.begin(&raw, is_dir)? else {
            continue;
        };
        if is_dir {
            directory(root, &rel)?;
        } else {
            let size = entry.size();
            limits.account(size)?;
            write_entry(root, &rel, size, &mut entry)?;
        }
    }
    Ok(())
}

fn extract_zip(file: &Path, root: &Path) -> Result<()> {
    let meta = fs::metadata(file)?;
    if !meta.is_file() || meta.len() > MAX_ARCHIVE_BYTES {
        return Err("missing or oversized ZIP archive".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(file)?
        .take(MAX_ARCHIVE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err("ZIP archive exceeds size limit".into());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() > MAX_ENTRIES {
        return Err("archive has too many entries".into());
    }
    let mut limits = Limits::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let is_dir = entry.is_dir();
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                return Err("archive contains a link or special file".into());
            }
        }
        let mut raw = entry.name().to_owned();
        if is_dir {
            raw = raw.trim_end_matches('/').to_owned();
        }
        if raw.is_empty() && is_dir {
            continue;
        }
        let Some(rel) = limits.begin(&raw, is_dir)? else {
            continue;
        };
        if is_dir {
            directory(root, &rel)?;
        } else {
            let size = entry.size();
            limits.account(size)?;
            write_entry(root, &rel, size, &mut entry)?;
        }
    }
    Ok(())
}

fn extraction_root(target_root: &Path) -> Result<PathBuf> {
    fs::create_dir_all(target_root)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let root = target_root.join(format!(".extract-{}-{stamp}", std::process::id()));
    fs::create_dir(&root)?;
    Ok(root)
}

/// Import a local directory or a bounded ZIP/tar/tar.gz/tar.xz archive.
/// Archives are expanded into a private temporary directory under target_root
/// and then follow the same compilation, staging and publication path.
pub fn import_path(
    source: &Path,
    theme: Option<&str>,
    license: &Path,
    license_id: Option<&str>,
    size: u32,
    scale: u32,
    target_root: &Path,
) -> Result<PathBuf> {
    if source.is_dir() {
        return import_directory(source, theme, license, license_id, size, scale, target_root);
    }
    let meta = fs::metadata(source)?;
    if !meta.is_file() || meta.len() > MAX_ARCHIVE_BYTES {
        return Err("missing or oversized archive".into());
    }
    let filename = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid archive filename")?;
    let extract = extraction_root(target_root)?;
    let result = (|| -> Result<PathBuf> {
        let file = fs::File::open(source)?;
        if filename.ends_with(".zip") {
            extract_zip(source, &extract)?;
        } else if filename.ends_with(".tar.gz") || filename.ends_with(".tgz") {
            extract_tar(flate2::read::GzDecoder::new(file), &extract)?;
        } else if filename.ends_with(".tar.xz") || filename.ends_with(".txz") {
            extract_tar(xz2::read::XzDecoder::new(file), &extract)?;
        } else if filename.ends_with(".tar") {
            extract_tar(file, &extract)?;
        } else {
            return Err("unsupported archive suffix; expected .zip, .tar, .tar.gz, .tar.xz".into());
        }
        import_directory(
            &extract,
            theme,
            license,
            license_id,
            size,
            scale,
            target_root,
        )
    })();
    let _ = fs::remove_dir_all(&extract);
    result
}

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

    fn fixture(name: &str) -> PathBuf {
        let root = PathBuf::from("/tmp/opencode").join(format!(
            "{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("Example/48x48/apps")).unwrap();
        fs::write(root.join("Example/index.theme"),
            "[Icon Theme]\nName=Example\nDirectories=48x48/apps\n[48x48/apps]\nSize=48\nType=Fixed\n").unwrap();
        fs::write(
            root.join("Example/48x48/apps/folder.svg"),
            r##"<svg viewBox="0 0 48 48"><rect width="48" height="48" fill="#112233"/></svg>"##,
        )
        .unwrap();
        fs::write(root.join("LICENSE"), "Fixture license").unwrap();
        root
    }

    #[test]
    fn imports_tar_gz_tar_xz_and_zip_with_same_pipeline() {
        let root = fixture("rgui-archive-test");
        let source = root.join("Example");
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            builder.append_dir_all("Bundle/Example", &source).unwrap();
            builder.finish().unwrap();
        }
        let tar_gz = root.join("bundle.tar.gz");
        {
            let file = fs::File::create(&tar_gz).unwrap();
            let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            encoder.write_all(&tar_bytes).unwrap();
            encoder.finish().unwrap();
        }
        let tar_xz = root.join("bundle.tar.xz");
        {
            let file = fs::File::create(&tar_xz).unwrap();
            let mut encoder = xz2::write::XzEncoder::new(file, 1);
            encoder.write_all(&tar_bytes).unwrap();
            encoder.finish().unwrap();
        }
        let zip_path = root.join("bundle.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.add_directory("Bundle/Example/", options).unwrap();
            for (relative, local) in [
                ("Bundle/Example/index.theme", "Example/index.theme"),
                (
                    "Bundle/Example/48x48/apps/folder.svg",
                    "Example/48x48/apps/folder.svg",
                ),
            ] {
                writer.start_file(relative, options).unwrap();
                writer
                    .write_all(&fs::read(root.join(local)).unwrap())
                    .unwrap();
            }
            writer.finish().unwrap();
        }
        for (index, archive) in [tar_gz, tar_xz, zip_path].into_iter().enumerate() {
            let target = root.join(format!("installed-{index}"));
            let installed = import_path(
                &archive,
                None,
                &root.join("LICENSE"),
                Some("CC0-1.0"),
                48,
                1,
                &target,
            )
            .unwrap();
            let pack = rgui_icons::IconPack::open(installed.join("icons.rpack")).unwrap();
            assert_eq!(pack.len(), 1);
            assert_eq!(pack.title(), "Example");
            assert!(fs::read_dir(&target).unwrap().all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".extract-")
            }));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_traversal_links_and_colliding_paths() {
        let root = fixture("rgui-archive-hostile");
        let mut limits = Limits::new();
        for bad in [
            "../escape",
            "/absolute",
            "a/../../b",
            "a\\b",
            "a//../b",
            ".",
            "",
        ] {
            assert!(limits.begin(bad, false).is_err(), "{bad}");
        }
        limits.begin("Dir/file", false).unwrap();
        assert!(limits.begin("dir/file", false).is_err());
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            let mut header = tar::Header::new_gnu();
            header.set_size(0);
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_cksum();
            builder
                .append_data(&mut header, "Example/link", io::empty())
                .unwrap();
            builder.finish().unwrap();
        }
        let link_tar = root.join("link.tar");
        fs::write(&link_tar, tar_bytes).unwrap();
        let target = root.join("installed-hostile");
        assert!(import_path(
            &link_tar,
            None,
            &root.join("LICENSE"),
            Some("CC0-1.0"),
            48,
            1,
            &target,
        )
        .is_err());
        assert!(fs::read_dir(&target).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".extract-")
        }));
        fs::remove_dir_all(root).unwrap();
    }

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
