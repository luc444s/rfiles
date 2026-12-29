use super::*;
use crate::create::wide;

fn get_app(hwnd: HWND) -> Option<&'static mut App> {
    // SAFETY: WndProc only runs on the UI thread that owns the window; the
    // pointer is installed in WM_NCCREATE and cleared in WM_NCDESTROY.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { &mut *ptr })
    }
}

fn mods() -> u32 {
    let mut m = 0u32;
    if unsafe { GetKeyState(VK_SHIFT) } < 0 {
        m |= 1;
    }
    if unsafe { GetKeyState(VK_CONTROL) } < 0 {
        m |= 4;
    }
    if unsafe { GetKeyState(VK_MENU) } < 0 {
        m |= 8;
    }
    if (unsafe { GetKeyState(VK_CAPITAL) } & 1) != 0 {
        m |= 2;
    }
    m
}

fn lp_point(lparam: LPARAM) -> (f64, f64) {
    let x = (lparam & 0xffff) as i16 as f64;
    let y = ((lparam >> 16) & 0xffff) as i16 as f64;
    (x, y)
}

fn key_code(vk: u32) -> u32 {
    match vk as i32 {
        VK_ESCAPE => 1,
        VK_BACK => 14,
        VK_TAB => 15,
        VK_RETURN => 28,
        VK_SPACE => 57,
        VK_CAPITAL => 58,
        VK_PRIOR => 104,
        VK_NEXT => 109,
        VK_END => 107,
        VK_HOME => 102,
        VK_LEFT => 105,
        VK_UP => 103,
        VK_RIGHT => 106,
        VK_DOWN => 108,
        VK_SNAPSHOT => 99,
        VK_INSERT => 110,
        VK_DELETE => 111,
        VK_LWIN => 125,
        VK_RWIN => 126,
        VK_APPS => 127,
        VK_LSHIFT | VK_RSHIFT => 42,
        VK_LCONTROL | VK_RCONTROL => 29,
        VK_LMENU | VK_RMENU => 56,
        _ => {
            let scan = unsafe { MapVirtualKeyW(vk, 0) };
            if scan != 0 {
                scan & 0x7f
            } else {
                vk
            }
        }
    }
}

