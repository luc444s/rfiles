use crate::*;

impl Dispatch<wl_buffer::WlBuffer, usize> for State {
    fn event(
        state: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        id: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.released.push(*id);
        }
    }
}

impl App {
    pub(super) fn hybrid_eligible(&self) -> bool {
        self.single_pixel_available()
            && self.state.globals.subcompositor.is_some()
            && self.state.globals.shm.is_some()
            && self.background.a == 255
            && self.shapes.len() == usize::from(self.independent.is_some())
            && self.texts.iter().all(|text| {
                text.color.a == 255
                    && (!self.client_decorated() || text.y >= Self::TITLE_HEIGHT as i32)
            })
    }
    pub(super) fn make_plane(&self, bounds: Rect, input: bool) -> Plane {
        let q = self.queue.handle();
        let compositor = self.state.globals.compositor.as_ref().unwrap();
        let surface = compositor.create_surface(&q, ());
        if !input {
            // An empty region makes transparent glyphs pointer-transparent:
            // the text label over the button must not steal its click.
            let region = compositor.create_region(&q, ());
            surface.set_input_region(Some(&region));
            region.destroy();
        }
        let subsurface = self
            .state
            .globals
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&surface, &self.surface, &q, ());
        subsurface.set_position(bounds.x, bounds.y);
        subsurface.set_desync();
        if self.dirty.layout_invalid() {
            subsurface.set_sync();
        }
        Plane {
            surface,
            subsurface,
            slots: Vec::new(),
            bounds,
            commits: 0,
            raster_pixels: 0,
        }
    }
    pub(super) fn text_bounds(&self) -> Rect {
        let mut bounds = Rect::new(0, 0, 0, 0);
        for text in &self.texts {
            let rect = text.bounds(self.text_scale).intersect(self.bounds());
            if rect.w == 0 || rect.h == 0 {
                continue;
            }
            bounds = if bounds.w == 0 {
                rect
            } else {
                bounds.union(rect)
            };
        }
        for shape in &self.decorations {
            if shape.solid_card.is_some() && self.hybrid.is_some() {
                continue;
            }
            let rect = shape.rect.intersect(self.bounds());
            if rect.w == 0 || rect.h == 0 {
                continue;
            }
            bounds = if bounds.w == 0 {
                rect
            } else {
                bounds.union(rect)
            };
        }
        bounds
    }
    pub(super) fn content_bounds_in(&self, region: Rect) -> Rect {
        let region = region.intersect(self.bounds());
        let mut bounds = Rect::new(0, 0, 0, 0);
        for rect in self.texts.iter().map(|t| t.bounds(self.text_scale)).chain(
            self.decorations
                .iter()
                .filter(|shape| shape.solid_card.is_none() || self.hybrid.is_none())
                .map(|shape| shape.rect),
        ) {
            let rect = rect.intersect(region);
            if rect.w != 0 && rect.h != 0 {
                bounds = if bounds.w == 0 {
                    rect
                } else {
                    bounds.union(rect)
                };
            }
        }
        bounds
    }
    pub(super) fn draw_content(
        canvas: &mut Canvas<'_>,
        bounds: Rect,
        scale: u32,
        decorations: &[Decoration],
        texts: &[Text],
    ) {
        for &shape in decorations {
            if shape.solid_card.is_some() {
                continue;
            }
            shape.paint(canvas, bounds, scale);
        }
        for text in texts {
            let x = text.x.saturating_sub(bounds.x).saturating_mul(scale as i32);
            let y = text.y.saturating_sub(bounds.y).saturating_mul(scale as i32);
            if let Some(font) = text.font {
                canvas.draw_text(&font, &text.value, x, y, text.color);
            } else {
                canvas.text(x, y, &text.value, text.color, 2 * scale);
            }
        }
    }
    pub(super) fn render_plane(
        plane: &mut Plane,
        bounds: Rect,
        base: usize,
        shm: &wl_shm::WlShm,
        q: &QueueHandle<State>,
        max_slots: usize,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) -> Result<bool> {
        let bytes = (bounds.w as usize)
            .checked_mul(bounds.h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("plane size overflow")?;
        if bytes > i32::MAX as usize || bounds.w > i32::MAX as u32 / 4 {
            return Err("plane too large for wl_shm".into());
        }
        let id = if let Some(id) = plane
            .slots
            .iter()
            .position(|s| !s.busy && s.width == bounds.w && s.height == bounds.h)
        {
            id
        } else if plane.slots.len() < max_slots {
            let id = plane.slots.len();
            plane
                .slots
                .push(slot(shm, q, bytes, bounds.w, bounds.h, base + id)?);
            id
        } else if let Some(id) = plane.slots.iter().position(|s| !s.busy) {
            let next = slot(shm, q, bytes, bounds.w, bounds.h, base + id)?;
            plane.slots[id].buffer.destroy();
            plane.slots[id] = next;
            id
        } else {
            return Ok(false);
        };
        let slot = &mut plane.slots[id];
        // A freshly ftruncate'd memfd reads as zero without committing any
        // physical pages. Do not fault transparent parts of sparse corner
        // strips or text planes merely to write the zeroes already there.
        if slot.initialized {
            slot.map.fill(0);
        }
        draw(&mut Canvas::new(&mut slot.map, bounds.w, bounds.h).ok_or("invalid plane canvas")?);
        slot.initialized = true;
        slot.busy = true;
        plane.surface.attach(Some(&slot.buffer), 0, 0);
        plane
            .surface
            .damage_buffer(0, 0, bounds.w as i32, bounds.h as i32);
        plane.surface.commit();
        plane.commits += 1;
        plane.raster_pixels += u64::from(bounds.w) * u64::from(bounds.h);
        Ok(true)
    }
    /// Partial repaint of an already initialized custom panel slot. The
    /// existing buffer is intentionally kept (not zeroed); the canvas is
    /// clipped to the damaged physical rectangle and only that region is
    /// submitted with damage_buffer. Falls back (returns false) when no
    /// reusable slot exists, e.g. after idle release or a resize.
    pub(super) fn render_plane_partial(
        plane: &mut Plane,
        bounds: Rect,
        damage: Rect,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) -> Result<bool> {
        if plane.slots.len() != 1 {
            return Ok(false);
        }
        let slot = &mut plane.slots[0];
        if slot.busy
            || !slot.initialized
            || slot.width != bounds.w
            || slot.height != bounds.h
            || damage.w == 0
            || damage.h == 0
            || damage.x < 0
            || damage.y < 0
            || (damage.x as u32).saturating_add(damage.w) > bounds.w
            || (damage.y as u32).saturating_add(damage.h) > bounds.h
        {
            return Ok(false);
        }
        let mut canvas =
            Canvas::new(&mut slot.map, bounds.w, bounds.h).ok_or("invalid partial plane canvas")?;
        canvas.clip(damage);
        draw(&mut canvas);
        slot.busy = true;
        plane.surface.attach(Some(&slot.buffer), 0, 0);
        plane
            .surface
            .damage_buffer(damage.x, damage.y, damage.w as i32, damage.h as i32);
        plane.surface.commit();
        plane.commits += 1;
        plane.raster_pixels += u64::from(damage.w) * u64::from(damage.h);
        Ok(true)
    }
}
