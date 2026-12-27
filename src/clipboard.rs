//! Cross-process clipboard for rfiles windows. Uses a small file in
//! `$XDG_RUNTIME_DIR` containing the mode (`copy`/`cut`) and a `text/uri-list`.
use crate::fs;
use crate::state::{ClipMode, Clipboard};
use std::{
    fs as stdfs,
    path::{Path, PathBuf},
};

fn clipboard_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("rfiles-clipboard")
}

fn encode(clip: &Clipboard) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(match clip.mode {
        ClipMode::Copy => b"copy\n".as_slice(),
        ClipMode::Cut => b"cut\n".as_slice(),
    });
    out.extend_from_slice(&fs::uri_list(&clip.paths));
    out
}

fn decode(bytes: &[u8]) -> Option<Clipboard> {
    let newline = bytes.iter().position(|&byte| byte == b'\n')?;
    let mode = match &bytes[..newline] {
        b"copy" => ClipMode::Copy,
        b"cut" => ClipMode::Cut,
        _ => return None,
    };
    let paths = fs::parse_uri_list(&bytes[newline + 1..]);
    if paths.is_empty() {
        return None;
    }
    Some(Clipboard { mode, paths })
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        stdfs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    {
        use std::io::Write;
        let mut options = stdfs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary).map_err(|error| error.to_string())?;
        file.write_all(bytes).map_err(|error| error.to_string())?;
    }
    stdfs::rename(&temporary, path).map_err(|error| {
        let _ = stdfs::remove_file(&temporary);
        error.to_string()
    })
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    stdfs::read(path).ok()
}

pub fn save(clip: &Clipboard) -> Result<(), String> {
    write_file(&clipboard_path(), &encode(clip))
}

pub fn load() -> Option<Clipboard> {
    decode(&read_file(&clipboard_path())?)
}

pub fn from_uri_list(bytes: &[u8]) -> Option<Clipboard> {
    let paths = fs::parse_uri_list(bytes);
    if paths.is_empty() {
        None
    } else {
        Some(Clipboard {
            mode: ClipMode::Copy,
            paths,
        })
    }
}

pub fn clear() {
    let _ = stdfs::remove_file(clipboard_path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_round_trip_preserves_mode_and_paths() {
        let clip = Clipboard {
            mode: ClipMode::Cut,
            paths: vec![PathBuf::from("/tmp/a b.txt"), PathBuf::from("/tmp/ñandú")],
        };
        let decoded = decode(&encode(&clip)).unwrap();
        assert_eq!(decoded.mode, ClipMode::Cut);
        assert_eq!(decoded.paths, clip.paths);

        let path = std::env::temp_dir().join(format!("rfiles-clip-test-{}", std::process::id()));
        write_file(&path, &encode(&clip)).unwrap();
        let loaded = decode(&read_file(&path).unwrap()).unwrap();
        assert_eq!(loaded.mode, ClipMode::Cut);
        assert_eq!(loaded.paths, clip.paths);
        let _ = stdfs::remove_file(&path);

        assert!(decode(b"copy\n").is_none());
        assert!(decode(b"other\nfile:///tmp/x\n").is_none());
    }
}
