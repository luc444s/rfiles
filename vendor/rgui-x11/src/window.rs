use super::*;

pub(crate) fn resize_direction(width: u32, height: u32, x: f64, y: f64) -> Option<u8> {
    let w = f64::from(width);
    let h = f64::from(height);
    if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
        return None;
    }
    let g = App::RESIZE_GRIP;
    let left = x < g;
    let right = x >= w - g;
    let top = y < g;
    let bottom = y >= h - g;
    // EWMH _NET_WM_MOVERESIZE directions.
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(0), // top-left
        (_, true, true, _) => Some(2), // top-right
        (true, _, _, true) => Some(5), // bottom-left
        (_, true, _, true) => Some(7), // bottom-right
        (true, _, _, _) => Some(3),    // left
        (_, true, _, _) => Some(4),    // right
        (_, _, true, _) => Some(1),    // top
        (_, _, _, true) => Some(6),    // bottom
        _ => None,
    }
}

impl App {
    pub fn new(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, false)
    }

    /// Fixed-size dialog window centered on the X11 screen.
    pub fn new_fixed_centered(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner_with(title, width, height, false, true)
    }

    pub(super) fn write_dialog_fixed_hints(&self, x: i16, y: i16) {
        let normal_hints = create::intern(self.conn, "WM_NORMAL_HINTS").unwrap_or(0);
        let size_hints = create::intern(self.conn, "WM_SIZE_HINTS").unwrap_or(0);
        if normal_hints != 0 && size_hints != 0 {
            // USPosition | USSize | PMinSize | PMaxSize
            let flags = 1u32 | 2 | 16 | 32;
            let data: [u32; 18] = [
                flags,
                x.max(0) as u32,
                y.max(0) as u32,
                self.width,
                self.height,
                self.width,
                self.height,
                self.width,
                self.height,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ];
            unsafe {
                xcb_change_property(
                    self.conn,
                    XCB_PROP_MODE_REPLACE,
                    self.window,
                    normal_hints,
                    size_hints,
                    32,
                    data.len() as u32,
                    data.as_ptr() as *const c_void,
                );
            }
        }
        let window_type = create::intern(self.conn, "_NET_WM_WINDOW_TYPE").unwrap_or(0);
        let dialog = create::intern(self.conn, "_NET_WM_WINDOW_TYPE_DIALOG").unwrap_or(0);
        if window_type != 0 && dialog != 0 {
            unsafe {
                xcb_change_property(
                    self.conn,
                    XCB_PROP_MODE_REPLACE,
                    self.window,
                    window_type,
                    XCB_ATOM_ATOM,
                    32,
                    1,
                    &dialog as *const u32 as *const c_void,
                );
            }
        }
        let state = create::intern(self.conn, "_NET_WM_STATE").unwrap_or(0);
        let modal = create::intern(self.conn, "_NET_WM_STATE_MODAL").unwrap_or(0);
        if state != 0 && modal != 0 {
            unsafe {
                xcb_change_property(
                    self.conn,
                    XCB_PROP_MODE_REPLACE,
                    self.window,
                    state,
                    XCB_ATOM_ATOM,
                    32,
                    1,
                    &modal as *const u32 as *const c_void,
                );
            }
        }
    }

    /// A frameless window. The application provides its own close control;
    /// edges remain resizable and an optional drag zone can move it.
    pub fn new_borderless(width: u32, height: u32) -> Result<Self> {
        Self::new_inner("", width, height, true)
    }

    /// Frameless window with its title set before the initial map.
    pub fn new_borderless_titled(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, true)
    }

    pub fn set_window_title(&mut self, title: &str) {
        self.title = title.to_owned();
        self.write_title();
        unsafe {
            xcb_flush(self.conn);
        }
    }

    pub fn set_app_id(&mut self, app_id: &str) {
        self.app_id = app_id.to_owned();
        self.write_app_id();
        unsafe {
            xcb_flush(self.conn);
        }
    }

    /// Logical rectangle where a borderless window can be dragged. Edge
    /// resize grips remain active outside it.
    pub fn set_borderless_move_zone(&mut self, zone: Option<Rect>) {
        self.borderless_move_zone =
            zone.filter(|rect| rect.w > 0 && rect.h > 0 && rect.intersect(self.bounds()) == *rect);
    }

    pub fn close(&mut self) {
        self.close = true;
    }

    /// Ask the window manager to iconify this window.
    pub fn minimize(&mut self) {
        let message = create::intern(self.conn, "WM_CHANGE_STATE").unwrap_or(0);
        self.send_window_manager_message(message, [3, 0, 0, 0, 0]);
    }

    /// Toggle horizontal and vertical maximization through EWMH.
    pub fn toggle_maximize(&mut self) {
        let message = create::intern(self.conn, "_NET_WM_STATE").unwrap_or(0);
        let horizontal = create::intern(self.conn, "_NET_WM_STATE_MAXIMIZED_HORZ").unwrap_or(0);
        let vertical = create::intern(self.conn, "_NET_WM_STATE_MAXIMIZED_VERT").unwrap_or(0);
        if horizontal == 0 || vertical == 0 {
            return;
        }
        self.send_window_manager_message(message, [2, horizontal, vertical, 1, 0]);
    }

    fn send_window_manager_message(&self, message: u32, data: [u32; 5]) {
        if message == 0 {
            return;
        }
        let event = xcb_client_message_event_t {
            response_type: XCB_CLIENT_MESSAGE,
            format: 32,
            sequence: 0,
            window: self.window,
            type_: message,
            data,
        };
        let mask = XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT | XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY;
        unsafe {
            xcb_send_event(
                self.conn,
                0,
                (*self.screen).root,
                mask,
                &event as *const xcb_client_message_event_t as *const libc::c_char,
            );
            xcb_flush(self.conn);
        }
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    pub(super) fn write_title(&self) {
        let bytes = self.title.as_bytes();
        // SAFETY: property/atom values were obtained from this connection; the
        // string lives for the duration of the request builder call.
        unsafe {
            xcb_change_property(
                self.conn,
                XCB_PROP_MODE_REPLACE,
                self.window,
                self.atoms.net_wm_name,
                self.atoms.utf8_string,
                8,
                bytes.len() as u32,
                bytes.as_ptr() as *const c_void,
            );
            xcb_change_property(
                self.conn,
                XCB_PROP_MODE_REPLACE,
                self.window,
                XCB_ATOM_WM_NAME,
                XCB_ATOM_STRING,
                8,
                bytes.len() as u32,
                bytes.as_ptr() as *const c_void,
            );
        }
    }

    pub(super) fn write_app_id(&self) {
        let mut bytes = Vec::with_capacity(self.app_id.len() * 2 + 2);
        bytes.extend_from_slice(self.app_id.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(self.app_id.as_bytes());
        bytes.push(0);
        unsafe {
            xcb_change_property(
                self.conn,
                XCB_PROP_MODE_REPLACE,
                self.window,
                self.atoms.wm_class,
                XCB_ATOM_STRING,
                8,
                bytes.len() as u32,
                bytes.as_ptr() as *const c_void,
            );
        }
    }

    fn send_moveresize(&self, root_x: i16, root_y: i16, direction: u8, button: u8) {
        let mut event = xcb_client_message_event_t {
            response_type: XCB_CLIENT_MESSAGE,
            format: 32,
            sequence: 0,
            window: self.window,
            type_: self.atoms.net_wm_moveresize,
            data: [
                u32::from(root_x.max(0) as u16),
                u32::from(root_y.max(0) as u16),
                u32::from(direction),
                u32::from(button),
                1,
            ],
        };
        event.sequence = 0;
        let mask = XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT | XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY;
        unsafe {
            xcb_send_event(
                self.conn,
                0,
                (*self.screen).root,
                mask,
                &event as *const xcb_client_message_event_t as *const libc::c_char,
            );
            xcb_flush(self.conn);
        }
    }

    /// Returns true when the press was consumed by borderless move/resize.
    pub(super) fn handle_borderless_press(
        &mut self,
        x: f64,
        y: f64,
        root_x: i16,
        root_y: i16,
        button: u8,
    ) -> bool {
        if !self.borderless {
            return false;
        }
        if let Some(direction) = resize_direction(self.width, self.height, x, y) {
            self.send_moveresize(root_x, root_y, direction, button);
            return true;
        }
        if self
            .borderless_move_zone
            .is_some_and(|zone| zone.contains(x, y))
        {
            self.send_moveresize(root_x, root_y, 8, button);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_edges_map_to_ewmh_directions() {
        assert_eq!(resize_direction(800, 600, 1.0, 1.0), Some(0));
        assert_eq!(resize_direction(800, 600, 799.0, 599.0), Some(7));
        assert_eq!(resize_direction(800, 600, 400.0, 300.0), None);
    }
}
