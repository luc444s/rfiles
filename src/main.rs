//! rfiles — Phase 1 list-oriented native file manager.
mod format;
mod fs;

use format::StackString;
use fs::{Entry, LoadResult, Place, SortKey};
use rgui_core::{Color, Rect};
use rgui_draw::font::{Font, Strike};
use rgui_draw::Canvas;
use rgui_wayland::{App, InputEvent};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fmt::Write as _,
    io::Read,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

static FONT_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles.rfont"));

const TOP_BG: Color = Color::rgb(244, 246, 249);
const SIDE_BG: Color = Color::rgb(238, 240, 245);
const LIST_BG: Color = Color::rgb(255, 255, 255);
const STATUS_BG: Color = Color::rgb(246, 247, 250);
const BORDER: Color = Color::rgb(220, 224, 231);
const TEXT: Color = Color::rgb(35, 40, 48);
const MUTED: Color = Color::rgb(116, 123, 136);
const FAINT: Color = Color::rgb(188, 194, 203);
const ACCENT: Color = Color::rgb(53, 132, 228);
const SELECT: Color = Color::rgb(202, 224, 252);
const FIELD: Color = Color::rgb(229, 233, 240);
const FOLDER: Color = Color::rgb(224, 171, 72);
const FOLDER_TAB: Color = Color::rgb(204, 148, 50);
const PAPER: Color = Color::rgb(238, 241, 246);
const PAPER_EDGE: Color = Color::rgb(154, 164, 180);
const CLOSE_BG: Color = Color::rgb(232, 235, 241);
const CLOSE_INK: Color = Color::rgb(82, 89, 102);

const TOP_H: i32 = 44;
const STATUS_H: i32 = 24;
const SIDE_W: i32 = 188;
const HEADER_H: i32 = 30;
const ROW_H: i32 = 28;
const SIZE_W: i32 = 82;
const MOD_W: i32 = 142;
const MENU_W: i32 = 240;
const SUBMENU_W: i32 = 220;
const MENU_ITEM_H: i32 = 28;
const MENU_SEP_H: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Normal,
    Reload,
    Back,
    Forward,
}

#[derive(Clone, Copy)]
struct Layout {
    width: i32,
    height: i32,
    top: Rect,
    sidebar: Rect,
    list: Rect,
    status: Rect,
    header: Rect,
    rows: Rect,
}
impl Layout {
    fn new(width: u32, height: u32, top_offset: i32) -> Self {
        let width = width.min(i32::MAX as u32) as i32;
        let height = height.min(i32::MAX as u32) as i32;
        let y0 = top_offset.clamp(0, height);
        let top_h = TOP_H.min((height - y0).max(0));
        let status_h = STATUS_H.min((height - y0 - top_h).max(0));
        let body_y = y0 + top_h;
        let body_h = (height - body_y - status_h).max(0);
        let side_w = SIDE_W.min(width);
        let sidebar = Rect::new(0, body_y, side_w as u32, body_h as u32);
        let list = Rect::new(
            side_w,
            body_y,
            (width - side_w).max(0) as u32,
            body_h as u32,
        );
        let header_h = HEADER_H.min(body_h);
        let header = Rect::new(list.x, list.y, list.w, header_h as u32);
        let rows = Rect::new(
            list.x,
            list.y + header_h,
            list.w,
            (body_h - header_h).max(0) as u32,
        );
        Self {
            width,
            height,
            top: Rect::new(0, y0, width as u32, top_h as u32),
            sidebar,
            list,
            status: Rect::new(0, height - status_h, width as u32, status_h as u32),
            header,
            rows,
        }
    }
    fn regions(&self) -> Vec<Rect> {
        let mut regions = Vec::with_capacity(4);
        if self.top.w > 0 && self.top.h > 0 {
            regions.push(self.top);
        }
        if self.sidebar.w > 0 && self.sidebar.h > 0 {
            regions.push(self.sidebar);
        }
        if self.list.w > 0 && self.list.h > 0 {
            regions.push(self.list);
        }
        if self.status.w > 0 && self.status.h > 0 {
            regions.push(self.status);
        }
        regions
    }
    fn back_rect(&self) -> Rect {
        Rect::new(12, self.top.y + 8, 28, 28)
    }
    fn forward_rect(&self) -> Rect {
        Rect::new(46, self.top.y + 8, 28, 28)
    }
    fn up_rect(&self) -> Rect {
        Rect::new(80, self.top.y + 8, 28, 28)
    }
    fn close_rect(&self) -> Rect {
        Rect::new((self.width - 40).max(0), self.top.y + 8, 28, 28)
    }
    fn path_rect(&self) -> Rect {
        let x = 118;
        let w = (self.width - x - 76).max(0);
        Rect::new(x, self.top.y + 8, w as u32, 28)
    }
    fn move_rect(&self) -> Option<Rect> {
        let w = self.width - 72 - 42;
        (w > 0).then(|| Rect::new(self.width - 72, self.top.y, 30, self.top.h.min(44)))
    }
    fn side_item_rect(&self, index: usize) -> Rect {
        Rect::new(
            self.sidebar.x + 8,
            self.sidebar.y + 8 + index as i32 * 32,
            self.sidebar.w.saturating_sub(16),
            28,
        )
    }
    fn name_x(&self) -> i32 {
        self.list.x + 38
    }
    fn name_w(&self) -> i32 {
        (self.list.w as i32 - 38 - SIZE_W - MOD_W - 8).max(0)
    }
    fn size_x(&self) -> i32 {
        self.list.x + (self.list.w as i32 - MOD_W - SIZE_W).max(0)
    }
    fn modified_x(&self) -> i32 {
        self.list.x + (self.list.w as i32 - MOD_W).max(0)
    }
    fn row_at(&self, x: f64, y: f64, scroll: i32, count: usize) -> Option<usize> {
        if !self.rows.contains(x, y) || x < self.rows.x as f64 {
            return None;
        }
        let local = (y as i32 - self.rows.y + scroll).max(0);
        let index = (local / ROW_H) as usize;
        (index < count && x >= self.rows.x as f64).then_some(index)
    }
}