impl App {
    pub fn new(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, false)
    }

    /// A frameless window. The application provides its own close control;
    /// edges remain resizable and an optional drag zone can move it.
    pub fn new_borderless(width: u32, height: u32) -> Result<Self> {
        Self::new_inner("", width, height, true)
    }

    /// Frameless window with its real title supplied at creation time.
    pub fn new_borderless_titled(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, true)
    }

    pub fn set_window_title(&mut self, title: &str) {
        self.title = title.to_owned();
        let text = wide(&self.title);
        if !self.hwnd.is_null() {
            unsafe {
                SetWindowTextW(self.hwnd, text.as_ptr());
            }
        }
    }

    /// Win32 class registration happens at window creation; the app id is
    /// retained for API compatibility.
    pub fn set_app_id(&mut self, app_id: &str) {
        self.app_id = app_id.to_owned();
    }

    /// Logical rectangle where a borderless window can be dragged. Edge
    /// resize grips remain active outside it.
    pub fn set_borderless_move_zone(&mut self, zone: Option<Rect>) {
        self.borderless_move_zone =
            zone.filter(|rect| rect.w > 0 && rect.h > 0 && rect.intersect(self.bounds()) == *rect);
    }

    /// Toggle between a native decorated window (caption, minimize, maximize
    /// and close buttons) and a frameless WS_POPUP window at runtime.
    pub fn set_borderless(&mut self, borderless: bool) {
        if self.borderless == borderless {
            return;
        }
        self.borderless = borderless;
        if self.hwnd.is_null() {
            return;
        }
        let style = if borderless {
            WS_POPUP
        } else {
            WS_OVERLAPPEDWINDOW
        };
        // SAFETY: hwnd is a valid top-level window owned by this App.
        unsafe {
            let old = GetWindowLongPtrW(self.hwnd, GWL_STYLE) as u32;
            let new_style = (old & !(WS_OVERLAPPEDWINDOW | WS_POPUP)) | style | WS_VISIBLE;
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, new_style as isize);
            let mut frame = RECT {
                left: 0,
                top: 0,
                right: self.width as i32,
                bottom: self.height as i32,
            };
            let (outer_w, outer_h) = if borderless {
                (self.width as i32, self.height as i32)
            } else {
                AdjustWindowRectEx(&mut frame, new_style & !WS_VISIBLE, 0, WS_EX_ACCEPTFILES);
                (frame.right - frame.left, frame.bottom - frame.top)
            };
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                0,
                0,
                outer_w,
                outer_h,
                0x0002 | 0x0004 | 0x0010 | SWP_FRAMECHANGED,
            );
        }
        self.frame_initialized = false;
        self.dirty.layout(self.bounds());
    }

    /// Minimize the native or borderless window.
    pub fn minimize(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: hwnd is a valid top-level window owned by this App.
            unsafe {
                ShowWindow(self.hwnd, SW_MINIMIZE);
            }
        }
    }

    /// Maximize or restore the window.
    pub fn toggle_maximize(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: hwnd is a valid top-level window owned by this App.
            unsafe {
                let zoomed = IsZoomed(self.hwnd) != 0;
                ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
            }
        }
    }

    pub fn is_maximized(&self) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        // SAFETY: hwnd is a valid top-level window owned by this App.
        unsafe { IsZoomed(self.hwnd) != 0 }
    }

    pub fn close(&mut self) {
        self.close = true;
        if !self.hwnd.is_null() {
            // SAFETY: hwnd is valid and wake the message loop via WM_NULL.
            unsafe {
                PostMessageW(self.hwnd, WM_NULL, 0, 0);
            }
        }
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
}

