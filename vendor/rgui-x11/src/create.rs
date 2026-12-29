//! X11 connection/screen setup and initial window creation.

use super::*;

pub(super) fn intern(conn: *mut xcb_connection_t, name: &str) -> Result<u32> {
    // SAFETY: all pointers are valid for the duration of the synchronous call.
    let cookie = unsafe {
        xcb_intern_atom(
            conn,
            0,
            name.len() as u16,
            name.as_ptr() as *const libc::c_char,
        )
    };
    let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
    let reply = unsafe { xcb_intern_atom_reply(conn, cookie, &mut err) };
    if reply.is_null() {
        if !err.is_null() {
            // SAFETY: libxcb allocates replies/errors with malloc.
            unsafe { libc::free(err as *mut c_void) };
        }
        return Err(format!("could not intern X11 atom {name}").into());
    }
    let atom = unsafe { (*reply).atom };
    unsafe { libc::free(reply as *mut c_void) };
    Ok(atom)
}

fn query_shm(conn: *mut xcb_connection_t) -> Option<ShmInfo> {
    if std::env::var_os("RGUI_DISABLE_SHM").is_some() {
        return None;
    }
    // SAFETY: `xcb_shm_id` is an exported extension descriptor; query extension
    // data is cached by libxcb and only read here.
    let ext = unsafe { xcb_get_extension_data(conn, &raw mut xcb_shm_id) };
    if ext.is_null() || unsafe { (*ext).present } == 0 {
        return None;
    }
    let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
    let reply = unsafe { xcb_shm_query_version_reply(conn, xcb_shm_query_version(conn), &mut err) };
    if reply.is_null() {
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        return None;
    }
    let fd_attach = unsafe {
        (*reply).major_version > 1 || ((*reply).major_version == 1 && (*reply).minor_version >= 2)
    };
    unsafe { libc::free(reply as *mut c_void) };
    Some(ShmInfo {
        first_event: unsafe { (*ext).first_event },
        fd_attach,
    })
}

impl App {
    pub(super) fn new_inner(
        title: &str,
        width: u32,
        height: u32,
        borderless: bool,
    ) -> Result<Self> {
        Self::new_inner_with(title, width, height, borderless, false)
    }

    pub(super) fn new_inner_with(
        title: &str,
        width: u32,
        height: u32,
        borderless: bool,
        fixed_centered: bool,
    ) -> Result<Self> {
        if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
            return Err("window dimensions must fit positive X11 coordinates".into());
        }
        let mut screen_num: libc::c_int = 0;
        let conn = unsafe { xcb_connect(std::ptr::null(), &mut screen_num) };
        if conn.is_null() {
            return Err("could not connect to X11 display".into());
        }
        if unsafe { xcb_connection_has_error(conn) } != 0 {
            unsafe { xcb_disconnect(conn) };
            return Err("could not connect to X11 display".into());
        }
        let setup = unsafe { xcb_get_setup(conn) };
        if setup.is_null() {
            unsafe { xcb_disconnect(conn) };
            return Err("X11 setup missing".into());
        }
        let mut it = unsafe { xcb_setup_roots_iterator(setup) };
        for _ in 0..screen_num.max(0) {
            if it.rem <= 1 {
                break;
            }
            unsafe { xcb_screen_next(&mut it) };
        }
        if it.data.is_null() || it.rem <= 0 {
            unsafe { xcb_disconnect(conn) };
            return Err("X11 screen missing".into());
        }
        let screen = it.data;
        let depth = unsafe { (*screen).root_depth };
        if depth != 24 && depth != 32 {
            unsafe { xcb_disconnect(conn) };
            return Err("rgui-x11 requires a 24-bit or 32-bit TrueColor visual".into());
        }
        let min_keycode = unsafe { (*setup).min_keycode };

        let atoms = Atoms {
            wm_protocols: intern(conn, "WM_PROTOCOLS")?,
            wm_delete: intern(conn, "WM_DELETE_WINDOW")?,
            net_wm_name: intern(conn, "_NET_WM_NAME")?,
            utf8_string: intern(conn, "UTF8_STRING")?,
            wm_class: intern(conn, "WM_CLASS")?,
            motif_wm_hints: intern(conn, "_MOTIF_WM_HINTS")?,
            net_wm_moveresize: intern(conn, "_NET_WM_MOVERESIZE")?,
            net_wm_pid: intern(conn, "_NET_WM_PID")?,
            clipboard: intern(conn, "CLIPBOARD")?,
            primary: XCB_ATOM_PRIMARY,
            targets: intern(conn, "TARGETS")?,
            text_uri_list: intern(conn, "text/uri-list")?,
            text_plain_utf8: intern(conn, "text/plain;charset=utf-8")?,
            text_plain: intern(conn, "text/plain")?,
            selection_property: intern(conn, "RGUI_SELECTION")?,
            xdnd_aware: intern(conn, "XdndAware")?,
            xdnd_selection: intern(conn, "XdndSelection")?,
            xdnd_enter: intern(conn, "XdndEnter")?,
            xdnd_position: intern(conn, "XdndPosition")?,
            xdnd_status: intern(conn, "XdndStatus")?,
            xdnd_drop: intern(conn, "XdndDrop")?,
            xdnd_finished: intern(conn, "XdndFinished")?,
            xdnd_leave: intern(conn, "XdndLeave")?,
            xdnd_action_copy: intern(conn, "XdndActionCopy")?,
            xdnd_action_move: intern(conn, "XdndActionMove")?,
            xdnd_action_list: intern(conn, "XdndActionList")?,
            xdnd_type_list: intern(conn, "XdndTypeList")?,
            xdnd_drop_property: intern(conn, "RGUI_XDND_DROP")?,
        };
        let shm = query_shm(conn);

