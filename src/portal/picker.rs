use super::*;

pub(super) fn find_wayland_display() -> Option<OsString> {
    if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
        if !display.is_empty() {
            return Some(OsString::from(display));
        }
    }
    let mut dirs = Vec::new();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        dirs.push(PathBuf::from(runtime));
    }
    let uid = unsafe { libc::geteuid() };
    dirs.push(PathBuf::from(format!("/run/user/{uid}")));
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .ok()?
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with("wayland-") && !name.ends_with(".lock"))
            .collect();
        names.sort();
        if let Some(name) = names.into_iter().next() {
            return Some(OsString::from(name));
        }
    }
    None
}

pub(super) fn ensure_gui_environment(command: &mut Command) {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        if let Some(display) = find_wayland_display() {
            command.env("WAYLAND_DISPLAY", display);
        }
    }
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        let uid = unsafe { libc::geteuid() };
        let candidate = PathBuf::from(format!("/run/user/{uid}"));
        if candidate.is_dir() {
            command.env("XDG_RUNTIME_DIR", candidate);
        }
    }
}

pub(super) fn picker_executable(path: PathBuf) -> PathBuf {
    // cargo install atomically replaces the executable while the portal
    // service remains alive. /proc/self/exe then points to the old inode;
    // prefer the new executable at the original path for future pickers.
    if let Some(original) = path.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        let replacement = PathBuf::from(original);
        if replacement.is_file() {
            return replacement;
        }
    }
    if path.is_file() {
        path
    } else {
        PathBuf::from("/proc/self/exe")
    }
}

pub(super) fn launch_picker(title: &str, options: &OpenOptions, save: bool) -> Result<Vec<String>, String> {
    let executable = picker_executable(
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/proc/self/exe")),
    );
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let sequence = PICKER_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let output = runtime.join(format!(
        "rfiles-picker-{}-{}.uri",
        std::process::id(),
        sequence
    ));
    let _ = std::fs::remove_file(&output);
    let mut command = Command::new(executable);
    command
        .arg("--picker")
        .arg("--output")
        .arg(&output)
        .stdin(Stdio::null());
    if save {
        command.arg("--save");
        if let Some(name) = &options.current_name {
            command.arg("--name").arg(name);
        }
    } else {
        if options.multiple {
            command.arg("--multiple");
        }
        if options.directory {
            command.arg("--directory");
        }
    }
    if let Some(label) = &options.accept_label {
        command.arg("--accept-label").arg(label);
    }
    if !title.trim().is_empty() {
        command.arg("--title").arg(title);
    }
    if let Some(folder) = &options.current_folder {
        if folder.is_dir() {
            command.arg(folder);
        }
    }
    ensure_gui_environment(&mut command);
    let status = command
        .status()
        .map_err(|error| format!("cannot launch rfiles picker: {error}"))?;
    let data = std::fs::read(&output).ok();
    let _ = std::fs::remove_file(&output);
    if status.success() {
        let data = data.ok_or_else(|| "picker exited without writing a selection".to_string())?;
        let uris = data
            .split(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
            .filter(|line| !line.is_empty())
            .map(|line| {
                String::from_utf8(line.to_vec())
                    .map_err(|_| "picker wrote a non-UTF-8 URI".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(uris)
    } else if status.code() == Some(1) || status.code().is_none() {
        Ok(Vec::new())
    } else {
        Err(format!("picker failed: {status}"))
    }
}