fn menu_height(items: &[MenuEntry]) -> i32 {
    items
        .iter()
        .map(|item| MENU_ITEM_H + if item.separator { MENU_SEP_H } else { 0 })
        .sum::<i32>()
        + 8
}
fn menu_rects(menu: &Menu, layout: &Layout) -> (Rect, Option<Rect>) {
    let h = menu_height(&menu.items);
    let x = menu.x.clamp(0, (layout.width - MENU_W).max(0));
    let y = menu.y.clamp(0, (layout.height - h).max(0));
    let main = Rect::new(x, y, MENU_W as u32, h as u32);
    let sub = if menu.submenu_open {
        let sh = menu_height(&menu.submenu);
        let sx = if x + MENU_W + SUBMENU_W <= layout.width {
            x + MENU_W
        } else {
            (x - SUBMENU_W).max(0)
        };
        let sy = y.clamp(0, (layout.height - sh).max(0));
        Some(Rect::new(sx, sy, SUBMENU_W as u32, sh as u32))
    } else {
        None
    };
    (main, sub)
}
fn menu_hit(items: &[MenuEntry], rect: Rect, x: f64, y: f64) -> Option<usize> {
    if !rect.contains(x, y) {
        return None;
    }
    let mut yy = rect.y + 4;
    for (index, item) in items.iter().enumerate() {
        if (yy..yy + MENU_ITEM_H).contains(&(y as i32)) {
            return Some(index);
        }
        yy += MENU_ITEM_H + if item.separator { MENU_SEP_H } else { 0 };
    }
    None
}
fn dialog_rect(layout: &Layout, dialog: &Dialog) -> Rect {
    let w = 440.min(layout.width - 16).max(200);
    let wanted = match dialog.kind {
        DialogKind::Input { .. } => 168,
        DialogKind::Properties => 300,
    };
    let h = wanted.min(layout.height - 16).max(120);
    Rect::new(
        (layout.width - w) / 2,
        (layout.height - h) / 2,
        w as u32,
        h as u32,
    )
}
fn dialog_buttons(layout: &Layout, dialog: &Dialog) -> (Rect, Rect) {
    let r = dialog_rect(layout, dialog);
    let ok = Rect::new(
        r.x + r.w as i32 - 12 - 96,
        r.y + r.h as i32 - 12 - 28,
        96,
        28,
    );
    let cancel = Rect::new(ok.x - 8 - 96, ok.y, 96, 28);
    (cancel, ok)
}
fn menu_entries_background(paste: bool) -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::NewFolder,
            label: "New Folder...",
            enabled: true,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With",
            enabled: true,
            submenu: true,
            separator: false,
        },
        MenuEntry {
            id: MenuItemId::Paste,
            label: "Paste",
            enabled: paste,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties",
            enabled: true,
            submenu: false,
            separator: false,
        },
    ]
}
fn menu_entries_files() -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With",
            enabled: true,
            submenu: true,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::Cut,
            label: "Cut",
            enabled: true,
            submenu: false,
            separator: false,
        },
        MenuEntry {
            id: MenuItemId::Copy,
            label: "Copy",
            enabled: true,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::MoveTo,
            label: "Move To...",
            enabled: true,
            submenu: false,
            separator: false,
        },
        MenuEntry {
            id: MenuItemId::CopyTo,
            label: "Copy To...",
            enabled: true,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::Rename,
            label: "Rename...",
            enabled: true,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::Compress,
            label: "Compress...",
            enabled: true,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::Trash,
            label: "Move to Trash",
            enabled: true,
            submenu: false,
            separator: true,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties",
            enabled: true,
            submenu: false,
            separator: false,
        },
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipMode {
    Copy,
    Cut,
}
struct Clipboard {
    mode: ClipMode,
    paths: Vec<PathBuf>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DropTarget {
    Row(usize),
    Place(usize),
}
struct DragState {
    paths: Vec<PathBuf>,
    serial: u32,
    start: (f64, f64),
    active: bool,
    target: Option<DropTarget>,
    copy: bool,
    collapse: Option<usize>,
}
struct ExternalDrag {
    accepts: bool,
    target: Option<DropTarget>,
}
fn drop_target_at(
    layout: &Layout,
    places: &[Place],
    entries: &[Entry],
    scroll: i32,
    x: f64,
    y: f64,
) -> Option<DropTarget> {
    if let Some(place) = (0..places.len()).find(|index| layout.side_item_rect(*index).contains(x, y)) {
        return Some(DropTarget::Place(place));
    }
    if let Some(row) = layout.row_at(x, y, scroll, entries.len()) {
        let entry = &entries[row];
        if entry.is_dir && !entry.broken {
            return Some(DropTarget::Row(row));
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuItemId {
    NewFolder,
    OpenDefault,
    RunProgram,
    Paste,
    Cut,
    Copy,
    MoveTo,
    CopyTo,
    Rename,
    Compress,
    Trash,
    Properties,
}
#[derive(Clone, Copy)]
struct MenuEntry {
    id: MenuItemId,
    label: &'static str,
    enabled: bool,
    submenu: bool,
    separator: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuTarget {
    Background,
    Entries,
}
struct Menu {
    x: i32,
    y: i32,
    target: MenuTarget,
    paths: Vec<PathBuf>,
    dir: PathBuf,
    items: Vec<MenuEntry>,
    submenu: Vec<MenuEntry>,
    submenu_open: bool,
    hover: Option<usize>,
    submenu_hover: Option<usize>,
}

enum InputPurpose {
    NewFolder { dir: PathBuf },
    Rename { from: PathBuf },
    MoveTo { paths: Vec<PathBuf> },
    CopyTo { paths: Vec<PathBuf> },
    Compress { dir: PathBuf, names: Vec<OsString> },
}
enum DialogKind {
    Input {
        purpose: InputPurpose,
        action: &'static str,
    },
    Properties,
}
struct Dialog {
    kind: DialogKind,
    title: String,
    text: String,
    error: Option<String>,
    lines: Vec<String>,
}

#[derive(Clone, Copy)]
struct Fonts {
    small: Strike<'static>,
    body: Strike<'static>,
    title: Strike<'static>,
}

struct Files {
    layout: Layout,
    fonts: Fonts,
    places: Vec<Place>,
    current: Option<PathBuf>,
    current_display: String,
    entries: Vec<Entry>,
    sort: SortKey,
    descending: bool,
    show_hidden: bool,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    cursor: Option<usize>,
    scroll: i32,
    editing: bool,
    edit_text: String,
    error: Option<String>,
    notice: Option<String>,
    loading: bool,
    pending_id: u64,
    pending_action: Action,
    last_click: Option<(Instant, usize, f64, f64)>,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    sender: Sender<LoadResult>,
    receiver: Receiver<LoadResult>,
    wake_reader: UnixStream,
    wake_writer: UnixStream,
    trace: bool,
    clipboard: Option<Clipboard>,
    drag: Option<DragState>,
    external_drag: Option<ExternalDrag>,
    menu: Option<Menu>,
    dialog: Option<Dialog>,
    overlay_rect: Option<Rect>,
    task_id: u64,
    task_sender: Sender<fs::TaskResult>,
    task_receiver: Receiver<fs::TaskResult>,
    prop_id: u64,
    prop_sender: Sender<fs::PropertyResult>,
    prop_receiver: Receiver<fs::PropertyResult>,
}
impl Files {
    fn sync_overlay(&mut self, app: &mut App) {
        let rect = if let Some(menu) = &self.menu {
            let (main, sub) = menu_rects(menu, &self.layout);
            Some(sub.map_or(main, |sub| main.union(sub)))
        } else if let Some(dialog) = &self.dialog {
            Some(dialog_rect(&self.layout, dialog))
        } else {
            None
        };
        self.overlay_rect = rect;
        if rect.is_some() {
            if !app.set_overlay(rect) {
                self.menu = None;
                self.dialog = None;
                self.overlay_rect = None;
                app.set_overlay(None);
                return;
            }
            app.request_overlay_repaint();
        } else {
            app.set_overlay(None);
        }
    }
    fn close_popups(&mut self, app: &mut App) {
        if self.menu.is_some() || self.dialog.is_some() || self.overlay_rect.is_some() {
            self.menu = None;
            self.dialog = None;
            self.overlay_rect = None;
            app.set_overlay(None);
        }
    }
    fn spawn_task(&mut self, app: &mut App, task: fs::Task) {
        self.task_id = self.task_id.wrapping_add(1).max(1);
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.error = Some("Could not create worker wake channel".into());
            app.request_repaint(self.layout.status);
            return;
        };
        fs::spawn_task(self.task_sender.clone(), wake, self.task_id, task);
        self.notice = Some("Working...".into());
        self.error = None;
        app.request_repaint(self.layout.status);
    }
    fn open_paths_default(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        let mut failed = false;
        for path in paths {
            match Command::new("xdg-open").arg(&path).spawn() {
                Ok(_) => {}
                Err(error) => {
                    self.error = Some(format!("Cannot open {}: {error}", path.display()));
                    self.notice = None;
                    failed = true;
                }
            }
        }
        if !failed {
            self.error = None;
            self.notice = Some("Opened with default application".into());
        }
        app.request_repaint(self.layout.status);
    }
    fn open_run_program(&mut self, app: &mut App, path: PathBuf) {
        let mut command = Command::new(&path);
        if let Some(parent) = path.parent() {
            command.current_dir(parent);
        }
        match command.spawn() {
            Ok(_) => {
                self.notice = Some(format!("Started {}", path.display()));
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Cannot run {}: {error}", path.display())),
        }
        app.request_repaint(self.layout.status);
    }
    fn open_context_menu(&mut self, app: &mut App, x: f64, y: f64) {
        if self.dialog.is_some() {
            return;
        }
        let Some(dir) = self.current.clone() else {
            return;
        };
        if let Some(row) = self.layout.row_at(x, y, self.scroll, self.entries.len()) {
            if !self.selected.contains(&row) {
                self.select_single(row);
                self.selection_changed(app);
            }
            let indices: Vec<usize> = self
                .selected
                .iter()
                .copied()
                .filter(|index| *index < self.entries.len())
                .collect();
            if indices.is_empty() {
                return;
            }
            let paths: Vec<PathBuf> = indices
                .iter()
                .map(|i| self.entries[*i].path(&dir))
                .collect();
            let run_enabled = indices.len() == 1
                && self.entries[indices[0]].executable
                && !self.entries[indices[0]].is_dir
                && !self.entries[indices[0]].broken;
            let submenu = vec![
                MenuEntry {
                    id: MenuItemId::OpenDefault,
                    label: "Default Application",
                    enabled: true,
                    submenu: false,
                    separator: false,
                },
                MenuEntry {
                    id: MenuItemId::RunProgram,
                    label: "Run as Program",
                    enabled: run_enabled,
                    submenu: false,
                    separator: false,
                },
            ];
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Entries,
                paths,
                dir,
                items: menu_entries_files(),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
        } else if self.layout.rows.contains(x, y) {
            let paste = self.clipboard.as_ref().is_some_and(|c| !c.paths.is_empty());
            let submenu = vec![MenuEntry {
                id: MenuItemId::OpenDefault,
                label: "Default Application",
                enabled: true,
                submenu: false,
                separator: false,
            }];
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
    fn dialog_input(
        app: &mut App,
        title: &str,
        text: String,
        action: &'static str,
        purpose: InputPurpose,
    ) -> Dialog {
        let _ = app;
        Dialog {
            kind: DialogKind::Input { purpose, action },
            title: title.into(),
            text,
            error: None,
            lines: Vec::new(),
        }
    }
    fn activate_menu(&mut self, app: &mut App, id: MenuItemId) {
        let Some(menu) = self.menu.take() else { return };
        let paths = menu.paths.clone();
        let dir = menu.dir.clone();
        match id {
            MenuItemId::NewFolder => {
                self.dialog = Some(Self::dialog_input(
                    app,
                    "New Folder",
                    String::new(),
                    "Create",
                    InputPurpose::NewFolder { dir },
                ));
            }
            MenuItemId::OpenDefault => {
                self.open_paths_default(app, paths);
            }
            MenuItemId::RunProgram => {
                if let Some(path) = paths.first().cloned() {
                    self.open_run_program(app, path);
                }
            }
            MenuItemId::Paste => {
                if let Some(clip) = self.clipboard.as_ref() {
                    let task = fs::Task::Transfer {
                        paths: clip.paths.clone(),
                        dest: dir,
                        cut: clip.mode == ClipMode::Cut,
                    };
                    self.spawn_task(app, task);
                }
            }
            MenuItemId::Cut | MenuItemId::Copy => {
                let paths: Vec<PathBuf> = if menu.target == MenuTarget::Entries {
                    paths
                } else {
                    Vec::new()
                };
                self.clipboard = Some(Clipboard {
                    mode: if id == MenuItemId::Cut {
                        ClipMode::Cut
                    } else {
                        ClipMode::Copy
                    },
                    paths,
                });
                self.notice = Some("Selection placed in rfiles clipboard".into());
                self.error = None;
                app.request_repaint(self.layout.status);
                app.request_repaint(self.layout.list);
            }
            MenuItemId::MoveTo | MenuItemId::CopyTo => {
                let purpose = if id == MenuItemId::MoveTo {
                    InputPurpose::MoveTo { paths }
                } else {
                    InputPurpose::CopyTo { paths }
                };
                self.dialog = Some(Self::dialog_input(
                    app,
                    if id == MenuItemId::MoveTo {
                        "Move To"
                    } else {
                        "Copy To"
                    },
                    self.current_display.clone(),
                    if id == MenuItemId::MoveTo {
                        "Move Here"
                    } else {
                        "Copy Here"
                    },
                    purpose,
                ));
            }
            MenuItemId::Rename => {
                if let Some(from) = paths.first().cloned() {
                    let name = from
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.dialog = Some(Self::dialog_input(
                        app,
                        "Rename",
                        name,
                        "Rename",
                        InputPurpose::Rename { from },
                    ));
                }
            }
            MenuItemId::Compress => {
                let names: Vec<OsString> = if menu.target == MenuTarget::Entries {
                    if paths.len() == 1 {
                        paths[0]
                            .file_name()
                            .map(OsString::from)
                            .into_iter()
                            .collect()
                    } else {
                        paths
                            .iter()
                            .filter_map(|p| p.file_name().map(OsString::from))
                            .collect()
                    }
                } else {
                    dir.file_name().map(OsString::from).into_iter().collect()
                };
                let default = if names.len() == 1 {
                    format!("{}.tar.gz", names[0].to_string_lossy())
                } else {
                    "archive.tar.gz".into()
                };
                if names.is_empty() {
                    self.error = Some("Nothing to compress".into());
                    app.request_repaint(self.layout.status);
                } else {
                    self.dialog = Some(Self::dialog_input(
                        app,
                        "Compress (.tar.gz)",
                        default,
                        "Compress",
                        InputPurpose::Compress { dir, names },
                    ));
                }
            }
            MenuItemId::Trash => {
                if !paths.is_empty() {
                    self.spawn_task(app, fs::Task::Trash { paths });
                }
            }
            MenuItemId::Properties => {
                if menu.target == MenuTarget::Background || paths.len() == 1 {
                    let path = paths.first().cloned().unwrap_or(dir);
                    self.prop_id = self.prop_id.wrapping_add(1).max(1);
                    if let Ok(wake) = self.wake_writer.try_clone() {
                        fs::spawn_properties(self.prop_sender.clone(), wake, self.prop_id, path);
                        self.notice = Some("Reading properties...".into());
                        app.request_repaint(self.layout.status);
                    }
                } else {
                    let mut lines = vec![format!("Selected items: {}", paths.len())];
                    let mut total = 0u64;
                    for path in &paths {
                        if let Ok(meta) = std::fs::symlink_metadata(path) {
                            if meta.is_file() {
                                total = total.saturating_add(meta.len());
                            }
                        }
                    }
                    lines.push(format!("Total regular-file size: {total} bytes"));
                    for path in paths.iter().take(3) {
                        lines.push(
                            path.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        );
                    }
                    if paths.len() > 3 {
                        lines.push(format!("... and {} more", paths.len() - 3));
                    }
                    self.dialog = Some(Dialog {
                        kind: DialogKind::Properties,
                        title: "Properties".into(),
                        text: String::new(),
                        error: None,
                        lines,
                    });
                }
            }
        }
        self.sync_overlay(app);
    }
    fn submit_dialog(&mut self, app: &mut App) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let text = dialog.text.trim().to_string();
        let result = match &dialog.kind {
            DialogKind::Properties => {
                self.sync_overlay(app);
                return;
            }
            DialogKind::Input { purpose, .. } => match purpose {
                InputPurpose::NewFolder { dir } => {
                    if text.is_empty() || text == "." || text == ".." || text.contains('/') {
                        Err("Invalid folder name".to_string())
                    } else {
                        let task = fs::Task::NewFolder {
                            dir: dir.clone(),
                            name: text.clone(),
                        };
                        self.spawn_task(app, task);
                        Ok(())
                    }
                }
                InputPurpose::Rename { from } => {
                    if text.is_empty() || text == "." || text == ".." || text.contains('/') {
                        Err("Invalid file name".to_string())
                    } else if let (Some(parent), Some(old)) = (from.parent(), from.file_name()) {
                        if text == old.to_string_lossy() {
                            Ok(())
                        } else {
                            let task = fs::Task::Rename {
                                from: from.clone(),
                                to: parent.join(&text),
                            };
                            self.spawn_task(app, task);
                            Ok(())
                        }
                    } else {
                        Err("Invalid source path".to_string())
                    }
                }
                InputPurpose::MoveTo { paths } | InputPurpose::CopyTo { paths } => {
                    let home = std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("/"));
                    let raw = if text == "~" {
                        home.clone()
                    } else if let Some(rest) = text.strip_prefix("~/") {
                        home.join(rest)
                    } else {
                        PathBuf::from(&text)
                    };
                    let dest = if raw.is_absolute() {
                        raw
                    } else {
                        self.current.clone().unwrap_or(home).join(raw)
                    };
                    if !dest.is_dir() {
                        Err("Destination is not an existing directory".into())
                    } else {
                        let cut = matches!(
                            dialog.kind,
                            DialogKind::Input {
                                purpose: InputPurpose::MoveTo { .. },
                                ..
                            }
                        );
                        let task = fs::Task::Transfer {
                            paths: paths.clone(),
                            dest,
                            cut,
                        };
                        self.spawn_task(app, task);
                        Ok(())
                    }
                }
                InputPurpose::Compress { dir, names } => {
                    if text.is_empty() || text.contains('/') {
                        Err("Invalid archive name".into())
                    } else {
                        let archive = if Path::new(&text).is_absolute() {
                            PathBuf::from(&text)
                        } else {
                            dir.join(&text)
                        };
                        let task = fs::Task::Compress {
                            dir: dir.clone(),
                            names: names.clone(),
                            archive,
                        };
                        self.spawn_task(app, task);
                        Ok(())
                    }
                }
            },
        };
        match result {
            Ok(()) => {
                self.sync_overlay(app);
            }
            Err(message) => {
                dialog.error = Some(message);
                self.dialog = Some(dialog);
                self.sync_overlay(app);
            }
        }
    }
    fn request_load(&mut self, app: &mut App, path: PathBuf, action: Action) {
        self.pending_id = self.pending_id.wrapping_add(1).max(1);
        let id = self.pending_id;
        self.pending_action = action;
        self.loading = true;
        self.error = None;
        self.notice = None;
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.loading = false;
            self.error = Some("Could not create worker wake channel".into());
            app.request_repaint(self.layout.status);
            return;
        };
        fs::spawn_load(
            self.sender.clone(),
            wake,
            id,
            path,
            self.show_hidden,
            self.sort,
            self.descending,
        );
        app.request_repaint(self.layout.status);
    }
    fn refresh_path(&mut self, app: &mut App) {
        if let Some(path) = self.current.clone() {
            self.request_load(app, path, Action::Reload);
        }
    }
    fn navigate(&mut self, app: &mut App, path: PathBuf, action: Action) {
        self.editing = false;
        self.request_load(app, path, action);
    }
    fn go_back(&mut self, app: &mut App) {
        if let Some(path) = self.back.last().cloned() {
            self.navigate(app, path, Action::Back);
        }
    }
    fn go_forward(&mut self, app: &mut App) {
        if let Some(path) = self.forward.last().cloned() {
            self.navigate(app, path, Action::Forward);
        }
    }
    fn go_up(&mut self, app: &mut App) {
        if let Some(parent) = self
            .current
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
        {
            self.navigate(app, parent, Action::Normal);
        }
    }
    fn apply_result(&mut self, app: &mut App, result: LoadResult) {
        if result.id != self.pending_id {
            return;
        }
        self.loading = false;
        match result.result {
            Ok(data) => {
                self.close_popups(app);
                let old = self.current.take();
                match self.pending_action {
                    Action::Normal => {
                        if let Some(old) = old.as_ref() {
                            if old != &data.path {
                                self.back.push(old.clone());
                                self.forward.clear();
                            }
                        }
                    }
                    Action::Back => {
                        if self.back.last().is_some_and(|p| p == &data.path) {
                            self.back.pop();
                        }
                        if let Some(old) = old.filter(|p| p != &data.path) {
                            self.forward.push(old);
                        }
                    }
                    Action::Forward => {
                        if self.forward.last().is_some_and(|p| p == &data.path) {
                            self.forward.pop();
                        }
                        if let Some(old) = old.filter(|p| p != &data.path) {
                            self.back.push(old);
                        }
                    }
                    Action::Reload => {}
                }
                self.current_display = data.path.to_string_lossy().into_owned();
                self.current = Some(data.path.clone());
                self.entries = data.entries;
                self.selected.clear();
                self.anchor = None;
                self.cursor = None;
                self.scroll = 0;
                self.editing = false;
                self.last_click = None;
                if self.trace {
                    eprintln!(
                        "rfiles load path={} entries={} scan_us={}",
                        data.path.display(),
                        self.entries.len(),
                        data.elapsed_us
                    );
                }
                app.request_layout();
            }
            Err((path, error)) => {
                self.error = Some(format!("{}: {}", path.display(), error));
                app.request_repaint(self.layout.status);
                app.request_repaint(self.layout.top);
            }
        }
    }
    fn clamp_scroll(&mut self) {
        let content = self.entries.len().saturating_mul(ROW_H as usize);
        let max = (content as i32 - self.layout.rows.h as i32).max(0);
        self.scroll = self.scroll.clamp(0, max);
    }
    fn scroll_by(&mut self, delta: i32, app: &mut App) {
        let before = self.scroll;
        self.scroll = self.scroll.saturating_add(delta);
        self.clamp_scroll();
        if self.scroll != before {
            self.last_click = None;
            app.request_repaint(self.layout.list);
        }
    }
    fn ensure_visible(&mut self, index: usize) {
        let top = index as i32 * ROW_H;
        let bottom = top + ROW_H;
        let view_top = self.scroll;
        let view_bottom = view_top + self.layout.rows.h as i32;
        if top < view_top {
            self.scroll = top;
        } else if bottom > view_bottom {
            self.scroll = bottom - self.layout.rows.h as i32;
        }
        self.clamp_scroll();
    }
    fn selection_changed(&self, app: &mut App) {
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    fn select_single(&mut self, index: usize) {
        self.selected.clear();
        self.selected.insert(index);
        self.anchor = Some(index);
        self.cursor = Some(index);
    }
    fn select_range(&mut self, index: usize) {
        let anchor = self.anchor.unwrap_or(index);
        self.selected.clear();
        let (low, high) = if anchor <= index {
            (anchor, index)
        } else {
            (index, anchor)
        };
        for i in low..=high {
            self.selected.insert(i);
        }
        self.cursor = Some(index);
    }
    fn toggle(&mut self, index: usize) {
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
        self.anchor = Some(index);
        self.cursor = Some(index);
    }
    fn open_entry(&mut self, app: &mut App, index: usize) {
        let Some(dir) = self.current.clone() else {
            return;
        };
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let path = entry.path(&dir);
        if entry.is_dir && !entry.broken {
            self.navigate(app, path, Action::Normal);
        } else if entry.broken {
            self.error = Some(format!("{}: broken symbolic link", entry.display()));
            app.request_repaint(self.layout.status);
        } else {
            match Command::new("xdg-open").arg(&path).spawn() {
                Ok(_) => {
                    self.error = None;
                    self.notice = Some(format!("Opened {}", entry.display()));
                }
                Err(error) => {
                    self.error = Some(format!("Cannot open {}: {error}", entry.display()));
                    self.notice = None;
                }
            }
            app.request_repaint(self.layout.status);
        }
    }
    fn sort_by(&mut self, app: &mut App, key: SortKey) {
        if self.sort == key {
            self.descending = !self.descending;
        } else {
            self.sort = key;
            self.descending = false;
        }
        fs::sort_entries(&mut self.entries, self.sort, self.descending);
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.clamp_scroll();
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
        if self.trace {
            eprintln!(
                "rfiles sort key={} descending={}",
                match key {
                    SortKey::Name => "name",
                    SortKey::Size => "size",
                    SortKey::Modified => "modified",
                },
                self.descending
            );
        }
    }
    fn begin_edit(&mut self, app: &mut App) {
        self.last_click = None;
        self.editing = true;
        self.edit_text = self.current_display.clone();
        app.request_repaint(self.layout.top);
    }
    fn submit_edit(&mut self, app: &mut App) {
        let input = self.edit_text.trim().to_string();
        if input.is_empty() {
            self.editing = false;
            app.request_repaint(self.layout.top);
            return;
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let raw = if input == "~" {
            home.clone()
        } else if let Some(rest) = input.strip_prefix("~/") {
            home.join(rest)
        } else {
            PathBuf::from(input)
        };
        let path = if raw.is_absolute() {
            raw
        } else {
            self.current.as_ref().unwrap_or(&home).join(raw)
        };
        self.editing = false;
        self.navigate(app, path, Action::Normal);
    }
    fn move_cursor(&mut self, index: i32, extend: bool, app: &mut App) {
        if self.entries.is_empty() {
            return;
        }
        let index = index.max(0).min(self.entries.len() as i32 - 1) as usize;
        if extend {
            if self.anchor.is_none() {
                self.anchor = self.cursor.or(Some(index));
            }
            self.select_range(index);
        } else {
            self.select_single(index);
        }
        self.ensure_visible(index);
        self.selection_changed(app);
    }
    fn drop_target_now(&self, x: f64, y: f64) -> Option<DropTarget> {
        drop_target_at(
            &self.layout,
            &self.places,
            &self.entries,
            self.scroll,
            x,
            y,
        )
    }
    fn drop_target_path(&self, target: DropTarget) -> Option<PathBuf> {
        match target {
            DropTarget::Row(index) => {
                let dir = self.current.as_ref()?;
                let entry = self.entries.get(index)?;
                (entry.is_dir && !entry.broken).then(|| entry.path(dir))
            }
            DropTarget::Place(index) => self.places.get(index).map(|place| place.path.clone()),
        }
    }
    fn target_name(&self, target: DropTarget) -> Option<&str> {
        match target {
            DropTarget::Row(index) => self.entries.get(index).map(Entry::display),
            DropTarget::Place(index) => self.places.get(index).map(|place| place.label),
        }
    }
    fn drop_highlight(&self) -> Option<DropTarget> {
        if let Some(drag) = &self.drag {
            if drag.active {
                return drag.target;
            }
        }
        if let Some(external) = &self.external_drag {
            if external.accepts {
                return external.target;
            }
        }
        None
    }
    fn drag_hint(&self) -> Option<String> {
        if let Some(drag) = &self.drag {
            if drag.active {
                let count = drag.paths.len();
                let verb = if drag.copy { "Copy" } else { "Move" };
                let items = if count == 1 { "item" } else { "items" };
                if let Some(name) = drag.target.and_then(|target| self.target_name(target)) {
                    return Some(format!("{verb} {count} {items} to {name}"));
                }
                return Some(format!("{verb} {count} {items} — drop on a folder"));
            }
        }
        if let Some(external) = &self.external_drag {
            if external.accepts {
                if let Some(name) = external.target.and_then(|target| self.target_name(target)) {
                    return Some(format!("Drop to copy into {name}"));
                }
                return Some("Drop files to copy here".into());
            }
        }
        None
    }
    fn request_drag_repaint(&self, app: &mut App) {
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.sidebar);
        app.request_repaint(self.layout.status);
    }
    fn complete_drop(&mut self, app: &mut App, paths: Vec<PathBuf>, dest: PathBuf, cut: bool) {
        let canonical_dest = std::fs::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
        let filtered: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| {
                path.parent()
                    .and_then(|parent| std::fs::canonicalize(parent).ok())
                    .as_deref()
                    != Some(canonical_dest.as_path())
            })
            .collect();
        if filtered.is_empty() {
            self.notice = Some("Already in that folder".into());
            self.error = None;
            app.request_repaint(self.layout.status);
            return;
        }
        self.spawn_task(
            app,
            fs::Task::Transfer {
                paths: filtered,
                dest,
                cut,
            },
        );
    }
    fn handle_pointer_up(&mut self, app: &mut App, x: f64, y: f64, ctrl: bool) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if drag.active {
            drag.copy = ctrl;
            if let Some(target) = self.drop_target_now(x, y) {
                if let Some(dest) = self.drop_target_path(target) {
                    self.complete_drop(app, drag.paths, dest, !drag.copy);
                }
            }
        } else if let Some(row) = drag.collapse {
            self.select_single(row);
            self.selection_changed(app);
        }
        self.request_drag_repaint(app);
    }
    fn handle_pointer_leave(&mut self, app: &mut App) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if drag.active {
            let data = fs::uri_list(&drag.paths);
            if data.is_empty() {
                self.error = Some("Cannot export selection".into());
                self.notice = None;
            } else {
                let label = if drag.paths.len() == 1 {
                    drag.paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    format!("{} items", drag.paths.len())
                };
                let payload = vec![("text/uri-list".to_string(), data)];
                if app.start_drag(drag.serial, payload, &label) {
                    self.error = None;
                } else {
                    self.error = Some("Drag and drop unavailable".into());
                    self.notice = None;
                }
            }
        } else if let Some(row) = drag.collapse {
            self.select_single(row);
            self.selection_changed(app);
        }
        self.request_drag_repaint(app);
    }
    fn handle_drag_enter(&mut self, app: &mut App, x: f64, y: f64, accepts: bool) {
        if self.dialog.is_some() || self.menu.is_some() {
            self.external_drag = Some(ExternalDrag {
                accepts: false,
                target: None,
            });
            self.request_drag_repaint(app);
            return;
        }
        let target = if accepts {
            self.drop_target_now(x, y)
        } else {
            None
        };
        let changed = self
            .external_drag
            .as_ref()
            .is_none_or(|current| current.accepts != accepts || current.target != target);
        self.external_drag = Some(ExternalDrag { accepts, target });
        if changed {
            self.request_drag_repaint(app);
        }
    }
    fn handle_drag_move(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(accepts) = self.external_drag.as_ref().map(|drag| drag.accepts) else {
            return;
        };
        let target = if accepts && self.dialog.is_none() && self.menu.is_none() {
            self.drop_target_now(x, y)
        } else {
            None
        };
        let mut changed = false;
        if let Some(external) = self.external_drag.as_mut() {
            if external.target != target {
                external.target = target;
                changed = true;
            }
        }
        if changed {
            self.request_drag_repaint(app);
        }
    }
    fn handle_drag_leave(&mut self, app: &mut App) {
        if self.external_drag.take().is_some() {
            self.request_drag_repaint(app);
        }
    }
    fn handle_drop_data(&mut self, app: &mut App, x: f64, y: f64, text: &str) {
        self.external_drag = None;
        if self.dialog.is_some() || self.menu.is_some() {
            self.notice = Some("Drop ignored while a dialog is open".into());
            self.error = None;
            self.request_drag_repaint(app);
            return;
        }
        let paths = fs::parse_uri_list(text.as_bytes());
        if paths.is_empty() {
            self.error = Some("Unsupported drop data".into());
            self.notice = None;
            self.request_drag_repaint(app);
            return;
        }
        let target = self.drop_target_now(x, y);
        let dest = if let Some(target) = target {
            self.drop_target_path(target)
        } else if self.layout.list.contains(x, y) {
            self.current.clone()
        } else {
            None
        };
        if let Some(dest) = dest {
            self.complete_drop(app, paths, dest, false);
        } else {
            self.notice = Some("Drop cancelled".into());
            self.error = None;
            app.request_repaint(self.layout.status);
        }
        self.request_drag_repaint(app);
    }
    fn handle_right_click(&mut self, app: &mut App, x: f64, y: f64) {
        if self.dialog.is_some() {
            return;
        }
        self.menu = None;
        self.open_context_menu(app, x, y);
    }
    fn handle_pointer_move(&mut self, app: &mut App, x: f64, y: f64, ctrl: bool) {
        if self.drag.is_some() {
            let target = self.drop_target_now(x, y);
            let mut changed = false;
            if let Some(drag) = self.drag.as_mut() {
                let old_target = drag.target;
                let old_copy = drag.copy;
                let was_active = drag.active;
                drag.copy = ctrl;
                if !drag.active {
                    let dx = x - drag.start.0;
                    let dy = y - drag.start.1;
                    if dx * dx + dy * dy >= 36.0 {
                        drag.active = true;
                    }
                }
                if drag.active {
                    drag.target = target;
                }
                changed =
                    drag.active != was_active || drag.target != old_target || drag.copy != old_copy;
                if !drag.active {
                    drag.target = None;
                }
            }
            if changed {
                self.request_drag_repaint(app);
            }
            return;
        }
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let layout = self.layout;
        let (main, sub) = menu_rects(menu, &layout);
        let new_main = menu_hit(&menu.items, main, x, y);
        let new_sub = if let Some(sub) = sub {
            menu_hit(&menu.submenu, sub, x, y)
        } else {
            None
        };
        if menu.hover != new_main || menu.submenu_hover != new_sub {
            menu.hover = new_main;
            menu.submenu_hover = new_sub;
            app.request_overlay_repaint();
        }
    }
    fn handle_menu_click(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(menu) = self.menu.as_ref() else {
            return;
        };
        let (main, sub) = menu_rects(menu, &self.layout);
        let mut activate: Option<MenuItemId> = None;
        if let Some(sub) = sub {
            if let Some(index) = menu_hit(&menu.submenu, sub, x, y) {
                let entry = menu.submenu[index];
                if entry.enabled {
                    activate = Some(entry.id);
                }
            }
        }
        if activate.is_none() {
            if let Some(index) = menu_hit(&menu.items, main, x, y) {
                let entry = menu.items[index];
                if entry.submenu {
                    if let Some(menu) = self.menu.as_mut() {
                        menu.submenu_open = true;
                        menu.hover = Some(index);
                        menu.submenu_hover = None;
                    }
                    self.sync_overlay(app);
                    return;
                }
                if entry.enabled {
                    activate = Some(entry.id);
                }
            }
        }
        if let Some(id) = activate {
            self.activate_menu(app, id);
            if self.menu.is_none() && self.dialog.is_none() {
                self.overlay_rect = None;
                app.set_overlay(None);
            }
        } else if !main.contains(x, y) && sub.is_none_or(|r| !r.contains(x, y)) {
            self.menu = None;
            self.overlay_rect = None;
            app.set_overlay(None);
        } else if self.menu.as_ref().is_some_and(|m| !m.submenu_open) {
            // Clicking a disabled item keeps the menu open without action.
            self.sync_overlay(app);
        }
    }
    fn handle_dialog_click(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(dialog) = self.dialog.as_ref() else {
            return;
        };
        let rect = dialog_rect(&self.layout, dialog);
        let (cancel, ok) = dialog_buttons(&self.layout, dialog);
        let is_properties = matches!(dialog.kind, DialogKind::Properties);
        if ok.contains(x, y) {
            if is_properties {
                self.dialog = None;
                self.sync_overlay(app);
            } else {
                self.submit_dialog(app);
            }
        } else if cancel.contains(x, y) || (is_properties && !rect.contains(x, y)) {
            self.dialog = None;
            self.sync_overlay(app);
        }
    }
    fn handle_menu_key(&mut self, app: &mut App, code: u32) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let in_sub = menu.submenu_open;
        let items = if in_sub { &menu.submenu } else { &menu.items };
        let hover = if in_sub {
            menu.submenu_hover
        } else {
            menu.hover
        };
        match code {
            1 => {
                if in_sub {
                    menu.submenu_open = false;
                    menu.submenu_hover = None;
                } else {
                    self.menu = None;
                    self.overlay_rect = None;
                    app.set_overlay(None);
                    return;
                }
            }
            103 => {
                let current = hover.unwrap_or(0) as i32;
                let len = items.len() as i32;
                for step in 1..=len {
                    let idx = (current - step).rem_euclid(len) as usize;
                    if items[idx].enabled {
                        if in_sub {
                            menu.submenu_hover = Some(idx);
                        } else {
                            menu.hover = Some(idx);
                        }
                        break;
                    }
                }
            }
            108 => {
                let current = hover.map_or(-1, |v| v as i32);
                let len = items.len() as i32;
                for step in 1..=len {
                    let idx = (current + step).rem_euclid(len) as usize;
                    if items[idx].enabled {
                        if in_sub {
                            menu.submenu_hover = Some(idx);
                        } else {
                            menu.hover = Some(idx);
                        }
                        break;
                    }
                }
            }
            102 | 107 => {
                let range: Vec<usize> = if code == 102 {
                    (0..items.len()).collect()
                } else {
                    (0..items.len()).rev().collect()
                };
                for idx in range {
                    if items[idx].enabled {
                        if in_sub {
                            menu.submenu_hover = Some(idx);
                        } else {
                            menu.hover = Some(idx);
                        }
                        break;
                    }
                }
            }
            105 | 28 | 96 => {
                let entry = if in_sub {
                    menu.submenu_hover
                } else {
                    menu.hover
                }
                .map(|i| items[i]);
                match entry {
                    Some(entry) if entry.submenu && !in_sub => {
                        menu.submenu_open = true;
                        menu.submenu_hover = Some(0);
                    }
                    Some(entry) if entry.enabled => {
                        let id = entry.id;
                        self.activate_menu(app, id);
                        if self.menu.is_none() && self.dialog.is_none() {
                            self.overlay_rect = None;
                            app.set_overlay(None);
                        }
                        return;
                    }
                    _ => {}
                }
            }
            106 if !in_sub => {
                let is_sub = hover
                    .and_then(|i| menu.items.get(i))
                    .is_some_and(|e| e.submenu);
                if is_sub {
                    menu.submenu_open = true;
                    menu.submenu_hover = Some(0);
                }
            }
            _ => {}
        }
        self.sync_overlay(app);
    }
    fn handle_dialog_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        let Some(dialog) = self.dialog.as_ref() else {
            return;
        };
        if matches!(dialog.kind, DialogKind::Properties) {
            if code == 1 || code == 28 || code == 96 {
                self.dialog = None;
                self.sync_overlay(app);
            }
            return;
        }
        match code {
            1 => {
                self.dialog = None;
                self.sync_overlay(app);
            }
            28 | 96 => self.submit_dialog(app),
            14 => {
                if let Some(dialog) = self.dialog.as_mut() {
                    dialog.text.pop();
                }
                self.sync_overlay(app);
            }
            22 if ctrl => {
                if let Some(dialog) = self.dialog.as_mut() {
                    dialog.text.clear();
                }
                self.sync_overlay(app);
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = evdev_char(code, shift) {
                    if let Some(dialog) = self.dialog.as_mut() {
                        dialog.text.push(ch);
                    }
                    self.sync_overlay(app);
                }
            }
            _ => {}
        }
    }
    fn handle_click(
        &mut self,
        app: &mut App,
        serial: u32,
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
    ) {
        self.drag = None;
        if self.dialog.is_some() {
            self.handle_dialog_click(app, x, y);
            return;
        }
        if self.menu.is_some() {
            self.handle_menu_click(app, x, y);
            return;
        }
        if self.layout.close_rect().contains(x, y) {
            app.close();
            return;
        }
        if self.layout.path_rect().contains(x, y) {
            self.begin_edit(app);
            return;
        }
        if self.layout.back_rect().contains(x, y) {
            self.go_back(app);
            return;
        }
        if self.layout.forward_rect().contains(x, y) {
            self.go_forward(app);
            return;
        }
        if self.layout.up_rect().contains(x, y) {
            self.go_up(app);
            return;
        }
        if let Some(row) = self.layout.row_at(x, y, self.scroll, self.entries.len()) {
            let now = Instant::now();
            let double = !ctrl
                && !shift
                && self.last_click.is_some_and(|(then, last, lx, ly)| {
                    last == row
                        && now.duration_since(then) < Duration::from_millis(350)
                        && (x - lx).abs() <= 6.0
                        && (y - ly).abs() <= 6.0
                });
            self.last_click = if double { None } else { Some((now, row, x, y)) };
            let mut collapse = None;
            if double {
                self.select_single(row);
                self.selection_changed(app);
                self.open_entry(app, row);
            } else if ctrl {
                self.toggle(row);
                self.selection_changed(app);
            } else if shift {
                self.select_range(row);
                self.ensure_visible(row);
                self.selection_changed(app);
            } else if self.selected.contains(&row) {
                collapse = Some(row);
            } else {
                self.select_single(row);
                self.selection_changed(app);
            }
            if !double {
                let paths: Vec<PathBuf> = self
                    .selected
                    .iter()
                    .filter_map(|index| {
                        let entry = self.entries.get(*index)?;
                        let dir = self.current.as_ref()?;
                        Some(entry.path(dir))
                    })
                    .collect();
                if !paths.is_empty() {
                    self.drag = Some(DragState {
                        paths,
                        serial,
                        start: (x, y),
                        active: false,
                        target: None,
                        copy: ctrl,
                        collapse,
                    });
                }
            }
            return;
        }
        if self.layout.header.contains(x, y) {
            let key = if x >= self.layout.modified_x() as f64 {
                SortKey::Modified
            } else if x >= self.layout.size_x() as f64 {
                SortKey::Size
            } else {
                SortKey::Name
            };
            self.sort_by(app, key);
            return;
        }
        if self.layout.sidebar.contains(x, y) {
            if let Some(index) = self
                .places
                .iter()
                .enumerate()
                .find(|(i, _)| self.layout.side_item_rect(*i).contains(x, y))
                .map(|(i, _)| i)
            {
                let path = self.places[index].path.clone();
                self.navigate(app, path, Action::Normal);
            }
            return;
        }
        if self.layout.list.contains(x, y) && !self.selected.is_empty() {
            self.selected.clear();
            self.anchor = None;
            self.cursor = None;
            self.selection_changed(app);
        }
    }
    fn handle_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        if self.dialog.is_some() {
            self.handle_dialog_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.menu.is_some() {
            self.handle_menu_key(app, code);
            return;
        }
        if self.editing {
            self.handle_edit_key(app, code, ctrl, shift, alt);
            return;
        }
        if ctrl && code == 38 {
            self.begin_edit(app); // Ctrl+L
            return;
        }
        if ctrl && code == 35 {
            self.show_hidden = !self.show_hidden; // Ctrl+H
            self.refresh_path(app);
            return;
        }
        if ctrl && code == 30 {
            self.selected.clear(); // Ctrl+A
            for i in 0..self.entries.len() {
                self.selected.insert(i);
            }
            self.cursor = (!self.entries.is_empty()).then_some(0);
            self.anchor = self.cursor;
            self.selection_changed(app);
            return;
        }
        if (code == 68 && shift) || code == 139 {
            let x = self.layout.rows.x as f64 + 24.0;
            let y = if let Some(index) = self.cursor {
                self.layout.rows.y as f64 + index as f64 * ROW_H as f64 - self.scroll as f64 + 10.0
            } else {
                self.layout.rows.y as f64 + 120.0
            };
            self.open_context_menu(app, x, y);
            return;
        }
        if ctrl || alt {
            return;
        }
        let page = (self.layout.rows.h as usize / ROW_H as usize).max(1) as i32;
        let current = self.cursor.unwrap_or(0) as i32;
        let last = self.entries.len().saturating_sub(1) as i32;
        match code {
            1 => {
                if !self.selected.is_empty() {
                    self.selected.clear();
                    self.anchor = None;
                    self.cursor = None;
                    self.selection_changed(app);
                }
            }
            28 | 96 => {
                if let Some(index) = self.cursor.or_else(|| self.selected.iter().next().copied()) {
                    self.open_entry(app, index);
                }
            }
            63 => self.refresh_path(app), // F5
            103 => self.move_cursor(current.saturating_sub(1), shift, app),
            108 => self.move_cursor(current.saturating_add(1), shift, app),
            104 => self.move_cursor(current.saturating_sub(page), shift, app),
            109 => self.move_cursor(current.saturating_add(page), shift, app),
            102 => self.move_cursor(0, shift, app),
            107 => self.move_cursor(last, shift, app),
            57 => {
                if let Some(index) = self.cursor {
                    self.toggle(index);
                    self.selection_changed(app);
                }
            }
            _ => {}
        }
    }
    fn handle_edit_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        match code {
            1 => {
                self.editing = false;
            }
            28 | 96 => {
                self.submit_edit(app);
                return;
            }
            14 => {
                self.edit_text.pop();
            }
            22 if ctrl => self.edit_text.clear(), // Ctrl+U
            _ if !ctrl && !alt => {
                if let Some(ch) = evdev_char(code, shift) {
                    self.edit_text.push(ch);
                }
            }
            _ => {}
        }
        app.request_repaint(self.layout.top);
    }
    fn handle_scroll(&mut self, app: &mut App, x: f64, y: f64, dy: f64) {
        if self.menu.is_some() || self.dialog.is_some() {
            return;
        }
        if self.layout.list.contains(x, y) {
            let delta = (dy * 24.0).round() as i32;
            self.scroll_by(delta, app);
        }
    }
    fn handle_resize(&mut self, app: &mut App, width: u32, height: u32) {
        self.close_popups(app);
        self.layout = Layout::new(width, height, app.content_top());
        self.last_click = None;
        app.set_borderless_move_zone(self.layout.move_rect());
        if !app.set_paint_regions(&self.layout.regions()) {
            app.request_layout();
        }
        self.clamp_scroll();
        app.request_layout();
    }
}

