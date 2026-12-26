//! Filesystem model and on-demand worker. No GUI or Wayland types live here.
use std::{
    cmp::Ordering,
    ffi::{CString, OsString},
    fs,
    io::{self, Write as _},
    os::unix::ffi::{OsStrExt, OsStringExt},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::Sender,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone)]
pub struct Entry {
    /// Original operating-system bytes. Never reconstructed from `display`.
    pub name: OsString,
    /// Only stored when the original bytes are not valid UTF-8; valid names
    /// borrow their display text directly from `name` without duplication.
    pub lossy_display: Option<String>,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub broken: bool,
    pub executable: bool,
    pub size: Option<u64>,
    pub modified: Option<u64>,
}
impl Entry {
    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(&self.name)
    }
    pub fn display(&self) -> &str {
        self.lossy_display
            .as_deref()
            .or_else(|| self.name.to_str())
            .unwrap_or("?")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
}

#[derive(Clone)]
pub struct Place {
    pub label: &'static str,
    pub path: PathBuf,
}

fn bytes(name: &std::ffi::OsStr) -> &[u8] {
    name.as_bytes()
}

fn name_order(a: &[u8], b: &[u8]) -> Ordering {
    a.iter()
        .map(u8::to_ascii_lowercase)
        .cmp(b.iter().map(u8::to_ascii_lowercase))
        .then_with(|| a.cmp(b))
}
fn entry_name_order(a: &Entry, b: &Entry) -> Ordering {
    name_order(bytes(&a.name), bytes(&b.name))
}

