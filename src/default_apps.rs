//! XDG default applications: reads desktop entries and mimeapps.list files
//! without external tools, and writes user defaults to mimeapps.list safely.
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) struct AppCategory {
    pub(crate) label: &'static str,
    pub(crate) mimes: &'static [&'static str],
}

const WEB: &[&str] = &[
    "x-scheme-handler/http",
    "x-scheme-handler/https",
    "text/html",
];
const MAIL: &[&str] = &["x-scheme-handler/mailto"];
const FILES: &[&str] = &["inode/directory"];
const TEXT: &[&str] = &["text/plain"];
const IMAGES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
const VIDEO: &[&str] = &["video/mp4", "video/x-matroska", "video/webm"];
const MUSIC: &[&str] = &["audio/mpeg", "audio/flac", "audio/ogg"];
const PDF: &[&str] = &["application/pdf"];

pub(crate) const CATEGORIES: &[AppCategory] = &[
    AppCategory { label: "Web browser", mimes: WEB },
    AppCategory { label: "Email", mimes: MAIL },
    AppCategory { label: "File manager", mimes: FILES },
    AppCategory { label: "Text editor", mimes: TEXT },
    AppCategory { label: "Image viewer", mimes: IMAGES },
    AppCategory { label: "Video player", mimes: VIDEO },
    AppCategory { label: "Music player", mimes: MUSIC },
    AppCategory { label: "PDF viewer", mimes: PDF },
];

#[derive(Clone, Debug)]
struct DesktopApp {
    id: String,
    name: String,
    mime_types: Vec<String>,
    categories: Vec<String>,
    exec: String,
    no_display: bool,
    path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DefaultApps {
    entries: Vec<DesktopApp>,
    defaults: HashMap<String, Vec<String>>,
    terminal_id: Option<String>,
    write_target: Option<PathBuf>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn home_dir() -> PathBuf {
    env_path("HOME")
        .or_else(|| env_path("USERPROFILE"))
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn config_home() -> PathBuf {
    env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home_dir().join(".config"))
}

fn data_home() -> PathBuf {
    env_path("XDG_DATA_HOME").unwrap_or_else(|| home_dir().join(".local/share"))
}

fn config_dirs() -> Vec<PathBuf> {
    let raw = std::env::var("XDG_CONFIG_DIRS").unwrap_or_default();
    let dirs: Vec<PathBuf> = raw
        .split(':')
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    if dirs.is_empty() {
        vec![PathBuf::from("/etc/xdg")]
    } else {
        dirs
    }
}

fn data_dirs() -> Vec<PathBuf> {
    let raw = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let dirs: Vec<PathBuf> = raw
        .split(':')
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    if dirs.is_empty() {
        vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ]
    } else {
        dirs
    }
}

fn desktop_names() -> Vec<String> {
    let raw = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut names = Vec::new();
    for part in raw.split(':') {
        let name = part.trim().to_ascii_lowercase();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![data_home().join("applications")];
    for base in data_dirs() {
        dirs.push(base.join("applications"));
    }
    dirs
}

fn parse_desktop(path: &Path) -> Option<(DesktopApp, bool)> {
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut in_entry = false;
    let mut name = String::new();
    let mut kind = String::new();
    let mut mime_types = Vec::new();
    let mut categories = Vec::new();
    let mut exec = String::new();
    let mut no_display = false;
    let mut hidden = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Name" => name = value.trim().to_string(),
            "Type" => kind = value.trim().to_string(),
            "MimeType" => {
                mime_types = value
                    .split(';')
                    .map(str::trim)
                    .filter(|mime| !mime.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            "Categories" => {
                categories = value
                    .split(';')
                    .map(str::trim)
                    .filter(|category| !category.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            "Exec" => exec = value.trim().to_string(),
            "NoDisplay" => no_display = value.trim().eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.trim().eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    let id = path.file_name()?.to_string_lossy().into_owned();
    if hidden {
        return Some((
            DesktopApp {
                id,
                name: String::new(),
                mime_types: Vec::new(),
                categories: Vec::new(),
                exec: String::new(),
                no_display: true,
                path: path.to_path_buf(),
            },
            true,
        ));
    }
    if kind != "Application" || name.is_empty() {
        return None;
    }
    Some((
        DesktopApp {
            id,
            name,
            mime_types,
            categories,
            exec,
            no_display,
            path: path.to_path_buf(),
        },
        false,
    ))
}

fn collect_desktop_apps() -> Vec<DesktopApp> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in desktop_dirs() {
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = read
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".desktop"))
            })
            .collect();
        paths.sort();
        for path in paths {
            let Some(id) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if seen.contains(&id) {
                continue;
            }
            seen.insert(id);
            if let Some((app, hidden)) = parse_desktop(&path) {
                if !hidden && !app.name.is_empty() {
                    apps.push(app);
                }
            }
        }
    }
    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    apps
}

fn parse_default_file(path: &Path, defaults: &mut HashMap<String, Vec<String>>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let mut in_defaults = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_defaults = line == "[Default Applications]";
            continue;
        }
        if !in_defaults || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((mime, value)) = line.split_once('=') else {
            continue;
        };
        let mime = mime.trim();
        if mime.is_empty() || defaults.contains_key(mime) {
            continue;
        }
        let ids: Vec<String> = value
            .split(';')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            defaults.insert(mime.to_string(), ids);
        }
    }
}

