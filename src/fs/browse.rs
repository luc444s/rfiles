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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey { Name, Size, Type, Modified }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    RecycleBin,
    ThisPc,
    Partition,
}

impl PlaceKind {
    pub fn is_home_child(self) -> bool {
        matches!(
            self,
            Self::Desktop
                | Self::Documents
                | Self::Downloads
                | Self::Pictures
                | Self::Music
                | Self::Videos
        )
    }
}

#[derive(Clone)]
pub struct Place {
    pub label: String,
    pub path: PathBuf,
    pub kind: PlaceKind,
}

#[derive(Clone)]
pub struct DriveInfo {
    pub label: String,
    pub path: PathBuf,
    pub total: u64,
    pub free: u64,
    pub available: bool,
}

impl DriveInfo {
    pub fn used_fraction(&self) -> f32 {
        if !self.available || self.total == 0 {
            return 0.0;
        }
        self.total.saturating_sub(self.free) as f32 / self.total as f32
    }
}

#[cfg(unix)]
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is NUL-terminated and `stats` is writable for statvfs.
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    let block = u64::from(stats.f_frsize);
    let total = block.saturating_mul(stats.f_blocks);
    let free = block.saturating_mul(stats.f_bavail);
    Some((total, free))
}

#[cfg(windows)]
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    // SAFETY: all pointers reference valid buffers for the call duration.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            &mut total,
            &mut total_free,
        )
    };
    (ok != 0).then_some((total, free))
}

#[cfg(not(any(unix, windows)))]
fn disk_space(_path: &Path) -> Option<(u64, u64)> {
    None
}