fn evdev_char(code: u32, shift: bool) -> Option<char> {
    let (plain, shifted) = match code {
        2 => ('1', '!'),
        3 => ('2', '@'),
        4 => ('3', '#'),
        5 => ('4', '$'),
        6 => ('5', '%'),
        7 => ('6', '^'),
        8 => ('7', '&'),
        9 => ('8', '*'),
        10 => ('9', '('),
        11 => ('0', ')'),
        12 => ('-', '_'),
        13 => ('=', '+'),
        16 => ('q', 'Q'),
        17 => ('w', 'W'),
        18 => ('e', 'E'),
        19 => ('r', 'R'),
        20 => ('t', 'T'),
        21 => ('y', 'Y'),
        22 => ('u', 'U'),
        23 => ('i', 'I'),
        24 => ('o', 'O'),
        25 => ('p', 'P'),
        26 => ('[', '{'),
        27 => (']', '}'),
        30 => ('a', 'A'),
        31 => ('s', 'S'),
        32 => ('d', 'D'),
        33 => ('f', 'F'),
        34 => ('g', 'G'),
        35 => ('h', 'H'),
        36 => ('j', 'J'),
        37 => ('k', 'K'),
        38 => ('l', 'L'),
        39 => (';', ':'),
        40 => ('\'', '"'),
        41 => ('`', '~'),
        43 => ('\\', '|'),
        44 => ('z', 'Z'),
        45 => ('x', 'X'),
        46 => ('c', 'C'),
        47 => ('v', 'V'),
        48 => ('b', 'B'),
        49 => ('n', 'N'),
        50 => ('m', 'M'),
        51 => (',', '<'),
        52 => ('.', '>'),
        53 => ('/', '?'),
        57 => (' ', ' '),
        _ => return None,
    };
    Some(if shift { shifted } else { plain })
}

