use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{SystemTime, UNIX_EPOCH};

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
    pack_only: bool,
    no_pack: bool,
    dry_run: bool,
}

fn usage() -> &'static str {
    "\
Usage (from the rfiles repository root):
       cargo install-rfiles [--backend wayland|x11|win32] [--no-pack] [--dry-run]
       cargo install-rfiles-pack [--dry-run]

First time:
  git clone https://github.com/luc444s/rfiles
  cd rfiles
  cargo install-rfiles

Detects the current platform and installs rfiles with cargo:
  Linux   -> wayland when WAYLAND_DISPLAY or XDG_SESSION_TYPE=wayland
             x11 otherwise when DISPLAY or XDG_SESSION_TYPE=x11
  Windows -> win32

It also installs the bundled RFiles RPACK icon pack for the current user;
use --no-pack to skip them or --pack-only (cargo install-rfiles-pack) to install
only the icon packs. Use --backend to override automatic detection and
--dry-run to print the detected backend, cargo command and pack destination
without installing anything."
}

fn parse_args<I>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = String>,
{
    let mut backend = None;
    let mut pack_only = false;
    let mut no_pack = false;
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
            "--pack-only" => pack_only = true,
            "--no-pack" => no_pack = true,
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
    if pack_only && no_pack {
        return Err("--pack-only conflicts with --no-pack".into());
    }
    Ok(Options {
        backend,
        pack_only,
        no_pack,
        dry_run,
    })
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

fn user_data_home(os: &str, get_env: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, String> {
    if os == "windows" {
        let local = get_env("LOCALAPPDATA")
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "LOCALAPPDATA is not set".to_string())?;
        return Ok(PathBuf::from(local));
    }
    get_env("XDG_DATA_HOME")
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            get_env("HOME")
                .filter(|value| !value.trim().is_empty())
                .map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .ok_or_else(|| "HOME or XDG_DATA_HOME is required".to_string())
}

fn icon_pack_dir(os: &str, get_env: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, String> {
    if os == "windows" {
        return Ok(user_data_home(os, get_env)?.join("rgui").join("icon-packs"));
    }
    Ok(user_data_home(os, get_env)?.join("rgui").join("icon-packs"))
}

fn desktop_exec_arg(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw.contains(' ') || raw.contains('\t') || raw.contains('"') || raw.contains('\\') {
        format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        raw.into_owned()
    }
}

fn install_desktop_integration(
    root: &Path,
    bin: Option<&Path>,
    os: &str,
    dry_run: bool,
) -> Result<(), String> {
    if os == "windows" {
        return Ok(());
    }
    let data = user_data_home(os, &|key| env::var(key).ok())?;
    let desktop_target = data.join("applications").join("rfiles.desktop");
    let icon_target = data
        .join("icons")
        .join("hicolor")
        .join("scalable")
        .join("apps")
        .join("rfiles.svg");
    let mut desktop = String::from_utf8(
        fs::read(root.join("assets").join("rfiles.desktop"))
            .map_err(|error| format!("cannot read assets/rfiles.desktop: {error}"))?,
    )
    .map_err(|error| format!("invalid assets/rfiles.desktop: {error}"))?;
    if let Some(bin) = bin {
        desktop = desktop.replace(
            "Exec=rfiles %U",
            &format!("Exec={} %U", desktop_exec_arg(bin)),
        );
    }
    let icon = fs::read(root.join("assets").join("logo.svg"))
        .map_err(|error| format!("cannot read assets/logo.svg: {error}"))?;
    if dry_run {
        println!("install: desktop entry -> {}", desktop_target.display());
        println!("install: project icon -> {}", icon_target.display());
        return Ok(());
    }
    if let Some(parent) = desktop_target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    if let Some(parent) = icon_target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(&desktop_target, desktop.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", desktop_target.display()))?;
    fs::write(&icon_target, icon)
        .map_err(|error| format!("cannot write {}: {error}", icon_target.display()))?;
    println!("install: installed desktop entry and project icon");
    Ok(())
}

fn install_portal_integration(
    root: &Path,
    bin: &Path,
    os: &str,
    dry_run: bool,
) -> Result<(), String> {
    if os == "windows" {
        return Ok(());
    }
    let script = root.join("scripts").join("install-portal.sh");
    if !script.is_file() {
        return Err(format!("missing portal installer: {}", script.display()));
    }
    if dry_run {
        println!(
            "install: portal backend via sh {} {}",
            script.display(),
            bin.display()
        );
        return Ok(());
    }
    let status = Command::new("sh")
        .arg(&script)
        .arg(bin)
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

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

fn validate_pack(bytes: &[u8]) -> Result<u32, String> {
    if bytes.len() < 64 || &bytes[..8] != b"RPACK\0\0\0" {
        return Err("not an RPACK v2 package".into());
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    };
    if u16_at(8) != 2 || u16_at(10) != 0 {
        return Err("unsupported RPACK version or flags".into());
    }
    if u32_at(12) as usize != bytes.len() {
        return Err("RPACK total length mismatch".into());
    }
    let count = u32_at(16);
    if count == 0 {
        return Err("empty RPACK package".into());
    }
    if crc32(&bytes[64..]) != u32_at(52) {
        return Err("RPACK checksum mismatch".into());
    }
    Ok(count)
}

const BUNDLED_PACKS: &[(&str, &str, &str)] = &[
    ("RFiles", "themes/rfiles.rpack", "LICENSE"),
    ("Bootstrap", "themes/bootstrap.rpack", "themes/bootstrap/LICENSE"),
];

fn install_one_pack(
    root: &Path,
    os: &str,
    dry_run: bool,
    name: &str,
    pack_rel: &str,
    license_rel: &str,
) -> Result<PathBuf, String> {
    let pack_path = root.join(pack_rel);
    let license_path = root.join(license_rel);
    let pack = fs::read(&pack_path)
        .map_err(|error| format!("cannot read {}: {error}", pack_path.display()))?;
    let icons = validate_pack(&pack)?;
    let license = fs::read(&license_path)
        .map_err(|error| format!("cannot read {}: {error}", license_path.display()))?;
    if license.is_empty() || license.len() > 2 * 1024 * 1024 {
        return Err(format!("invalid {name} LICENSE"));
    }
    let pack_dir = icon_pack_dir(os, &|key| env::var(key).ok())?;
    let target = pack_dir.join(name);
    if dry_run {
        println!(
            "install: icon pack {name} ({} icons) -> {}",
            icons,
            target.display()
        );
        return Ok(target);
    }
    if fs::symlink_metadata(&target).is_ok() {
        println!(
            "install: icon pack {name} already installed at {}",
            target.display()
        );
        return Ok(target);
    }
    fs::create_dir_all(&pack_dir)
        .map_err(|error| format!("cannot create {}: {error}", pack_dir.display()))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let stage = pack_dir.join(format!(".staging-{name}-{}-{stamp}", process::id()));
    let result: Result<(), String> = (|| {
        fs::create_dir(&stage)
            .map_err(|error| format!("cannot create staging directory: {error}"))?;
        let licenses = stage.join("licenses");
        fs::create_dir(&licenses)
            .map_err(|error| format!("cannot create staging licenses: {error}"))?;
        fs::write(stage.join("icons.rpack"), &pack)
            .map_err(|error| format!("cannot stage icon pack: {error}"))?;
        fs::write(licenses.join("LICENSE"), &license)
            .map_err(|error| format!("cannot stage license: {error}"))?;
        let manifest = format!(
            "{{\"name\":\"{name}\",\"format\":\"rpack-v2\",\"icons\":{},\"license\":\"licenses/LICENSE\"}}\n",
            icons
        );
        fs::write(stage.join("manifest.json"), manifest)
            .map_err(|error| format!("cannot stage manifest: {error}"))?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err(format!("icon pack {name} already installed"));
        }
        fs::rename(&stage, &target)
            .map_err(|error| format!("cannot publish icon pack: {error}"))
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    println!("install: installed icon pack {name} at {}", target.display());
    Ok(target)
}

fn install_bundled_packs(root: &Path, os: &str, dry_run: bool) -> Result<(), String> {
    for (name, pack, license) in BUNDLED_PACKS {
        install_one_pack(root, os, dry_run, name, pack, license)?;
    }
    Ok(())
}

fn run() -> Result<(), (String, i32)> {
    let options = parse_args(env::args().skip(1)).map_err(|error| (error, 2))?;
    let os = env::consts::OS;
    let root = repo_root().map_err(|error| (error, 1))?;

    if !options.pack_only {
        let backend = resolve_backend(options.backend, os, &|key| env::var(key).ok())
            .map_err(|error| (error, 1))?;
        println!("install: detected OS={os} backend={}", backend.as_str());

        let mut args: Vec<OsString> = vec!["install".into()];
        args.push("--path".into());
        args.push(root.clone().into_os_string());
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
        } else {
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
        }
    } else {
        println!("install: detected OS={os} pack-only");
    }

    if !options.no_pack {
        install_bundled_packs(&root, os, options.dry_run).map_err(|error| (error, 1))?;
    }
    if !options.pack_only {
        let bin = installed_bin_path();
        install_desktop_integration(&root, bin.as_deref(), os, options.dry_run)
            .map_err(|error| (error, 1))?;
        if let Some(bin) = bin {
            install_portal_integration(&root, &bin, os, options.dry_run)
                .map_err(|error| (error, 1))?;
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
        assert!(!options.pack_only && !options.no_pack);
        let options = parse_args(["--pack-only"].map(String::from)).unwrap();
        assert!(options.pack_only);
        let options = parse_args(["--no-pack"].map(String::from)).unwrap();
        assert!(options.no_pack);
        assert!(parse_args(["--pack-only", "--no-pack"].map(String::from)).is_err());
        assert!(parse_args(["--backend", "nope"].map(String::from)).is_err());
    }

    #[test]
    fn icon_pack_directory_follows_xdg_and_windows_rules() {
        assert_eq!(
            icon_pack_dir(
                "linux",
                &env(&[("XDG_DATA_HOME", "/tmp/data"), ("HOME", "/home/luc")])
            )
            .unwrap(),
            PathBuf::from("/tmp/data/rgui/icon-packs")
        );
        assert_eq!(
            icon_pack_dir("linux", &env(&[("XDG_DATA_HOME", "relative"), ("HOME", "/home/luc")]))
                .unwrap(),
            PathBuf::from("/home/luc/.local/share/rgui/icon-packs")
        );
        assert_eq!(
            icon_pack_dir("windows", &env(&[("LOCALAPPDATA", "C:/Users/luc/AppData/Local")]))
                .unwrap(),
            PathBuf::from("C:/Users/luc/AppData/Local/rgui/icon-packs")
        );
    }

    #[test]
    fn bundled_packs_are_valid_rpacks() {
        let root = repo_root().unwrap();
        for (name, pack, _) in BUNDLED_PACKS {
            let bytes = std::fs::read(root.join(pack)).unwrap();
            let count = validate_pack(&bytes).unwrap();
            assert!(count >= 20, "{name}");
            let mut broken = bytes.clone();
            broken[64] ^= 1;
            assert!(validate_pack(&broken).is_err(), "{name}");
        }
    }
}