pub fn drive_infos(places: &[Place]) -> Vec<DriveInfo> {
    places
        .iter()
        .filter(|place| place.kind == PlaceKind::Partition)
        .map(|place| {
            let space = disk_space(&place.path);
            DriveInfo {
                label: place.label.clone(),
                path: place.path.clone(),
                total: space.map_or(0, |(total, _)| total),
                free: space.map_or(0, |(_, free)| free),
                available: space.is_some(),
            }
        })
        .collect()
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
            SortKey::Type => {
                let left = crate::format::file_type(
                    a.display(), a.is_dir, a.is_symlink, a.broken,
                );
                let right = crate::format::file_type(
                    b.display(), b.is_dir, b.is_symlink, b.broken,
                );
                left.as_str()
                    .cmp(right.as_str())
                    .then_with(|| entry_name_order(a, b))
            }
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

#[cfg(any(target_os = "linux", test))]
fn mount_path(raw: &str) -> PathBuf {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && index + 3 < bytes.len()
            && bytes[index + 1..=index + 3]
                .iter()
                .all(|byte| (b'0'..=b'7').contains(byte))
        {
            let value = (bytes[index + 1] - b'0') * 64
                + (bytes[index + 2] - b'0') * 8
                + (bytes[index + 3] - b'0');
            decoded.push(value);
            index += 4;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    PathBuf::from(crate::sys::os_from_bytes(decoded))
}

#[cfg(any(target_os = "linux", test))]
fn partitions_from_mountinfo(text: &str) -> Vec<Place> {
    use std::collections::BTreeMap;
    let mut by_device: BTreeMap<String, PathBuf> = BTreeMap::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else { continue };
        let Some(mount) = left.split_whitespace().nth(4) else { continue };
        let mut right = right.split_whitespace();
        let Some(_filesystem) = right.next() else { continue };
        let Some(source) = right.next() else { continue };
        if !source.starts_with("/dev/") || source.starts_with("/dev/loop") {
            continue;
        }
        let Some(device) = Path::new(source).file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let mount = mount_path(mount);
        if mount.as_os_str().is_empty() {
            continue;
        }
        let key = |path: &Path| (path.components().count(), path.as_os_str().len(), path.to_path_buf());
        let better = by_device
            .get(device)
            .is_none_or(|existing| key(&mount) < key(existing));
        if better {
            by_device.insert(device.to_string(), mount);
        }
    }
    let mut partitions: Vec<Place> = by_device
        .into_iter()
        .map(|(device, path)| Place {
            label: device,
            path,
            kind: PlaceKind::Partition,
        })
        .collect();
    partitions.sort_by(|a, b| {
        (a.path.components().count(), &a.path, &a.label)
            .cmp(&(b.path.components().count(), &b.path, &b.label))
    });
    partitions
}

fn known_partitions() -> Vec<Place> {
    #[cfg(target_os = "linux")]
    {
        let text = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        partitions_from_mountinfo(&text)
    }
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetLogicalDrives() -> u32;
        }
        // SAFETY: GetLogicalDrives takes no pointers and cannot fail destructively.
        let mask = unsafe { GetLogicalDrives() };
        (0..26)
            .filter(|index| mask & (1 << index) != 0)
            .map(|index| {
                let letter = char::from(b'A' + index as u8);
                Place {
                    label: format!("{letter}:"),
                    path: PathBuf::from(format!("{letter}:\\")),
                    kind: PlaceKind::Partition,
                }
            })
            .collect()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Vec::new()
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
    let mut places = vec![
        Place { label: "Home".into(), path: home.clone(), kind: PlaceKind::Home },
        Place { label: "Desktop".into(), path: fallback(configured[0].1.clone(), "Desktop"), kind: PlaceKind::Desktop },
        Place { label: "Documents".into(), path: fallback(configured[1].1.clone(), "Documents"), kind: PlaceKind::Documents },
        Place { label: "Downloads".into(), path: fallback(configured[2].1.clone(), "Downloads"), kind: PlaceKind::Downloads },
        Place { label: "Pictures".into(), path: fallback(configured[3].1.clone(), "Pictures"), kind: PlaceKind::Pictures },
        Place { label: "Music".into(), path: fallback(configured[4].1.clone(), "Music"), kind: PlaceKind::Music },
        Place { label: "Videos".into(), path: fallback(configured[5].1.clone(), "Videos"), kind: PlaceKind::Videos },
        Place { label: "Recycle Bin".into(), path: trash, kind: PlaceKind::RecycleBin },
        Place { label: "This PC".into(), path: fs_root(), kind: PlaceKind::ThisPc },
    ];
    places.extend(known_partitions());
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_lists_real_partitions_once_and_ignores_virtual_mounts() {
        let mountinfo = "\
29 1 8:1 / / rw,relatime - ext4 /dev/sda1 rw
36 29 0:28 / /dev rw - tmpfs tmpfs rw
70 29 8:4 / /home rw - ext4 /dev/sda4 rw
71 29 259:2 / /boot/efi rw - vfat /dev/nvme0n1p1 rw
72 29 7:0 / /snap/core ro - squashfs /dev/loop0 ro
73 29 253:0 / /srv/data rw - xfs /dev/mapper/vg-data rw
74 29 8:1 / /var/lib/containers rw - ext4 /dev/sda1 rw
75 29 0:30 / /run/user/1000 rw - tmpfs tmpfs rw
76 29 8:17 / /media/My\\040Disk rw - ext4 /dev/sdb1 rw
";
        let places = partitions_from_mountinfo(mountinfo);
        let labels: Vec<&str> = places.iter().map(|place| place.label.as_str()).collect();
        assert_eq!(labels, ["sda1", "sda4", "nvme0n1p1", "sdb1", "vg-data"]);
        assert!(places.iter().all(|place| place.kind == PlaceKind::Partition));
        assert_eq!(places[0].path, PathBuf::from("/"));
        assert_eq!(places[3].path, PathBuf::from("/media/My Disk"));
    }

    #[test]
    fn drive_usage_fraction_tracks_free_space() {
        let drive = DriveInfo {
            label: "sda1".into(),
            path: PathBuf::from("/"),
            total: 1000,
            free: 250,
            available: true,
        };
        assert!((drive.used_fraction() - 0.75).abs() < f32::EPSILON);
        let unavailable = DriveInfo {
            available: false,
            ..drive
        };
        assert_eq!(unavailable.used_fraction(), 0.0);
    }
}
