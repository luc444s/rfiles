//! Real rGUI confirmation window for permanent deletion.
//!
//! The main rfiles process spawns itself with `--confirm-delete` and sends the
//! selected paths through stdin. The child owns its own rGUI toplevel and
//! returns exit status 0 only when the user confirms the deletion.

use crate::font;
use crate::gui::{App, InputEvent};
use crate::paint;
use crate::theme::Theme;
use crate::wake::WakeWriter;
use rgui_core::Rect;
use std::{
    error::Error,
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::Sender,
};

pub(crate) struct ConfirmResult {
    pub(crate) confirmed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ConfirmOperation {
    MoveToTrash,
    DeletePermanently,
}

pub(crate) struct PendingConfirm {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) operation: ConfirmOperation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfirmButton {
    Yes,
    No,
}

pub(crate) struct ConfirmState {
    pub(crate) palette: crate::theme::Palette,
    pub(crate) fonts: crate::state::Fonts,
    pub(crate) question: String,
    pub(crate) item_name: String,
    pub(crate) created: Option<String>,
    pub(crate) is_dir: bool,
    pub(crate) focused: ConfirmButton,
    pub(crate) result: Option<bool>,
}

pub(crate) fn confirm_buttons(bounds: Rect) -> (Rect, Rect) {
    let w = bounds.w as i32;
    let h = bounds.h as i32;
    let button_w = 90.min((w - 36).max(64));
    let button_h = 30.min((h - 16).max(24));
    let y = (h - 16 - button_h).max(8);
    let no = Rect::new(
        (w - 18 - button_w).max(8),
        y,
        button_w as u32,
        button_h as u32,
    );
    let yes = Rect::new(
        (no.x - 10 - button_w).max(8),
        y,
        button_w as u32,
        button_h as u32,
    );
    (yes, no)
}

#[cfg(unix)]
fn format_local_date(seconds: u64) -> String {
    let time = seconds.min(i64::MAX as u64) as libc::time_t;
    // SAFETY: localtime_r initializes the provided tm on success.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&time, &mut tm).is_null() };
    if ok {
        format!(
            "{:02}/{:02}/{:04} {:02}:{:02}",
            tm.tm_mday,
            tm.tm_mon + 1,
            tm.tm_year + 1900,
            tm.tm_hour,
            tm.tm_min
        )
    } else {
        crate::format::modified(seconds).as_str().to_string()
    }
}

#[cfg(not(unix))]
fn format_local_date(seconds: u64) -> String {
    crate::format::modified(seconds).as_str().to_string()
}

struct ConfirmContent {
    title: String,
    question: String,
    item_name: String,
    created: Option<String>,
    is_dir: bool,
}

fn confirm_content(paths: &[PathBuf], operation: ConfirmOperation) -> ConfirmContent {
    let count = paths.len();
    let permanent = matches!(operation, ConfirmOperation::DeletePermanently);
    if count == 1 {
        let path = &paths[0];
        let meta = std::fs::metadata(path)
            .or_else(|_| std::fs::symlink_metadata(path))
            .ok();
        let is_dir = meta.as_ref().is_some_and(|meta| meta.is_dir());
        let (title, question) = match (operation, is_dir) {
            (ConfirmOperation::DeletePermanently, true) => (
                "Delete Folder",
                "Are you sure you want to delete this folder permanently?",
            ),
            (ConfirmOperation::DeletePermanently, false) => (
                "Delete File",
                "Are you sure you want to delete this file permanently?",
            ),
            (ConfirmOperation::MoveToTrash, true) => (
                "Move to Trash",
                "Are you sure you want to move this folder to the Trash?",
            ),
            (ConfirmOperation::MoveToTrash, false) => (
                "Move to Trash",
                "Are you sure you want to move this file to the Trash?",
            ),
        };
        let item_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let created = meta
            .and_then(|meta| meta.created().or_else(|_| meta.modified()).ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| format!("Creation date: {}", format_local_date(duration.as_secs())));
        ConfirmContent {
            title: title.into(),
            question: question.into(),
            item_name,
            created,
            is_dir,
        }
    } else if count > 1 {
        let (title, question) = if permanent {
            (
                "Delete Items".to_string(),
                format!("Are you sure you want to delete these {count} items permanently?"),
            )
        } else {
            (
                "Move to Trash".to_string(),
                format!("Are you sure you want to move these {count} items to the Trash?"),
            )
        };
        ConfirmContent {
            title,
            question,
            item_name: format!("{count} items selected"),
            created: None,
            is_dir: true,
        }
    } else {
        ConfirmContent {
            title: if permanent { "Delete" } else { "Move to Trash" }.into(),
            question: "No items selected.".into(),
            item_name: String::new(),
            created: None,
            is_dir: true,
        }
    }
}

struct ConfirmRequest {
    operation: ConfirmOperation,
    parent_width: u32,
    parent_height: u32,
    paths: Vec<PathBuf>,
}

#[cfg(unix)]
fn encode_paths(
    operation: ConfirmOperation,
    paths: &[PathBuf],
    parent_width: u32,
    parent_height: u32,
) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut out = Vec::new();
    let op = u32::from(matches!(operation, ConfirmOperation::DeletePermanently));
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&parent_width.max(1).to_le_bytes());
    out.extend_from_slice(&parent_height.max(1).to_le_bytes());
    out.extend_from_slice(&(paths.len() as u32).to_le_bytes());
    for path in paths {
        let bytes = path.as_os_str().as_bytes();
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

#[cfg(unix)]
fn decode_paths(data: &[u8]) -> ConfirmRequest {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let mut paths = Vec::new();
    let mut at = 0usize;
    let read_u32 = |at: &mut usize| -> Option<u32> {
        let bytes = data.get(*at..*at + 4)?;
        *at += 4;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let Some(op) = read_u32(&mut at) else {
        return ConfirmRequest {
            operation: ConfirmOperation::DeletePermanently,
            parent_width: 760,
            parent_height: 500,
            paths,
        };
    };
    let operation = if op == 0 {
        ConfirmOperation::MoveToTrash
    } else {
        ConfirmOperation::DeletePermanently
    };
    let Some(parent_width) = read_u32(&mut at) else {
        return ConfirmRequest {
            operation,
            parent_width: 760,
            parent_height: 500,
            paths,
        };
    };
    let Some(parent_height) = read_u32(&mut at) else {
        return ConfirmRequest {
            operation,
            parent_width: 760,
            parent_height: 500,
            paths,
        };
    };
    let Some(count) = read_u32(&mut at) else {
        return ConfirmRequest { operation, parent_width, parent_height, paths };
    };
    for _ in 0..count {
        let Some(len) = read_u32(&mut at) else { break };
        let end = at.saturating_add(len as usize);
        let Some(bytes) = data.get(at..end) else { break };
        at = end;
        paths.push(PathBuf::from(OsString::from_vec(bytes.to_vec())));
    }
    ConfirmRequest { operation, parent_width, parent_height, paths }
}

#[cfg(windows)]
fn encode_paths(
    operation: ConfirmOperation,
    paths: &[PathBuf],
    parent_width: u32,
    parent_height: u32,
) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let mut out = Vec::new();
    let op = u32::from(matches!(operation, ConfirmOperation::DeletePermanently));
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&parent_width.max(1).to_le_bytes());
    out.extend_from_slice(&parent_height.max(1).to_le_bytes());
    out.extend_from_slice(&(paths.len() as u32).to_le_bytes());
    for path in paths {
        let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        out.extend_from_slice(&(wide.len() as u32).to_le_bytes());
        for unit in wide {
            out.extend_from_slice(&unit.to_le_bytes());
        }
    }
    out
}