fn default_file_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let config = config_home();
    let desktops = desktop_names();
    for desktop in &desktops {
        paths.push(config.join(format!("{desktop}-mimeapps.list")));
    }
    paths.push(config.join("mimeapps.list"));
    for base in config_dirs() {
        for desktop in &desktops {
            paths.push(base.join(format!("{desktop}-mimeapps.list")));
        }
        paths.push(base.join("mimeapps.list"));
    }
    let data = data_home().join("applications");
    for desktop in &desktops {
        paths.push(data.join(format!("{desktop}-mimeapps.list")));
    }
    paths.push(data.join("mimeapps.list"));
    for base in data_dirs() {
        let applications = base.join("applications");
        for desktop in &desktops {
            paths.push(applications.join(format!("{desktop}-mimeapps.list")));
        }
        paths.push(applications.join("mimeapps.list"));
    }
    let mut unique = Vec::new();
    for path in paths {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    unique
}

fn writable_target() -> PathBuf {
    let config = config_home();
    for desktop in desktop_names() {
        let candidate = config.join(format!("{desktop}-mimeapps.list"));
        if candidate.is_file() {
            return candidate;
        }
    }
    config.join("mimeapps.list")
}

fn write_defaults(
    path: &Path,
    updates: &[(&str, &str)],
) -> io::Result<()> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    let mut section_start = lines
        .iter()
        .position(|line| line.trim() == "[Default Applications]");
    if section_start.is_none() {
        if !lines.is_empty() && !lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[Default Applications]".into());
        section_start = Some(lines.len() - 1);
    }
    let section_start = section_start.unwrap();
    let mut section_end = section_start + 1;
    while section_end < lines.len() && !lines[section_end].trim_start().starts_with('[') {
        section_end += 1;
    }
    for &(mime, app) in updates {
        let mut found = false;
        for line in &mut lines[section_start + 1..section_end] {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim() == mime {
                    *line = format!("{mime}={app}");
                    found = true;
                    break;
                }
            }
        }
        if !found {
            lines.insert(section_end, format!("{mime}={app}"));
            section_end += 1;
        }
    }
    let mut output = lines.join("\n");
    output.push('\n');
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    if let Err(error) = fs::write(&temporary, output) {
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

fn terminal_preference_path() -> Option<PathBuf> {
    let config = config_home();
    config.is_absolute().then(|| config.join("rfiles").join("terminal"))
}

fn write_terminal_preference(id: &str) -> io::Result<()> {
    let path = terminal_preference_path().ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "XDG_CONFIG_HOME is required")
    })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temporary, format!("{id}\n"))?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn spawn_reaped(mut command: Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn terminal_eligible(app: &DesktopApp) -> bool {
    !app.no_display
        && app.categories.iter().any(|category| category == "TerminalEmulator")
        && !app.exec.contains(" --server")
        && !app.exec.contains(" --client")
        && !app.name.trim().is_empty()
}

fn guess_mime(path: &Path) -> String {
    if path.is_dir() {
        return "inode/directory".into();
    }
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "txt" | "md" | "log" | "ini" | "cfg" | "conf" | "toml" | "yaml" | "yml" | "json"
        | "xml" | "html" | "htm" | "css" | "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp"
        | "sh" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
    .to_string()
}

pub(crate) fn mime_for_path(path: &Path) -> String {
    if path.is_dir() {
        return "inode/directory".into();
    }
    if let Ok(output) = Command::new("xdg-mime")
        .args(["query", "filetype"])
        .arg(path)
        .output()
    {
        if output.status.success() {
            let mime = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if mime.contains('/') {
                return mime;
            }
        }
    }
    guess_mime(path)
}

impl DefaultApps {
    pub(crate) fn load() -> Self {
        let entries = collect_desktop_apps();
        let mut defaults = HashMap::new();
        for path in default_file_paths() {
            parse_default_file(&path, &mut defaults);
        }
        let terminal_id = terminal_preference_path()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| text.trim().to_string())
            .filter(|id| !id.is_empty())
            .filter(|id| entries.iter().any(|app| app.id == *id && terminal_eligible(app)));
        Self {
            entries,
            defaults,
            terminal_id,
            write_target: Some(writable_target()),
        }
    }

    pub(crate) fn default_app_label_for_path(&self, path: &Path) -> Option<String> {
        let mime = mime_for_path(path);
        if let Some(ids) = self.defaults.get(&mime) {
            if let Some(id) = ids.first() {
                return Some(self.app_name(id));
            }
        }
        if let Ok(output) = Command::new("xdg-mime")
            .args(["query", "default", &mime])
            .output()
        {
            if output.status.success() {
                let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !id.is_empty() {
                    return Some(self.app_name(&id));
                }
            }
        }
        None
    }

    pub(crate) fn all_choices(&self) -> Vec<(String, String)> {
        self.entries
            .iter()
            .filter(|app| !app.no_display)
            .map(|app| (app.id.clone(), app.name.clone()))
            .collect()
    }

    pub(crate) fn launch(&self, id: &str, paths: &[PathBuf]) -> Result<String, String> {
        let app = self
            .entries
            .iter()
            .find(|app| app.id == id)
            .ok_or_else(|| format!("Application not found: {id}"))?;
        let mut command = Command::new("gio");
        command.arg("launch").arg(&app.path);
        for path in paths {
            command.arg(path);
        }
        spawn_reaped(command)
            .map_err(|error| format!("Cannot launch {}: {error}", app.name))?;
        Ok(app.name.clone())
    }

    fn app_name(&self, id: &str) -> String {
        self.entries
            .iter()
            .find(|app| app.id == id)
            .map(|app| app.name.clone())
            .unwrap_or_else(|| id.trim_end_matches(".desktop").to_string())
    }

    fn default_id(&self, category: &AppCategory) -> Option<String> {
        for mime in category.mimes {
            if let Some(ids) = self.defaults.get(*mime) {
                if let Some(id) = ids.first() {
                    return Some(id.clone());
                }
            }
        }
        None
    }

    pub(crate) fn default_label(&self, index: usize) -> String {
        let Some(category) = CATEGORIES.get(index) else {
            return String::new();
        };
        match self.default_id(category) {
            Some(id) => self.app_name(&id),
            None => "Not set".into(),
        }
    }

    fn available_ids(&self, category: &AppCategory, current: Option<&str>) -> Vec<String> {
        let mut ids: Vec<String> = self
            .entries
            .iter()
            .filter(|app| {
                !app.no_display
                    && app
                        .mime_types
                        .iter()
                        .any(|mime| category.mimes.contains(&mime.as_str()))
            })
            .map(|app| app.id.clone())
            .collect();
        if let Some(current) = current {
            if !ids.iter().any(|id| id == current) {
                ids.push(current.to_string());
            }
        }
        ids.sort_by(|a, b| {
            self.app_name(a)
                .to_ascii_lowercase()
                .cmp(&self.app_name(b).to_ascii_lowercase())
                .then_with(|| a.cmp(b))
        });
        ids.dedup();
        ids
    }

    pub(crate) fn has_choices(&self, index: usize) -> bool {
        CATEGORIES
            .get(index)
            .is_some_and(|category| !self.available_ids(category, None).is_empty())
    }

    /// Cycle to the next installed application for a category and persist all
    /// related MIME defaults in the user's mimeapps.list.
    pub(crate) fn cycle(&mut self, index: usize) -> Result<String, String> {
        let category = CATEGORIES
            .get(index)
            .ok_or_else(|| "Unknown application category".to_string())?;
        let current = self.default_id(category);
        let choices = self.available_ids(category, current.as_deref());
        if choices.is_empty() {
            return Err(format!("No applications available for {}", category.label));
        }
        let next = current
            .as_deref()
            .and_then(|id| choices.iter().position(|choice| choice == id))
            .map(|position| (position + 1) % choices.len())
            .unwrap_or(0);
        let next_id = choices[next].clone();
        let target = self
            .write_target
            .clone()
            .unwrap_or_else(writable_target);
        let updates: Vec<(&str, &str)> = category
            .mimes
            .iter()
            .map(|mime| (*mime, next_id.as_str()))
            .collect();
        write_defaults(&target, &updates).map_err(|error| {
            format!("Could not save default applications: {error}")
        })?;
        for mime in category.mimes {
            self.defaults.insert((*mime).to_string(), vec![next_id.clone()]);
        }
        self.write_target = Some(target);
        Ok(self.app_name(&next_id))
    }

    fn terminal_choices(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .entries
            .iter()
            .filter(|app| terminal_eligible(app))
            .map(|app| app.id.clone())
            .collect();
        ids.sort_by(|a, b| {
            self.app_name(a)
                .to_ascii_lowercase()
                .cmp(&self.app_name(b).to_ascii_lowercase())
                .then_with(|| a.cmp(b))
        });
        ids.dedup();
        ids
    }

    pub(crate) fn terminal_label(&self) -> String {
        self.terminal_id
            .as_deref()
            .map(|id| self.app_name(id))
            .unwrap_or_else(|| "Not set".into())
    }

    pub(crate) fn has_terminal_choices(&self) -> bool {
        !self.terminal_choices().is_empty()
    }

    pub(crate) fn cycle_terminal(&mut self) -> Result<String, String> {
        let choices = self.terminal_choices();
        if choices.is_empty() {
            return Err("No terminal applications available".into());
        }
        let next = self
            .terminal_id
            .as_deref()
            .and_then(|id| choices.iter().position(|choice| choice == id))
            .map(|position| (position + 1) % choices.len())
            .unwrap_or(0);
        let next_id = choices[next].clone();
        write_terminal_preference(&next_id)
            .map_err(|error| format!("Could not save terminal preference: {error}"))?;
        self.terminal_id = Some(next_id.clone());
        Ok(self.app_name(&next_id))
    }

    pub(crate) fn launch_terminal(&self, cwd: &Path) -> Result<String, String> {
        if let Some(app) = self
            .terminal_id
            .as_deref()
            .and_then(|id| self.entries.iter().find(|app| app.id == id))
        {
            let mut command = Command::new("gio");
            command.arg("launch").arg(&app.path).current_dir(cwd);
            spawn_reaped(command)
                .map_err(|error| format!("Cannot launch {}: {error}", app.name))?;
            return Ok(app.name.clone());
        }
        #[cfg(windows)]
        let program = std::env::var_os("TERMINAL").unwrap_or_else(|| "wt.exe".into());
        #[cfg(not(windows))]
        let program = std::env::var_os("TERMINAL").unwrap_or_else(|| "x-terminal-emulator".into());
        let mut command = Command::new(program);
        command.current_dir(cwd);
        spawn_reaped(command)
            .map_err(|error| format!("Cannot launch terminal: {error}"))?;
        Ok("Terminal".into())
    }
}