pub fn sort_entries(entries: &mut [Entry], key: SortKey, descending: bool) {
    entries.sort_by(|a, b| {
        let dirs = b.is_dir.cmp(&a.is_dir);
        if dirs != Ordering::Equal {
            return dirs;
        }
        let order = match key {
            SortKey::Name => entry_name_order(a, b),
            SortKey::Size => a
                .size
                .unwrap_or(0)
                .cmp(&b.size.unwrap_or(0))
                .then_with(|| entry_name_order(a, b)),
            SortKey::Modified => a
                .modified
                .unwrap_or(0)
                .cmp(&b.modified.unwrap_or(0))
                .then_with(|| entry_name_order(a, b)),
        };
        if descending {
            order.reverse()
        } else {
            order
        }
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

pub fn spawn_load(
    sender: Sender<LoadResult>,
    wake: std::os::unix::net::UnixStream,
    id: u64,
    requested: PathBuf,
    show_hidden: bool,
    sort: SortKey,
    descending: bool,
) {
    // On-demand worker: it exits immediately after this directory is scanned.
    std::thread::spawn(move || {
        let started = Instant::now();
        let result = match fs::canonicalize(&requested) {
            Err(error) => Err((requested, error)),
            Ok(path) => match scan(&path, show_hidden, sort, descending) {
                Err(error) => Err((path, error)),
                Ok(entries) => Ok(DirData {
                    path,
                    entries,
                    elapsed_us: started.elapsed().as_micros(),
                }),
            },
        };
        let _ = sender.send(LoadResult { id, result });
        use std::io::Write;
        let _ = (&wake).write(&[1]);
    });
}

fn scan(path: &Path, show_hidden: bool, sort: SortKey, descending: bool) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for result in fs::read_dir(path)? {
        let Ok(item) = result else { continue };
        let name = item.file_name();
        let raw = bytes(&name);
        let hidden = raw.first() == Some(&b'.');
        if hidden && !show_hidden {
            continue;
        }
        let full = path.join(&name);
        let Ok(link_meta) = fs::symlink_metadata(&full) else {
            continue;
        };
        let is_symlink = link_meta.file_type().is_symlink();
        let followed = fs::metadata(&full);
        let broken = is_symlink && followed.is_err();
        let meta = followed.as_ref().unwrap_or(&link_meta);
        let is_dir = meta.is_dir();
        let executable = !is_dir && meta.permissions().mode() & 0o111 != 0;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let lossy_display = if name.to_str().is_some() {
            None
        } else {
            Some(name.to_string_lossy().into_owned())
        };
        entries.push(Entry {
            lossy_display,
            name,
            is_dir,
            is_symlink,
            broken,
            executable,
            size: (!is_dir).then_some(meta.len()),
            modified,
        });
    }
    sort_entries(&mut entries, sort, descending);
    Ok(entries)
}

fn xdg_value(raw: &str, home: &Path) -> Option<PathBuf> {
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

/// XDG user directories, read once at startup. Falls back to the conventional
/// names only when no `user-dirs.dirs` entry exists.
pub fn places() -> Vec<Place> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let text = fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    let mut configured: Vec<(&'static str, Option<PathBuf>)> = vec![
        ("XDG_DESKTOP_DIR", None),
        ("XDG_DOCUMENTS_DIR", None),
        ("XDG_DOWNLOAD_DIR", None),
        ("XDG_PICTURES_DIR", None),
        ("XDG_MUSIC_DIR", None),
        ("XDG_VIDEOS_DIR", None),
    ];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if let Some((_, slot)) = configured.iter_mut().find(|(name, _)| *name == key) {
            *slot = xdg_value(value, &home);
        }
    }
    let home = fs::canonicalize(&home).unwrap_or(home);
    let fallback = |slot: Option<PathBuf>, name: &str| {
        let path = slot.unwrap_or_else(|| home.join(name));
        fs::canonicalize(&path).unwrap_or(path)
    };
    vec![
        Place {
            label: "Home",
            path: home.clone(),
        },
        Place {
            label: "Desktop",
            path: fallback(configured[0].1.clone(), "Desktop"),
        },
        Place {
            label: "Documents",
            path: fallback(configured[1].1.clone(), "Documents"),
        },
        Place {
            label: "Downloads",
            path: fallback(configured[2].1.clone(), "Downloads"),
        },
        Place {
            label: "Pictures",
            path: fallback(configured[3].1.clone(), "Pictures"),
        },
        Place {
            label: "Music",
            path: fallback(configured[4].1.clone(), "Music"),
        },
        Place {
            label: "Videos",
            path: fallback(configured[5].1.clone(), "Videos"),
        },
        Place {
            label: "Filesystem",
            path: PathBuf::from("/"),
        },
    ]
}

pub enum Task {
    NewFolder {
        dir: PathBuf,
        name: String,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Transfer {
        paths: Vec<PathBuf>,
        dest: PathBuf,
        cut: bool,
    },
    Trash {
        paths: Vec<PathBuf>,
    },
    Compress {
        dir: PathBuf,
        names: Vec<OsString>,
        archive: PathBuf,
    },
    Remove {
        paths: Vec<PathBuf>,
    },
    Undo {
        op: UndoOp,
    },
    ForceUndo {
        op: UndoOp,
    },
    Redo {
        op: UndoOp,
    },
}

/// Prefix used by the worker to request explicit confirmation before
/// deleting a copy that no longer matches the snapshot captured at copy time.
pub(crate) const CONFIRM_DELETE_PREFIX: &str = "confirmation required: ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    path: PathBuf,
    kind: u8,
    mode: u32,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
    symlink: Option<OsString>,
}

#[derive(Clone)]
pub struct TrashEntry {
    pub original: PathBuf,
    pub trashed: PathBuf,
    pub info: PathBuf,
    pub info_content: String,
}

#[derive(Clone)]
pub enum UndoOp {
    NewFolder {
        path: PathBuf,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Transfer {
        pairs: Vec<(PathBuf, PathBuf)>,
        cut: bool,
        /// Recursive metadata snapshot of each copied target. Empty entries
        /// mean verification was unavailable and force a confirmation prompt.
        expected: Vec<Vec<FileStamp>>,
    },
    Trash {
        entries: Vec<TrashEntry>,
    },
    Compress {
        dir: PathBuf,
        names: Vec<OsString>,
        archive: PathBuf,
    },
}

pub struct TaskResult {
    pub id: u64,
    pub result: Result<String, (PathBuf, String)>,
    pub undo: Option<UndoOp>,
}

pub struct PropertyResult {
    pub id: u64,
    pub title: String,
    pub lines: Vec<String>,
    pub error: Option<String>,
}

pub fn spawn_task(
    sender: Sender<TaskResult>,
    wake: std::os::unix::net::UnixStream,
    id: u64,
    task: Task,
) {
    std::thread::spawn(move || {
        let (result, undo) = match task {
            Task::NewFolder { dir, name } => {
                let path = dir.join(&name);
                let result = new_folder(&dir, &name);
                let undo = result.as_ref().ok().map(|_| UndoOp::NewFolder { path });
                (result, undo)
            }
            Task::Rename { from, to } => {
                let result = rename_path(&from, &to);
                let undo = result.as_ref().ok().map(|_| UndoOp::Rename {
                    from: from.clone(),
                    to: to.clone(),
                });
                (result, undo)
            }
            Task::Transfer { paths, dest, cut } => {
                let result = transfer(&paths, &dest, cut);
                let undo = result.as_ref().ok().map(|_| {
                    let pairs: Vec<(PathBuf, PathBuf)> = paths
                        .iter()
                        .filter_map(|src| {
                            src.file_name()
                                .map(|name| (src.clone(), dest.join(name)))
                        })
                        .collect();
                    let expected = if cut {
                        Vec::new()
                    } else {
                        pairs
                            .iter()
                            .map(|(_, target)| snapshot_tree(target).unwrap_or_default())
                            .collect()
                    };
                    UndoOp::Transfer {
                        pairs,
                        cut,
                        expected,
                    }
                });
                (result, undo)
            }
            Task::Trash { paths } => {
                let outcome = trash(&paths);
                let undo = outcome.as_ref().ok().map(|(_, entries)| UndoOp::Trash {
                    entries: entries.clone(),
                });
                (outcome.map(|(message, _)| message), undo)
            }
            Task::Compress {
                dir,
                names,
                archive,
            } => {
                let result = compress(&dir, &names, &archive);
                let undo = result.as_ref().ok().map(|_| UndoOp::Compress {
                    dir: dir.clone(),
                    names: names.clone(),
                    archive: archive.clone(),
                });
                (result, undo)
            }
            Task::Remove { paths } => {
                let mut result = Ok("Moved".into());
                for path in &paths {
                    match fs::symlink_metadata(path) {
                        Ok(_) => {
                            if let Err(error) = remove_path(path) {
                                result = Err((path.clone(), error.to_string()));
                                break;
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => {
                            result = Err((path.clone(), error.to_string()));
                            break;
                        }
                    }
                }
                (result, None)
            }
            Task::Undo { op } => (op.undo(), None),
            Task::ForceUndo { op } => (op.undo_forced(), None),
            Task::Redo { op } => (op.redo(), None),
        };
        let _ = sender.send(TaskResult { id, result, undo });
        use std::io::Write;
        let _ = (&wake).write(&[1]);
    });
}

pub fn spawn_properties(
    sender: Sender<PropertyResult>,
    wake: std::os::unix::net::UnixStream,
    id: u64,
    path: PathBuf,
) {
    std::thread::spawn(move || {
        let (title, lines, error) = properties(&path);
        let _ = sender.send(PropertyResult {
            id,
            title,
            lines,
            error,
        });
        use std::io::Write;
        let _ = (&wake).write(&[1]);
    });
}

fn new_folder(dir: &Path, name: &str) -> Result<String, (PathBuf, String)> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err((dir.join(name), "invalid folder name".into()));
    }
    let target = dir.join(name);
    if target.exists() || fs::symlink_metadata(&target).is_ok() {
        return Err((
            target,
            "a file or folder with that name already exists".into(),
        ));
    }
    fs::create_dir(&target).map_err(|e| (target.clone(), e.to_string()))?;
    Ok(format!("Created folder {name}"))
}

/// Atomic rename that never replaces an existing destination on Linux.
/// Some exotic filesystems reject RENAME_NOREPLACE with EINVAL/EOPNOTSUPP;
/// only in that case fall back to check-then-rename to preserve compatibility.
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let from_c = CString::new(from.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let to_c = CString::new(to.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // SAFETY: both pointers are valid NUL-terminated C strings for the call.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from_c.as_ptr(),
            libc::AT_FDCWD,
            to_c.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOSYS) | Some(libc::EINVAL) | Some(libc::EOPNOTSUPP) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "destination already exists",
                ));
            }
            fs::rename(from, to)
        }
        _ => Err(error),
    }
}

