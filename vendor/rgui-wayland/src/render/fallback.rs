use crate::*;

impl App {
    pub(crate) fn render(&mut self) -> Result<bool> {
        if self.hybrid.is_some() {
            if self.hybrid_eligible() {
                return self.render_hybrid(None);
            }
            self.disable_hybrid();
        }
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        let q = self.queue.handle();
        let solid = !self.client_decorated()
            && self.texts.is_empty()
            && self.decorations.is_empty()
            && self.shapes.len() == usize::from(self.independent.is_some())
            && self.background.a == 255
            && self.single_pixel_available();
        if solid {
            let pixel = self.state.globals.pixel.as_ref().unwrap();
            let c = self.background;
            let buffer = pixel.create_u32_rgba_buffer(
                u32::from(c.r) * 0x01010101,
                u32::from(c.g) * 0x01010101,
                u32::from(c.b) * 0x01010101,
                u32::MAX,
                &q,
                usize::MAX,
            );
            if let Some(viewport) = &self.viewport {
                viewport.set_destination(self.width as i32, self.height as i32);
            }
            self.surface.attach(Some(&buffer), 0, 0);
            self.surface.damage_buffer(0, 0, 1, 1);
            self.surface.commit();
            if let Some(old) = self.solid.replace(buffer) {
                old.destroy();
            }
            self.dirty.clear();
            return Ok(true);
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(-1, -1);
        }
        let bytes = usize::try_from(self.width)?
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("frame size overflow")?;
        if bytes > i32::MAX as usize
            || self.width > i32::MAX as u32 / 4
            || self.height > i32::MAX as u32
        {
            return Err("frame too large for wl_shm".into());
        }
        // Existing buffers of a different size remain alive until their release events arrive.
        let id = if let Some(id) = self
            .slots
            .iter()
            .position(|s| !s.busy && s.width == self.width && s.height == self.height)
        {
            id
        } else if let Some(id) = self.slots.iter().position(|s| !s.busy) {
            let shm = self.state.globals.shm.as_ref().ok_or("wl_shm missing")?;
            let replacement = slot(shm, &q, bytes, self.width, self.height, id)?;
            self.slots[id].buffer.destroy();
            self.slots[id] = replacement;
            id
        } else {
            if self.slots.len() >= 4 {
                return Ok(false);
            }
            let shm = self.state.globals.shm.as_ref().ok_or("wl_shm missing")?;
            let id = self.slots.len();
            self.slots
                .push(slot(shm, &q, bytes, self.width, self.height, id)?);
            id
        };
        let bounds = self.bounds();
        let client_decorated = self.client_decorated();
        let first_frame = !self.slots[id].initialized;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if index == id {
                if first_frame {
                    slot.pending.content(bounds);
                }
                for &region in self.dirty.regions() {
                    slot.pending.content(region);
                }
            } else if slot.width == self.width && slot.height == self.height {
                for &region in self.dirty.regions() {
                    slot.pending.content(region);
                }
                if slot.pending.regions().len() > 32 {
                    slot.pending.clear();
                    slot.pending.content(bounds);
                }
            }
        }
        let s = &mut self.slots[id];
        let mut canvas =
            Canvas::new(&mut s.map, self.width, self.height).ok_or("invalid canvas")?;
        for &region in s.pending.regions() {
            canvas.clip(region);
            canvas.fill(bounds, self.background);
            for (index, shape) in self.shapes.iter().enumerate() {
                if self
                    .independent
                    .as_ref()
                    .is_some_and(|child| child.id == index)
                {
                    continue;
                }
                canvas.clip(region.intersect(shape.clip.unwrap_or(bounds)));
                canvas.fill(shape.rect, shape.color);
            }
            canvas.clip(region);
            for &shape in &self.decorations {
                shape.paint(&mut canvas, Rect::new(0, 0, 0, 0), 1);
            }
            for text in &self.texts {
                canvas.clip(region);
                if let Some(font) = text.font {
                    canvas.draw_text(&font, &text.value, text.x, text.y, text.color);
                } else {
                    canvas.text(text.x, text.y, &text.value, text.color, 2);
                }
            }
            if client_decorated {
                canvas.clip(region);
                Self::draw_frame(
                    &mut canvas,
                    self.width,
                    self.height,
                    if self.title_text_enabled {
                        &self.title
                    } else {
                        ""
                    },
                    region,
                );
            }
        }
        s.pending.clear(); // Preserve the region vector's capacity across frames.
        s.initialized = true;
        s.busy = true;
        self.surface.attach(Some(&s.buffer), 0, 0);
        let switching_from_solid = self.solid.is_some();
        for &rect in self.dirty.regions() {
            let rect = rect.intersect(self.bounds());
            self.surface
                .damage_buffer(rect.x, rect.y, rect.w as i32, rect.h as i32);
        }
        if switching_from_solid || first_frame {
            self.surface
                .damage_buffer(0, 0, self.width as i32, self.height as i32);
        }
        self.dirty.clear();
        self.surface.commit();
        if let Some(old) = self.solid.take() {
            old.destroy();
        }
        Ok(true)
    }
    pub(super) fn disable_hybrid(&mut self) {
        self.ghost_rect = None;
        self.ghost_dirty = false;
        for card in self.solid_cards.drain(..) {
            card.destroy();
        }
        if let Some(mut hybrid) = self.hybrid.take() {
            for plane in hybrid.panels.drain(..).flatten() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.overlay.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.ghost.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.text.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.title.take() {
                plane.destroy();
            }
            self.dirty.layout(self.bounds());
        }
    }
}
