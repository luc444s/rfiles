//! rfiles — list-oriented native file manager.
mod files;
mod format;
mod fs;
mod paint;
mod state;

use fs::SortKey;
use rgui_draw::font::Font;
use rgui_wayland::{App, InputEvent};
use state::*;
use std::{
    collections::BTreeSet,
    io::Read,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::mpsc,
};

static FONT_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles.rfont"));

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
        ghost: None,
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
        paint::paint_files,
    )
}