fn rename_path(from: &Path, to: &Path) -> Result<String, (PathBuf, String)> {
    match rename_no_replace(from, to) {
        Ok(()) => Ok("Renamed".into()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err((to.to_path_buf(), "destination already exists".into()))
        }
        Err(error) => Err((from.to_path_buf(), error.to_string())),
    }
}

fn copy_file_exclusive(src: &Path, dst: &Path) -> io::Result<()> {
    use std::io::Read as _;
    let mut source = fs::File::open(src)?;
    let mut target = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)?;
    let copied = (|| -> io::Result<()> {
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = source.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            target.write_all(&buffer[..read])?;
        }
        Ok(())
    })();
    if let Err(error) = copied {
        let _ = fs::remove_file(dst);
        return Err(error);
    }
    Ok(())
}

fn copy_one(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        std::os::unix::fs::symlink(target, dst)?;
    } else if meta.is_dir() {
        fs::create_dir(dst)?;
        let copied = (|| -> io::Result<()> {
            for item in fs::read_dir(src)? {
                let item = item?;
                copy_one(&item.path(), &dst.join(item.file_name()))?;
            }
            Ok(())
        })();
        if let Err(error) = copied {
            let _ = remove_path(dst);
            return Err(error);
        }
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(meta.permissions().mode()));
    } else if meta.is_file() {
        if let Err(error) = copy_file_exclusive(src, dst) {
            return Err(error);
        }
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(meta.permissions().mode()));
    } else {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unsupported file type",
        ));
    }
    Ok(())
}

fn transfer(paths: &[PathBuf], dest: &Path, cut: bool) -> Result<String, (PathBuf, String)> {
    if paths.is_empty() {
        return Err((dest.to_path_buf(), "nothing selected".into()));
    }
    if !dest.is_dir() {
        return Err((dest.to_path_buf(), "destination is not a directory".into()));
    }
    let canonical_dest = fs::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf());
    for src in paths {
        let Some(name) = src.file_name() else {
            return Err((src.clone(), "invalid source name".into()));
        };
        let target = dest.join(name);
        if target.exists() || fs::symlink_metadata(&target).is_ok() {
            return Err((target, "destination already exists".into()));
        }
        if canonical_dest.starts_with(src) && src.is_dir() {
            return Err((src.clone(), "cannot copy a folder into itself".into()));
        }
        if cut {
            match rename_no_replace(src, &target) {
                Ok(()) => {}
                Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
                    copy_one(src, &target).map_err(|e| (src.clone(), e.to_string()))?;
                    if src.is_dir() {
                        fs::remove_dir_all(src).map_err(|e| (src.clone(), e.to_string()))?;
                    } else {
                        fs::remove_file(src).map_err(|e| (src.clone(), e.to_string()))?;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err((target, "destination already exists".into()));
                }
                Err(error) => return Err((src.clone(), error.to_string())),
            }
        } else {
            copy_one(src, &target).map_err(|e| (src.clone(), e.to_string()))?;
        }
    }
    Ok(if cut { "Moved".into() } else { "Copied".into() })
}

/// Recursive metadata snapshot used to detect external edits before undo
/// deletes a copied target. Includes names, types, sizes, timestamps,
/// permissions and symlink targets; inode numbers are excluded so redo after
/// undo remains valid when a fresh copy is created.
fn snapshot_tree(root: &Path) -> io::Result<Vec<FileStamp>> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), PathBuf::new())];
    while let Some((path, relative)) = stack.pop() {
        let meta = fs::symlink_metadata(&path)?;
        let file_type = meta.file_type();
        let kind = if file_type.is_symlink() {
            3
        } else if file_type.is_dir() {
            1
        } else if file_type.is_file() {
            2
        } else {
            4
        };
        let symlink = if file_type.is_symlink() {
            Some(fs::read_link(&path)?.into_os_string())
        } else {
            None
        };
        out.push(FileStamp {
            path: relative.clone(),
            kind,
            mode: meta.permissions().mode() & 0o7777,
            len: meta.len(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
            symlink,
        });
        if file_type.is_dir() {
            let mut children: Vec<_> = fs::read_dir(&path)?
                .filter_map(Result::ok)
                .map(|entry| entry.file_name())
                .collect();
            children.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            for name in children.into_iter().rev() {
                stack.push((path.join(&name), relative.join(&name)));
            }
        }
    }
    out.sort_by(|a, b| a.path.as_os_str().as_bytes().cmp(b.path.as_os_str().as_bytes()));
    Ok(out)
}