struct Painter<'a, 'b> {
    canvas: &'a mut Canvas<'b>,
    region: Rect,
    scale: u32,
}
impl Painter<'_, '_> {
    fn sx(&self, x: i32) -> i32 {
        x.saturating_sub(self.region.x)
            .saturating_mul(self.scale as i32)
    }
    fn sy(&self, y: i32) -> i32 {
        y.saturating_sub(self.region.y)
            .saturating_mul(self.scale as i32)
    }
    fn intersects(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        let intersection = Rect::new(x, y, w as u32, h as u32).intersect(self.region);
        intersection.w > 0 && intersection.h > 0
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas.fill(
            Rect::new(self.sx(x), self.sy(y), w as u32 * s, h as u32 * s),
            color,
        );
    }
    fn rounded(&mut self, x: i32, y: i32, w: i32, h: i32, radius: u32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas.rounded_rect(
            Rect::new(self.sx(x), self.sy(y), w as u32 * s, h as u32 * s),
            radius * s,
            color,
        );
    }
    fn circle(&mut self, x: i32, y: i32, d: i32, color: Color) {
        if d <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas
            .circle(self.sx(x), self.sy(y), d as u32 * s, color);
    }
    fn border_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, color: Color) {
        self.fill(x, y, w, t, color);
        self.fill(x, y + h - t, w, t, color);
        self.fill(x, y, t, h, color);
        self.fill(x + w - t, y, t, h, color);
    }
    fn text(&mut self, font: &Strike<'_>, x: i32, baseline: i32, text: &str, color: Color) {
        if text.is_empty() {
            return;
        }
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas
            .draw_text(&strike_copy(font), text, sx, sy, color);
    }
    fn text_width(&self, font: &Strike<'_>, text: &str) -> i32 {
        font.measure(text).0.div_ceil(self.scale) as i32
    }
    fn fit<'t>(&self, font: &Strike<'_>, text: &'t str, max_w: i32) -> (&'t str, bool) {
        if max_w <= 0 {
            return ("", text.chars().count() > 0);
        }
        if self.text_width(font, text) <= max_w {
            return (text, false);
        }
        let dots = self.text_width(font, "...").min(max_w);
        let budget = (max_w - dots).max(0);
        let mut end = 0;
        for (idx, ch) in text.char_indices() {
            let next = idx + ch.len_utf8();
            if self.text_width(font, &text[..next]) > budget {
                break;
            }
            end = next;
        }
        let prefix = &text[..end];
        (prefix, true)
    }
    fn text_fit(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
    ) {
        let (prefix, cut) = self.fit(font, text, max_w);
        self.text(font, x, baseline, prefix, color);
        if cut {
            let w = self.text_width(font, prefix);
            self.text(font, x + w, baseline, "...", color);
        }
    }
    fn text_fit_right(
        &mut self,
        font: &Strike<'_>,
        right: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
    ) {
        let (prefix, cut) = self.fit(font, text, max_w);
        let w = self.text_width(font, prefix);
        if cut {
            self.text(font, right - max_w, baseline, prefix, color);
            self.text(font, right - max_w + w, baseline, "...", color);
        } else {
            self.text(font, right - w, baseline, text, color);
        }
    }
}

