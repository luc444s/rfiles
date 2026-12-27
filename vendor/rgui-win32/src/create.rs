//! Win32 window class registration and initial window creation.

use super::*;

pub(super) fn wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

impl App {
    pub(super) fn new_inner(
        title: &str,
        width: u32,
        height: u32,
        borderless: bool,
    ) -> Result<Self> {
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err("window dimensions must fit positive Win32 coordinates".into());
        }
        // SAFETY: process-wide DPI awareness flag, safe before window creation.
        unsafe {
            SetProcessDPIAware();
        }
        let class_name = wide("rgui_win32_window");
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let cursor = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16) };
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window::wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: cursor,
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        let atom = unsafe { RegisterClassExW(&class) };
        if atom == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_CLASS_ALREADY_EXISTS {
                return Err(format!("could not register Win32 window class (error {err})").into());
            }
        }

        let mut dirty = Dirty::default();
        dirty.layout(Rect::new(0, 0, width, height));
        let mut app = Self {
            hwnd: std::ptr::null_mut(),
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
            frame: None,
            frame_initialized: false,
            idle_release_delay: None,
            idle_release_deadline: None,
            wake_deadline: None,
            pointer: (0.0, 0.0),
            pointer_left: false,
            modifiers: 0,
            close: false,
            resize_event: None,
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
            drag_events: Vec::new(),
            text_cursor: false,
            tracking_mouse: false,
            pointer_serial: 0,
        };

        let title_w = wide(title);
        let style = if borderless {
            WS_POPUP | WS_VISIBLE
        } else {
            WS_OVERLAPPEDWINDOW | WS_VISIBLE
        };
        // Decorated windows receive a native frame/title bar; adjust the
        // outer rectangle so the client area matches the requested logical
        // width/height, keeping `bounds()`/`WM_SIZE` consistent with X11.
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        let (window_width, window_height) = if borderless {
            (width as i32, height as i32)
        } else {
            // SAFETY: frame is a valid RECT and style/exstyle are constants.
            unsafe {
                AdjustWindowRectEx(&mut frame, style & !WS_VISIBLE, 0, WS_EX_ACCEPTFILES);
            }
            (frame.right - frame.left, frame.bottom - frame.top)
        };
        let app_ptr = (&mut app as *mut App).cast::<std::ffi::c_void>();
        // SAFETY: app lives on this stack frame and WndProc stores its pointer
        // during WM_NCCREATE before any later messages access it.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_ACCEPTFILES,
                class_name.as_ptr(),
                title_w.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                window_width,
                window_height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                app_ptr,
            )
        };
        if hwnd.is_null() {
            let err = unsafe { GetLastError() };
            return Err(format!("could not create Win32 window (error {err})").into());
        }
        app.hwnd = hwnd;
        // SAFETY: hwnd is a valid window created above.
        unsafe {
            DragAcceptFiles(hwnd, TRUE);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            SetFocus(hwnd);
        }
        Ok(app)
    }
}
