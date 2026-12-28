use crate::*;

impl App {
    pub(super) fn render_hybrid(
        &mut self,
        mut custom: Option<&mut CustomPainter<'_>>,
    ) -> Result<bool> {
        if self.dirty.is_empty()
            && !self.hybrid.as_ref().unwrap().title_dirty
            && !self.hybrid.as_ref().unwrap().text_dirty
            && !self.solid_cards.iter().any(|card| card.dirty)
            && !self.overlay_dirty
            && !self.ghost_dirty
        {
            return Ok(false);
        }
        let q = self.queue.handle();
        let max_slots = self.resize_slot_limit();
        // During a layout change, child planes must not become visible one
        // at a time before the resized root surface is ready. Keep their
        // commits synchronized until the parent commit below.
        let resizing = self.dirty.layout_invalid();
        if resizing {
            let hybrid = self.hybrid.as_ref().unwrap();
            for plane in [
                hybrid.title.as_ref(),
                hybrid.text.as_ref(),
                hybrid.overlay.as_ref(),
                hybrid.ghost.as_ref(),
            ]
            .into_iter()
            .flatten()
            .chain(hybrid.panels.iter().flatten())
            {
                plane.subsurface.set_sync();
            }
        }
        let root = self.solid.is_none()
            || self.dirty.layout_invalid()
            || self.hybrid.as_ref().unwrap().background != self.background;
        let mut parent_commit = root;
        let shm = self.state.globals.shm.as_ref().unwrap();
        let title_bounds = Rect::new(0, 0, self.width, Self::TITLE_HEIGHT.min(self.height));
        for i in 0..self.solid_cards.len() {
            if !self.solid_cards[i].dirty {
                continue;
            }
            let color = self.solid_cards[i].color;
            let needs_buffer = self.solid_cards[i].attached_color != color
                && !self.solid_cards[i]
                    .buffers
                    .iter()
                    .any(|(cached, _)| *cached == color);
            let next = needs_buffer.then(|| self.pixel_buffer(color));
            let card = &mut self.solid_cards[i];
            if card.attached_color != color {
                if let Some(next) = next {
                    if card.buffers.len() >= 8 {
                        let (_, old) = card.buffers.remove(0);
                        old.destroy();
                    }
                    card.buffers.push((color, next));
                }
                let buffer = &card
                    .buffers
                    .iter()
                    .find(|(cached, _)| *cached == color)
                    .unwrap()
                    .1;
                card.surface.attach(Some(buffer), 0, 0);
                card.surface.damage_buffer(0, 0, 1, 1);
                card.surface.commit();
                card.attached_color = color;
            }
            for corner in 0..4 {
                let bounds = self.solid_cards[i].corner_bounds(corner);
                if self.solid_cards[i].corners[corner].is_none() {
                    let plane = self.make_plane(bounds, false);
                    // Card corners are children of the card, not the root.
                    plane.subsurface.set_desync();
                    self.solid_cards[i].corners[corner] = Some(plane);
                    parent_commit = true;
                }
                let card = &mut self.solid_cards[i];
                let plane = card.corners[corner].as_mut().unwrap();
                plane.surface.set_buffer_scale(self.text_scale as i32);
                let scale = self.text_scale;
                let w = card
                    .rect
                    .w
                    .checked_mul(scale)
                    .ok_or("card width overflow")?;
                let h = card
                    .rect
                    .h
                    .checked_mul(scale)
                    .ok_or("card height overflow")?;
                let corner_size = card
                    .radius
                    .checked_mul(scale)
                    .ok_or("card corner size overflow")?;
                let x = if corner % 2 == 1 {
                    -((w - corner_size) as i32)
                } else {
                    0
                };
                let y = if corner >= 2 {
                    -((h - corner_size) as i32)
                } else {
                    0
                };
                if !Self::render_plane(
                    plane,
                    Rect::new(0, 0, corner_size, corner_size),
                    160 + i * 16 + corner * 4,
                    shm,
                    &q,
                    max_slots,
                    |canvas| {
                        canvas.rounded_cutouts(
                            Rect::new(x, y, w, h),
                            corner_size,
                            card.color,
                            card.backdrop,
                        );
                    },
                )? {
                    return Ok(false);
                }
            }
            self.solid_cards[i].dirty = false;
        }
        if self.client_decorated() && self.hybrid.as_ref().unwrap().title_dirty {
            if self.hybrid.as_ref().unwrap().title.is_none() {
                let plane = self.make_plane(title_bounds, true);
                self.hybrid.as_mut().unwrap().title = Some(plane);
                parent_commit = true;
            }
            let plane = self.hybrid.as_mut().unwrap().title.as_mut().unwrap();
            plane.bounds = title_bounds;
            let title = if self.title_text_enabled {
                &self.title
            } else {
                ""
            };
            if !Self::render_plane(
                plane,
                title_bounds,
                16,
                shm,
                &q,
                max_slots,
                |canvas| {
                    Self::draw_frame(
                        canvas,
                        title_bounds.w,
                        title_bounds.h,
                        title,
                        Rect::new(0, 0, title_bounds.w, title_bounds.h),
                    );
                },
            )? {
                return Ok(false);
            }
            self.hybrid.as_mut().unwrap().title_dirty = false;
        } else if !self.client_decorated() && self.hybrid.as_ref().unwrap().title_dirty {
            if let Some(plane) = self.hybrid.as_mut().unwrap().title.as_ref() {
                plane.surface.attach(None, 0, 0);
                plane.surface.commit();
            }
            self.hybrid.as_mut().unwrap().title_dirty = false;
        }
        if !self.render_hybrid_panels(&mut custom, &mut parent_commit)? {
            return Ok(false);
        }
        if !self.render_hybrid_layers(&mut custom, &mut parent_commit)? {
            return Ok(false);
        }
        if root {
            let buffer = self.pixel_buffer(self.background);
            self.viewport
                .as_ref()
                .unwrap()
                .set_destination(self.width as i32, self.height as i32);
            self.surface.attach(Some(&buffer), 0, 0);
            self.surface.damage_buffer(0, 0, 1, 1);
            if let Some(old) = self.solid.replace(buffer) {
                old.destroy();
            }
            self.hybrid.as_mut().unwrap().background = self.background;
        }
        if parent_commit {
            self.surface.commit();
        }
        // Destroy only after the parent commit has installed the complete
        // replacement. Drain old release events before those slot IDs can be
        // reused by a later region-count increase.
        let active = self.hybrid.as_ref().unwrap().regions.len();
        if self.hybrid.as_ref().unwrap().panels.len() > active {
            for plane in self.hybrid.as_mut().unwrap().panels.drain(active..).flatten() {
                plane.destroy();
            }
            self.queue.roundtrip(&mut self.state)?;
        }
        if resizing {
            let hybrid = self.hybrid.as_ref().unwrap();
            for plane in [
                hybrid.title.as_ref(),
                hybrid.text.as_ref(),
                hybrid.overlay.as_ref(),
                hybrid.ghost.as_ref(),
            ]
            .into_iter()
            .flatten()
            .chain(hybrid.panels.iter().flatten())
            {
                plane.subsurface.set_desync();
            }
        }
        self.dirty.clear();
        Ok(true)
    }
}