fn copy_matches_snapshot(target: &Path, expected: &[FileStamp]) -> bool {
    !expected.is_empty() && snapshot_tree(target).is_ok_and(|current| current == expected)
}

fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

fn uri_path(bytes: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(bytes.len() + 8);
    out.extend_from_slice(b"file://");
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte);
        } else {
            out.push(b'%');
            out.push(HEX[(byte >> 4) as usize]);
            out.push(HEX[(byte & 0x0f) as usize]);
        }
    }
    out
}

/// Build a `text/uri-list` payload: one absolute `file://` URI per CRLF
/// terminated line, with raw path bytes percent-encoded.
pub fn uri_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    for path in paths {
        if !path.is_absolute() {
            continue;
        }
        out.extend_from_slice(&uri_path(path.as_os_str().as_bytes()));
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let high = hex_value(bytes[index + 1])?;
            let low = hex_value(bytes[index + 2])?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    (!out.contains(&0)).then_some(out)
}

fn parse_file_uri(line: &[u8]) -> Option<PathBuf> {
    let rest = line.strip_prefix(b"file://")?;
    let path = if let Some(tail) = rest.strip_prefix(b"/") {
        let mut path = Vec::with_capacity(rest.len() + 1);
        path.push(b'/');
        path.extend_from_slice(tail);
        path
    } else {
        let slash = rest.iter().position(|&byte| byte == b'/')?;
        if &rest[..slash] != b"localhost" {
            return None;
        }
        rest[slash..].to_vec()
    };
    let decoded = percent_decode(&path)?;
    if decoded.first() != Some(&b'/') {
        return None;
    }
    Some(PathBuf::from(OsString::from_vec(decoded)))
}

