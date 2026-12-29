//! Shared retained scene, input and framebuffer-slot types.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct Decoration {
    pub(super) rect: Rect,
    pub(super) radius: u32,
    pub(super) color: Color,
    pub(super) circle: bool,
}
impl Decoration {
    pub(super) fn paint(self, canvas: &mut Canvas<'_>, origin: Rect, scale: u32) {
        rgui_draw::paint_decoration(
            canvas, self.rect, self.radius, self.color, self.circle, origin, scale,
        );
    }
}

#[derive(Clone, Copy)]
pub(super) struct KeyEvent {
    pub(super) code: u32,
    pub(super) pressed: bool,
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
    pub(super) caps: bool,
}

/// User input delivered by `App::run_state`. Key codes are Linux evdev codes.
#[derive(Clone, Debug)]
pub enum InputEvent {
    PointerDown {
        serial: u32,
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    PointerRight {
        x: f64,
        y: f64,
    },
    PointerMove {
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    PointerUp {
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    PointerLeave,
    TouchDown {
        serial: u32,
        x: f64,
        y: f64,
    },
    TouchMove {
        x: f64,
        y: f64,
    },
    TouchUp,
    TouchCancel,
    DragEnter {
        x: f64,
        y: f64,
        accepts: bool,
    },
    DragMove {
        x: f64,
        y: f64,
    },
    DragLeave,
    DropData {
        x: f64,
        y: f64,
        text: String,
        moved: bool,
    },
    DragFinished {
        moved: bool,
    },
    Scroll {
        x: f64,
        y: f64,
        dy: f64,
        ctrl: bool,
    },
    Key {
        code: u32,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        caps: bool,
    },
    Resize {
        width: u32,
        height: u32,
    },
}

pub(super) struct Atoms {
    pub(super) wm_protocols: u32,
    pub(super) wm_delete: u32,
    pub(super) net_wm_name: u32,
    pub(super) utf8_string: u32,
    pub(super) wm_class: u32,
    pub(super) motif_wm_hints: u32,
    pub(super) net_wm_moveresize: u32,
    pub(super) net_wm_state: u32,
    pub(super) net_wm_state_maximized_horz: u32,
    pub(super) net_wm_state_maximized_vert: u32,
    pub(super) wm_change_state: u32,
    pub(super) net_wm_pid: u32,
    pub(super) clipboard: u32,
    pub(super) targets: u32,
    pub(super) text_uri_list: u32,
    pub(super) text_plain_utf8: u32,
    pub(super) selection_property: u32,
    pub(super) xdnd_aware: u32,
    pub(super) xdnd_selection: u32,
    pub(super) xdnd_enter: u32,
    pub(super) xdnd_position: u32,
    pub(super) xdnd_status: u32,
    pub(super) xdnd_drop: u32,
    pub(super) xdnd_finished: u32,
    pub(super) xdnd_leave: u32,
    pub(super) xdnd_action_copy: u32,
    pub(super) xdnd_action_move: u32,
    pub(super) xdnd_action_list: u32,
    pub(super) xdnd_type_list: u32,
    pub(super) xdnd_drop_property: u32,
}

#[derive(Clone, Copy)]
pub(super) struct ShmInfo {
    pub(super) first_event: u8,
    pub(super) fd_attach: bool,
}

pub(super) enum ShmCleanup {
    Fd,
    Sysv(i32),
}

pub(super) enum Backing {
    Shm {
        ptr: *mut u8,
        len: usize,
        seg: u32,
        cleanup: ShmCleanup,
    },
    Cpu(Vec<u8>),
}

pub(super) struct Slot {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) busy: bool,
    pub(super) initialized: bool,
    pub(super) pending: Dirty,
    pub(super) backing: Backing,
}

impl Slot {
    pub(super) fn bytes(&self) -> usize {
        match &self.backing {
            Backing::Shm { len, .. } => *len,
            Backing::Cpu(v) => v.len(),
        }
    }
    pub(super) fn data_mut(&mut self) -> &mut [u8] {
        match &mut self.backing {
            // SAFETY: the SHM mapping lives as long as this slot, is sized to
            // `len`, and is only accessed from this single-threaded process.
            Backing::Shm { ptr, len, .. } => unsafe { std::slice::from_raw_parts_mut(*ptr, *len) },
            Backing::Cpu(v) => v.as_mut_slice(),
        }
    }
    /// Detach the server mapping, unmap locally and release the segment.
    pub(super) fn destroy(&mut self, conn: *mut xcb_connection_t) -> usize {
        let old = std::mem::replace(&mut self.backing, Backing::Cpu(Vec::new()));
        match old {
            Backing::Shm {
                ptr,
                len,
                seg,
                cleanup,
            } => {
                // SAFETY: `seg` was attached on this connection; ptr/len and
                // the cleanup token belong to the same mapping.
                unsafe {
                    xcb_shm_detach(conn, seg);
                    match cleanup {
                        ShmCleanup::Fd => {
                            // xcb_shm_attach_fd takes ownership of the fd and
                            // closes it after sending the request; closing it
                            // again here could hit an unrelated reused fd.
                            libc::munmap(ptr as *mut c_void, len);
                        }
                        ShmCleanup::Sysv(shmid) => {
                            libc::shmdt(ptr as *const c_void);
                            libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut());
                        }
                    }
                }
                len
            }
            Backing::Cpu(v) => {
                let n = v.len();
                drop(v);
                n
            }
        }
    }
}
