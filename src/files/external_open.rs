use super::*;

impl Files {
    pub(super) fn open_paths_default(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        let mut failed = false;
        for path in paths {
            match open_with_default(&path) {
                Ok(_) => {}
                Err(error) => {
                    self.set_error(Some(format!("Cannot open {}: {error}", path.display())));
                    self.set_notice(None);
                    failed = true;
                }
            }
        }
        if !failed {
            self.set_error(None);
            self.set_notice(Some("Opened with default application".into()));
        }
        app.request_repaint(self.layout.status);
    }
    pub(super) fn open_app_chooser(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.default_apps = crate::default_apps::DefaultApps::load();
        let apps = self.default_apps.all_choices();
        if apps.is_empty() {
            self.set_error(Some("No applications found".into()));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        }
        let text = if paths.len() == 1 {
            paths[0]
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            format!("{} items", paths.len())
        };
        self.dialog = Some(Dialog {
            kind: DialogKind::AppChooser {
                paths,
                apps,
                scroll: 0,
            },
            title: "Open With".into(),
            text,
            error: None,
            lines: Vec::new(),
        });
        self.sync_overlay(app);
    }
    pub(super) fn open_run_program(&mut self, app: &mut App, path: PathBuf) {
        let mut command = Command::new(&path);
        if let Some(parent) = path.parent() {
            command.current_dir(parent);
        }
        match crate::default_apps::spawn_reaped(command) {
            Ok(_) => {
                self.set_notice(Some(format!("Started {}", path.display())));
                self.set_error(None);
            }
            Err(error) => self.set_error(Some(format!("Cannot run {}: {error}", path.display()))),
        }
        app.request_repaint(self.layout.status);
    }
    pub(super) fn place_at(&self, x: f64, y: f64) -> Option<usize> {
        (0..self.places.len()).find(|index| {
            self.layout.place_visible(*index)
                && self.layout.side_item_rect(*index).contains(x, y)
        })
    }
    pub(super) fn open_with_submenu(&mut self, path: &Path, run_enabled: Option<bool>) -> Vec<MenuEntry> {
        self.default_apps = crate::default_apps::DefaultApps::load();
        let mut submenu = Vec::new();
        if let Some(label) = self.default_apps.default_app_label_for_path(path) {
            submenu.push(MenuEntry {
                id: MenuItemId::OpenDefault,
                label,
                enabled: true,
                submenu: false,
                separator: false,
                checked: None,
            });
        }
        submenu.push(MenuEntry {
            id: MenuItemId::OpenOther,
            label: "Other...".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        });
        if let Some(enabled) = run_enabled {
            submenu.push(MenuEntry {
                id: MenuItemId::RunProgram,
                label: "Run as Program".into(),
                enabled,
                submenu: false,
                separator: false,
                checked: None,
            });
        }
        submenu
    }
    pub(crate) fn open_context_menu(&mut self, app: &mut App, x: f64, y: f64) {
        if self.dialog.is_some() || self.settings.is_some() {
            return;
        }
        if self.active_view_mode() == ViewMode::List
            && self.layout.header.contains(x, y)
        {
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Header,
                paths: Vec::new(),
                dir: self.current.clone().unwrap_or_default(),
                items: menu_entries_header(),
                submenu: Vec::new(),
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
            self.sync_overlay(app);
            return;
        }
        if let Some(index) = self.place_at(x, y) {
            let path = self.places[index].path.clone();
            let target = if self.places[index].kind == crate::fs::PlaceKind::ThisPc {
                MenuTarget::ThisPc
            } else {
                MenuTarget::Place
            };
            let submenu = self.open_with_submenu(&path, None);
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target,
                dir: path.clone(),
                paths: vec![path],
                items: menu_entries_place(),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
            self.sync_overlay(app);
            return;
        }
        if self.this_pc_view() && !self.recursive_search_active() {
            if let Some(row) = self.item_at(x, y) {
                if !self.selected.contains(&row) {
                    self.select_single(row);
                    self.selection_changed(app);
                }
                let Some(path) = self.view_path(row) else {
                    return;
                };
                let submenu = self.open_with_submenu(&path, None);
                self.menu = Some(Menu {
                    x: x as i32,
                    y: y as i32,
                    target: MenuTarget::Place,
                    dir: path.clone(),
                    paths: vec![path],
                    items: menu_entries_place(),
                    submenu,
                    submenu_open: false,
                    hover: None,
                    submenu_hover: None,
                });
                self.sync_overlay(app);
                return;
            }
            return;
        }
        let Some(dir) = self.current.clone() else {
            return;
        };
        if let Some(row) = self.item_at(x, y) {
            if !self.selected.contains(&row) {
                self.select_single(row);
                self.selection_changed(app);
            }
            let indices: Vec<usize> = self
                .selected
                .iter()
                .copied()
                .filter(|index| *index < self.view_len())
                .collect();
            if indices.is_empty() {
                return;
            }
            let paths: Vec<PathBuf> = indices
                .iter()
                .filter_map(|i| self.view_path(*i))
                .collect();
            if paths.is_empty() {
                return;
            }
            let run_enabled = indices.len() == 1 && self.view_executable(indices[0]);
            let submenu = self.open_with_submenu(&paths[0], Some(run_enabled));
            let in_trash = fs::is_in_trash(&dir);
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Entries,
                paths,
                dir,
                items: menu_entries_files(in_trash),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
        } else if view::viewport(&self.layout, self.active_view_mode()).contains(x, y) {
            let paste = self.clipboard.as_ref().is_some_and(|c| !c.paths.is_empty());
            let submenu = self.open_with_submenu(&dir, None);
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Background,
                paths: vec![dir.clone()],
                dir,
                items: menu_entries_background(paste),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
        } else {
            return;
        }
        self.sync_overlay(app);
    }
}
