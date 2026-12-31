use super::*;
use super::helpers::*;

impl Files {
    fn execute_colors(&mut self, app: &mut App, arg: &str) {
        use crate::theme::{colors, Palette};
        let (verb, rest) = crate::vim::commands::parse(arg);
        let result: Result<String, String> = match verb {
            "set" => {
                let (role, hex) = crate::vim::commands::parse(rest);
                match (Palette::ROLES.iter().position(|name| *name == role), colors::parse_hex(hex)) {
                    (Some(index), Some(color)) => {
                        self.palette.set(index, color);
                        colors::save(self.theme.palette(), self.palette)
                            .map_err(|error| error.to_string())
                            .map(|()| format!("{role} = {hex}"))
                    }
                    _ => Err("Usage: :colors set ROLE #RRGGBB".into()),
                }
            }
            "reset" if rest.is_empty() => {
                self.palette = self.theme.palette();
                colors::save(self.palette, self.palette)
                    .map_err(|error| error.to_string())
                    .map(|()| "Colors reset to theme".into())
            }
            "list" | "" if rest.is_empty() => {
                let base = self.theme.palette();
                let roles: Vec<_> = Palette::ROLES.iter().enumerate()
                    .filter(|(index, _)| self.palette.get(*index) != base.get(*index))
                    .map(|(index, role)| {
                        let color = self.palette.get(index).unwrap();
                        format!("{role}=#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
                    }).collect();
                Ok(if roles.is_empty() { "Colors: theme defaults".into() } else { roles.join(", ") })
            }
            _ => Err("Usage: :colors [list|set ROLE #RRGGBB|reset]".into()),
        };
        self.status_notice(app, &result.unwrap_or_else(|error| format!("colors: {error}")));
        app.set_background(self.palette.list);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.sidebar);
        app.request_repaint(self.layout.top);
        app.request_repaint(self.layout.status);
        app.request_overlay_repaint();
    }
    pub(super) fn command_dir(&self) -> Option<PathBuf> {
        let current = self.current.as_ref()?;
        if is_this_pc_path(current) {
            return None;
        }
        Some(normalize_command_path(current))
    }
    pub(super) fn resolve_command_path(&self, arg: &str) -> Option<PathBuf> {
        if arg.is_empty() {
            return self.command_dir();
        }
        if arg == "~" {
            return Some(crate::sys::home_dir());
        }
        if let Some(rest) = arg.strip_prefix("~/") {
            return Some(normalize_command_path(&crate::sys::home_dir().join(rest)));
        }
        let path = PathBuf::from(arg);
        if path.is_absolute() {
            Some(normalize_command_path(&path))
        } else {
            Some(normalize_command_path(&self.command_dir()?.join(path)))
        }
    }
    pub(super) fn execute_vim_command(&mut self, app: &mut App, command: &str) {
        let (verb, arg) = crate::vim::commands::parse(command);
        match verb {
            "icons" => crate::icon_commands::execute(self, app, arg),
            "colors" => self.execute_colors(app, arg),
            "cd" => {
                if arg == "-" {
                    self.go_back(app);
                } else if let Some(path) = self.resolve_command_path(arg) {
                    if path.is_dir() {
                        self.navigate(app, path, Action::Normal);
                    } else {
                        self.status_notice(app, &format!("cd: not a directory: {}", path.display()));
                    }
                } else {
                    self.status_notice(app, "cd: no current directory");
                }
            }
            "home" => self.navigate(app, crate::sys::home_dir(), Action::Normal),
            "root" => self.navigate(app, PathBuf::from(std::path::MAIN_SEPARATOR.to_string()), Action::Normal),
            "pwd" => {
                let text = self
                    .command_dir()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default();
                self.status_notice(app, &text);
            }
            "refresh" | "reload" => self.refresh_path(app),
            "mkdir" => {
                if self.this_pc_view() {
                    self.status_notice(app, "Cannot create folders in This PC");
                } else if self.command_dir().is_none() {
                    self.status_notice(app, "mkdir: no current directory");
                } else if arg.is_empty() || Path::new(arg).file_name().is_none_or(|name| name != arg)
                    || matches!(arg, "." | "..") {
                    self.status_notice(app, "mkdir requires one folder name");
                } else if let Some(dir) = self.command_dir() {
                    self.queue_task(app, fs::Task::NewFolder { dir, name: arg.to_owned() });
                }
            }
            "touch" => {
                if arg.is_empty()
                    || arg.ends_with('/')
                    || arg.contains('\0')
                    || Path::new(arg).components().any(|part| {
                        matches!(part, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_))
                    })
                    || Path::new(arg).file_name().is_none()
                    || matches!(arg, "." | "..")
                {
                    self.status_notice(app, "touch requires a file name");
                } else if self.this_pc_view() {
                    self.status_notice(app, "Cannot create files in This PC");
                } else if let Some(dir) = self.command_dir() {
                    self.queue_task(
                        app,
                        fs::Task::NewFile {
                            dir,
                            name: arg.to_owned(),
                        },
                    );
                } else {
                    self.status_notice(app, "touch: no current directory");
                }
            }
            "rename" => {
                if arg.is_empty() {
                    self.rename_selection(app);
                } else if Path::new(arg).file_name().is_none_or(|name| name != arg)
                    || matches!(arg, "." | "..") {
                    self.status_notice(app, "rename requires one file name");
                } else if let [from] = self.selected_paths().as_slice() {
                    if let Some(parent) = from.parent() {
                        self.queue_task(app, fs::Task::Rename { from: from.clone(), to: parent.join(arg) });
                    }
                } else {
                    self.status_notice(app, "Select one item to rename");
                }
            }
            "copy" | "move" => {
                if arg.is_empty() {
                    self.status_notice(app, "Destination required");
                } else if let Some(dest) = self.resolve_command_path(arg) {
                    let paths = self.selected_paths();
                    if paths.is_empty() {
                        self.status_notice(app, "Nothing selected");
                    } else {
                        self.complete_drop(app, paths, dest, verb == "move");
                    }
                } else {
                    self.status_notice(app, &format!("{verb}: no current directory"));
                }
            }
            "trash" => self.trash_selection(app),
            "open" => {
                if let Some(index) = self.cursor { self.open_entry(app, index); }
            }
            "properties" => {
                let base = self.selected_paths().first().cloned().or_else(|| self.command_dir());
                if let Some(path) = base {
                    self.prop_id = self.prop_id.wrapping_add(1).max(1);
                    if let Ok(wake) = self.wake_writer.try_clone() {
                        fs::spawn_properties(self.prop_sender.clone(), wake, self.prop_id, path);
                        self.status_notice(app, "Reading properties...");
                    }
                }
            }
            "tabnew" => {
                if let Some(path) = self.resolve_command_path(arg) {
                    self.add_tab_at(app, path);
                } else {
                    self.status_notice(app, "tabnew: no current directory");
                }
            }
            "tabclose" | "q" | "quit" => self.close_tab(app, self.active_tab),
            "tabonly" => {
                while self.tabs.len() > 1 {
                    let other = if self.active_tab == 0 { 1 } else { 0 };
                    self.close_tab(app, other);
                }
            }
            "tabnext" => self.cycle_tab(app, false),
            "tabprevious" => self.cycle_tab(app, true),
            "tabfirst" => self.switch_tab(app, 0),
            "tablast" => self.switch_tab(app, self.tabs.len().saturating_sub(1)),
            "set" => match arg {
                "vim" | "novim" => {
                    let enabled = arg == "vim";
                    match crate::vim::config::save(enabled) {
                        Ok(()) => { self.vim.enabled = enabled; self.status_notice(app, if enabled { "Vim hybrid enabled" } else { "Vim disabled" }); }
                        Err(error) => self.status_notice(app, &format!("Vim preference: {error}")),
                    }
                }
                "list" => self.apply_view_mode(app, ViewMode::List),
                "grid" => self.apply_view_mode(app, ViewMode::Grid),
                "hidden" | "nohidden" => {
                    self.apply_show_hidden(app, arg == "hidden");
                }
                _ => self.status_notice(app, "Unknown setting"),
            },
            "terminal" => {
                self.default_apps = crate::default_apps::DefaultApps::load();
                let cwd = self
                    .command_dir()
                    .filter(|dir| dir.is_dir())
                    .unwrap_or_else(crate::sys::home_dir);
                match self.default_apps.launch_terminal(&cwd) {
                    Ok(_) => self.status_notice(app, "Terminal opened"),
                    Err(error) => self.status_notice(app, &error),
                }
            }
            _ => self.status_notice(app, "Unknown command"),
        }
    }
}
