use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Wayland,
    X11,
    Win32,
}

impl Backend {
    fn as_str(self) -> &'static str {
        match self {
            Self::Wayland => "wayland",
            Self::X11 => "x11",
            Self::Win32 => "win32",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "wayland" => Ok(Self::Wayland),
            "x11" => Ok(Self::X11),
            "win32" => Ok(Self::Win32),
            other => Err(format!(
                "invalid backend '{other}' (expected wayland, x11 or win32)"
            )),
        }
    }
}

struct Options {
    backend: Option<Backend>,
    dry_run: bool,
}

fn usage() -> &'static str {
    "\
Usage: cargo install-rfiles [--backend wayland|x11|win32] [--dry-run]

Detects the current platform and installs rfiles with cargo:
  Linux   -> wayland when WAYLAND_DISPLAY or XDG_SESSION_TYPE=wayland
             x11 otherwise when DISPLAY or XDG_SESSION_TYPE=x11
  Windows -> win32

Use --backend to override automatic detection and --dry-run to only print
the detected backend and cargo command."
}

fn parse_args<I>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = String>,
{
    let mut backend = None;
    let mut dry_run = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--backend" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--backend needs a value".to_string())?;
                backend = Some(Backend::parse(&value)?);
            }
            "--dry-run" => dry_run = true,
            "-h" | "--help" => {
                println!("{}", usage());
                process::exit(0);
            }
            _ if arg.starts_with("--backend=") => {
                backend = Some(Backend::parse(&arg["--backend=".len()..])?);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Options { backend, dry_run })
}

fn detect_backend(
    os: &str,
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
            } else {
                Err("could not detect a Wayland or X11 session; set WAYLAND_DISPLAY/DISPLAY or pass --backend wayland|x11".into())
            }
        }
        other => Err(format!(
            "unsupported platform '{other}' (rfiles supports Linux and Windows)"
        )),
    }
}

fn resolve_backend(
    explicit: Option<Backend>,
    os: &str,
    get_env: &dyn Fn(&str) -> Option<String>,
) -> Result<Backend, String> {
    match os {
        "windows" => match explicit {
            None | Some(Backend::Win32) => Ok(Backend::Win32),
            Some(other) => Err(format!(
                "backend '{}' is not valid on Windows (use win32)",
                other.as_str()
            )),
        },
        "linux" => {
            let backend = match explicit {
                Some(backend) => backend,
                None => detect_backend(os, get_env)?,
            };
            match backend {
                Backend::Wayland | Backend::X11 => Ok(backend),
                Backend::Win32 => Err("backend 'win32' is not valid on Linux".into()),
            }
        }
        other => Err(format!(
            "unsupported platform '{other}' (rfiles supports Linux and Windows)"
        )),
    }
}

fn repo_root() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "could not locate rfiles repository root".to_string())?;
    if !root.join("Cargo.toml").is_file() {
        return Err(format!(
            "rfiles Cargo.toml not found in repository root {}",
            root.display()
        ));
    }
    Ok(root.to_path_buf())
}

fn installed_bin_path() -> Option<PathBuf> {
    let bin_dir = if let Some(root) = env::var_os("CARGO_INSTALL_ROOT") {
        PathBuf::from(root).join("bin")
    } else if let Some(home) = env::var_os("CARGO_HOME") {
        PathBuf::from(home).join("bin")
    } else {
        let home = if cfg!(windows) {
            env::var_os("USERPROFILE")?
        } else {
            env::var_os("HOME")?
        };
        PathBuf::from(home).join(".cargo").join("bin")
    };
    let mut bin = bin_dir.join("rfiles");
    if cfg!(windows) {
        bin.set_extension("exe");
    }
    Some(bin)
}

