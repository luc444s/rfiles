//! "Set as default" integration: portal FileChooser backend, default file
//! manager desktop entry and Firefox portal-picker preference.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const PORTAL_DESCRIPTOR: &str = include_str!("../portal/rfiles.portal");
const PORTAL_SERVICE: &str = "org.freedesktop.impl.portal.desktop.rfiles";

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"))
}

fn data_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local/share"))
}

fn executable_path() -> Result<PathBuf, String> {
    let current = env::current_exe().map_err(|error| format!("executable: {error}"))?;
    if current.is_file() {
        Ok(current)
    } else {
        Ok(PathBuf::from("/proc/self/exe"))
    }
}

fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temporary, contents).map_err(|error| format!("{}: {error}", temporary.display()))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("{}: {error}", path.display()));
    }
    Ok(())
}

fn set_ini_key(content: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let prefix = format!("{key}=");
    let mut lines: Vec<String> = content.lines().map(str::to_owned).collect();
    let mut in_section = false;
    let mut saw_section = false;
    let mut wrote = false;
    let mut out = Vec::with_capacity(lines.len() + 2);
    for line in lines.drain(..) {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_section && !wrote {
                out.push(format!("{key}={value}"));
                wrote = true;
            }
            in_section = trimmed == header;
            saw_section |= in_section;
            out.push(line);
            continue;
        }
        if in_section && trimmed.starts_with(&prefix) {
            if !wrote {
                out.push(format!("{key}={value}"));
                wrote = true;
            }
            continue;
        }
        out.push(line);
    }
    if in_section && !wrote {
        out.push(format!("{key}={value}"));
        wrote = true;
    }
    if !saw_section || !wrote {
        if !out.is_empty() && out.last().is_some_and(|line| !line.trim().is_empty()) {
            out.push(String::new());
        }
        if !saw_section {
            out.push(header);
        }
        out.push(format!("{key}={value}"));
    }
    let mut result = out.join("\n");
    result.push('\n');
    result
}

fn update_key_file(path: &Path, section: &str, key: &str, value: &str) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let updated = set_ini_key(&existing, section, key, value);
    if updated != existing {
        write_atomic(path, updated.as_bytes())?;
    }
    Ok(())
}

fn desktop_entry(executable: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=rfiles\n\
         GenericName=File Manager\n\
         Comment=Ultra-lightweight native file manager built with rGUI\n\
         Exec={executable} %F\n\
         Icon=system-file-manager\n\
         Terminal=false\n\
         Categories=Utility;FileTools;FileManager;\n\
         MimeType=inode/directory;\n\
         StartupNotify=true\n\
         StartupWMClass=rfiles\n"
    )
}

fn install_portal(executable: &str) -> Result<(), String> {
    let data = data_dir();
    let portals_dir = data.join("xdg-desktop-portal/portals");
    write_atomic(&portals_dir.join("rfiles.portal"), PORTAL_DESCRIPTOR.as_bytes())?;
    let service = format!(
        "[D-BUS Service]\nName={PORTAL_SERVICE}\nExec={executable} --portal\n"
    );
    write_atomic(
        &data.join(format!("dbus-1/services/{PORTAL_SERVICE}.service")),
        service.as_bytes(),
    )?;
    let conf = config_dir().join("xdg-desktop-portal/portals.conf");
    let existing = fs::read_to_string(&conf).unwrap_or_default();
    let has_default = existing
        .lines()
        .any(|line| line.trim_start().starts_with("default="));
    let mut updated = set_ini_key(
        &existing,
        "preferred",
        "org.freedesktop.impl.portal.FileChooser",
        "rfiles",
    );
    if !has_default {
        updated = set_ini_key(&updated, "preferred", "default", "gnome;gtk");
    }
    write_atomic(&conf, updated.as_bytes())?;
    Ok(())
}

fn install_desktop_entry(executable: &str) -> Result<(), String> {
    let data = data_dir();
    let desktop = data.join("applications/rfiles.desktop");
    write_atomic(&desktop, desktop_entry(executable).as_bytes())?;
    let mimeapps = config_dir().join("mimeapps.list");
    update_key_file(&mimeapps, "Default Applications", "inode/directory", "rfiles.desktop")
}

fn update_firefox_profile(profile: &Path) -> Result<(), String> {
    let userjs = profile.join("user.js");
    let existing = fs::read_to_string(&userjs).unwrap_or_default();
    let key = "widget.use-xdg-desktop-portal.file-picker";
    let pref = format!("user_pref(\"{key}\", 1);");
    let mut found = false;
    let mut lines: Vec<String> = Vec::new();
    for line in existing.lines() {
        if line.contains(key) {
            if !found {
                lines.push(pref.clone());
                found = true;
            }
        } else {
            lines.push(line.to_owned());
        }
    }
    if !found {
        if !lines.is_empty() && lines.last().is_some_and(|line| !line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("// Use the xdg-desktop-portal FileChooser from rfiles".into());
        lines.push(pref);
    }
    let mut updated = lines.join("\n");
    updated.push('\n');
    write_atomic(&userjs, updated.as_bytes())
}

fn install_firefox_preferences() -> Result<(), String> {
    let home = home_dir();
    let bases = [
        home.join(".mozilla/firefox"),
        home.join(".config/mozilla/firefox"),
        home.join("snap/firefox/common/.mozilla/firefox"),
    ];
    for base in bases {
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let profile = entry.path();
            if !profile.is_dir() {
                continue;
            }
            if !profile.join("prefs.js").is_file() && !profile.join("user.js").is_file() {
                continue;
            }
            update_firefox_profile(&profile)?;
        }
    }
    Ok(())
}

fn restart_portal() {
    let _ = Command::new("systemctl")
        .args(["--user", "restart", "xdg-desktop-portal.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub(crate) fn set_as_default() -> Result<(), String> {
    let executable = executable_path()?;
    let executable_str = executable.to_string_lossy();
    install_portal(&executable_str)?;
    install_desktop_entry(&executable_str)?;
    install_firefox_preferences()?;
    restart_portal();
    Ok(())
}
