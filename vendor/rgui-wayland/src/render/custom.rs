use crate::*;

impl App {
    pub(crate) fn render_custom(&mut self, paint: &mut CustomPainter<'_>) -> Result<bool> {
        if self.hybrid.is_some() {
            if self.hybrid_eligible() {
                return self.render_hybrid(Some(paint));
            }
            self.disable_hybrid();
        }
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        let bytes = usize::try_from(self.width)?
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("frame size overflow")?;
        if bytes > i32::MAX as usize {
            return Err("frame too large for wl_shm".into());
        }
        let q = self.queue.handle();
        let shm = self.state.globals.shm.as_ref().ok_or("wl_shm missing")?;
        let id = if let Some(id) = self
            .slots
            .iter()
            .position(|s| !s.busy && s.width == self.width && s.height == self.height)
        {
            id
        } else if let Some(id) = self.slots.iter().position(|s| !s.busy) {
            let next = slot(shm, &q, bytes, self.width, self.height, id)?;
            self.slots[id].buffer.destroy();
            self.slots[id] = next;
            id
        } else if self.slots.len() < if self.single_buffer { 1 } else { 4 } {
            let id = self.slots.len();
            self.slots
                .push(slot(shm, &q, bytes, self.width, self.height, id)?);
            id
        } else {
            return Ok(false);
        };
        let bounds = self.bounds();
        let slot = &mut self.slots[id];
        slot.map.fill(0);
        let mut canvas =
            Canvas::new(&mut slot.map, self.width, self.height).ok_or("invalid canvas")?;
        canvas.fill(bounds, self.background);
        paint(&mut canvas, bounds, 1);
        slot.initialized = true;
        slot.busy = true;
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface
            .damage_buffer(0, 0, self.width as i32, self.height as i32);
        self.surface.commit();
        self.dirty.clear();
        Ok(true)
    }
}