pub(crate) unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            // SAFETY: lParam points to CREATESTRUCTW during WM_NCCREATE.
            let cs = unsafe { &*(lparam as *const CREATESTRUCTW) };
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            }
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        _ => {}
    }
    let Some(app) = get_app(hwnd) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_SIZE => {
            let width = (lparam & 0xffff) as u32;
            let height = ((lparam >> 16) & 0xffff) as u32;
            if width > 0 && height > 0 && (width != app.width || height != app.height) {
                app.width = width;
                app.height = height;
                app.frame_initialized = false;
                app.dirty.layout(app.bounds());
                app.resize_event = Some((width, height));
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            unsafe {
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
            }
            let rect = Rect::new(
                ps.rcPaint.left,
                ps.rcPaint.top,
                (ps.rcPaint.right - ps.rcPaint.left).max(0) as u32,
                (ps.rcPaint.bottom - ps.rcPaint.top).max(0) as u32,
            )
            .intersect(app.bounds());
            if rect.w > 0 && rect.h > 0 {
                app.dirty.content(rect);
            } else {
                app.dirty.content(app.bounds());
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            app.close = true;
            0
        }
        WM_DESTROY => {
            app.close = true;
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCHITTEST => {
            if !app.borderless {
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            let sx = (lparam & 0xffff) as i16 as i32;
            let sy = ((lparam >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            unsafe {
                ScreenToClient(hwnd, &mut pt);
            }
            let x = f64::from(pt.x);
            let y = f64::from(pt.y);
            if let Some(dir) = resize_direction(app.width, app.height, x, y) {
                return match dir {
                    0 => HTTOPLEFT,
                    1 => HTTOP,
                    2 => HTTOPRIGHT,
                    3 => HTLEFT,
                    4 => HTRIGHT,
                    5 => HTBOTTOMLEFT,
                    6 => HTBOTTOM,
                    _ => HTBOTTOMRIGHT,
                };
            }
            if app
                .borderless_move_zone
                .is_some_and(|zone| zone.contains(x, y))
            {
                return HTCAPTION;
            }
            HTCLIENT
        }
        WM_SETCURSOR => {
            let hit = (lparam & 0xffff) as i32;
            if hit == HTCLIENT as i32 {
                let id = if app.text_cursor {
                    IDC_IBEAM
                } else {
                    IDC_ARROW
                };
                let cursor = unsafe { LoadCursorW(std::ptr::null_mut(), id as *const u16) };
                unsafe {
                    SetCursor(cursor);
                }
                return 1;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            let (x, y) = lp_point(lparam);
            app.pointer = (x, y);
            app.modifiers = mods();
            app.motions.push((x, y));
            if !app.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme) } != 0 {
                    app.tracking_mouse = true;
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            app.tracking_mouse = false;
            app.pointer_left = true;
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lp_point(lparam);
            app.pointer = (x, y);
            app.modifiers = mods();
            app.pointer_serial = app.pointer_serial.wrapping_add(1);
            unsafe {
                SetCapture(hwnd);
            }
            app.presses.push((app.pointer_serial, x, y));
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = lp_point(lparam);
            app.pointer = (x, y);
            app.modifiers = mods();
            unsafe {
                ReleaseCapture();
            }
            app.releases.push((x, y));
            0
        }
        WM_RBUTTONDOWN => {
            let (x, y) = lp_point(lparam);
            app.pointer = (x, y);
            app.modifiers = mods();
            app.right_presses.push((x, y));
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xffff) as i16;
            let sx = (lparam & 0xffff) as i16 as i32;
            let sy = ((lparam >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            unsafe {
                ScreenToClient(hwnd, &mut pt);
            }
            app.pointer = (f64::from(pt.x), f64::from(pt.y));
            app.modifiers = mods();
            if delta != 0 {
                app.scrolls.push(-f64::from(delta) / 120.0);
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let pressed = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let state = mods();
            app.modifiers = state;
            app.keys.push(KeyEvent {
                code: key_code(wparam as u32),
                pressed,
                ctrl: state & 4 != 0,
                shift: state & 1 != 0,
                alt: state & 8 != 0,
                caps: state & 2 != 0,
            });
            0
        }
        WM_DROPFILES => {
            let hdrop = wparam as HDROP;
            let count = unsafe { DragQueryFileW(hdrop, 0xffff_ffff, std::ptr::null_mut(), 0) };
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                DragQueryPoint(hdrop, &mut pt);
            }
            let mut text = String::new();
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) } as usize;
                let mut buf = vec![0u16; len + 1];
                unsafe {
                    DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len as u32 + 1);
                }
                if let Ok(path) = String::from_utf16(&buf[..len]) {
                    if !text.is_empty() {
                        text.push_str("\r\n");
                    }
                    let normalized = path.replace('\\', "/");
                    text.push_str("file:///");
                    text.push_str(&normalized);
                }
            }
            unsafe {
                DragFinish(hdrop);
            }
            let x = f64::from(pt.x);
            let y = f64::from(pt.y);
            app.pointer = (x, y);
            app.drag_events.push(InputEvent::DragEnter {
                x,
                y,
                accepts: true,
            });
            app.drag_events.push(InputEvent::DropData {
                x,
                y,
                text,
                moved: false,
            });
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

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
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(0),
        (_, true, true, _) => Some(2),
        (true, _, _, true) => Some(5),
        (_, true, _, true) => Some(7),
        (true, _, _, _) => Some(3),
        (_, true, _, _) => Some(4),
        (_, _, true, _) => Some(1),
        (_, _, _, true) => Some(6),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_edges_map_to_window_directions() {
        assert_eq!(resize_direction(800, 600, 1.0, 1.0), Some(0));
        assert_eq!(resize_direction(800, 600, 799.0, 599.0), Some(7));
        assert_eq!(resize_direction(800, 600, 400.0, 300.0), None);
    }
}
