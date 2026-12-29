//! `rfiles update --latest`: pull the latest source and rebuild/reinstall.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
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

fn install_binary(source: &Path, backend: Backend, dry_run: bool) -> Result<(), String> {
    let mut command = Command::new("cargo");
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
        let desktop = fs::read(&desktop_source).map_err(|error| error.to_string())?;
        let icon = fs::read(&icon_source).map_err(|error| error.to_string())?;
        if let Some(parent) = desktop_target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        if let Some(parent) = icon_target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&desktop_target, desktop).map_err(|error| error.to_string())?;
        fs::write(&icon_target, icon).map_err(|error| error.to_string())?;
        println!("update: updated desktop entry and project icon");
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
    if !options.dry_run {
        println!("update: rfiles is up to date");
    }
    Ok(())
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
}