#[cfg(windows)]
fn decode_paths(data: &[u8]) -> ConfirmRequest {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    let mut paths = Vec::new();
    let mut at = 0usize;
    let read_u32 = |at: &mut usize| -> Option<u32> {
        let bytes = data.get(*at..*at + 4)?;
        *at += 4;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let Some(op) = read_u32(&mut at) else {
        return ConfirmRequest {
            operation: ConfirmOperation::DeletePermanently,
            parent_width: 760,
            parent_height: 500,
            paths,
        };
    };
    let operation = if op == 0 {
        ConfirmOperation::MoveToTrash
    } else {
        ConfirmOperation::DeletePermanently
    };
    let Some(parent_width) = read_u32(&mut at) else {
        return ConfirmRequest {
            operation,
            parent_width: 760,
            parent_height: 500,
            paths,
        };
    };
    let Some(parent_height) = read_u32(&mut at) else {
        return ConfirmRequest {
            operation,
            parent_width: 760,
            parent_height: 500,
            paths,
        };
    };
    let Some(count) = read_u32(&mut at) else {
        return ConfirmRequest { operation, parent_width, parent_height, paths };
    };
    for _ in 0..count {
        let Some(len) = read_u32(&mut at) else { break };
        let end = at.saturating_add(len as usize * 2);
        let Some(bytes) = data.get(at..end) else { break };
        at = end;
        let wide: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        paths.push(PathBuf::from(OsString::from_wide(&wide)));
    }
    ConfirmRequest { operation, parent_width, parent_height, paths }
}

const DIALOG_WIDTH_PERCENT: u32 = 40;
const DIALOG_HEIGHT_PERCENT: u32 = 22;

pub(crate) fn dialog_size(parent_width: u32, parent_height: u32) -> (u32, u32) {
    let width = parent_width
        .max(1)
        .saturating_mul(DIALOG_WIDTH_PERCENT)
        / 100;
    let height = parent_height
        .max(1)
        .saturating_mul(DIALOG_HEIGHT_PERCENT)
        / 100;
    (width.clamp(480, 660), height.clamp(190, 240))
}

pub(crate) fn spawn_confirm_window(
    operation: ConfirmOperation,
    paths: Vec<PathBuf>,
    parent_width: u32,
    parent_height: u32,
    sender: Sender<ConfirmResult>,
    wake: WakeWriter,
) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut child = Command::new(executable)
        .arg("--confirm-delete")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let encoded = encode_paths(operation, &paths, parent_width, parent_height);
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(error) = stdin.write_all(&encoded) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.to_string());
        }
    }
    std::thread::spawn(move || {
        let confirmed = child.wait().map(|status| status.success()).unwrap_or(false);
        let _ = sender.send(ConfirmResult { confirmed });
        let mut wake = &wake;
        let _ = wake.write(&[1]);
    });
    Ok(())
}

