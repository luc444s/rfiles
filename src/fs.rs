//! Filesystem model and on-demand worker. No GUI or Wayland types live here.
use std::{
    ffi::OsString,
    fs,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc::Sender, Mutex},
    time::UNIX_EPOCH,
};
use crate::rfs::identity::{copy_matches_snapshot, snapshot_tree, FileStamp};
use crate::rfs::operations::copy_one;
use crate::rfs::batch::transfer_batch;

#[cfg(test)]
#[path = "fs/integrity_tests.rs"]
mod integrity_tests;
#[path = "fs/uri.rs"]
mod uri;
#[cfg(unix)]
#[path = "fs/trash.rs"]
mod trash_impl;
#[cfg(windows)]
#[path = "fs/trash_windows.rs"]
mod trash_impl;
#[path = "fs/worker.rs"]
mod worker;
mod permanent;
#[path = "fs/restore.rs"]
mod restore;
#[path = "fs/undo.rs"]
mod undo;
#[path = "fs/browse.rs"]
mod browse;
#[path = "fs/properties.rs"]
mod properties_impl;
pub use uri::{parse_uri_list, uri_list};
#[allow(unused_imports)]
pub use worker::{spawn_properties, spawn_task, spawn_task_with_progress};
pub use permanent::is_in_trash;
#[allow(unused_imports)]
pub use browse::{Entry, SortKey, Place, PlaceKind, DriveInfo, DirData, LoadResult, spawn_load, sort_entries, places, drive_infos};
#[cfg(test)]
use browse::{scan, xdg_value};
use trash_impl::trash;
use restore::restore_from_trash;
#[cfg(test)]
use trash_impl::trash_with_data;
use worker::rename_path;
#[cfg(test)]
use worker::new_folder;
use undo::{remove_path, compress};
use properties_impl::properties;

pub enum Task {
    NewFolder {
        dir: PathBuf,
        name: String,
    },
    NewFile {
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
    DeletePermanent {
        paths: Vec<PathBuf>,
    },
    Restore {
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
    NewFile {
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
        identity: crate::rfs::identity::FileIdentity,
    },
}

pub struct TaskResult {
    pub id: u64,
    pub result: Result<String, (PathBuf, String)>,
    pub undo: Option<UndoOp>,
}

#[derive(Clone, Copy)]
pub struct TaskProgress {
    pub id: u64,
    pub current: u64,
    pub total: u64,
}

pub struct PropertyResult {
    pub id: u64,
    pub title: String,
    pub lines: Vec<String>,
    pub error: Option<String>,
}

/// Atomic rename that never replaces an existing destination on Linux.
/// Unsupported filesystems fail closed instead of check-then-rename.
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    crate::rfs::operations::rename_no_replace(from, to)
}

#[cfg(test)]
fn transfer(paths: &[PathBuf], dest: &Path, cut: bool) -> Result<String, (PathBuf, String)> {
    let outcome = transfer_batch(paths, dest, cut);
    outcome.failed.into_iter().next().map_or_else(
        || Ok(if cut { "Moved".into() } else { "Copied".into() }),
        Err,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::MetadataExt;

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
            dev: 1,
            ino: 1,
            modified_nsec: 0,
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
        let mut typed = vec![
            entry("z.png", false, Some(1)),
            entry("a.txt", false, Some(1)),
            entry("m.rs", false, Some(1)),
            entry("Folder", true, None),
        ];
        sort_entries(&mut typed, SortKey::Type, false);
        let names: Vec<_> = typed.iter().map(|e| e.display()).collect();
        assert_eq!(names, ["Folder", "z.png", "m.rs", "a.txt"]);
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
            dev: 1,
            ino: 1,
            modified_nsec: 0,
        };
        assert_eq!(item.display(), shown);
        assert_eq!(item.name.as_bytes(), b"bad-\xff-name");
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
    fn compression_is_exclusive_and_undo_refuses_replaced_archive() {
        if Command::new("tar").arg("--version").output().is_err() {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "rfiles-compress-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&base).unwrap();
        fs::write(base.join("source"), b"original").unwrap();
        let archive = base.join("archive.tar.gz");
        fs::write(&archive, b"existing").unwrap();
        assert!(compress(&base, &[OsString::from("source")], &archive).is_err());
        assert_eq!(fs::read(&archive).unwrap(), b"existing");
        fs::remove_file(&archive).unwrap();
        compress(&base, &[OsString::from("source")], &archive).unwrap();
        let op = UndoOp::Compress {
            dir: base.clone(),
            names: vec![OsString::from("source")],
            archive: archive.clone(),
            identity: crate::rfs::identity::FileIdentity::at(&archive).unwrap(),
        };
        fs::write(&archive, b"edited in place").unwrap();
        assert!(op.undo().is_err());
        assert_eq!(fs::read(&archive).unwrap(), b"edited in place");
        let other = base.join("other");
        fs::write(&other, b"replacement").unwrap();
        fs::rename(&other, &archive).unwrap();
        assert!(op.undo().is_err());
        assert_eq!(fs::read(&archive).unwrap(), b"replacement");
        fs::remove_dir_all(base).unwrap();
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
