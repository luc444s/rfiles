use std::{
    cmp::Ordering,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    time::{Instant, UNIX_EPOCH},
};

#[derive(Clone)]
pub struct Entry {
    /// Original operating-system bytes; never reconstructed from display text.
    pub name: OsString,
    pub lossy_display: Option<String>,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub broken: bool,
    pub executable: bool,
    pub size: Option<u64>,
    pub modified: Option<u64>,
    /// File identity metadata captured during directory scan for thumbnail cache keys.
    pub dev: u64,
    pub ino: u64,
    pub modified_nsec: i64,
}
impl Entry {
    pub fn path(&self, dir: &Path) -> PathBuf { dir.join(&self.name) }
    pub fn display(&self) -> &str {
        self.lossy_display.as_deref().or_else(|| self.name.to_str()).unwrap_or("?")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortKey { Name, Size, Modified }

#[derive(Clone)]
pub struct Place {
    pub label: &'static str,
    pub path: PathBuf,
}

fn bytes(name: &std::ffi::OsStr) -> &[u8] { crate::sys::os_bytes(name) }
fn name_order(a: &[u8], b: &[u8]) -> Ordering {
    a.iter().map(u8::to_ascii_lowercase).cmp(b.iter().map(u8::to_ascii_lowercase))
        .then_with(|| a.cmp(b))
}
fn entry_name_order(a: &Entry, b: &Entry) -> Ordering {
    name_order(bytes(&a.name), bytes(&b.name))
}

pub fn sort_entries(entries: &mut [Entry], key: SortKey, descending: bool) {
    entries.sort_by(|a, b| {
        let dirs = b.is_dir.cmp(&a.is_dir);
        if dirs != Ordering::Equal { return dirs; }
        let order = match key {
            SortKey::Name => entry_name_order(a, b),
            SortKey::Size => a.size.unwrap_or(0).cmp(&b.size.unwrap_or(0))
                .then_with(|| entry_name_order(a, b)),
            SortKey::Modified => a.modified.unwrap_or(0).cmp(&b.modified.unwrap_or(0))
                .then_with(|| entry_name_order(a, b)),
        };
        if descending { order.reverse() } else { order }
    });
}

pub struct DirData {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub elapsed_us: u128,
}
pub struct LoadResult {
    pub id: u64,
    pub result: Result<DirData, (PathBuf, io::Error)>,
}

pub fn spawn_load(sender: Sender<LoadResult>, wake: crate::wake::WakeWriter,
    id: u64, requested: PathBuf, show_hidden: bool, sort: SortKey, descending: bool) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let result = match fs::canonicalize(&requested) {
            Err(error) => Err((requested, error)),
            Ok(path) => match scan(&path, show_hidden, sort, descending) {
                Err(error) => Err((path, error)),
                Ok(entries) => Ok(DirData {
                    path, entries, elapsed_us: started.elapsed().as_micros(),
                }),
            },
        };
        let _ = sender.send(LoadResult { id, result });
        use std::io::Write;
        let _ = (&wake).write(&[1]);
    });
}

pub(super) fn scan(path: &Path, show_hidden: bool, sort: SortKey, descending: bool)
    -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for result in fs::read_dir(path)? {
        let Ok(item) = result else { continue };
        let name = item.file_name();
        if bytes(&name).first() == Some(&b'.') && !show_hidden { continue; }
        let full = path.join(&name);
        let Ok(link_meta) = fs::symlink_metadata(&full) else { continue };
        let is_symlink = link_meta.file_type().is_symlink();
        let followed = fs::metadata(&full);
        let broken = is_symlink && followed.is_err();
        let meta = followed.as_ref().unwrap_or(&link_meta);
        let is_dir = meta.is_dir();
        let executable = !is_dir && crate::sys::is_executable(meta, &full);
        let modified = meta.modified().ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
        let lossy_display = if name.to_str().is_some() { None }
            else { Some(name.to_string_lossy().into_owned()) };
        let (dev, ino, _, modified_nsec) = crate::sys::metadata_identity(meta);
        entries.push(Entry {
            lossy_display, name, is_dir, is_symlink, broken, executable,
            size: (!is_dir).then_some(meta.len()), modified,
            dev, ino, modified_nsec,
        });
    }
    sort_entries(&mut entries, sort, descending);
    Ok(entries)
}

pub(super) fn xdg_value(raw: &str, home: &Path) -> Option<PathBuf> {
    let text = raw.trim().strip_prefix('"')?.strip_suffix('"')?;
    let expanded = if text == "$HOME" {
        home.to_path_buf()
    } else if let Some(rest) = text.strip_prefix("$HOME/") {
        home.join(rest)
    } else {
        PathBuf::from(text)
    };
    expanded.is_absolute().then_some(expanded)
}

fn fs_root() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("SystemDrive")
            .map(|d| PathBuf::from(format!("{}/", d.to_string_lossy())))
            .unwrap_or_else(|| PathBuf::from("C:/"))
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/")
    }
}

pub fn places() -> Vec<Place> {
    let home = crate::sys::home_dir();
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let text = fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    let mut configured: Vec<(&'static str, Option<PathBuf>)> = vec![
        ("XDG_DESKTOP_DIR", None), ("XDG_DOCUMENTS_DIR", None),
        ("XDG_DOWNLOAD_DIR", None), ("XDG_PICTURES_DIR", None),
        ("XDG_MUSIC_DIR", None), ("XDG_VIDEOS_DIR", None),
    ];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let Some((key, value)) = line.split_once('=') else { continue };
        if let Some((_, slot)) = configured.iter_mut().find(|(name, _)| *name == key) {
            *slot = xdg_value(value, &home);
        }
    }
    let home = fs::canonicalize(&home).unwrap_or(home);
    let fallback = |slot: Option<PathBuf>, name: &str| {
        let path = slot.unwrap_or_else(|| home.join(name));
        fs::canonicalize(&path).unwrap_or(path)
    };
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let trash = data.join("Trash/files");
    let _ = fs::create_dir_all(&trash);
    let _ = fs::create_dir_all(data.join("Trash/info"));
    vec![
        Place { label: "Home", path: home.clone() },
        Place { label: "Desktop", path: fallback(configured[0].1.clone(), "Desktop") },
        Place { label: "Documents", path: fallback(configured[1].1.clone(), "Documents") },
        Place { label: "Downloads", path: fallback(configured[2].1.clone(), "Downloads") },
        Place { label: "Pictures", path: fallback(configured[3].1.clone(), "Pictures") },
        Place { label: "Music", path: fallback(configured[4].1.clone(), "Music") },
        Place { label: "Videos", path: fallback(configured[5].1.clone(), "Videos") },
        Place { label: "Recycle Bin", path: trash },
        Place { label: "Filesystem", path: fs_root() },
    ]
}