// `Strike` borrows immutable bytes but its lifetime parameter is tied to the
// static slice at the call site. Keeping this tiny helper avoids changing the
// renderer API just for a local borrow inside the painter.
fn strike_copy<'a>(font: &Strike<'a>) -> Strike<'a> {
    *font
}

fn draw_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, entry: &Entry) {
    if entry.is_dir {
        p.rounded(x + 1, y + 2, 8, 5, 2, FOLDER_TAB);
        p.rounded(x, y + 4, 16, 10, 2, FOLDER);
    } else {
        p.rounded(x + 2, y + 1, 12, 15, 2, PAPER_EDGE);
        p.rounded(x + 3, y + 2, 10, 12, 1, PAPER);
        p.fill(x + 5, y + 6, 6, 1, PAPER_EDGE);
        p.fill(x + 5, y + 9, 6, 1, PAPER_EDGE);
    }
    if entry.is_symlink {
        p.circle(
            x + 10,
            y + 10,
            8,
            if entry.broken {
                Color::rgb(210, 86, 86)
            } else {
                ACCENT
            },
        );
        p.fill(x + 12, y + 12, 3, 3, Color::rgb(255, 255, 255));
    }
}

fn draw_side_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, label: &str) {
    match label {
        "Home" => {
            p.rounded(x + 1, y + 5, 14, 10, 2, ACCENT);
            p.fill(x + 5, y + 9, 4, 6, Color::rgb(255, 255, 255));
            p.fill(x + 3, y + 3, 10, 4, Color::rgb(100, 164, 238));
        }
        "Filesystem" => {
            p.rounded(x + 1, y + 3, 14, 11, 2, Color::rgb(133, 145, 163));
            p.fill(x + 3, y + 7, 10, 1, Color::rgb(226, 231, 238));
            p.circle(x + 11, y + 11, 2, ACCENT);
        }
        _ => {
            p.rounded(x + 1, y + 2, 8, 5, 2, FOLDER_TAB);
            p.rounded(x, y + 4, 16, 10, 2, FOLDER);
        }
    }
}

