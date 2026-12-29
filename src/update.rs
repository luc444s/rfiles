//! `rfiles update --latest`: pull the latest source and rebuild/reinstall.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    sync::mpsc::Sender,
    thread,
};

const REMOTE: &str = "https://github.com/luc444s/rfiles.git";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Wayland,
    X11,
    Win32,
}

impl Backend {
    fn label(self) -> &'static str {
        match self {
            Self::Wayland => "wayland",
            Self::X11 => "x11",
            Self::Win32 => "win32",
        }
    }
}

struct Options {
    latest: bool,
    dry_run: bool,
}

fn usage() -> &'static str {
    "\
Usage: rfiles update [--latest] [--dry-run]

Pulls the latest rfiles source (or clones it if no local checkout exists),
rebuilds the matching backend with cargo, installs the binary, and updates the
bundled RFiles RPACK icon pack. Use --dry-run to print the plan without changes."
}

fn parse_args<I>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = String>,
{
    let mut latest = false;
    let mut dry_run = false;
    for arg in args {
        match arg.as_str() {
            "--latest" => latest = true,
            "--dry-run" => dry_run = true,
            "-h" | "--help" => {
                println!("{}", usage());
                process::exit(0);
            }
            other => return Err(format!("unknown update option: {other}")),
        }
    }
    Ok(Options { latest, dry_run })
}

fn detect_backend(
    os: &str,
    compiled_x11: bool,
    get_env: &dyn Fn(&str) -> Option<String>,
) -> Result<Backend, String> {
    let non_empty = |key: &str| get_env(key).is_some_and(|value| !value.trim().is_empty());
    match os {
        "windows" => Ok(Backend::Win32),
        "linux" => {
            let session = get_env("XDG_SESSION_TYPE")
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if non_empty("WAYLAND_DISPLAY") || session == "wayland" {
                Ok(Backend::Wayland)
            } else if non_empty("DISPLAY") || session == "x11" {
                Ok(Backend::X11)
            } else if compiled_x11 {
                Ok(Backend::X11)
            } else {
                Ok(Backend::Wayland)
            }
        }
        other => Err(format!("unsupported platform '{other}'")),
    }
}

fn compiled_x11() -> bool {
    cfg!(all(feature = "x11", not(feature = "wayland")))
}

fn local_source() -> Result<Option<PathBuf>, String> {
    if let Some(path) = env::var_os("RFILES_SOURCE") {
        let path = PathBuf::from(path);
        if !path.join("Cargo.toml").is_file() {
            return Err(format!(
                "RFILES_SOURCE does not contain Cargo.toml: {}",
                path.display()
            ));
        }
        return Ok(Some(path));
    }
    let compiled = Path::new(env!("CARGO_MANIFEST_DIR"));
    if compiled.join("Cargo.toml").is_file()
        && compiled.join("src").join("update.rs").is_file()
    {
        return Ok(Some(compiled.to_path_buf()));
    }
    Ok(None)
}

fn run_checked(command: &mut Command, label: &str, dry_run: bool) -> Result<(), String> {
    if dry_run {
        println!("update: {label}");
        return Ok(());
    }
    let status = command
        .status()
        .map_err(|error| format!("failed to run {label}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} failed ({})",
            status
                .code()
                .map(|code| format!("exit code {code}"))
                .unwrap_or_else(|| "terminated by signal".into())
        ))
    }
}

fn is_git_checkout(path: &Path) -> bool {
    path.join(".git").exists()
}

