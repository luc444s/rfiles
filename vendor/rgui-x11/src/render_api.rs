use super::*;

impl App {
    /// X11 has no single-pixel/viewporter subsurface protocol. Hybrid is not
    /// available and callers transparently use the raster path.
    pub fn enable_hybrid(&mut self) -> bool {
        false
    }

    pub fn set_hybrid_regions(&mut self, _regions: &[Rect]) -> bool {
        false
    }

    /// Fixed, non-overlapping custom paint regions (for example rfiles' top,
    /// sidebar, list and status panels). Each region is painted and clipped
    /// independently so scrolling content cannot leak into adjacent bars.
    pub fn set_paint_regions(&mut self, regions: &[Rect]) -> bool {
        if regions.is_empty() || regions.len() > 12 {
            return false;
        }
        let bounds = self.bounds();
        for (index, region) in regions.iter().enumerate() {
            if region.w == 0
                || region.h == 0
                || region.intersect(bounds) != *region
                || regions[..index].iter().any(|other| {
                    let intersection = region.intersect(*other);
                    intersection.w > 0 && intersection.h > 0
                })
            {
                return false;
            }
        }
        self.paint_regions.clear();
        self.paint_regions.extend_from_slice(regions);
        self.dirty.layout(bounds);
        true
    }

    pub fn request_repaint(&mut self, rect: Rect) {
        let rect = rect.intersect(self.bounds());
        if rect.w > 0 && rect.h > 0 {
            self.dirty.content(rect);
        }
    }

    pub fn request_layout(&mut self) {
        self.dirty.layout(self.bounds());
    }

    pub fn output_scale(&self) -> u32 {
        1
    }

    /// Logical dimensions of the X11 screen. X11 has no output scale model
    /// here, so pixels are logical pixels.
    pub fn output_logical_size(&self) -> Option<(u32, u32)> {
        if self.screen.is_null() {
            return None;
        }
        // SAFETY: screen is owned by the connection and valid until Drop.
        let screen = unsafe { &*self.screen };
        Some((
            u32::from(screen.width_in_pixels),
            u32::from(screen.height_in_pixels),
        ))
    }

