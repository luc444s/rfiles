//! rfiles — list-oriented native file manager.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use rfiles::rthumb;
mod bundled_pack;
mod custom_icons;
mod clipboard;
mod confirm;
mod default_apps;
mod defaults;
mod external_icons;
mod file_icons;
mod files;
mod folder_icons;
mod gui;
mod font;
mod format;
mod fs;
mod icon_geometry;
mod icon_commands;
mod key_repeat;
mod location;
mod rfs;
mod resize_mode;
mod scroll;
mod marquee;
mod paint;
mod picker;
mod preview;
#[cfg(unix)]
mod portal;
mod search;
mod settings;
mod state;
mod svg;
mod tabs;
mod theme;
mod update;
mod view;
mod vim;
mod thumbnail_ui;
mod titlebar;
mod zoom;
mod sys;
mod wake { pub use rfiles::wake::*; }
mod window_bar;

use fs::SortKey;
use crate::gui::{App, InputEvent};
use state::*;
use std::{
    collections::BTreeSet,
    io::Read,
    path::PathBuf,
    sync::{mpsc, Arc},
    time::Duration,
};

fn create_app(
    title: &str,
    bar: window_bar::WindowBar,
) -> Result<App, Box<dyn std::error::Error>> {
    #[cfg(windows)]
    {
        if bar.is_native() {
            App::new(title, 760, 500)
        } else {
            App::new_borderless_titled(title, 760, 500)
        }
    }
    #[cfg(not(windows))]
    {
        if bar.is_native() {
            App::new(title, 760, 500)
        } else {
            App::new_borderless_titled(title, 760, 500)
        }
    }
}