/// Parse a `text/uri-list` payload. Accepts CRLF or LF, ignores empty lines
/// and `#` comments, accepts an empty host or `localhost`, and keeps only
/// absolute file URIs with percent-decoded raw bytes. Order is preserved and
/// duplicates are removed.
pub fn parse_uri_list(bytes: &[u8]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for raw in bytes.split(|&byte| byte == b'\n') {
        let mut line = raw.strip_suffix(b"\r").unwrap_or(raw);
        while line.first().is_some_and(|byte| byte.is_ascii_whitespace()) {
            line = &line[1..];
        }
        while line.last().is_some_and(|byte| byte.is_ascii_whitespace()) {
            line = &line[..line.len() - 1];
        }
        if line.is_empty() || line.first() == Some(&b'#') {
            continue;
        }
        if let Some(path) = parse_file_uri(line) {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

fn unescape_mount_point(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let code = &bytes[i + 1..i + 4];
            let value = match code {
                b"040" => Some(b' '),
                b"011" => Some(b'\t'),
                b"012" => Some(b'\n'),
                b"134" => Some(b'\\'),
                _ => None,
            };
            if let Some(value) = value {
                out.push(value);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn mount_point_for(path: &Path) -> PathBuf {
    let resolved = path
        .parent()
        .and_then(|parent| fs::canonicalize(parent).ok())
        .and_then(|parent| path.file_name().map(|name| parent.join(name)))
        .unwrap_or_else(|| path.to_path_buf());
    let mut best = PathBuf::from("/");
    if let Ok(info) = fs::read("/proc/self/mountinfo") {
        let info = String::from_utf8_lossy(&info);
        for line in info.lines() {
            let mut fields = line.split_whitespace();
            let Some(_id) = fields.next() else { continue };
            let Some(_parent) = fields.next() else { continue };
            let Some(_dev) = fields.next() else { continue };
            let Some(_root) = fields.next() else { continue };
            let Some(mount) = fields.next() else { continue };
            let bytes = unescape_mount_point(mount.as_bytes());
            let candidate = PathBuf::from(OsString::from_vec(bytes));
            if resolved.starts_with(&candidate)
                && candidate.as_os_str().as_bytes().len() >= best.as_os_str().as_bytes().len()
            {
                best = candidate;
            }
        }
    }
    best
}

fn volume_trash_dir(path: &Path, uid: u32) -> io::Result<(PathBuf, Option<PathBuf>)> {
    let topdir = mount_point_for(path);
    let root_trash = topdir.join(".Trash");
    let shared = fs::symlink_metadata(&root_trash)
        .map(|meta| {
            meta.is_dir()
                && !meta.file_type().is_symlink()
                && meta.uid() == uid
                && meta.permissions().mode() & 0o1000 != 0
        })
        .unwrap_or(false);
    let base = if shared {
        root_trash.join(uid.to_string())
    } else {
        topdir.join(format!(".Trash-{uid}"))
    };
    let files = base.join("files");
    let info = base.join("info");
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    Ok((base, Some(topdir)))
}

fn trash_with_data(
    paths: &[PathBuf],
    data: &Path,
) -> Result<(String, Vec<TrashEntry>), (PathBuf, String)> {
    let uid = unsafe { libc::geteuid() };
    let home_files = data.join("Trash/files");
    let home_info = data.join("Trash/info");
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(_) => return Err((path.clone(), "file no longer exists".into())),
        };
        let Some(name) = path.file_name() else {
            return Err((path.clone(), "invalid name".into()));
        };
        fs::create_dir_all(&home_files).map_err(|e| (home_files.clone(), e.to_string()))?;
        fs::create_dir_all(&home_info).map_err(|e| (home_info.clone(), e.to_string()))?;
        let home_device = fs::symlink_metadata(&home_files)
            .map_err(|e| (home_files.clone(), e.to_string()))?
            .dev();
        let (files, info, relative_path) = if meta.dev() == home_device {
            (home_files.clone(), home_info.clone(), false)
        } else {
            let (base, _) = volume_trash_dir(path, uid)
                .map_err(|e| (path.clone(), e.to_string()))?;
            (base.join("files"), base.join("info"), true)
        };
        let encoded_path = if relative_path {
            percent_encode(path.strip_prefix(&mount_point_for(path)).unwrap_or(path).as_os_str().as_bytes())
        } else {
            percent_encode(path.as_os_str().as_bytes())
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let stamp = crate::format::modified(now);
        let deletion_date = format!("{}T00:00:00", stamp.as_str().replacen(' ', "T", 1));
        let content = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");
        let mut counter = 0u32;
        loop {
            let mut candidate_name = name.to_os_string();
            if counter > 0 {
                candidate_name.push(format!(".{counter}"));
            }
            let candidate = files.join(&candidate_name);
            let info_path = info.join(format!(
                "{}.trashinfo",
                candidate.file_name().unwrap().to_string_lossy()
            ));
            if fs::symlink_metadata(&candidate).is_ok()
                || fs::symlink_metadata(&info_path).is_ok()
            {
                counter = counter.checked_add(1).ok_or_else(|| {
                    (path.clone(), "too many trash name collisions".to_string())
                })?;
                continue;
            }
            let mut file = match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&info_path)
            {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    counter = counter.checked_add(1).ok_or_else(|| {
                        (path.clone(), "too many trash name collisions".to_string())
                    })?;
                    continue;
                }
                Err(error) => return Err((info_path, error.to_string())),
            };
            if let Err(error) = file.write_all(content.as_bytes()) {
                let _ = fs::remove_file(&info_path);
                return Err((info_path, error.to_string()));
            }
            drop(file);
            match rename_no_replace(path, &candidate) {
                Ok(()) => {
                    entries.push(TrashEntry {
                        original: path.clone(),
                        trashed: candidate,
                        info: info_path,
                        info_content: content.clone(),
                    });
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let _ = fs::remove_file(&info_path);
                    counter = counter.checked_add(1).ok_or_else(|| {
                        (path.clone(), "too many trash name collisions".to_string())
                    })?;
                }
                Err(error) => {
                    let _ = fs::remove_file(&info_path);
                    return Err((path.clone(), error.to_string()));
                }
            }
        }
    }
    Ok(("Moved to Trash".into(), entries))
}

fn trash(paths: &[PathBuf]) -> Result<(String, Vec<TrashEntry>), (PathBuf, String)> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    trash_with_data(paths, &data)
}

fn remove_path(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn move_path_exact(from: &Path, to: &Path) -> Result<(), (PathBuf, String)> {
    if fs::symlink_metadata(from).is_err() {
        return Err((from.to_path_buf(), "source no longer exists".into()));
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err((to.to_path_buf(), "destination already exists".into()));
    }
    if let Some(parent) = to.parent() {
        if !parent.is_dir() {
            return Err((
                parent.to_path_buf(),
                "destination folder no longer exists".into(),
            ));
        }
    }
    match rename_no_replace(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            copy_one(from, to).map_err(|error| (from.to_path_buf(), error.to_string()))?;
            remove_path(from).map_err(|error| (from.to_path_buf(), error.to_string()))
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err((to.to_path_buf(), "destination already exists".into()))
        }
        Err(error) => Err((from.to_path_buf(), error.to_string())),
    }
}

impl UndoOp {
    pub fn undo(&self) -> Result<String, (PathBuf, String)> {
        self.undo_impl(false)
    }

    /// Undo after the user explicitly confirmed deleting an externally
    /// modified copy. Other operations keep their normal validation.
    pub fn undo_forced(&self) -> Result<String, (PathBuf, String)> {
        self.undo_impl(true)
    }

    fn undo_impl(&self, force_copy_delete: bool) -> Result<String, (PathBuf, String)> {
        match self {
            UndoOp::NewFolder { path } => {
                if fs::symlink_metadata(path).is_err() {
                    return Err((path.clone(), "folder no longer exists".into()));
                }
                if fs::read_dir(path)
                    .map(|mut entries| entries.next().is_some())
                    .unwrap_or(false)
                {
                    return Err((path.clone(), "folder is not empty".into()));
                }
                fs::remove_dir(path).map_err(|error| (path.clone(), error.to_string()))?;
                Ok("Undid New Folder".into())
            }
            UndoOp::Rename { from, to } => {
                rename_path(to, from)?;
                Ok("Undid Rename".into())
            }
            UndoOp::Transfer { pairs, cut, expected } => {
                if *cut {
                    for (source, target) in pairs.iter().rev() {
                        move_path_exact(target, source)?;
                    }
                    Ok("Undid Move".into())
                } else {
                    for (index, (_, target)) in pairs.iter().enumerate().rev() {
                        match fs::symlink_metadata(target) {
                            Ok(_) => {
                                if !force_copy_delete {
                                    let snapshot = expected.get(index).map_or(&[][..], Vec::as_slice);
                                    if !copy_matches_snapshot(target, snapshot) {
                                        return Err((
                                            target.clone(),
                                            format!(
                                                "{CONFIRM_DELETE_PREFIX}{}",
                                                target.display()
                                            ),
                                        ));
                                    }
                                }
                                remove_path(target)
                                    .map_err(|error| (target.clone(), error.to_string()))?;
                            }
                            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                            Err(error) => return Err((target.clone(), error.to_string())),
                        }
                    }
                    Ok("Undid Copy".into())
                }
            }
            UndoOp::Trash { entries } => {
                for entry in entries.iter().rev() {
                    move_path_exact(&entry.trashed, &entry.original)?;
                    let _ = fs::remove_file(&entry.info);
                }
                Ok("Undid Move to Trash".into())
            }
            UndoOp::Compress { archive, .. } => {
                if fs::symlink_metadata(archive).is_err() {
                    return Err((archive.clone(), "archive no longer exists".into()));
                }
                fs::remove_file(archive).map_err(|error| (archive.clone(), error.to_string()))?;
                Ok("Undid Compress".into())
            }
        }
    }

    pub fn redo(&self) -> Result<String, (PathBuf, String)> {
        match self {
            UndoOp::NewFolder { path } => {
                if fs::symlink_metadata(path).is_ok() {
                    return Err((path.clone(), "destination already exists".into()));
                }
                fs::create_dir(path).map_err(|error| (path.clone(), error.to_string()))?;
                Ok("Redid New Folder".into())
            }
            UndoOp::Rename { from, to } => {
                rename_path(from, to)?;
                Ok("Redid Rename".into())
            }
            UndoOp::Transfer { pairs, cut, .. } => {
                if *cut {
                    for (source, target) in pairs {
                        move_path_exact(source, target)?;
                    }
                    Ok("Redid Move".into())
                } else {
                    for (source, target) in pairs {
                        if fs::symlink_metadata(target).is_ok() {
                            return Err((target.clone(), "destination already exists".into()));
                        }
                        copy_one(source, target)
                            .map_err(|error| (source.clone(), error.to_string()))?;
                    }
                    Ok("Redid Copy".into())
                }
            }
            UndoOp::Trash { entries } => {
                for entry in entries {
                    if fs::symlink_metadata(&entry.original).is_err() {
                        return Err((entry.original.clone(), "file no longer exists".into()));
                    }
                    if fs::symlink_metadata(&entry.trashed).is_ok() {
                        return Err((entry.trashed.clone(), "trash target already exists".into()));
                    }
                    if let Some(parent) = entry.trashed.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| (parent.to_path_buf(), error.to_string()))?;
                    }
                    if let Some(parent) = entry.info.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| (parent.to_path_buf(), error.to_string()))?;
                    }
                    fs::write(&entry.info, entry.info_content.as_bytes())
                        .map_err(|error| (entry.info.clone(), error.to_string()))?;
                    if let Err(error) = move_path_exact(&entry.original, &entry.trashed) {
                        let _ = fs::remove_file(&entry.info);
                        return Err(error);
                    }
                }
                Ok("Redid Move to Trash".into())
            }
            UndoOp::Compress {
                dir,
                names,
                archive,
            } => {
                compress(dir, names, archive)?;
                Ok("Redid Compress".into())
            }
        }
    }
}