    /// Change the logical window size, including before the first render.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || width > i16::MAX as u32 || height > i16::MAX as u32 {
            return;
        }
        if (width, height) == (self.width, self.height) {
            return;
        }
        self.width = width;
        self.height = height;
        self.dirty.layout(self.bounds());
        let values = [width, height];
        // SAFETY: window and connection are live; values contains the two
        // CARD32 values requested by CONFIGURE_WINDOW_WIDTH|HEIGHT.
        unsafe {
            xcb_configure_window(
                self.conn,
                self.window,
                XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT,
                values.as_ptr() as *const c_void,
            );
            xcb_flush(self.conn);
        }
    }

    pub fn set_compiled_text_scale(&mut self, scale: u32) -> bool {
        if !(1..=4).contains(&scale) || scale > 1 {
            return false;
        }
        self.text_scale = 1;
        true
    }

    /// X11 window managers own the title bar, so there is no toolkit inset.
    pub fn content_top(&self) -> i32 {
        0
    }

    pub fn set_overlay(&mut self, rect: Option<Rect>) -> bool {
        if rect.is_some_and(|r| r.w == 0 || r.h == 0 || r.intersect(self.bounds()) != r) {
            return false;
        }
        let old = std::mem::replace(&mut self.overlay_rect, rect);
        if old != rect {
            if let Some(old) = old {
                self.dirty.content(old);
            }
            if let Some(new) = rect {
                self.dirty.content(new);
            }
        }
        true
    }

    pub fn request_overlay_repaint(&mut self) {
        if let Some(rect) = self.overlay_rect {
            self.dirty.content(rect);
        }
    }

    pub fn set_ghost(&mut self, rect: Option<Rect>) -> bool {
        if rect.is_some_and(|r| r.w == 0 || r.h == 0 || r.intersect(self.bounds()) != r) {
            return false;
        }
        let old = std::mem::replace(&mut self.ghost_rect, rect);
        if old != rect {
            if let Some(old) = old {
                self.dirty.content(old);
            }
            if let Some(new) = rect {
                self.dirty.content(new);
            }
        }
        true
    }

    pub fn request_ghost_repaint(&mut self) {
        if let Some(rect) = self.ghost_rect {
            self.dirty.content(rect);
        }
    }

    /// Retained for API compatibility with `rgui-wayland`. The X11 backend
    /// always uses one shared-memory framebuffer slot and waits for its SHM
    /// completion before repainting, minimizing mapped memory by default.
    pub fn set_single_buffer(&mut self, _enabled: bool) {}

    pub fn set_release_idle_buffers(&mut self, delay: Option<Duration>) {
        self.idle_release_delay = delay;
        if delay.is_none() {
            self.idle_release_deadline = None;
        }
    }

    pub(super) fn note_frame(&mut self) {
        if let Some(delay) = self.idle_release_delay {
            self.idle_release_deadline = Some(Instant::now() + delay);
        }
    }

    /// Drop all mapped framebuffers once every slot has been released by the
    /// X server. Returns the number of mapped bytes released.
    pub fn release_idle_buffers(&mut self) -> usize {
        if self.slots.is_empty() || self.slots.iter().any(|slot| slot.busy) {
            return 0;
        }
        let mut freed = 0;
        for slot in self.slots.drain(..) {
            let mut slot = slot;
            freed += slot.destroy(self.conn);
        }
        freed
    }

    pub fn set_background(&mut self, color: Color) {
        if self.background != color {
            self.background = color;
            self.dirty.content(self.bounds());
        }
    }

    pub fn add_rect(&mut self, rect: Rect, color: Color) -> usize {
        let id = self.shapes.len();
        self.shapes.push(Shape {
            rect,
            color,
            clip: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        id
    }

    pub fn add_rounded_rect(&mut self, rect: Rect, radius: u32, color: Color) -> usize {
        let id = self.decorations.len();
        self.decorations.push(Decoration {
            rect,
            radius,
            color,
            circle: false,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        id
    }

    /// Kept for API compatibility with rgui-wayland; the raster fallback is
    /// always used on X11.
    pub fn add_solid_card(
        &mut self,
        _rect: Rect,
        _radius: u32,
        _color: Color,
        _backdrop: Color,
    ) -> Option<usize> {
        None
    }

    pub fn add_circle(&mut self, x: i32, y: i32, diameter: u32, color: Color) -> usize {
        let id = self.decorations.len();
        let rect = Rect::new(x, y, diameter, diameter);
        self.decorations.push(Decoration {
            rect,
            radius: diameter / 2,
            color,
            circle: true,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        id
    }

    pub fn set_decoration_color(&mut self, id: usize, color: Color) {
        if let Some(shape) = self.decorations.get_mut(id) {
            if shape.color != color {
                shape.color = color;
                let rect = shape.rect.intersect(self.bounds());
                self.dirty.content(rect);
            }
        }
    }

    pub fn add_text(&mut self, x: i32, y: i32, value: &str, color: Color) -> usize {
        let id = self.texts.len();
        let text = Text {
            x,
            y,
            value: value.to_owned(),
            color,
            font: None,
        };
        self.dirty
            .content(text.bounds(self.text_scale).intersect(self.bounds()));
        self.texts.push(text);
        id
    }

    pub fn add_compiled_text(
        &mut self,
        font: Strike<'static>,
        x: i32,
        y: i32,
        value: &str,
        color: Color,
    ) -> usize {
        let id = self.texts.len();
        let text = Text {
            x,
            y,
            value: value.to_owned(),
            color,
            font: Some(font),
        };
        self.dirty
            .content(text.bounds(self.text_scale).intersect(self.bounds()));
        self.texts.push(text);
        id
    }

    pub fn set_text(&mut self, id: usize, value: &str) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.value == value {
                return;
            }
            let old = text.bounds(self.text_scale);
            text.value.clear();
            text.value.push_str(value);
            let bounds = text.bounds(self.text_scale);
            self.dirty
                .content(old.union(bounds).intersect(self.bounds()));
        }
    }

    pub fn set_text_color(&mut self, id: usize, color: Color) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.color != color {
                text.color = color;
                let bounds = text.bounds(self.text_scale).intersect(self.bounds());
                self.dirty.content(bounds);
            }
        }
    }

    pub fn set_text_strike(&mut self, id: usize, font: Strike<'static>) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.font.is_none() {
                return;
            }
            let old = text.bounds(self.text_scale);
            text.font = Some(font);
            let changed = old.union(text.bounds(self.text_scale));
            self.dirty.content(changed.intersect(self.bounds()));
        }
    }

    pub fn add_independent_rect(&mut self, rect: Rect, color: Color) -> usize {
        self.add_rect(rect, color)
    }

    pub fn set_clip(&mut self, id: usize, clip: Rect) {
        if let Some(shape) = self.shapes.get_mut(id) {
            let old = shape.rect;
            shape.clip = Some(clip);
            self.dirty.content(old.intersect(self.bounds()));
        }
    }

    pub fn set_color(&mut self, id: usize, color: Color) {
        if let Some(shape) = self.shapes.get_mut(id) {
            if shape.color != color {
                shape.color = color;
                let rect = shape.rect.intersect(self.bounds());
                self.dirty.content(rect);
            }
        }
    }

    pub fn shape(&self, id: usize) -> Option<Shape> {
        self.shapes.get(id).copied()
    }

    pub fn single_pixel_available(&self) -> bool {
        false
    }

    pub fn print_render_diagnostics(&self) {
        let shm_slots = self
            .slots
            .iter()
            .filter(|s| matches!(s.backing, Backing::Shm { .. }))
            .count();
        let mut total = 0usize;
        let mut submitted = 0usize;
        let mut reusable = 0usize;
        eprintln!(
            "rgui_diag backend=x11 shm_available={} surfaces=1 subsurfaces=0 buffers={} single_pixel_buffers=0 shm_buffers={}",
            self.shm.is_some(),
            self.slots.len(),
            shm_slots
        );
        for (i, slot) in self.slots.iter().enumerate() {
            let bytes = slot.bytes();
            total += bytes;
            if slot.busy {
                submitted += bytes;
            } else {
                reusable += bytes;
            }
            let shm = matches!(slot.backing, Backing::Shm { .. });
            eprintln!(
                "rgui_diag buffer=fallback/{i} dimensions={}x{} stride={} format=argb8888 mapped_bytes={} busy={} initialized={} owner=plane mit_shm={}",
                slot.width,
                slot.height,
                slot.width * 4,
                bytes,
                slot.busy,
                slot.initialized,
                shm
            );
        }
        eprintln!(
            "rgui_diag shm_mapped_bytes={total} submitted_bytes={submitted} reusable_bytes={reusable}"
        );
    }
}