fn print_usage() {
    println!(
        "Usage: rfiles [DIRECTORY] [--this-pc] [--trace]\n\
         \n\
         Update from source and reinstall:\n\
         rfiles update --latest [--dry-run]\n\
         \n\
         File picker mode (used by xdg-desktop-portal):\n\
         rfiles --picker --output FILE [--multiple] [--directory] [--save]\n\
         \x20       [--name NAME] [--title TEXT] [--accept-label TEXT] [DIRECTORY]\n\
         \n\
         Portal backend service:\n\
         rfiles --portal"
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.first().map(String::as_str) == Some("update") {
        return update::run(&raw_args[1..]);
    }
    let mut trace = false;
    let mut portal_mode = false;
    let mut confirm_delete = false;
    let mut start_this_pc = false;
    let mut picker_mode = false;
    let mut picker_output: Option<PathBuf> = None;
    let mut picker_multiple = false;
    let mut picker_directory = false;
    let mut picker_save = false;
    let mut picker_name: Option<String> = None;
    let mut picker_title: Option<String> = None;
    let mut picker_accept_label: Option<String> = None;
    let mut initial_arg: Option<PathBuf> = None;
    let mut iter = raw_args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--trace" => trace = true,
            "--portal" => portal_mode = true,
            "--confirm-delete" => confirm_delete = true,
            "--this-pc" => start_this_pc = true,
            "--picker" => picker_mode = true,
            "--multiple" => picker_multiple = true,
            "--directory" => picker_directory = true,
            "--save" => picker_save = true,
            "--name" => {
                picker_name = Some(iter.next().ok_or("--name requires text")?);
            }
            "--output" => {
                let value = iter.next().ok_or("--output requires a file path")?;
                picker_output = Some(PathBuf::from(value));
            }
            "--title" => {
                picker_title = Some(iter.next().ok_or("--title requires text")?);
            }
            "--accept-label" => {
                picker_accept_label = Some(iter.next().ok_or("--accept-label requires text")?);
            }
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--" => {
                if let Some(value) = iter.next() {
                    if initial_arg.replace(PathBuf::from(value)).is_some() {
                        return Err("unexpected extra directory argument".into());
                    }
                }
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option: {other}").into());
            }
            other => {
                if initial_arg.replace(PathBuf::from(other)).is_some() {
                    return Err("unexpected extra directory argument".into());
                }
            }
        }
    }
    if confirm_delete {
        if portal_mode
            || picker_mode
            || picker_output.is_some()
            || initial_arg.is_some()
            || start_this_pc
            || trace
        {
            return Err("--confirm-delete cannot be combined with other options".into());
        }
        let confirmed = confirm::run_confirm_window()?;
        std::process::exit(if confirmed { 0 } else { 1 });
    }
    if portal_mode {
        if picker_mode || picker_output.is_some() {
            return Err("--portal cannot be combined with picker options".into());
        }
        #[cfg(unix)]
        portal::run_portal()?;
        #[cfg(not(unix))]
        return Err("portal backend is only available on Unix".into());
    }
    if !picker_mode && picker_output.is_some() {
        return Err("--output requires --picker".into());
    }
    if picker_save && picker_directory {
        return Err("--save cannot be combined with --directory".into());
    }
    if picker_name.is_some() && !picker_save {
        return Err("--name requires --save".into());
    }
    let picker = if picker_mode {
        let output = picker_output.ok_or("--picker requires --output FILE")?;
        Some(picker::Picker::new(
            output,
            picker_multiple,
            picker_directory,
            picker_save,
            picker_name.take(),
            picker_title.take(),
            picker_accept_label.take(),
        ))
    } else {
        None
    };
    let window_title = picker
        .as_ref()
        .map(|picker| picker.title.clone())
        .unwrap_or_else(|| "rfiles".to_string());
    let picker_active = picker.is_some();
    let theme = theme::Theme::load_preference();
    let mut palette = theme.palette();
    theme::colors::load_into(&mut palette);
    let window_bar = window_bar::WindowBar::load_preference();
    let mut icon_warning = bundled_pack::ensure_installed();
    if let Some(existing) = external_icons::initialize() {
        icon_warning = Some(match icon_warning {
            Some(first) => format!("{first}; {existing}"),
            None => existing,
        });
    }
    let mut app = create_app(&window_title, window_bar)?;
    #[cfg(not(windows))]
    let resize_mode = resize_mode::configured();
    #[cfg(not(windows))]
    app.set_resize_mode(resize_mode);
    if picker_active {
        // On Wayland, size the picker as a proportion of the active logical
        // output. On X11 keep the compact default geometry so the window
        // manager can center the floating picker without resizing over it.
        #[cfg(not(feature = "x11"))]
        if let Some((output_w, output_h)) = app.output_logical_size() {
            let width = ((u64::from(output_w) * 4) / 5).max(1) as u32;
            let height = ((u64::from(output_h) * 4) / 5).max(1) as u32;
            app.set_window_size(width, height);
        }
    }
    let (window_w, window_h) = (app.bounds().w, app.bounds().h);
    app.set_window_title(&window_title);
    // Use a separate app identity for the picker so the compositor treats it
    // as a fresh centered window instead of reusing/restoring the geometry or
    // half-screen placement of the regular rfiles window.
    app.set_app_id(if picker_active { "org.rgui.filepicker" } else { "rfiles" });
    app.set_background(palette.list);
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
    // Event-driven UI: after one second without frames, drop released SHM
    // backing (one-shot wake, no periodic timer). The next repaint allocates
    // and paints fresh buffers on demand.
    app.set_release_idle_buffers(Some(Duration::from_millis(1000)));
    let mut layout = Layout::with_picker(window_w, window_h, 0, picker_active);
    layout.columns = view::load_columns_preference();
    let regions_ok = app.set_paint_regions(&layout.regions());
    if hybrid && !regions_ok {
        return Err("could not configure rfiles paint regions".into());
    }
    let font_choice = font::FontChoice::load_preference();
    let fonts = font::load_fonts(font_choice, scale).ok_or("missing font strikes")?;
    let (wake_reader, wake_writer) = wake::pair()?;
    wake_reader.set_nonblocking(true)?;
    let (sender, receiver) = mpsc::channel();
    let (task_sender0, task_receiver0) = mpsc::channel();
    let (task_progress_sender0, task_progress_receiver0) = mpsc::channel();
    let (confirm_sender0, confirm_receiver0) = mpsc::channel();
    let (pick_sender0, pick_receiver0) = mpsc::channel();
    let (prop_sender0, prop_receiver0) = mpsc::channel();
    let (search_sender0, search_receiver0) = mpsc::channel();
    let (update_sender0, update_receiver0) = mpsc::channel();
    let home = sys::home_dir();
    if !picker_active && initial_arg.is_none() && !start_this_pc {
        if let Some(remembered) = location::load() {
            if is_this_pc_path(&remembered) {
                start_this_pc = true;
            } else {
                initial_arg = Some(remembered);
            }
        }
    }
    let initial = initial_arg.unwrap_or_else(|| home.clone());
    let thumb_config = rthumb::ThumbConfig::load();
    let thumbnails = rthumb::ThumbnailManager::new(thumb_config, wake_writer.try_clone()?)?;
    let preview_engine = preview::PreviewEngine::new(wake_writer.try_clone()?)?;
    let places = fs::places();
    let home_children: Vec<_> = places
        .iter()
        .filter(|place| place.kind.is_home_child())
        .cloned()
        .collect();
    let partitions: Vec<_> = places
        .iter()
        .filter(|place| place.kind == fs::PlaceKind::Partition)
        .cloned()
        .collect();
    let mut state = Files {
        layout,
        fonts,
        font_choice,
        key_repeat_rate: key_repeat::load_preference(),
        scroll_speed: scroll::load_preference(),
        caps_lock: false,
        #[cfg(not(windows))]
        resize_mode,
        held_key: None,
        scale,
        places,
        sidebar_focus: None,
        drives: Vec::new(),
        this_pc_folders_expanded: true,
        this_pc_drives_expanded: true,
        home_children,
        home_expanded: true,
        partitions,
        disks_expanded: true,
        theme,
        palette,
        window_bar,
        titlebar: titlebar::TitlebarConfig::load_preference(),
        settings: None,
        view_mode: view::ViewMode::load_preference(),
        vim: vim::Vim::from_environment(),
        grid_zoom: view::load_zoom_preference(),
        marquee: None,
        current: None,
        tabs: vec![TabView::new(initial.clone())],
        active_tab: 0,
        current_display: String::new(),
        path_hits: Vec::new(),
        entries: Arc::new(Vec::new()),
        sort: SortKey::Name,
        descending: false,
        show_hidden: view::load_hidden_preference(),
        search_home_first: view::load_search_home_first_preference(),
        selected: BTreeSet::new(),
        anchor: None,
        cursor: None,
        scroll: 0,
        scrollbar_drag: None,
        scrollbar_visible_until: None,
        editing: false,
        edit_text: String::new(),
        inline_edit: None,
        pending_inline_edit: None,
        pending_select_path: None,
        error: None,
        error_deadline: None,
        notice: None,
        notice_deadline: None,
        notice_timeout: view::load_notice_timeout_preference(),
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
        touch: None,
        external_drag: None,
        ghost: None,
        exported: None,
        menu: None,
        dialog: None,
        preview: None,
        preview_engine,
        space_down: false,
        space_previewed: false,
        space_release_due: None,
        overlay_rect: None,
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
        history_pending: None,
        drop_finish_id: None,
        paste_cut_id: None,
        task_id: 0,
        task_sender: task_sender0,
        task_receiver: task_receiver0,
        task_progress_sender: task_progress_sender0,
        task_progress_receiver: task_progress_receiver0,
        task_progress: None,
        confirm_sender: confirm_sender0,
        confirm_receiver: confirm_receiver0,
        pending_confirm: None,
        pick_sender: pick_sender0,
        pick_receiver: pick_receiver0,
        pending_pick: None,
        prop_id: 0,
        prop_sender: prop_sender0,
        prop_receiver: prop_receiver0,
        search: SearchState::default(),
        search_highlight: Vec::new(),
        search_sender: search_sender0,
        search_receiver: search_receiver0,
        search_job_id: 0,
        search_cancel: None,
        update_status: crate::update::UpdateStatus::Idle,
        update_sender: update_sender0,
        update_receiver: update_receiver0,
        thumbnails,
        thumb_view: Vec::new(),
        default_apps: default_apps::DefaultApps::default(),
        picker,
    };
    if let Some(warning) = icon_warning {
        state.set_notice(Some(warning));
    }
    state.update_move_zone(&mut app);
    if start_this_pc {
        state.show_this_pc(&mut app, Action::Normal);
    } else {
        state.request_load(&mut app, initial, Action::Normal);
    }
    let wake_fd = state.wake_reader.wait_handle();
    if state.picker.is_none() {
        println!(
            "rfiles: Phase 1; scale={scale}×; regions={}",
            layout.regions().len()
        );
    }
    app.run_state(
        &mut state,
        Some(wake_fd),
        |state, event, app| {
            if state.pending_confirm.is_some()
                && !matches!(&event, InputEvent::Resize { .. })
            {
                return;
            }
            match event {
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
            InputEvent::TouchDown { serial, x, y } => state.handle_touch_down(app, serial, x, y),
            InputEvent::TouchMove { x, y } => state.handle_touch_move(app, x, y),
            InputEvent::TouchUp => state.handle_touch_up(app),
            InputEvent::TouchCancel => state.handle_touch_cancel(app),
            InputEvent::DragEnter { x, y, accepts } => {
                state.handle_drag_enter(app, x, y, accepts)
            }
            InputEvent::DragMove { x, y } => state.handle_drag_move(app, x, y),
            InputEvent::DragLeave => state.handle_drag_leave(app),
            InputEvent::DropData {
                x,
                y,
                text,
                moved,
            } => state.handle_drop_data(app, x, y, &text, moved),
            InputEvent::DragFinished { moved } => state.handle_drag_finished(app, moved),
            InputEvent::Scroll { x, y, dy, ctrl } => state.handle_scroll(app, x, y, dy, ctrl),
            InputEvent::Key {
                code,
                pressed,
                ctrl,
                shift,
                alt,
                caps,
            } => state.handle_key_event(app, code, pressed, ctrl, shift, alt, caps),
            InputEvent::Resize { width, height } => state.handle_resize(app, width, height),
            }
            state.arm_key_wake(app);
        },
        |state, app| {
            state.handle_key_repeat_timeout(app);
            state.handle_touch_timeout(app);
            state.handle_scrollbar_timeout(app);
            state.handle_space_release_timeout(app);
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
            while let Ok(progress) = state.task_progress_receiver.try_recv() {
                state.handle_task_progress(app, progress);
            }
            while let Ok(result) = state.confirm_receiver.try_recv() {
                state.handle_confirm_result(app, result);
            }
            while let Ok(result) = state.pick_receiver.try_recv() {
                state.handle_pick_result(app, result);
            }
            while let Ok(result) = state.task_receiver.try_recv() {
                state.handle_task_result(app, result);
            }
            while let Ok(prop) = state.prop_receiver.try_recv() {
                let _ = prop.id;
                state.set_notice(None);
                state.dialog = Some(Dialog {
                    kind: DialogKind::Properties,
                    title: prop.title,
                    text: String::new(),
                    error: prop.error,
                    lines: prop.lines,
                });
                state.sync_overlay(app);
            }
            while let Ok(result) = state.search_receiver.try_recv() {
                state.handle_search_result(app, result);
            }
            while let Ok(event) = state.update_receiver.try_recv() {
                state.handle_update_event(app, event);
            }
            state.handle_thumbnail_results(app);
            state.handle_preview_results(app);
            state.handle_notice_timeout(app);
            state.arm_key_wake(app);
        },
        paint::paint_files,
    )?;
    if state.picker.is_none() {
        state.remember_location();
    }
    if let Some(picker) = &state.picker {
        if picker.finished != Some(true) {
            std::process::exit(1);
        }
    }
    Ok(())
}