fn draw_chevron(p: &mut Painter<'_, '_>, cx: i32, cy: i32, up: bool, color: Color) {
    for i in 0..4 {
        let h = if up { i } else { 3 - i };
        p.fill(cx - 4 + i, cy - 2 + h, 1, 1, color);
        p.fill(cx + 3 - i, cy - 2 + h, 1, 1, color);
    }
}

fn paint_files(state: &mut Files, canvas: &mut Canvas<'_>, region: Rect, scale: u32) {
    let l = state.layout;
    let fonts = state.fonts;
    let mut p = Painter {
        canvas,
        region,
        scale,
    };
    if state.overlay_rect == Some(region) && (state.menu.is_some() || state.dialog.is_some()) {
        paint_overlay(state, &mut p, &fonts);
        return;
    }
    let touch = |x: i32, y: i32, w: i32, h: i32| {
        w > 0
            && h > 0
            && region.intersect(Rect::new(x, y, w as u32, h as u32)).w > 0
            && region.intersect(Rect::new(x, y, w as u32, h as u32)).h > 0
    };
    // Region backgrounds.
    if touch(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32) {
        p.fill(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32, TOP_BG);
        p.fill(0, l.top.y + l.top.h as i32 - 1, l.width, 1, BORDER);
    }
    if touch(
        l.sidebar.x,
        l.sidebar.y,
        l.sidebar.w as i32,
        l.sidebar.h as i32,
    ) {
        p.fill(
            l.sidebar.x,
            l.sidebar.y,
            l.sidebar.w as i32,
            l.sidebar.h as i32,
            SIDE_BG,
        );
        p.fill(
            l.sidebar.x + l.sidebar.w as i32 - 1,
            l.sidebar.y,
            1,
            l.sidebar.h as i32,
            BORDER,
        );
    }
    if touch(l.list.x, l.list.y, l.list.w as i32, l.list.h as i32) {
        p.fill(
            l.list.x,
            l.list.y,
            l.list.w as i32,
            l.list.h as i32,
            LIST_BG,
        );
    }
    if touch(l.status.x, l.status.y, l.status.w as i32, l.status.h as i32) {
        p.fill(
            l.status.x,
            l.status.y,
            l.status.w as i32,
            l.status.h as i32,
            STATUS_BG,
        );
        p.fill(0, l.status.y, l.width, 1, BORDER);
    }

    // Top bar controls.
    if touch(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32) {
        for (rect, enabled, kind) in [
            (l.back_rect(), !state.back.is_empty(), 0),
            (l.forward_rect(), !state.forward.is_empty(), 1),
            (
                l.up_rect(),
                state.current.as_ref().and_then(|p| p.parent()).is_some(),
                2,
            ),
        ] {
            p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 8, FIELD);
            let ink = if enabled { TEXT } else { FAINT };
            let cx = rect.x + 14;
            let cy = rect.y + 14;
            match kind {
                0 => {
                    p.fill(cx - 3, cy, 7, 1, ink);
                    for i in 0..3 {
                        p.fill(cx - 3 + i, cy - 3 + i, 1, 1, ink);
                        p.fill(cx - 3 + i, cy + 3 - i, 1, 1, ink);
                    }
                }
                1 => {
                    p.fill(cx - 4, cy, 7, 1, ink);
                    for i in 0..3 {
                        p.fill(cx + 2 - i, cy - 3 + i, 1, 1, ink);
                        p.fill(cx + 2 - i, cy + 3 - i, 1, 1, ink);
                    }
                }
                _ => {
                    p.fill(cx - 5, cy + 3, 10, 1, ink);
                    p.fill(cx, cy - 4, 1, 8, ink);
                    for i in 0..3 {
                        p.fill(cx - 3 + i, cy - 2 + i, 1, 1, ink);
                        p.fill(cx + 3 - i, cy - 2 + i, 1, 1, ink);
                    }
                }
            }
        }
        let path = l.path_rect();
        if p.intersects(path.x, path.y, path.w as i32, path.h as i32) {
            p.rounded(
                path.x,
                path.y,
                path.w as i32,
                path.h as i32,
                8,
                if state.editing {
                    Color::rgb(255, 255, 255)
                } else {
                    FIELD
                },
            );
            if state.editing {
                p.border_rect(path.x, path.y, path.w as i32, path.h as i32, 1, ACCENT);
            }
            if state.editing {
                let mut cutoff = 0;
                let cursor = "|";
                while p.text_width(&fonts.title, &state.edit_text[cutoff..])
                    + p.text_width(&fonts.title, cursor)
                    > path.w as i32 - 20
                {
                    let Some((offset, ch)) = state.edit_text[cutoff..].char_indices().next() else {
                        break;
                    };
                    cutoff += offset + ch.len_utf8();
                }
                let mut stack = StackString::new();
                let _ = write!(&mut stack, "{}|", &state.edit_text[cutoff..]);
                p.text(&fonts.title, path.x + 10, path.y + 20, stack.as_str(), TEXT);
            } else {
                let (prefix, cut) = p.fit(&fonts.title, &state.current_display, path.w as i32 - 20);
                p.text(&fonts.title, path.x + 10, path.y + 20, prefix, TEXT);
                if cut {
                    let w = p.text_width(&fonts.title, prefix);
                    p.text(&fonts.title, path.x + 10 + w, path.y + 20, "...", MUTED);
                }
            }
        }
    }
    draw_close(state, &mut p, &l);
    draw_sidebar(state, &mut p, &l, &fonts);
    draw_list(state, &mut p, &l, &fonts);
    draw_status(state, &mut p, &l, &fonts);
}