fn run() -> Result<(), (String, i32)> {
    let options = parse_args(env::args().skip(1)).map_err(|error| (error, 2))?;
    let os = env::consts::OS;
    let backend = resolve_backend(options.backend, os, &|key| env::var(key).ok())
        .map_err(|error| (error, 1))?;
    let root = repo_root().map_err(|error| (error, 1))?;

    println!("install: detected OS={os} backend={}", backend.as_str());

    let mut args: Vec<OsString> = vec!["install".into()];
    args.push("--path".into());
    args.push(root.into_os_string());
    args.push("--locked".into());
    args.push("--force".into());
    match backend {
        Backend::Wayland => {}
        Backend::X11 => {
            args.push("--no-default-features".into());
            args.push("--features".into());
            args.push("x11".into());
        }
        Backend::Win32 => {
            args.push("--no-default-features".into());
            args.push("--features".into());
            args.push("win32".into());
        }
    }

    if options.dry_run {
        let rendered: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        println!("install: cargo {}", rendered.join(" "));
        return Ok(());
    }

    let status = Command::new("cargo")
        .args(&args)
        .status()
        .map_err(|error| (format!("failed to run cargo: {error}"), 1))?;
    if !status.success() {
        return Err((
            format!(
                "cargo install failed ({})",
                status
                    .code()
                    .map(|code| format!("exit code {code}"))
                    .unwrap_or_else(|| "terminated by signal".into())
            ),
            status.code().unwrap_or(1),
        ));
    }

    if let Some(bin) = installed_bin_path() {
        if bin.is_file() {
            println!("install: installed {}", bin.display());
        } else {
            println!("install: cargo finished; check cargo's bin directory for rfiles");
        }
    }
    Ok(())
}

fn main() {
    if let Err((message, code)) = run() {
        eprintln!("install: {message}");
        if code == 2 {
            eprintln!("{}", usage());
        }
        process::exit(code);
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
    fn detects_wayland_from_wayland_display() {
        let backend = detect_backend("linux", &env(&[("WAYLAND_DISPLAY", "wayland-0")])).unwrap();
        assert_eq!(backend, Backend::Wayland);
    }

    #[test]
    fn prefers_wayland_when_both_session_variables_exist() {
        let backend = detect_backend(
            "linux",
            &env(&[
                ("WAYLAND_DISPLAY", "wayland-0"),
                ("DISPLAY", ":0"),
                ("XDG_SESSION_TYPE", "wayland"),
            ]),
        )
        .unwrap();
        assert_eq!(backend, Backend::Wayland);
    }

    #[test]
    fn detects_x11_from_display() {
        let backend = detect_backend("linux", &env(&[("DISPLAY", ":0")])).unwrap();
        assert_eq!(backend, Backend::X11);
    }

    #[test]
    fn detects_x11_from_session_type() {
        let backend =
            detect_backend("linux", &env(&[("XDG_SESSION_TYPE", "x11")])).unwrap();
        assert_eq!(backend, Backend::X11);
    }

    #[test]
    fn errors_without_graphical_session() {
        let error = detect_backend("linux", &env(&[])).unwrap_err();
        assert!(error.contains("could not detect"));
    }

    #[test]
    fn detects_windows() {
        assert_eq!(detect_backend("windows", &env(&[])).unwrap(), Backend::Win32);
        assert_eq!(resolve_backend(None, "windows", &env(&[])).unwrap(), Backend::Win32);
    }

    #[test]
    fn rejects_mismatched_overrides() {
        assert!(resolve_backend(Some(Backend::Win32), "linux", &env(&[])).is_err());
        assert!(
            resolve_backend(Some(Backend::X11), "windows", &env(&[])).is_err()
        );
        assert_eq!(
            resolve_backend(
                Some(Backend::X11),
                "linux",
                &env(&[("WAYLAND_DISPLAY", "wayland-0")])
            )
            .unwrap(),
            Backend::X11
        );
    }

    #[test]
    fn rejects_unknown_platform() {
        let error = detect_backend("macos", &env(&[])).unwrap_err();
        assert!(error.contains("unsupported platform"));
    }

    #[test]
    fn parses_options() {
        let options = parse_args(["--backend=x11", "--dry-run"].map(String::from)).unwrap();
        assert_eq!(options.backend, Some(Backend::X11));
        assert!(options.dry_run);
        assert!(parse_args(["--backend", "nope"].map(String::from)).is_err());
    }
}
