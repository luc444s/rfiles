//! Minimal hand-written XCB + MIT-SHM bindings.
//!
//! Keeping these declarations local avoids pulling an X11 wrapper crate (and
//! its transitive dependencies) into the CPU-only toolkit. Only the requests
//! needed by the backend are declared.
#![allow(non_camel_case_types, dead_code)]

use libc::{c_int, c_uint};

#[repr(C)]
pub struct xcb_connection_t {
    _private: [u8; 0],
}
#[repr(C)]
pub struct xcb_extension_t {
    _private: [u8; 0],
}

pub type xcb_window_t = u32;
pub type xcb_drawable_t = u32;
pub type xcb_gcontext_t = u32;
pub type xcb_visualid_t = u32;
pub type xcb_atom_t = u32;
pub type xcb_colormap_t = u32;
pub type xcb_shm_seg_t = u32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_void_cookie_t {
    pub sequence: c_uint,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_intern_atom_cookie_t {
    pub sequence: c_uint,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_get_input_focus_cookie_t {
    pub sequence: c_uint,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_shm_query_version_cookie_t {
    pub sequence: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_generic_event_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub pad: [u32; 7],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_generic_error_t {
    pub response_type: u8,
    pub error_code: u8,
    pub sequence: u16,
    pub resource_id: u32,
    pub minor_code: u16,
    pub major_code: u8,
    pub pad0: u8,
    pub full_sequence: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_format_t {
    pub depth: u8,
    pub bits_per_pixel: u8,
    pub scanline_pad: u8,
    pub pad0: [u8; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_screen_t {
    pub root: xcb_window_t,
    pub default_colormap: xcb_colormap_t,
    pub white_pixel: u32,
    pub black_pixel: u32,
    pub current_input_masks: u32,
    pub width_in_pixels: u16,
    pub height_in_pixels: u16,
    pub width_in_millimeters: u16,
    pub height_in_millimeters: u16,
    pub min_installed_maps: u16,
    pub max_installed_maps: u16,
    pub root_visual: xcb_visualid_t,
    pub backing_stores: u8,
    pub save_unders: u8,
    pub root_depth: u8,
    pub allowed_depths_len: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_setup_t {
    pub status: u8,
    pub pad0: u8,
    pub protocol_major_version: u16,
    pub protocol_minor_version: u16,
    pub length: u16,
    pub release_number: u32,
    pub resource_id_base: u32,
    pub resource_id_mask: u32,
    pub motion_buffer_size: u32,
    pub vendor_len: u16,
    pub maximum_request_length: u16,
    pub roots_len: u8,
    pub pixmap_formats_len: u8,
    pub image_byte_order: u8,
    pub bitmap_format_bit_order: u8,
    pub bitmap_format_scanline_unit: u8,
    pub bitmap_format_scanline_pad: u8,
    pub min_keycode: u8,
    pub max_keycode: u8,
    pub pad1: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_screen_iterator_t {
    pub data: *mut xcb_screen_t,
    pub rem: c_int,
    pub index: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_query_extension_reply_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub length: u32,
    pub present: u8,
    pub major_opcode: u8,
    pub first_event: u8,
    pub first_error: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_intern_atom_reply_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub length: u32,
    pub atom: xcb_atom_t,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_get_input_focus_reply_t {
    pub response_type: u8,
    pub revert_to: u8,
    pub sequence: u16,
    pub length: u32,
    pub focus: xcb_window_t,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_shm_query_version_reply_t {
    pub response_type: u8,
    pub shared_pixmaps: u8,
    pub sequence: u16,
    pub length: u32,
    pub major_version: u16,
    pub minor_version: u16,
    pub uid: u16,
    pub gid: u16,
    pub pixmap_format: u8,
    pub pad0: [u8; 15],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_shm_completion_event_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub drawable: xcb_drawable_t,
    pub minor_event: u16,
    pub major_event: u8,
    pub pad1: u8,
    pub shmseg: xcb_shm_seg_t,
    pub offset: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_expose_event_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub window: xcb_window_t,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub count: u16,
    pub pad1: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_configure_notify_event_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub event: xcb_window_t,
    pub window: xcb_window_t,
    pub above_sibling: xcb_window_t,
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub border_width: u16,
    pub override_redirect: u8,
    pub pad1: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_destroy_notify_event_t {
    pub response_type: u8,
    pub pad0: u8,
    pub sequence: u16,
    pub event: xcb_window_t,
    pub window: xcb_window_t,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_key_press_event_t {
    pub response_type: u8,
    pub detail: u8,
    pub sequence: u16,
    pub time: u32,
    pub root: xcb_window_t,
    pub event: xcb_window_t,
    pub child: xcb_window_t,
    pub root_x: i16,
    pub root_y: i16,
    pub event_x: i16,
    pub event_y: i16,
    pub state: u16,
    pub same_screen: u8,
    pub pad0: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_button_press_event_t {
    pub response_type: u8,
    pub detail: u8,
    pub sequence: u16,
    pub time: u32,
    pub root: xcb_window_t,
    pub event: xcb_window_t,
    pub child: xcb_window_t,
    pub root_x: i16,
    pub root_y: i16,
    pub event_x: i16,
    pub event_y: i16,
    pub state: u16,
    pub same_screen: u8,
    pub pad0: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_motion_notify_event_t {
    pub response_type: u8,
    pub detail: u8,
    pub sequence: u16,
    pub time: u32,
    pub root: xcb_window_t,
    pub event: xcb_window_t,
    pub child: xcb_window_t,
    pub root_x: i16,
    pub root_y: i16,
    pub event_x: i16,
    pub event_y: i16,
    pub state: u16,
    pub same_screen: u8,
    pub pad0: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_enter_notify_event_t {
    pub response_type: u8,
    pub detail: u8,
    pub sequence: u16,
    pub time: u32,
    pub root: xcb_window_t,
    pub event: xcb_window_t,
    pub child: xcb_window_t,
    pub root_x: i16,
    pub root_y: i16,
    pub event_x: i16,
    pub event_y: i16,
    pub state: u16,
    pub mode: u8,
    pub same_screen_focus: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct xcb_client_message_event_t {
    pub response_type: u8,
    pub format: u8,
    pub sequence: u16,
    pub window: xcb_window_t,
    pub type_: xcb_atom_t,
    pub data: [u32; 5],
}

pub const XCB_ATOM_PRIMARY: xcb_atom_t = 1;
pub const XCB_ATOM_STRING: xcb_atom_t = 31;
pub const XCB_ATOM_CARDINAL: xcb_atom_t = 6;
pub const XCB_ATOM_WM_NAME: xcb_atom_t = 39;
pub const XCB_ATOM_WM_CLASS: xcb_atom_t = 67;
pub const XCB_PROP_MODE_REPLACE: u8 = 0;
pub const XCB_IMAGE_FORMAT_Z_PIXMAP: u8 = 2;
pub const XCB_WINDOW_CLASS_INPUT_OUTPUT: u16 = 1;

pub const XCB_CW_BACK_PIXEL: u32 = 1 << 1;
pub const XCB_CW_BORDER_PIXEL: u32 = 1 << 3;
pub const XCB_CW_BIT_GRAVITY: u32 = 1 << 4;
pub const XCB_CW_EVENT_MASK: u32 = 1 << 11;
pub const XCB_GRAVITY_NORTH_WEST: u32 = 1;
pub const XCB_CONFIG_WINDOW_WIDTH: u16 = 4;
pub const XCB_CONFIG_WINDOW_HEIGHT: u16 = 8;

pub const XCB_EVENT_MASK_KEY_PRESS: u32 = 1;
pub const XCB_EVENT_MASK_KEY_RELEASE: u32 = 2;
pub const XCB_EVENT_MASK_BUTTON_PRESS: u32 = 4;
pub const XCB_EVENT_MASK_BUTTON_RELEASE: u32 = 8;
pub const XCB_EVENT_MASK_ENTER_WINDOW: u32 = 16;
pub const XCB_EVENT_MASK_LEAVE_WINDOW: u32 = 32;
pub const XCB_EVENT_MASK_POINTER_MOTION: u32 = 64;
pub const XCB_EVENT_MASK_EXPOSURE: u32 = 32768;
pub const XCB_EVENT_MASK_STRUCTURE_NOTIFY: u32 = 131072;
pub const XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY: u32 = 524288;
pub const XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT: u32 = 1048576;
pub const XCB_EVENT_MASK_FOCUS_CHANGE: u32 = 2097152;
pub const XCB_EVENT_MASK_PROPERTY_CHANGE: u32 = 4194304;

pub const XCB_EXPOSE: u8 = 12;
pub const XCB_DESTROY_NOTIFY: u8 = 17;
pub const XCB_CONFIGURE_NOTIFY: u8 = 22;
pub const XCB_CLIENT_MESSAGE: u8 = 33;
pub const XCB_KEY_PRESS: u8 = 2;
pub const XCB_KEY_RELEASE: u8 = 3;
pub const XCB_BUTTON_PRESS: u8 = 4;
pub const XCB_BUTTON_RELEASE: u8 = 5;
pub const XCB_MOTION_NOTIFY: u8 = 6;
pub const XCB_ENTER_NOTIFY: u8 = 7;
pub const XCB_LEAVE_NOTIFY: u8 = 8;

pub const XCB_SHM_COMPLETION: u8 = 0;