pub(crate) fn run_confirm_window() -> Result<bool, Box<dyn Error>> {
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data)?;
    let request = decode_paths(&data);
    let content = confirm_content(&request.paths, request.operation);
    let (dialog_width, dialog_height) = dialog_size(request.parent_width, request.parent_height);
    let theme = Theme::load_preference();
    let mut palette = theme.palette();
    crate::theme::colors::load_into(&mut palette);
    let choice = font::FontChoice::load_preference();
    #[cfg(not(windows))]
    let mut app = App::new_fixed_centered(&content.title, dialog_width, dialog_height)?;
    #[cfg(windows)]
    let mut app = App::new(&content.title, dialog_width, dialog_height)?;
    app.set_app_id("org.rgui.confirm-delete");
    app.set_background(palette.list);
    let hybrid = app.enable_hybrid();
    let requested_scale = std::env::var("RFILES_SCALE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    let scale = if !hybrid {
        1
    } else {
        requested_scale
            .unwrap_or_else(|| app.output_scale())
            .clamp(1, 2)
    };
    app.set_compiled_text_scale(scale);
    app.set_single_buffer(true);
    app.set_release_idle_buffers(Some(std::time::Duration::from_millis(1000)));
    let regions_ok = app.set_paint_regions(&[Rect::new(
        0,
        0,
        dialog_width,
        dialog_height,
    )]);
    if hybrid && !regions_ok {
        return Err("could not configure confirmation window regions".into());
    }
    let fonts = font::load_fonts(choice, scale).ok_or("missing font strikes")?;
    let mut state = ConfirmState {
        palette,
        fonts,
        question: content.question,
        item_name: content.item_name,
        created: content.created,
        is_dir: content.is_dir,
        focused: ConfirmButton::Yes,
        result: None,
    };
    app.run_state(
        &mut state,
        None,
        |state, event, app| match event {
            InputEvent::Key {
                code,
                pressed: true,
                ..
            } => match code {
                1 => {
                    state.result = Some(false);
                    app.close();
                }
                28 | 96 | 57 => {
                    state.result = Some(matches!(state.focused, ConfirmButton::Yes));
                    app.close();
                }
                15 | 23 | 105 | 106 => {
                    state.focused = match state.focused {
                        ConfirmButton::Yes => ConfirmButton::No,
                        ConfirmButton::No => ConfirmButton::Yes,
                    };
                    app.request_repaint(app.bounds());
                }
                _ => {}
            },
            InputEvent::PointerMove { x, y, .. } => {
                let (yes, no) = confirm_buttons(app.bounds());
                let focused = if yes.contains(x, y) {
                    Some(ConfirmButton::Yes)
                } else if no.contains(x, y) {
                    Some(ConfirmButton::No)
                } else {
                    None
                };
                if let Some(focused) = focused.filter(|focused| *focused != state.focused) {
                    state.focused = focused;
                    app.request_repaint(app.bounds());
                }
            }
            InputEvent::PointerDown { x, y, .. } => {
                let (yes, no) = confirm_buttons(app.bounds());
                if yes.contains(x, y) {
                    state.result = Some(true);
                    app.close();
                } else if no.contains(x, y) {
                    state.result = Some(false);
                    app.close();
                }
            }
            InputEvent::Resize { .. } => {
                app.request_layout();
            }
            _ => {}
        },
        |_, _| {},
        |state, canvas, region, scale| {
            paint::paint_confirm_window(state, canvas, region, scale);
        },
    )?;
    Ok(state.result.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_roundtrip_preserves_raw_bytes() {
        let raw = {
            #[cfg(unix)]
            {
                use std::ffi::OsString;
                use std::os::unix::ffi::OsStringExt;
                PathBuf::from(OsString::from_vec(b"bad-\xff.txt".to_vec()))
            }
            #[cfg(windows)]
            {
                PathBuf::from("bad-file.txt")
            }
        };
        let paths = vec![PathBuf::from("/tmp/a b"), raw];
        let encoded = encode_paths(ConfirmOperation::MoveToTrash, &paths, 1000, 600);
        let request = decode_paths(&encoded);
        assert_eq!(request.operation, ConfirmOperation::MoveToTrash);
        assert_eq!(request.parent_width, 1000);
        assert_eq!(request.parent_height, 600);
        assert_eq!(request.paths, paths);
    }

    #[test]
    fn dialog_size_uses_fixed_percentage_bounds() {
        assert_eq!(dialog_size(1000, 600), (480, 190));
        assert_eq!(dialog_size(1920, 1080), (660, 237));
        assert_eq!(dialog_size(400, 300), (480, 190));
        assert_eq!(dialog_size(1600, 1068), (640, 234));
    }

    #[test]
    fn buttons_stay_inside_small_windows() {
        for (w, h) in [(760, 256), (320, 180), (200, 120), (1, 1)] {
            let bounds = Rect::new(0, 0, w, h);
            let (yes, no) = confirm_buttons(bounds);
            assert!(yes.x >= 0 && yes.y >= 0);
            assert!(no.x >= 0 && no.y >= 0);
            assert!(yes.x + yes.w as i32 <= w as i32 || w < 20);
            assert!(no.x + no.w as i32 <= w as i32 || w < 20);
        }
    }

    #[test]
    fn folder_content_is_english_for_both_operations() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-confirm-copy-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let folder = base.join("Nueva carpeta");
        std::fs::create_dir_all(&folder).unwrap();
        let content = confirm_content(
            std::slice::from_ref(&folder),
            ConfirmOperation::DeletePermanently,
        );
        assert_eq!(content.title, "Delete Folder");
        assert_eq!(
            content.question,
            "Are you sure you want to delete this folder permanently?"
        );
        assert_eq!(content.item_name, "Nueva carpeta");
        assert!(content
            .created
            .is_some_and(|date| date.starts_with("Creation date: ")));
        let trash = confirm_content(
            std::slice::from_ref(&folder),
            ConfirmOperation::MoveToTrash,
        );
        assert_eq!(trash.title, "Move to Trash");
        assert_eq!(
            trash.question,
            "Are you sure you want to move this folder to the Trash?"
        );
        let _ = std::fs::remove_dir_all(base);
    }
}