fn paint_overlay(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    if let Some(menu) = &state.menu {
        let (main, sub) = menu_rects(menu, &state.layout);
        let draw_box = |p: &mut Painter<'_, '_>,
                        r: Rect,
                        items: &[MenuEntry],
                        hover: Option<usize>,
                        submenu: bool| {
            p.rounded(
                r.x,
                r.y,
                r.w as i32,
                r.h as i32,
                10,
                Color::rgb(225, 228, 235),
            );
            p.rounded(
                r.x + 1,
                r.y + 1,
                r.w as i32 - 2,
                r.h as i32 - 2,
                9,
                Color::rgb(252, 252, 253),
            );
            let mut yy = r.y + 4;
            for (index, item) in items.iter().enumerate() {
                if hover == Some(index) && item.enabled {
                    p.rounded(r.x + 4, yy, r.w as i32 - 8, MENU_ITEM_H, 6, SELECT);
                }
                let color = if item.enabled { TEXT } else { FAINT };
                p.text_fit(
                    &fonts.body,
                    r.x + 12,
                    yy + 19,
                    item.label,
                    r.w as i32 - if submenu || item.submenu { 34 } else { 20 },
                    color,
                );
                if submenu || item.submenu {
                    let cx = r.x + r.w as i32 - 14;
                    let cy = yy + 14;
                    for k in 0..3 {
                        p.fill(cx - 2 + k, cy - 3 + k, 1, 1, color);
                        p.fill(cx - 2 + k, cy + 3 - k, 1, 1, color);
                    }
                }
                yy += MENU_ITEM_H;
                if item.separator {
                    p.fill(r.x + 8, yy + 3, r.w as i32 - 16, 1, BORDER);
                    yy += MENU_SEP_H;
                }
            }
        };
        draw_box(p, main, &menu.items, menu.hover, false);
        if let Some(sub) = sub {
            draw_box(p, sub, &menu.submenu, menu.submenu_hover, true);
        }
        return;
    }
    let Some(dialog) = &state.dialog else { return };
    let r = dialog_rect(&state.layout, dialog);
    p.rounded(
        r.x,
        r.y,
        r.w as i32,
        r.h as i32,
        12,
        Color::rgb(225, 228, 235),
    );
    p.rounded(
        r.x + 1,
        r.y + 1,
        r.w as i32 - 2,
        r.h as i32 - 2,
        11,
        Color::rgb(252, 252, 253),
    );
    p.text(&fonts.title, r.x + 18, r.y + 30, &dialog.title, TEXT);
    let (cancel, ok) = dialog_buttons(&state.layout, dialog);
    let is_props = matches!(dialog.kind, DialogKind::Properties);
    if is_props {
        let mut y = r.y + 58;
        for line in &dialog.lines {
            if y > ok.y - 14 {
                break;
            }
            p.text_fit(&fonts.small, r.x + 18, y, line, r.w as i32 - 36, TEXT);
            y += 19;
        }
        if let Some(error) = &dialog.error {
            p.text_fit(
                &fonts.small,
                r.x + 18,
                y,
                error,
                r.w as i32 - 36,
                Color::rgb(170, 52, 52),
            );
        }
    } else {
        let field = Rect::new(r.x + 18, r.y + 48, r.w.saturating_sub(36), 28);
        p.rounded(
            field.x,
            field.y,
            field.w as i32,
            field.h as i32,
            7,
            Color::rgb(255, 255, 255),
        );
        p.border_rect(field.x, field.y, field.w as i32, field.h as i32, 1, ACCENT);
        let mut cutoff = 0;
        let cursor = "|";
        while p.text_width(&fonts.body, &dialog.text[cutoff..]) + p.text_width(&fonts.body, cursor)
            > field.w as i32 - 16
        {
            let Some((offset, ch)) = dialog.text[cutoff..].char_indices().next() else {
                break;
            };
            cutoff += offset + ch.len_utf8();
        }
        let mut stack = StackString::new();
        let _ = write!(&mut stack, "{}|", &dialog.text[cutoff..]);
        p.text(&fonts.body, field.x + 8, field.y + 19, stack.as_str(), TEXT);
        if let Some(error) = &dialog.error {
            p.text_fit(
                &fonts.small,
                r.x + 18,
                r.y + 94,
                error,
                r.w as i32 - 36,
                Color::rgb(170, 52, 52),
            );
        }
    }
    p.rounded(
        cancel.x,
        cancel.y,
        cancel.w as i32,
        cancel.h as i32,
        7,
        FIELD,
    );
    p.text(&fonts.body, cancel.x + 26, cancel.y + 19, "Cancel", TEXT);
    p.rounded(ok.x, ok.y, ok.w as i32, ok.h as i32, 7, ACCENT);
    let action = match &dialog.kind {
        DialogKind::Properties => "Close",
        DialogKind::Input { action, .. } => *action,
    };
    let aw = p.text_width(&fonts.body, action);
    p.text(
        &fonts.body,
        ok.x + (ok.w as i32 - aw) / 2,
        ok.y + 19,
        action,
        Color::rgb(255, 255, 255),
    );
}

fn draw_close(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout) {
    let close = l.close_rect();
    if !p.intersects(close.x, close.y, close.w as i32, close.h as i32) {
        return;
    }
    p.rounded(
        close.x,
        close.y,
        close.w as i32,
        close.h as i32,
        14,
        CLOSE_BG,
    );
    let cx = close.x + 14;
    let cy = close.y + 14;
    for i in 0..9 {
        p.fill(cx - 4 + i, cy - 4 + i, 1, 1, CLOSE_INK);
        p.fill(cx + 4 - i, cy - 4 + i, 1, 1, CLOSE_INK);
    }
    let _ = state;
}

fn draw_sidebar(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if !p.intersects(
        l.sidebar.x,
        l.sidebar.y,
        l.sidebar.w as i32,
        l.sidebar.h as i32,
    ) {
        return;
    }
    for (i, place) in state.places.iter().enumerate() {
        let item = l.side_item_rect(i);
        if item.y + item.h as i32 > l.sidebar.y + l.sidebar.h as i32 {
            continue;
        }
        let selected = state
            .current
            .as_ref()
            .is_some_and(|path| path == &place.path);
        let drop = state.drop_highlight() == Some(DropTarget::Place(i));
        if selected || drop {
            p.rounded(item.x, item.y, item.w as i32, item.h as i32, 7, SELECT);
        }
        if drop {
            p.border_rect(item.x, item.y, item.w as i32, item.h as i32, 1, ACCENT);
        }
        draw_side_icon(p, item.x + 8, item.y + 6, place.label);
        p.text_fit(
            &fonts.body,
            item.x + 32,
            item.y + 19,
            place.label,
            item.w as i32 - 38,
            if selected || drop { ACCENT } else { TEXT },
        );
    }
}

fn draw_list(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if l.header.w == 0
        || l.header.h == 0
        || !p.intersects(l.list.x, l.list.y, l.list.w as i32, l.list.h as i32)
    {
        return;
    }
    p.fill(
        l.header.x,
        l.header.y,
        l.header.w as i32,
        l.header.h as i32,
        Color::rgb(250, 251, 252),
    );
    p.fill(
        l.header.x,
        l.header.y + l.header.h as i32 - 1,
        l.header.w as i32,
        1,
        BORDER,
    );
    let baseline = l.header.y + 20;
    let active = TEXT;
    let idle = MUTED;
    let name_color = if state.sort == SortKey::Name {
        active
    } else {
        idle
    };
    let size_color = if state.sort == SortKey::Size {
        active
    } else {
        idle
    };
    let mod_color = if state.sort == SortKey::Modified {
        active
    } else {
        idle
    };
    p.text(&fonts.body, l.list.x + 12, baseline, "Name", name_color);
    if state.sort == SortKey::Name {
        draw_chevron(
            p,
            l.list.x + 54,
            baseline - 4,
            !state.descending,
            name_color,
        );
    }
    let size_right = l.size_x() + SIZE_W - 12;
    p.text_fit_right(
        &fonts.body,
        size_right,
        baseline,
        "Size",
        SIZE_W - 20,
        size_color,
    );
    if state.sort == SortKey::Size {
        draw_chevron(
            p,
            l.size_x() + SIZE_W - 4,
            baseline - 4,
            !state.descending,
            size_color,
        );
    }
    let mod_x = l.modified_x() + 10;
    p.text(&fonts.body, mod_x, baseline, "Modified", mod_color);
    if state.sort == SortKey::Modified {
        draw_chevron(p, mod_x + 64, baseline - 4, !state.descending, mod_color);
    }
    p.fill(
        l.size_x() - 1,
        l.header.y + 5,
        1,
        l.header.h as i32 - 10,
        Color::rgb(235, 237, 241),
    );
    p.fill(
        l.modified_x() - 1,
        l.header.y + 5,
        1,
        l.header.h as i32 - 10,
        Color::rgb(235, 237, 241),
    );

    if l.rows.w == 0 || l.rows.h == 0 {
        return;
    }
    let rows_h = l.rows.h as i32;
    let first = (state.scroll.max(0) / ROW_H) as usize;
    let visible = (((rows_h + state.scroll.rem_euclid(ROW_H)) + ROW_H - 1) / ROW_H) as usize + 1;
    let end = state.entries.len().min(first.saturating_add(visible));
    let row_baseline_offset = 19;
    // Clip row drawing to the viewport by checking y explicitly.
    for index in first..end {
        let y = l.rows.y + index as i32 * ROW_H - state.scroll;
        if y + ROW_H <= l.rows.y || y >= l.rows.y + rows_h {
            continue;
        }
        if !p.intersects(l.rows.x, y, l.rows.w as i32, ROW_H) {
            continue;
        }
        let entry = &state.entries[index];
        let is_cut = state.clipboard.as_ref().is_some_and(|clip| {
            clip.mode == ClipMode::Cut
                && clip
                    .paths
                    .iter()
                    .any(|path| path.file_name() == Some(entry.name.as_os_str()))
        });
        let selected = state.selected.contains(&index);
        let drop = state.drop_highlight() == Some(DropTarget::Row(index));
        if selected {
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                6,
                SELECT,
            );
            p.rounded(l.rows.x + 4, y + 4, 3, ROW_H - 8, 2, ACCENT);
        } else if state.cursor == Some(index) {
            // Keyboard cursor is visible even when extended selection is off.
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                6,
                Color::rgb(244, 247, 252),
            );
        }
        if drop {
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                6,
                ACCENT,
            );
            p.rounded(
                l.rows.x + 5,
                y + 2,
                (l.rows.w as i32 - 10).max(0),
                ROW_H - 4,
                5,
                SELECT,
            );
        }
        draw_icon(p, l.rows.x + 12, y + 6, entry);
        let text_color = if is_cut { MUTED } else { TEXT };
        p.text_fit(
            &fonts.body,
            l.name_x(),
            y + row_baseline_offset,
            entry.display(),
            l.name_w(),
            text_color,
        );
        if let Some(bytes) = entry.size {
            let size = format::size(bytes);
            p.text_fit_right(
                &fonts.body,
                size_right,
                y + row_baseline_offset,
                size.as_str(),
                SIZE_W - 20,
                MUTED,
            );
        }
        if let Some(seconds) = entry.modified {
            let stamp = format::modified(seconds);
            p.text_fit(
                &fonts.small,
                mod_x,
                y + row_baseline_offset,
                stamp.as_str(),
                MOD_W - 18,
                MUTED,
            );
        }
    }
    if state.entries.is_empty() && !state.loading {
        let message = "This folder is empty";
        let width = p.text_width(&fonts.body, message);
        p.text(
            &fonts.body,
            l.rows.x + (l.rows.w as i32 - width) / 2,
            l.rows.y + 34,
            message,
            MUTED,
        );
    }
}

