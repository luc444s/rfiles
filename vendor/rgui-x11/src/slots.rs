use super::*;

impl App {
    pub(super) fn create_slot(&mut self, width: u32, height: u32) -> Result<Slot> {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("frame size overflow")?;
        if len > i32::MAX as usize {
            return Err("frame too large for X11 image transfer".into());
        }
        if let Some(shm) = self.shm {
            if shm.fd_attach {
                // MIT-SHM 1.2 fd passing over memfd matches Wayland's mapping
                // model and works where SysV shared memory is unavailable.
                let name = b"rgui-shm\0";
                let fd = unsafe {
                    libc::memfd_create(name.as_ptr() as *const libc::c_char, libc::MFD_CLOEXEC)
                };
                if fd >= 0 {
                    let sized = unsafe { libc::ftruncate(fd, len as libc::off_t) } == 0;
                    let ptr = if sized {
                        unsafe {
                            libc::mmap(
                                std::ptr::null_mut(),
                                len,
                                libc::PROT_READ | libc::PROT_WRITE,
                                libc::MAP_SHARED,
                                fd,
                                0,
                            )
                        }
                    } else {
                        libc::MAP_FAILED
                    };
                    if ptr != libc::MAP_FAILED {
                        let seg = unsafe { xcb_generate_id(self.conn) };
                        let err = unsafe {
                            let cookie = xcb_shm_attach_fd_checked(self.conn, seg, fd, 0);
                            xcb_request_check(self.conn, cookie)
                        };
                        if err.is_null() {
                            return Ok(Slot {
                                width,
                                height,
                                busy: false,
                                initialized: false,
                                pending: Dirty::default(),
                                backing: Backing::Shm {
                                    ptr: ptr as *mut u8,
                                    len,
                                    seg,
                                    cleanup: ShmCleanup::Fd,
                                },
                            });
                        }
                        unsafe {
                            libc::free(err as *mut c_void);
                            libc::munmap(ptr, len);
                        }
                        self.shm = None;
                    } else {
                        unsafe {
                            libc::close(fd);
                        }
                    }
                }
            } else {
                // SAFETY: sizes are checked; shmget/shmat return sentinel
                // errors which are tested below. The segment is owned here.
                let shmid =
                    unsafe { libc::shmget(libc::IPC_PRIVATE, len.max(1), libc::IPC_CREAT | 0o600) };
                if shmid >= 0 {
                    let ptr = unsafe { libc::shmat(shmid, std::ptr::null(), 0) };
                    if ptr != (-1isize) as *mut c_void {
                        let seg = unsafe { xcb_generate_id(self.conn) };
                        let err = unsafe {
                            let cookie = xcb_shm_attach_checked(self.conn, seg, shmid as u32, 0);
                            xcb_request_check(self.conn, cookie)
                        };
                        if err.is_null() {
                            return Ok(Slot {
                                width,
                                height,
                                busy: false,
                                initialized: false,
                                pending: Dirty::default(),
                                backing: Backing::Shm {
                                    ptr: ptr as *mut u8,
                                    len,
                                    seg,
                                    cleanup: ShmCleanup::Sysv(shmid),
                                },
                            });
                        }
                        unsafe {
                            libc::free(err as *mut c_void);
                            libc::shmdt(ptr);
                            libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut());
                        }
                        self.shm = None;
                    } else {
                        unsafe {
                            libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut());
                        }
                    }
                }
            }
        }
        Ok(Slot {
            width,
            height,
            busy: false,
            initialized: false,
            pending: Dirty::default(),
            backing: Backing::Cpu(vec![0; len]),
        })
    }

    pub(super) fn allocate_slot(&mut self, width: u32, height: u32) -> Result<Option<usize>> {
        // One reusable slot bounds mapped SHM to width×height×4 bytes. If it
        // is still owned by the server, the dirty region stays queued until
        // its completion event wakes the event loop.
        let max_slots = 1;
        if let Some(id) = self
            .slots
            .iter()
            .position(|s| !s.busy && s.width == width && s.height == height)
        {
            return Ok(Some(id));
        }
        if let Some(id) = self.slots.iter().position(|s| !s.busy) {
            let next = self.create_slot(width, height)?;
            self.slots[id].destroy(self.conn);
            self.slots[id] = next;
            return Ok(Some(id));
        }
        if self.slots.len() < max_slots {
            let next = self.create_slot(width, height)?;
            self.slots.push(next);
            return Ok(Some(self.slots.len() - 1));
        }
        Ok(None)
    }

    pub(super) fn paint_region(
        canvas: &mut Canvas<'_>,
        region: Rect,
        bounds: Rect,
        background: Color,
        shapes: &[Shape],
        decorations: &[Decoration],
        texts: &[Text],
    ) {
        canvas.clip(region);
        canvas.fill(bounds, background);
        for shape in shapes {
            canvas.clip(region.intersect(shape.clip.unwrap_or(bounds)));
            canvas.fill(shape.rect, shape.color);
        }
        canvas.clip(region);
        for &shape in decorations {
            shape.paint(canvas, Rect::new(0, 0, 0, 0), 1);
        }
        for text in texts {
            canvas.clip(region);
            if let Some(font) = text.font {
                canvas.draw_text(&font, &text.value, text.x, text.y, text.color);
            } else {
                canvas.text(text.x, text.y, &text.value, text.color, 2);
            }
        }
    }

    pub(super) fn send_shm_regions(&self, width: u32, height: u32, seg: u32, regions: &[Rect]) {
        let len = regions.len();
        for (i, &region) in regions.iter().enumerate() {
            let send_event = u8::from(i + 1 == len);
            unsafe {
                xcb_shm_put_image(
                    self.conn,
                    self.window,
                    self.gc,
                    width as u16,
                    height as u16,
                    region.x as u16,
                    region.y as u16,
                    region.w as u16,
                    region.h as u16,
                    region.x as i16,
                    region.y as i16,
                    self.depth,
                    XCB_IMAGE_FORMAT_Z_PIXMAP,
                    send_event,
                    seg,
                    0,
                );
            }
        }
    }

    pub(super) unsafe fn send_cpu_regions(&self, ptr: *const u8, width: u32, regions: &[Rect]) {
        let stride = (width as usize) * 4;
        for &region in regions {
            for row in region.y as usize..(region.y as usize + region.h as usize) {
                let offset = row * stride + region.x as usize * 4;
                unsafe {
                    xcb_put_image(
                        self.conn,
                        XCB_IMAGE_FORMAT_Z_PIXMAP,
                        self.window,
                        self.gc,
                        region.w as u16,
                        1,
                        region.x as i16,
                        row as i16,
                        0,
                        self.depth,
                        region.w * 4,
                        ptr.add(offset),
                    );
                }
            }
        }
    }
}