        let window = unsafe { xcb_generate_id(conn) };
        let (pos_x, pos_y) = if fixed_centered {
            let screen_w = i32::from(unsafe { (*screen).width_in_pixels });
            let screen_h = i32::from(unsafe { (*screen).height_in_pixels });
            (
                ((screen_w - width as i32) / 2).max(0) as i16,
                ((screen_h - height as i32) / 2).max(0) as i16,
            )
        } else {
            (0, 0)
        };
        let event_mask = XCB_EVENT_MASK_KEY_PRESS
            | XCB_EVENT_MASK_KEY_RELEASE
            | XCB_EVENT_MASK_BUTTON_PRESS
            | XCB_EVENT_MASK_BUTTON_RELEASE
            | XCB_EVENT_MASK_POINTER_MOTION
            | XCB_EVENT_MASK_ENTER_WINDOW
            | XCB_EVENT_MASK_LEAVE_WINDOW
            | XCB_EVENT_MASK_EXPOSURE
            | XCB_EVENT_MASK_STRUCTURE_NOTIFY
            | XCB_EVENT_MASK_FOCUS_CHANGE
            | XCB_EVENT_MASK_PROPERTY_CHANGE;
        // Preserve the overlapping pixels across ConfigureNotify resizes.
        // ForgetGravity (the X11 default) clears the whole window before
        // the next frame, producing a visible flash under a compositor.
        let values: [u32; 4] = [0x141414, 0, XCB_GRAVITY_NORTH_WEST, event_mask];
        let value_mask =
            XCB_CW_BACK_PIXEL | XCB_CW_BORDER_PIXEL | XCB_CW_BIT_GRAVITY | XCB_CW_EVENT_MASK;
        unsafe {
            xcb_create_window(
                conn,
                0,
                window,
                (*screen).root,
                pos_x,
                pos_y,
                width as u16,
                height as u16,
                0,
                XCB_WINDOW_CLASS_INPUT_OUTPUT,
                0,
                value_mask,
                values.as_ptr() as *const c_void,
            );
        }
        let gc = unsafe { xcb_generate_id(conn) };
        unsafe {
            xcb_create_gc(conn, gc, window, 0, std::ptr::null());
        }

        let mut dirty = Dirty::default();
        dirty.layout(Rect::new(0, 0, width, height));
        let app = Self {
            conn,
            screen,
            window,
            gc,
            depth,
            min_keycode,
            atoms,
            shm,
            width,
            height,
            background: Color::rgb(20, 20, 20),
            title: title.to_owned(),
            app_id: "rgui".to_owned(),
            borderless,
            borderless_move_zone: None,
            shapes: Vec::new(),
            decorations: Vec::new(),
            texts: Vec::new(),
            text_scale: 1,
            dirty,
            slots: Vec::new(),
            idle_release_delay: None,
            idle_release_deadline: None,
            wake_deadline: None,
            pointer: (0.0, 0.0),
            pointer_root: (0, 0),
            last_time: 0,
            pointer_left: false,
            modifiers: 0,
            close: false,
            resize_event: None,
            resize: ResizeController::default(),
            presses: Vec::new(),
            right_presses: Vec::new(),
            motions: Vec::new(),
            scrolls: Vec::new(),
            releases: Vec::new(),
            keys: Vec::new(),
            press_scratch: Vec::new(),
            right_scratch: Vec::new(),
            motion_scratch: Vec::new(),
            scroll_scratch: Vec::new(),
            release_scratch: Vec::new(),
            key_scratch: Vec::new(),
            overlay_rect: None,
            ghost_rect: None,
            paint_regions: Vec::new(),
            clipboard_data: None,
            clipboard_text: None,
            primary_text: None,
            pending_events: Vec::new(),
            xdnd: XdndState::default(),
        };

        // WM_DELETE_WINDOW protocol.
        let protocols = [app.atoms.wm_delete];
        unsafe {
            xcb_change_property(
                conn,
                XCB_PROP_MODE_REPLACE,
                window,
                app.atoms.wm_protocols,
                4, // XCB_ATOM_ATOM
                32,
                1,
                protocols.as_ptr() as *const c_void,
            );
        }
        let pid = std::process::id();
        unsafe {
            xcb_change_property(
                conn,
                XCB_PROP_MODE_REPLACE,
                window,
                app.atoms.net_wm_pid,
                XCB_ATOM_CARDINAL,
                32,
                1,
                &pid as *const u32 as *const c_void,
            );
        }
        if borderless {
            // Motif hints: decorations off so the WM keeps the window
            // frameless while still managing focus, stacking and geometry.
            let hints: [u32; 5] = [2, 0, 0, 0, 0];
            unsafe {
                xcb_change_property(
                    conn,
                    XCB_PROP_MODE_REPLACE,
                    window,
                    app.atoms.motif_wm_hints,
                    app.atoms.motif_wm_hints,
                    32,
                    5,
                    hints.as_ptr() as *const c_void,
                );
            }
        }
        app.write_title();
        app.write_app_id();
        if fixed_centered {
            app.write_dialog_fixed_hints(pos_x, pos_y);
        }
        app.xdnd_advertise();
        unsafe {
            xcb_map_window(conn, window);
            xcb_flush(conn);
        }
        Ok(app)
    }
}