fn find_cargo() -> Result<PathBuf, String> {
    let name = if cfg!(windows) { "cargo.exe" } else { "cargo" };
    if let Some(cargo) = env::var_os("CARGO") {
        let path = PathBuf::from(cargo);
        if path.is_file() {
            return Ok(path);
        }
    }
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    let mut dirs = Vec::new();
    if let Some(home) = env::var_os("CARGO_HOME") {
        dirs.push(PathBuf::from(home).join("bin"));
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        dirs.push(PathBuf::from(home).join(".cargo").join("bin"));
    }
    dirs.push(PathBuf::from("/usr/local/cargo/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs.push(PathBuf::from("/usr/bin"));
    for dir in dirs {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err("cargo was not found in PATH or standard Cargo locations".into())
}

fn cargo_command() -> Result<Command, String> {
    let cargo = find_cargo()?;
    let mut command = Command::new(&cargo);
    if let Some(dir) = cargo.parent() {
        let mut paths = vec![dir.to_path_buf()];
        if let Some(existing) = env::var_os("PATH") {
            paths.extend(env::split_paths(&existing));
        }
        if let Ok(joined) = env::join_paths(paths) {
            command.env("PATH", joined);
        }
    }
    Ok(command)
}

fn install_binary(source: &Path, backend: Backend, dry_run: bool) -> Result<(), String> {
    let mut command = cargo_command()?;
    command
        .arg("install")
        .arg("--path")
        .arg(source)
        .arg("--locked")
        .arg("--force");
    match backend {
        Backend::Wayland => {}
        Backend::X11 => {
            command.arg("--no-default-features").arg("--features").arg("x11");
        }
        Backend::Win32 => {
            command.arg("--no-default-features").arg("--features").arg("win32");
        }
    }
    println!(
        "update: installing rfiles from {} ({})",
        source.display(),
        backend.label()
    );
    if dry_run {
        println!(
            "update: cargo install --path {} --locked --force{}",
            source.display(),
            match backend {
                Backend::Wayland => "",
                Backend::X11 => " --no-default-features --features x11",
                Backend::Win32 => " --no-default-features --features win32",
            }
        );
        return Ok(());
    }
    let status = command
        .status()
        .map_err(|error| format!("failed to run cargo install: {error}"))?;
    if !status.success() {
        return Err(format!(
            "cargo install failed ({})",
            status
                .code()
                .map(|code| format!("exit code {code}"))
                .unwrap_or_else(|| "terminated by signal".into())
        ));
    }
    Ok(())
}

fn update_pack(source: &Path, dry_run: bool) -> Result<(), String> {
    let packs = [
        ("RFiles", "themes/rfiles.rpack", "LICENSE"),
        ("Bootstrap", "themes/bootstrap.rpack", "themes/bootstrap/LICENSE"),
    ];
    for (name, pack_rel, license_rel) in packs {
        let pack = source.join(pack_rel);
        let license = source.join(license_rel);
        if !pack.is_file() {
            println!("update: no bundled icon pack {name} in source; skipped");
            continue;
        }
        let opened = rgui_icons::IconPack::open(&pack).map_err(|error| error.to_string())?;
        if opened.is_empty() {
            return Err(format!("bundled {name} icon pack is empty"));
        }
        let root =
            rgui_iconc::install::default_pack_dir().map_err(|error| error.to_string())?;
        let target = root.join(name);
        if dry_run {
            println!(
                "update: icon pack {name} ({} icons) -> {}",
                opened.len(),
                target.display()
            );
            continue;
        }
        if fs::symlink_metadata(&target).is_ok() {
            rgui_iconc::install::remove_at(&root, name).map_err(|error| error.to_string())?;
        }
        rgui_iconc::install::install_at(&root, name, &pack, &license)
            .map_err(|error| error.to_string())?;
        println!("update: updated icon pack {name} at {}", target.display());
    }
    Ok(())
}
fn update_desktop_integration(source: &Path, dry_run: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = (source, dry_run);
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let desktop_source = source.join("assets").join("rfiles.desktop");
        let icon_source = source.join("assets").join("logo.svg");
        if !desktop_source.is_file() || !icon_source.is_file() {
            println!("update: no desktop entry/logo in source; skipped");
            return Ok(());
        }
        let data = crate::sys::data_home();
        let desktop_target = data.join("applications").join("rfiles.desktop");
        let icon_target = data
            .join("icons")
            .join("hicolor")
            .join("scalable")
            .join("apps")
            .join("rfiles.svg");
        if dry_run {
            println!("update: desktop entry -> {}", desktop_target.display());
            println!("update: project icon -> {}", icon_target.display());
            return Ok(());
        }
        let mut desktop = fs::read_to_string(&desktop_source).map_err(|error| error.to_string())?;
        if let Some(bin) = installed_bin_path()
            .filter(|path| path.is_file())
            .or_else(|| env::current_exe().ok())
        {
            let raw = bin.to_string_lossy();
            let arg = if raw.contains(' ') || raw.contains('\t') || raw.contains('"') || raw.contains('\\') {
                format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                raw.into_owned()
            };
            desktop = desktop.replace("Exec=rfiles %U", &format!("Exec={arg} %U"));
        }
        let icon = fs::read(&icon_source).map_err(|error| error.to_string())?;
        if let Some(parent) = desktop_target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        if let Some(parent) = icon_target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&desktop_target, desktop.as_bytes()).map_err(|error| error.to_string())?;
        fs::write(&icon_target, icon).map_err(|error| error.to_string())?;
        println!("update: updated desktop entry and project icon");
        Ok(())
    }
}

fn installed_bin_path() -> Option<PathBuf> {
    let bin_dir = if let Some(root) = env::var_os("CARGO_INSTALL_ROOT") {
        PathBuf::from(root).join("bin")
    } else if let Some(home) = env::var_os("CARGO_HOME") {
        PathBuf::from(home).join("bin")
    } else {
        let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"))?;
        PathBuf::from(home).join(".cargo").join("bin")
    };
    let mut bin = bin_dir.join("rfiles");
    if cfg!(windows) {
        bin.set_extension("exe");
    }
    Some(bin)
}

fn update_portal_integration(source: &Path, dry_run: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = (source, dry_run);
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let script = source.join("scripts").join("install-portal.sh");
        if !script.is_file() {
            println!("update: portal installer not found in source; skipped");
            return Ok(());
        }
        let bin = installed_bin_path()
            .filter(|path| path.is_file())
            .or_else(|| env::current_exe().ok())
            .ok_or_else(|| "could not locate installed rfiles binary".to_string())?;
        if dry_run {
            println!(
                "update: portal backend via sh {} {}",
                script.display(),
                bin.display()
            );
            return Ok(());
        }
        let status = Command::new("sh")
            .arg(&script)
            .arg(&bin)
            .status()
            .map_err(|error| format!("cannot run {}: {error}", script.display()))?;
        if !status.success() {
            return Err(format!(
                "portal installer failed ({})",
                status
                    .code()
                    .map(|code| format!("exit code {code}"))
                    .unwrap_or_else(|| "terminated by signal".into())
            ));
        }
        Ok(())
    }
}

