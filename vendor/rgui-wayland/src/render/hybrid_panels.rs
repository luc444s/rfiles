use crate::*;

impl App {
    pub(super) fn render_hybrid_panels(
        &mut self,
        custom: &mut Option<&mut CustomPainter<'_>>,
        parent_commit: &mut bool,
    ) -> Result<bool> {
        let q = self.queue.handle();
        let max_slots = self.resize_slot_limit();
        let shm = self.state.globals.shm.as_ref().unwrap();
        let text_bounds = self.text_bounds();
        if !self.hybrid.as_ref().unwrap().regions.is_empty() {
            let count = self.hybrid.as_ref().unwrap().regions.len();
            for index in 0..count {
                let region = self.hybrid.as_ref().unwrap().regions[index];
                let bounds = if custom.is_some() {
                    region.intersect(self.bounds())
                } else {
                    self.content_bounds_in(region)
                };
                if !self.hybrid.as_ref().unwrap().text_dirty
                    || (!self.dirty.layout_invalid()
                        && !self.dirty.regions().iter().any(|dirty| {
                            let intersect = dirty.intersect(region);
                            intersect.w != 0 && intersect.h != 0
                        }))
                {
                    continue;
                }
                if bounds.w == 0 || bounds.h == 0 {
                    if let Some(plane) = self.hybrid.as_mut().unwrap().panels[index].as_ref() {
                        plane.surface.attach(None, 0, 0);
                        plane.surface.commit();
                    }
                    continue;
                }
                if self.hybrid.as_ref().unwrap().panels[index].is_none() {
                    let plane = self.make_plane(bounds, false);
                    self.hybrid.as_mut().unwrap().panels[index] = Some(plane);
                    *parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().panels[index]
                    .as_mut()
                    .unwrap();
                plane.surface.set_buffer_scale(self.text_scale as i32);
                if plane.bounds.x != bounds.x || plane.bounds.y != bounds.y {
                    plane.subsurface.set_position(bounds.x, bounds.y);
                    *parent_commit = true;
                }
                plane.bounds = bounds;
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    bounds.w.checked_mul(scale).ok_or("panel width overflow")?,
                    bounds.h.checked_mul(scale).ok_or("panel height overflow")?,
                );
                if let Some(paint) = custom.as_deref_mut() {
                    // When possible repaint only the union of dirty rects
                    // clipped to this fixed panel instead of clearing and
                    // re-rasterizing the whole panel SHM buffer.
                    let partial = if self.dirty.layout_invalid() || self.dirty.regions().len() > 8 {
                        None
                    } else {
                        let mut union = Rect::new(0, 0, 0, 0);
                        for dirty in self.dirty.regions() {
                            let clipped = dirty.intersect(region);
                            if clipped.w != 0 && clipped.h != 0 {
                                union = if union.w == 0 {
                                    clipped
                                } else {
                                    union.union(clipped)
                                };
                            }
                        }
                        (union.w != 0 && union != region)
                            .then(|| {
                                let scale = scale as i64;
                                let x = (i64::from(union.x) - i64::from(bounds.x)) * scale;
                                let y = (i64::from(union.y) - i64::from(bounds.y)) * scale;
                                let w = i64::from(union.w) * scale;
                                let h = i64::from(union.h) * scale;
                                if x < 0 || y < 0 || w <= 0 || h <= 0 {
                                    Rect::new(0, 0, 0, 0)
                                } else {
                                    Rect::new(x as i32, y as i32, w as u32, h as u32)
                                }
                            })
                            .filter(|damage| damage.w != 0 && damage.h != 0)
                    };
                    let mut did_partial = false;
                    if let Some(damage) = partial {
                        let paint_ref = &mut *paint;
                        did_partial =
                            Self::render_plane_partial(plane, physical, damage, |canvas| {
                                paint_ref(canvas, bounds, scale)
                            })?;
                    }
                    if !did_partial {
                        let paint_ref = &mut *paint;
                        if !Self::render_plane(
                            plane,
                            physical,
                            40 + index * 4,
                            shm,
                            &q,
                            max_slots,
                            |canvas| {
                                paint_ref(canvas, bounds, scale);
                            },
                        )? {
                            return Ok(false);
                        }
                    }
                } else {
                    let texts = &self.texts;
                    let decorations = &self.decorations;
                    if !Self::render_plane(
                        plane,
                        physical,
                        40 + index * 4,
                        shm,
                        &q,
                        max_slots,
                        |canvas| {
                            canvas.clip(Rect::new(
                                (region.x - bounds.x).saturating_mul(scale as i32),
                                (region.y - bounds.y).saturating_mul(scale as i32),
                                region.w.saturating_mul(scale),
                                region.h.saturating_mul(scale),
                            ));
                            Self::draw_content(canvas, bounds, scale, decorations, texts);
                        },
                    )? {
                        return Ok(false);
                    }
                }
            }
            // Panels outside the new layout stay attached until all active
            // replacements have been painted. Detach them in the same
            // synchronized parent commit as the resized panels.
            if self.dirty.layout_invalid() {
                for plane in self.hybrid.as_ref().unwrap().panels[count..].iter().flatten() {
                    plane.surface.attach(None, 0, 0);
                    plane.surface.commit();
                    *parent_commit = true;
                }
            }
            self.hybrid.as_mut().unwrap().text_dirty = false;
        } else if text_bounds.w > 0 && text_bounds.h > 0 && self.hybrid.as_ref().unwrap().text_dirty
        {
            if self.hybrid.as_ref().unwrap().text.is_none() {
                let plane = self.make_plane(text_bounds, false);
                self.hybrid.as_mut().unwrap().text = Some(plane);
                *parent_commit = true;
            }
            let plane = self.hybrid.as_mut().unwrap().text.as_mut().unwrap();
            plane.surface.set_buffer_scale(self.text_scale as i32);
            if plane.bounds.x != text_bounds.x || plane.bounds.y != text_bounds.y {
                plane.subsurface.set_position(text_bounds.x, text_bounds.y);
                *parent_commit = true;
            }
            plane.bounds = text_bounds;
            let texts = &self.texts;
            let decorations = &self.decorations;
            let scale = self.text_scale;
            let physical = Rect::new(
                0,
                0,
                text_bounds
                    .w
                    .checked_mul(scale)
                    .ok_or("text plane width overflow")?,
                text_bounds
                    .h
                    .checked_mul(scale)
                    .ok_or("text plane height overflow")?,
            );
            if !Self::render_plane(
                plane,
                physical,
                32,
                shm,
                &q,
                max_slots,
                |canvas| {
                    Self::draw_content(canvas, text_bounds, scale, decorations, texts);
                },
            )? {
                return Ok(false);
            }
            self.hybrid.as_mut().unwrap().text_dirty = false;
        } else if text_bounds.w == 0 {
            if let Some(plane) = self.hybrid.as_mut().unwrap().text.as_ref() {
                plane.surface.attach(None, 0, 0);
                plane.surface.commit();
            }
            self.hybrid.as_mut().unwrap().text_dirty = false;
        }
        Ok(true)
    }
}
