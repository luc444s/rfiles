use crate::clipboard;
use crate::fs::{self, Entry, LoadResult, SortKey};
use crate::state::*;
use crate::view::{self, ViewMode};
use rgui_core::Rect;
use crate::gui::App;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) fn open_with_default(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]).arg(path);
        command
    };
    #[cfg(not(windows))]
    let command = {
        let mut command = Command::new("xdg-open");
        command.arg(path);
        command
    };
    crate::default_apps::spawn_reaped(command)
}

mod navigation;
mod this_pc;
mod tasks;
mod overlay;
mod external_open;
mod menus;
mod dialogs;
mod touch;
mod selection;
mod drag_drop;
mod drag_source;
mod clipboard_ops;
mod inline_edit;
mod file_ops;
mod pointer;
mod menu_input;
mod click;
mod sidebar;
mod keys;
mod main_key;
mod vim;
mod vim_commands;
mod picker_edit;
mod scroll_resize;
mod helpers;

#[cfg(test)]
mod tests;

pub(crate) use helpers::evdev_char;