fn compress(dir: &Path, names: &[OsString], archive: &Path) -> Result<String, (PathBuf, String)> {
    if names.is_empty() {
        return Err((archive.to_path_buf(), "nothing selected".into()));
    }
    if fs::symlink_metadata(archive).is_ok() {
        return Err((archive.to_path_buf(), "archive already exists".into()));
    }
    let output = Command::new("tar")
        .current_dir(dir)
        .arg("-czf")
        .arg(archive)
        .arg("--")
        .args(names)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| (archive.to_path_buf(), format!("cannot run tar: {e}")))?;
    if !output.status.success() {
        let _ = fs::remove_file(archive);
        return Err((
            archive.to_path_buf(),
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    Ok(format!(
        "Created {}",
        archive.file_name().unwrap_or_default().to_string_lossy()
    ))
}

fn properties(path: &Path) -> (String, Vec<String>, Option<String>) {
    let title = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let mut lines = Vec::new();
    match fs::symlink_metadata(path) {
        Err(error) => return (title, lines, Some(error.to_string())),
        Ok(link) => {
            let is_link = link.file_type().is_symlink();
            let meta_result = fs::metadata(path);
            let meta = meta_result.as_ref().unwrap_or(&link);
            let kind = if is_link {
                if meta_result.is_err() {
                    "Broken Symbolic Link"
                } else {
                    "Symbolic Link"
                }
            } else if meta.is_dir() {
                "Directory"
            } else {
                "File"
            };
            lines.push(format!(
                "Name: {}",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ));
            lines.push(format!(
                "Location: {}",
                path.parent().unwrap_or(Path::new("")).display()
            ));
            lines.push(format!("Type: {kind}"));
            lines.push(format!(
                "Size: {}",
                if meta.is_dir() {
                    "—".to_string()
                } else {
                    format!("{} bytes", meta.len())
                }
            ));
            lines.push(format!(
                "Modified: {}",
                meta.modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .map(|s| crate::format::modified(s).as_str().to_string())
                    .unwrap_or_else(|| "—".into())
            ));
            lines.push(format!(
                "Permissions: {:o}",
                meta.permissions().mode() & 0o7777
            ));
            lines.push(format!("Owner: {}:{}", meta.uid(), meta.gid()));
            if is_link {
                if let Ok(target) = fs::read_link(path) {
                    lines.push(format!("Link target: {}", target.to_string_lossy()));
                }
            }
            if meta.is_dir() {
                let count = fs::read_dir(path).map(|it| it.filter_map(Result::ok).count());
                lines.push(format!(
                    "Entries: {}",
                    count.map(|n| n.to_string()).unwrap_or_else(|_| "—".into())
                ));
            }
        }
    }
    (title, lines, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn entry(name: &str, is_dir: bool, size: Option<u64>) -> Entry {
        Entry {
            name: OsString::from(name),
            lossy_display: None,
            is_dir,
            is_symlink: false,
            broken: false,
            executable: false,
            size,
            modified: size,
        }
    }

    #[test]
    fn sorting_keeps_directories_first_and_is_deterministic() {
        let mut entries = vec![
            entry("b.txt", false, Some(1)),
            entry("Folder", true, None),
            entry("a.txt", false, Some(2)),
            entry("Alpha", true, None),
        ];
        sort_entries(&mut entries, SortKey::Name, false);
        let names: Vec<_> = entries.iter().map(|e| e.display()).collect();
        assert_eq!(names, ["Alpha", "Folder", "a.txt", "b.txt"]);
        sort_entries(&mut entries, SortKey::Name, true);
        let names: Vec<_> = entries.iter().map(|e| e.display()).collect();
        assert_eq!(names, ["Folder", "Alpha", "b.txt", "a.txt"]);
        sort_entries(&mut entries, SortKey::Size, false);
        let names: Vec<_> = entries.iter().map(|e| e.display()).collect();
        assert_eq!(names, ["Alpha", "Folder", "b.txt", "a.txt"]);
    }

    #[test]
    fn non_utf8_display_is_separate_from_original_bytes() {
        let raw = OsString::from_vec(b"bad-\xff-name".to_vec());
        let shown = raw.to_string_lossy().into_owned();
        let item = Entry {
            name: raw.clone(),
            lossy_display: Some(shown.clone()),
            is_dir: false,
            is_symlink: false,
            broken: false,
            executable: false,
            size: Some(3),
            modified: None,
        };
        assert_eq!(item.display(), shown);
        assert_eq!(bytes(&item.name), b"bad-\xff-name");
        let path = item.path(Path::new("/tmp"));
        assert_eq!(path.file_name().unwrap().as_bytes(), b"bad-\xff-name");
    }

    #[test]
    fn xdg_values_expand_home_and_reject_relative_paths() {
        let home = Path::new("/home/demo");
        assert_eq!(
            xdg_value("\"$HOME/Downloads\"", home),
            Some(PathBuf::from("/home/demo/Downloads"))
        );
        assert_eq!(
            xdg_value("\"/srv/data\"", home),
            Some(PathBuf::from("/srv/data"))
        );
        assert_eq!(xdg_value("\"relative/path\"", home), None);
        assert_eq!(xdg_value("not-quoted", home), None);
    }

    #[test]
    fn uri_list_round_trips_special_and_non_utf8_paths() {
        let raw = OsString::from_vec(b"bad-\xff.txt".to_vec());
        let paths = vec![
            PathBuf::from("/tmp/a b/mañana.txt"),
            PathBuf::from("/tmp/100%/#hash"),
            PathBuf::from("/tmp").join(raw),
        ];
        let encoded = uri_list(&paths);
        let text = String::from_utf8(encoded.clone()).expect("percent-encoded output is ASCII");
        assert!(text.starts_with("file:///tmp/a%20b/ma%C3%B1ana.txt\r\n"));
        assert!(text.contains("file:///tmp/100%25/%23hash\r\n"));
        assert!(text.contains("file:///tmp/bad-%FF.txt\r\n"));
        assert_eq!(parse_uri_list(&encoded), paths);
    }

    #[test]
    fn parse_uri_list_handles_lf_comments_localhost_and_invalid_input() {
        let text = b"\r\n# comment\r\nfile://localhost/tmp/a%20b\nfile:///tmp/a%20b\r\nfile:///tmp/a%20b\r\nhttp://example.com/x\r\nfile://otherhost/tmp/x\r\nfile:///tmp/bad%ZZ\r\nfile:///tmp/nul%00x\r\nrelative/file\r\n";
        let parsed = parse_uri_list(text);
        assert_eq!(parsed, vec![PathBuf::from("/tmp/a b")]);
        assert!(parse_uri_list(b"text/plain\r\n").is_empty());
        assert!(uri_list(&[PathBuf::from("relative")]).is_empty());
    }

    #[test]
    fn undo_redo_new_folder_rename_and_transfers() {
        let base = std::env::temp_dir().join(format!("rfiles-undo-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join("work");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        fs::write(&file, b"hello").unwrap();

        let folder = dir.join("created");
        new_folder(&dir, "created").unwrap();
        let folder_op = UndoOp::NewFolder {
            path: folder.clone(),
        };
        folder_op.undo().unwrap();
        assert!(!folder.exists());
        folder_op.redo().unwrap();
        assert!(folder.is_dir());

        let renamed = dir.join("b.txt");
        rename_path(&file, &renamed).unwrap();
        let rename_op = UndoOp::Rename {
            from: file.clone(),
            to: renamed.clone(),
        };
        rename_op.undo().unwrap();
        assert!(file.exists() && !renamed.exists());
        rename_op.redo().unwrap();
        assert!(renamed.exists() && !file.exists());

        let copy_dest = base.join("copy");
        fs::create_dir_all(&copy_dest).unwrap();
        transfer(std::slice::from_ref(&renamed), &copy_dest, false).unwrap();
        let copied = copy_dest.join("b.txt");
        assert!(copied.exists());
        let copy_op = UndoOp::Transfer {
            pairs: vec![(renamed.clone(), copied.clone())],
            cut: false,
            expected: vec![snapshot_tree(&copied).unwrap()],
        };
        copy_op.undo().unwrap();
        assert!(!copied.exists() && renamed.exists());
        copy_op.redo().unwrap();
        assert_eq!(fs::read(&copied).unwrap(), b"hello");

        let move_dest = base.join("move");
        fs::create_dir_all(&move_dest).unwrap();
        transfer(std::slice::from_ref(&renamed), &move_dest, true).unwrap();
        let moved = move_dest.join("b.txt");
        assert!(moved.exists() && !renamed.exists());
        let move_op = UndoOp::Transfer {
            pairs: vec![(renamed.clone(), moved.clone())],
            cut: true,
            expected: Vec::new(),
        };
        move_op.undo().unwrap();
        assert!(renamed.exists() && !moved.exists());
        move_op.redo().unwrap();
        assert!(moved.exists() && !renamed.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn undo_redo_trash_restores_file_and_info() {
        let base = std::env::temp_dir().join(format!("rfiles-trash-undo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("files")).unwrap();
        fs::create_dir_all(base.join("info")).unwrap();
        let original = base.join("doc.txt");
        let trashed = base.join("files/doc.txt");
        let info = base.join("info/doc.txt.trashinfo");
        fs::write(&original, b"content").unwrap();
        let content = "[Trash Info]\nPath=/tmp/doc.txt\nDeletionDate=2026-01-01T00:00:00\n".to_string();
        fs::write(&info, &content).unwrap();
        fs::rename(&original, &trashed).unwrap();
        let op = UndoOp::Trash {
            entries: vec![TrashEntry {
                original: original.clone(),
                trashed: trashed.clone(),
                info: info.clone(),
                info_content: content.clone(),
            }],
        };
        op.undo().unwrap();
        assert!(original.exists() && !trashed.exists() && !info.exists());
        op.redo().unwrap();
        assert!(trashed.exists() && !original.exists());
        assert_eq!(fs::read_to_string(&info).unwrap(), content);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn undo_copy_refuses_modified_target_without_confirmation() {
        let base = std::env::temp_dir().join(format!("rfiles-copy-modified-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("keep.txt"), b"one").unwrap();
        transfer(std::slice::from_ref(&src), &dst, false).unwrap();
        let copied = dst.join("src");
        let expected = snapshot_tree(&copied).unwrap();
        fs::write(copied.join("extra.txt"), b"important").unwrap();
        let op = UndoOp::Transfer {
            pairs: vec![(src.clone(), copied.clone())],
            cut: false,
            expected: vec![expected],
        };
        let error = op.undo().unwrap_err();
        assert!(error.1.starts_with(CONFIRM_DELETE_PREFIX));
        assert!(copied.join("extra.txt").exists(), "undo must not delete new files");
        op.undo_forced().unwrap();
        assert!(!copied.exists());

        // Also detect in-place content changes on a single file.
        let file = src.join("file.txt");
        fs::write(&file, b"original").unwrap();
        transfer(std::slice::from_ref(&file), &dst, false).unwrap();
        let copied_file = dst.join("file.txt");
        let expected_file = snapshot_tree(&copied_file).unwrap();
        fs::write(&copied_file, b"modified-longer").unwrap();
        let op = UndoOp::Transfer {
            pairs: vec![(file.clone(), copied_file.clone())],
            cut: false,
            expected: vec![expected_file],
        };
        assert!(op.undo().unwrap_err().1.starts_with(CONFIRM_DELETE_PREFIX));
        assert!(copied_file.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copy_and_rename_never_overwrite_existing_destinations() {
        let base = std::env::temp_dir().join(format!("rfiles-noreplace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let src = base.join("src.txt");
        let dst = base.join("dst.txt");
        fs::write(&src, b"source").unwrap();
        fs::write(&dst, b"keep").unwrap();
        let error = copy_one(&src, &dst).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&dst).unwrap(), b"keep");
        let other = base.join("other.txt");
        fs::write(&other, b"other").unwrap();
        assert!(rename_path(&src, &dst).is_err());
        assert_eq!(fs::read(&src).unwrap(), b"source");
        assert_eq!(fs::read(&dst).unwrap(), b"keep");
        rename_no_replace(&src, &other).unwrap_err();
        assert!(src.exists() && other.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn trash_uses_volume_trash_when_home_is_on_another_filesystem() {
        let shm = Path::new("/dev/shm");
        if !shm.is_dir() {
            return;
        }
        let data = std::env::temp_dir().join(format!("rfiles-trash-data-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let unique = format!("rfiles-trash-test-{}", std::process::id());
        let original = shm.join(&unique);
        let _ = fs::remove_file(&original);
        if fs::symlink_metadata(shm).map(|m| m.dev()).ok()
            == fs::symlink_metadata(std::env::temp_dir()).map(|m| m.dev()).ok()
        {
            return;
        }
        fs::write(&original, b"usb").unwrap();
        let (_, entries) = trash_with_data(std::slice::from_ref(&original), &data).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(!original.exists());
        assert!(entries[0].trashed.starts_with(shm));
        assert!(entries[0].info_content.contains(&format!("Path={unique}\n")));
        let op = UndoOp::Trash { entries: entries.clone() };
        op.undo().unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"usb");
        let _ = fs::remove_file(&original);
        let _ = fs::remove_dir_all(&data);
        if let Some(parent) = entries[0].trashed.parent().and_then(Path::parent) {
            let _ = fs::remove_dir(parent.join("files"));
            let _ = fs::remove_dir(parent.join("info"));
            let _ = fs::remove_dir(parent);
        }
    }

    #[test]
    fn scan_filters_hidden_preserves_non_utf8_and_lists_directories() {
        let base = std::env::temp_dir().join(format!("rfiles-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("subdir")).unwrap();
        fs::write(base.join("visible"), b"hello").unwrap();
        fs::write(base.join(".hidden"), b"quiet").unwrap();
        let raw = OsString::from_vec(b"invalid-\xfe.txt".to_vec());
        fs::write(base.join(&raw), b"raw").unwrap();
        let entries = scan(&base, false, SortKey::Name, false).unwrap();
        assert!(entries.iter().all(|e| e.name != ".hidden"));
        assert!(entries.iter().any(|e| e.name == raw.as_os_str()));
        assert_eq!(entries[0].name, "subdir");
        assert!(entries[0].is_dir);
        let all = scan(&base, true, SortKey::Name, false).unwrap();
        assert_eq!(all.len(), entries.len() + 1);
        let _ = fs::remove_dir_all(&base);
    }
}