fn draw_status(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if l.status.h == 0
        || !p.intersects(l.status.x, l.status.y, l.status.w as i32, l.status.h as i32)
    {
        return;
    }
    let baseline = l.status.y + 17;
    if let Some(hint) = state.drag_hint() {
        p.text_fit(
            &fonts.small,
            l.status.x + 10,
            baseline,
            &hint,
            l.width - 20,
            ACCENT,
        );
        return;
    }
    let mut text = StackString::new();
    if let Some(error) = &state.error {
        let _ = write!(&mut text, "{error}");
        p.text_fit(
            &fonts.small,
            l.status.x + 10,
            baseline,
            text.as_str(),
            l.width - 20,
            Color::rgb(170, 52, 52),
        );
        return;
    }
    if state.loading {
        p.text(&fonts.small, l.status.x + 10, baseline, "Loading...", MUTED);
        return;
    }
    if let Some(notice) = &state.notice {
        p.text_fit(
            &fonts.small,
            l.status.x + 10,
            baseline,
            notice,
            l.width - 20,
            ACCENT,
        );
        return;
    }
    let count = state.entries.len();
    let selected = state.selected.len();
    let item_word = if count == 1 { "item" } else { "items" };
    if selected == 0 {
        let _ = write!(&mut text, "{count} {item_word}");
    } else {
        let _ = write!(&mut text, "{count} {item_word}  |  {selected} selected");
    }
    p.text(
        &fonts.small,
        l.status.x + 10,
        baseline,
        text.as_str(),
        MUTED,
    );
    if state.show_hidden {
        let hint = "Hidden files shown";
        let w = p.text_width(&fonts.small, hint);
        p.text(&fonts.small, l.width - w - 10, baseline, hint, MUTED);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let trace = args.iter().any(|arg| arg == "--trace");
    let initial_arg = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .map(PathBuf::from);
    let font = Font::from_bytes(FONT_BYTES)?;
    let mut app = App::new_borderless(760, 500)?;
    app.set_window_title("rfiles");
    app.set_app_id("rfiles");
    app.set_background(LIST_BG);
    let hybrid = app.enable_hybrid();
    let requested_scale = std::env::var("RFILES_SCALE")
        .ok()
        .and_then(|v| v.parse::<u32>().ok());
    let scale = if !hybrid {
        1
    } else {
        requested_scale
            .unwrap_or_else(|| app.output_scale())
            .clamp(1, 2)
    };
    app.set_compiled_text_scale(scale);
    app.set_single_buffer(true);
    let layout = Layout::new(760, 500, 0);
    app.set_borderless_move_zone(layout.move_rect());
    if hybrid && !app.set_paint_regions(&layout.regions()) {
        return Err("could not configure rfiles paint regions".into());
    }
    let small = font
        .strike((12 * scale) as u16)
        .ok_or("missing 12px strike")?;
    let body = font
        .strike((14 * scale) as u16)
        .ok_or("missing 14px strike")?;
    let title = font
        .strike((16 * scale) as u16)
        .ok_or("missing 16px strike")?;
    let (wake_reader, wake_writer) = UnixStream::pair()?;
    wake_reader.set_nonblocking(true)?;
    let (sender, receiver) = mpsc::channel();
    let (task_sender0, task_receiver0) = mpsc::channel();
    let (prop_sender0, prop_receiver0) = mpsc::channel();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let initial = initial_arg.unwrap_or_else(|| home.clone());
    let mut state = Files {
        layout,
        fonts: Fonts { small, body, title },
        places: fs::places(),
        current: None,
        current_display: String::new(),
        entries: Vec::new(),
        sort: SortKey::Name,
        descending: false,
        show_hidden: false,
        selected: BTreeSet::new(),
        anchor: None,
        cursor: None,
        scroll: 0,
        editing: false,
        edit_text: String::new(),
        error: None,
        notice: None,
        loading: false,
        pending_id: 0,
        pending_action: Action::Normal,
        last_click: None,
        back: Vec::new(),
        forward: Vec::new(),
        sender,
        receiver,
        wake_reader,
        wake_writer,
        trace,
        clipboard: None,
        drag: None,
        external_drag: None,
        menu: None,
        dialog: None,
        overlay_rect: None,
        task_id: 0,
        task_sender: task_sender0,
        task_receiver: task_receiver0,
        prop_id: 0,
        prop_sender: prop_sender0,
        prop_receiver: prop_receiver0,
    };
    state.request_load(&mut app, initial, Action::Normal);
    let wake_fd = {
        use std::os::fd::AsRawFd;
        state.wake_reader.as_raw_fd()
    };
    println!(
        "rfiles: Phase 1; scale={scale}×; regions={}",
        layout.regions().len()
    );
    app.run_state(
        &mut state,
        Some(wake_fd),
        |state, event, app| match event {
            InputEvent::PointerDown {
                serial,
                x,
                y,
                ctrl,
                shift,
                ..
            } => state.handle_click(app, serial, x, y, ctrl, shift),
            InputEvent::PointerRight { x, y } => state.handle_right_click(app, x, y),
            InputEvent::PointerMove { x, y, ctrl, .. } => {
                state.handle_pointer_move(app, x, y, ctrl)
            }
            InputEvent::PointerUp { x, y, ctrl, .. } => {
                state.handle_pointer_up(app, x, y, ctrl)
            }
            InputEvent::PointerLeave => state.handle_pointer_leave(app),
            InputEvent::DragEnter { x, y, accepts } => {
                state.handle_drag_enter(app, x, y, accepts)
            }
            InputEvent::DragMove { x, y } => state.handle_drag_move(app, x, y),
            InputEvent::DragLeave => state.handle_drag_leave(app),
            InputEvent::DropData { x, y, text } => state.handle_drop_data(app, x, y, &text),
            InputEvent::Scroll { x, y, dy } => state.handle_scroll(app, x, y, dy),
            InputEvent::Key {
                code,
                pressed,
                ctrl,
                shift,
                alt,
            } => {
                if pressed {
                    state.handle_key(app, code, ctrl, shift, alt);
                }
            }
            InputEvent::Resize { width, height } => state.handle_resize(app, width, height),
        },
        |state, app| {
            let mut drain = [0u8; 64];
            loop {
                match state.wake_reader.read(&mut drain) {
                    Ok(0) => break,
                    Ok(_) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
            while let Ok(result) = state.receiver.try_recv() {
                state.apply_result(app, result);
            }
            while let Ok(result) = state.task_receiver.try_recv() {
                let _ = result.id;
                let (is_error, message) = match result.result {
                    Ok(message) => (false, message),
                    Err((path, error)) => (true, format!("{}: {error}", path.display())),
                };
                if let Some(path) = state.current.clone() {
                    state.request_load(app, path, Action::Reload);
                }
                if is_error {
                    state.error = Some(message);
                    state.notice = None;
                } else {
                    state.notice = Some(message);
                    state.error = None;
                }
                app.request_repaint(state.layout.status);
            }
            while let Ok(prop) = state.prop_receiver.try_recv() {
                let _ = prop.id;
                state.notice = None;
                state.dialog = Some(Dialog {
                    kind: DialogKind::Properties,
                    title: prop.title,
                    text: String::new(),
                    error: prop.error,
                    lines: prop.lines,
                });
                state.sync_overlay(app);
            }
        },
        paint_files,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_regions_partition_the_window_without_overlap() {
        let l = Layout::new(900, 600, 0);
        let regions = l.regions();
        assert_eq!(regions.len(), 4);
        let total: u32 = regions.iter().map(|r| r.w * r.h).sum();
        assert_eq!(total, 900 * 600);
        for (i, a) in regions.iter().enumerate() {
            for b in &regions[..i] {
                let overlap = a.intersect(*b);
                assert_eq!(overlap.w * overlap.h, 0);
            }
        }
        assert_eq!(l.row_at(260.0, 75.0, 0, 10), Some(0));
        assert_eq!(l.row_at(260.0, 75.0, 28, 10), Some(1));
        assert_eq!(l.row_at(260.0, 10.0, 0, 10), None);
        // Whole row width and fractional scroll offset stay aligned.
        assert_eq!(
            l.row_at(l.list.x as f64 + 1.0, l.rows.y as f64 + 1.0, 0, 10),
            Some(0)
        );
        assert_eq!(
            l.row_at(
                l.list.x as f64 + l.list.w as f64 - 1.0,
                l.rows.y as f64 + ROW_H as f64 - 1.0,
                0,
                10
            ),
            Some(0)
        );
        assert_eq!(
            l.row_at(l.list.x as f64 + 20.0, l.rows.y as f64 + 1.0, 10, 10),
            Some(0)
        );
        assert_eq!(
            l.row_at(
                l.list.x as f64 + 20.0,
                l.rows.y as f64 + ROW_H as f64 - 9.0,
                10,
                10
            ),
            Some(1)
        );
    }
    #[test]
    fn context_menu_geometry_stays_inside_window_and_hit_tests() {
        let layout = Layout::new(760, 500, 0);
        let menu = Menu {
            x: 750,
            y: 490,
            target: MenuTarget::Entries,
            paths: Vec::new(),
            dir: PathBuf::from("/"),
            items: menu_entries_files(),
            submenu: vec![
                MenuEntry {
                    id: MenuItemId::OpenDefault,
                    label: "Default Application",
                    enabled: true,
                    submenu: false,
                    separator: false,
                },
                MenuEntry {
                    id: MenuItemId::RunProgram,
                    label: "Run as Program",
                    enabled: false,
                    submenu: false,
                    separator: false,
                },
            ],
            submenu_open: true,
            hover: None,
            submenu_hover: None,
        };
        let (main, sub) = menu_rects(&menu, &layout);
        assert!(main.intersect(Rect::new(0, 0, 760, 500)) == main);
        let sub = sub.unwrap();
        assert!(sub.intersect(Rect::new(0, 0, 760, 500)) == sub);
        assert_eq!(main.x + main.w as i32, 760);
        assert!(menu_hit(
            &menu.items,
            main,
            main.x as f64 + 10.0,
            main.y as f64 + 10.0
        )
        .is_some());
        let labels: Vec<_> = menu_entries_background(true)
            .iter()
            .map(|e| e.label)
            .collect();
        assert_eq!(
            labels,
            ["New Folder...", "Open With", "Paste", "Properties"]
        );
    }
    #[test]
    fn drop_targets_resolve_sidebar_folders_and_reject_files_and_background() {
        let layout = Layout::new(900, 600, 0);
        let places = vec![
            Place {
                label: "Home",
                path: PathBuf::from("/home"),
            },
            Place {
                label: "Documents",
                path: PathBuf::from("/home/Documents"),
            },
        ];
        let entry = |name: &str, is_dir: bool, broken: bool| Entry {
            name: OsString::from(name),
            lossy_display: None,
            is_dir,
            is_symlink: broken,
            broken,
            executable: false,
            size: is_dir.then_some(None).flatten().or(Some(1)),
            modified: None,
        };
        let entries = vec![
            entry("Folder", true, false),
            entry("file.txt", false, false),
            entry("broken-link", true, true),
        ];
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, 60.0),
            Some(DropTarget::Place(0))
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, 92.0),
            Some(DropTarget::Place(1))
        );
        let row_y = layout.rows.y as f64 + ROW_H as f64 * 0.5;
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 300.0, row_y),
            Some(DropTarget::Row(0))
        );
        assert_eq!(
            drop_target_at(
                &layout,
                &places,
                &entries,
                0,
                300.0,
                row_y + ROW_H as f64
            ),
            None
        );
        assert_eq!(
            drop_target_at(
                &layout,
                &places,
                &entries,
                0,
                300.0,
                row_y + ROW_H as f64 * 2.0
            ),
            None
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 300.0, 300.0),
            None
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, 300.0),
            None
        );
    }
    #[test]
    fn evdev_text_mapping_supports_paths_and_shift() {
        assert_eq!(evdev_char(53, false), Some('/'));
        assert_eq!(evdev_char(53, true), Some('?'));
        assert_eq!(evdev_char(20, true), Some('T'));
        assert_eq!(evdev_char(43, false), Some('\\'));
        assert_eq!(evdev_char(29, false), None);
    }
    #[test]
    fn very_small_windows_never_produce_empty_regions() {
        for (w, h) in [(1, 1), (100, 20), (200, 60), (320, 120)] {
            let layout = Layout::new(w, h, 0);
            let regions = layout.regions();
            assert!(!regions.is_empty());
            assert!(regions.iter().all(|r| r.w > 0 && r.h > 0));
            assert!(regions
                .iter()
                .all(|r| r.intersect(Rect::new(0, 0, w, h)) == *r));
        }
    }
}