struct TempSource(PathBuf);
impl Drop for TempSource {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let options = parse_args(args.iter().cloned()).map_err(|error| {
        format!("{error}\n{}", usage())
    })?;
    let _ = options.latest;
    let os = env::consts::OS;
    let backend = detect_backend(os, compiled_x11(), &|key| env::var(key).ok())
        .map_err(|error| format!("update: {error}"))?;

    let (source, _temp) = match local_source().map_err(|error| format!("update: {error}"))? {
        Some(source) => (source, None),
        None => {
            let temp = env::temp_dir().join(format!("rfiles-update-{}", process::id()));
            if temp.exists() {
                let _ = fs::remove_dir_all(&temp);
            }
            let mut clone = Command::new("git");
            clone
                .arg("clone")
                .arg("--depth")
                .arg("1")
                .arg(REMOTE)
                .arg(&temp);
            let label = format!("git clone --depth 1 {REMOTE} {}", temp.display());
            if options.dry_run {
                run_checked(&mut clone, &label, true).map_err(|error| format!("update: {error}"))?;
                println!("update: cargo install --path <cloned> --locked --force");
                println!("update: icon pack RFiles -> <user data>/rgui/icon-packs/RFiles");
                return Ok(());
            }
            run_checked(&mut clone, &label, false).map_err(|error| format!("update: {error}"))?;
            (temp.clone(), Some(TempSource(temp)))
        }
    };

    if is_git_checkout(&source) {
        let mut pull = Command::new("git");
        pull.arg("-C")
            .arg(&source)
            .arg("pull")
            .arg("--ff-only");
        let label = format!("git -C {} pull --ff-only", source.display());
        run_checked(&mut pull, &label, options.dry_run)
            .map_err(|error| format!("update: {error}"))?;
    } else if !options.dry_run {
        println!(
            "update: {} is not a git checkout; building current source",
            source.display()
        );
    }

    install_binary(&source, backend, options.dry_run)
        .map_err(|error| format!("update: {error}"))?;
    update_pack(&source, options.dry_run).map_err(|error| format!("update: {error}"))?;
    update_desktop_integration(&source, options.dry_run)
        .map_err(|error| format!("update: {error}"))?;
    update_portal_integration(&source, options.dry_run)
        .map_err(|error| format!("update: {error}"))?;
    if !options.dry_run {
        println!("update: rfiles is up to date");
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UpdateStatus {
    Idle,
    Checking,
    UpToDate { current: String, latest: String },
    Available { current: String, latest: String },
    Updating { latest: String, message: String },
    Updated { latest: String },
    CheckError(String),
    UpdateError(String),
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self::Idle
    }
}

impl UpdateStatus {
    pub(crate) fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Updating { .. })
    }
}

