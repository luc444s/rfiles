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
        let x = self
            .rect
            .x
            .saturating_sub(origin.x)
            .saturating_mul(scale as i32);
        let y = self
            .rect
            .y
            .saturating_sub(origin.y)
            .saturating_mul(scale as i32);
        let width = self.rect.w.saturating_mul(scale);
        let height = self.rect.h.saturating_mul(scale);
        if self.circle {
            canvas.circle(x, y, width.min(height), self.color);
        } else {
            canvas.rounded_rect(
                Rect::new(x, y, width, height),
                self.radius.saturating_mul(scale),
                self.color,
            );
        }
    }
}

pub(super) struct Text {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) value: String,
    pub(super) color: Color,
    pub(super) font: Option<Strike<'static>>,
}
impl Text {
    pub(super) fn bounds(&self, scale: u32) -> Rect {
        if let Some(font) = self.font {
            let s = i64::from(scale);
            if let Some((left, top, right, bottom)) = font.ink_bounds(&self.value) {
                let x0 = i64::from(self.x) + i64::from(left).div_euclid(s) - 1;
                let y0 = i64::from(self.y) + i64::from(top).div_euclid(s) - 1;
                let x1 = i64::from(self.x) + (i64::from(right) + s - 1).div_euclid(s) + 1;
                let y1 = i64::from(self.y) + (i64::from(bottom) + s - 1).div_euclid(s) + 1;
                let x0 = x0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let y0 = y0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let w = (x1 - i64::from(x0)).clamp(0, i64::from(u32::MAX)) as u32;
                let h = (y1 - i64::from(y0)).clamp(0, i64::from(u32::MAX)) as u32;
                return Rect::new(x0, y0, w, h);
            }
            let (w, h) = font.measure(&self.value);
            return Rect::new(
                self.x,
                self.y
                    .saturating_sub(i32::from(font.ascent()).div_euclid(scale as i32)),
                w.div_ceil(scale).max(1),
                h.div_ceil(scale).max(1),
            );
        }
        Rect::new(
            self.x,
            self.y,
            self.value
                .chars()
                .count()
                .saturating_mul(12)
                .min(i32::MAX as usize) as u32,
            14,
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct KeyEvent {
    pub(super) code: u32,
    pub(super) pressed: bool,
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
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