pub(crate) enum UpdateEvent {
    Status(UpdateStatus),
}

pub(crate) fn build_commit() -> &'static str {
    env!("RFILES_BUILD_COMMIT")
}

pub(crate) fn short_commit(commit: &str) -> String {
    commit.chars().take(7).collect()
}

fn latest_commit() -> Result<String, String> {
    let output = Command::new("git")
        .args(["ls-remote", REMOTE, "refs/heads/main"])
        .output()
        .map_err(|error| format!("could not run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-remote failed: {}",
            tail_text(&String::from_utf8_lossy(&output.stderr))
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let hash = text
        .split_whitespace()
        .next()
        .filter(|hash| hash.len() >= 7 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| "git ls-remote returned no main commit".to_string())?;
    Ok(hash.to_string())
}

fn tail_text(text: &str) -> String {
    let lines: Vec<&str> = text.lines().rev().take(4).collect();
    let joined = lines.into_iter().rev().collect::<Vec<_>>().join(" ");
    joined.chars().rev().take(320).collect::<String>().chars().rev().collect()
}

fn run_quiet(command: &mut Command, label: &str) -> Result<String, String> {
    command.stdin(Stdio::null());
    let output = command
        .output()
        .map_err(|error| format!("failed to run {label}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{label} failed: {}",
            tail_text(&String::from_utf8_lossy(&output.stderr))
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn perform_update_gui(progress: &mut dyn FnMut(&str)) -> Result<String, String> {
    let os = env::consts::OS;
    let backend = detect_backend(os, compiled_x11(), &|key| env::var(key).ok())?;
    let (source, _temp) = match local_source()? {
        Some(source) => (source, None),
        None => {
            progress("Cloning rfiles source...");
            let temp = env::temp_dir().join(format!("rfiles-update-{}", process::id()));
            if temp.exists() {
                let _ = fs::remove_dir_all(&temp);
            }
            let mut clone = Command::new("git");
            clone
                .arg("clone")
                .arg("--depth")
                .arg("1")
                .arg(REMOTE)
                .arg(&temp);
            run_quiet(&mut clone, "git clone")?;
            (temp.clone(), Some(TempSource(temp)))
        }
    };
    if is_git_checkout(&source) {
        progress("Pulling latest source...");
        let mut pull = Command::new("git");
        pull.arg("-C")
            .arg(&source)
            .arg("pull")
            .arg("--ff-only");
        run_quiet(&mut pull, "git pull")?;
    }
    progress("Building and installing rfiles...");
    let mut cargo = cargo_command()?;
    cargo
        .arg("install")
        .arg("--path")
        .arg(&source)
        .arg("--locked")
        .arg("--force");
    match backend {
        Backend::Wayland => {}
        Backend::X11 => {
            cargo.arg("--no-default-features").arg("--features").arg("x11");
        }
        Backend::Win32 => {
            cargo.arg("--no-default-features").arg("--features").arg("win32");
        }
    }
    run_quiet(&mut cargo, "cargo install")?;
    progress("Updating icon packs...");
    update_pack(&source, false)?;
    progress("Updating desktop entry...");
    update_desktop_integration(&source, false)?;
    progress("Updating browser portal integration...");
    update_portal_integration(&source, false)?;
    let mut rev = Command::new("git");
    rev.arg("-C").arg(&source).arg("rev-parse").arg("HEAD");
    let commit = run_quiet(&mut rev, "git rev-parse")
        .map(|value| value.trim().to_string())
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| build_commit().to_string());
    Ok(commit)
}

fn notify(sender: &Sender<UpdateEvent>, wake: &crate::wake::WakeWriter, status: UpdateStatus) {
    let _ = sender.send(UpdateEvent::Status(status));
    use std::io::Write;
    let _ = (&*wake).write(&[1]);
}

fn spawn_check_task(
    sender: Sender<UpdateEvent>,
    wake: crate::wake::WakeWriter,
    current_override: Option<String>,
) {
    thread::spawn(move || {
        notify(&sender, &wake, UpdateStatus::Checking);
        let latest = match latest_commit() {
            Ok(latest) => latest,
            Err(error) => {
                notify(&sender, &wake, UpdateStatus::CheckError(error));
                return;
            }
        };
        let current = current_override.unwrap_or_else(|| build_commit().to_string());
        if current == latest && current != "unknown" {
            notify(
                &sender,
                &wake,
                UpdateStatus::UpToDate { current, latest },
            );
        } else {
            notify(
                &sender,
                &wake,
                UpdateStatus::Available { current, latest },
            );
        }
    });
}

fn spawn_apply_task(
    sender: Sender<UpdateEvent>,
    wake: crate::wake::WakeWriter,
    latest: String,
) {
    thread::spawn(move || {
        notify(
            &sender,
            &wake,
            UpdateStatus::Updating {
                latest: latest.clone(),
                message: "Starting update...".into(),
            },
        );
        let result = perform_update_gui(&mut |message| {
            notify(
                &sender,
                &wake,
                UpdateStatus::Updating {
                    latest: latest.clone(),
                    message: message.to_string(),
                },
            );
        });
        match result {
            Ok(commit) => notify(&sender, &wake, UpdateStatus::Updated { latest: commit }),
            Err(error) => notify(&sender, &wake, UpdateStatus::UpdateError(error)),
        }
    });
}

impl crate::state::Files {
    pub(crate) fn trigger_update_check(&mut self, app: &mut crate::gui::App) {
        if self.update_status.busy() {
            return;
        }
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.update_status =
                UpdateStatus::CheckError("Could not create update wake channel".into());
            app.request_overlay_repaint();
            return;
        };
        let current_override = match &self.update_status {
            UpdateStatus::Updated { latest } => Some(latest.clone()),
            _ => None,
        };
        self.update_status = UpdateStatus::Checking;
        app.request_overlay_repaint();
        spawn_check_task(self.update_sender.clone(), wake, current_override);
    }

    pub(crate) fn trigger_update_now(&mut self, app: &mut crate::gui::App) {
        if self.update_status.busy() {
            return;
        }
        let UpdateStatus::Available { latest, .. } = &self.update_status else {
            return;
        };
        let latest = latest.clone();
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.update_status =
                UpdateStatus::UpdateError("Could not create update wake channel".into());
            app.request_overlay_repaint();
            return;
        };
        self.update_status = UpdateStatus::Updating {
            latest: latest.clone(),
            message: "Starting update...".into(),
        };
        app.request_overlay_repaint();
        spawn_apply_task(self.update_sender.clone(), wake, latest);
    }

    pub(crate) fn handle_update_event(
        &mut self,
        app: &mut crate::gui::App,
        event: UpdateEvent,
    ) {
        match event {
            UpdateEvent::Status(status) => {
                self.update_status = status;
                app.request_overlay_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        move |key: &str| map.get(key).cloned()
    }

    #[test]
    fn parses_update_options() {
        let options = parse_args(["--latest", "--dry-run"].map(String::from)).unwrap();
        assert!(options.latest);
        assert!(options.dry_run);
        assert!(parse_args(["--bogus"].map(String::from)).is_err());
    }

    #[test]
    fn detects_update_backend() {
        assert_eq!(
            detect_backend("linux", false, &env(&[("WAYLAND_DISPLAY", "wayland-0")])).unwrap(),
            Backend::Wayland
        );
        assert_eq!(
            detect_backend("linux", false, &env(&[("DISPLAY", ":0")])).unwrap(),
            Backend::X11
        );
        assert_eq!(
            detect_backend("linux", true, &env(&[])).unwrap(),
            Backend::X11
        );
        assert_eq!(
            detect_backend("linux", false, &env(&[])).unwrap(),
            Backend::Wayland
        );
        assert_eq!(detect_backend("windows", false, &env(&[])).unwrap(), Backend::Win32);
    }

    #[test]
    fn update_status_tracks_busy_state_and_short_commit() {
        assert!(!UpdateStatus::Idle.busy());
        assert!(UpdateStatus::Checking.busy());
        assert!(UpdateStatus::Updating { latest: "abc".into(), message: "x".into() }.busy());
        assert!(!UpdateStatus::CheckError("x".into()).busy());
        assert!(!UpdateStatus::UpdateError("x".into()).busy());
        assert_eq!(short_commit("0123456789abcdef"), "0123456");
        assert_eq!(build_commit(), env!("RFILES_BUILD_COMMIT"));
    }
}
