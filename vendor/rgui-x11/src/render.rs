use super::*;

impl App {
    pub(super) fn render(&mut self) -> Result<bool> {
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        if self.width > i16::MAX as u32 || self.height > i16::MAX as u32 {
            return Err("window too large for X11 PutImage coordinates".into());
        }
        let (width, height) = (self.width, self.height);
        let Some(id) = self.allocate_slot(width, height)? else {
            return Ok(false);
        };
        let bounds = self.bounds();
        let regions: Vec<_> = self
            .dirty
            .regions()
            .iter()
            .map(|region| region.intersect(bounds))
            .filter(|region| region.w > 0 && region.h > 0)
            .collect();
        if regions.is_empty() {
            self.dirty.clear();
            return Ok(false);
        }
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if index == id {
                if !slot.initialized {
                    slot.pending.content(bounds);
                }
                for &region in &regions {
                    slot.pending.content(region);
                }
            } else if slot.width == width && slot.height == height {
                for &region in &regions {
                    slot.pending.content(region);
                }
                if slot.pending.regions().len() > 32 {
                    slot.pending.clear();
                    slot.pending.content(bounds);
                }
            }
        }
        // Keep the vector capacity with the slot and move it out only while
        // painting so the framebuffer and region list can be borrowed at once.
        let mut pending = std::mem::replace(&mut self.slots[id].pending, Dirty::default());
        if !self.slots[id].initialized {
            pending.content(bounds);
        }
        let painted = {
            let data = self.slots[id].data_mut();
            match Canvas::new(data, width, height) {
                Some(mut canvas) => {
                    for &region in pending.regions() {
                        Self::paint_region(
                            &mut canvas,
                            region,
                            bounds,
                            self.background,
                            &self.shapes,
                            &self.decorations,
                            &self.texts,
                        );
                    }
                    true
                }
                None => false,
            }
        };
        if !painted {
            self.slots[id].pending = pending;
            return Err("invalid framebuffer canvas".into());
        }
        let shm_seg = match &self.slots[id].backing {
            Backing::Shm { seg, .. } => Some(*seg),
            Backing::Cpu(_) => None,
        };
        if let Some(seg) = shm_seg {
            self.send_shm_regions(width, height, seg, pending.regions());
            self.slots[id].busy = true;
        } else if let Backing::Cpu(ref data) = self.slots[id].backing {
            unsafe { self.send_cpu_regions(data.as_ptr(), width, pending.regions()) };
            // XPutImage copies into the XCB output buffer during the call;
            // synchronize before allowing this CPU buffer to be overwritten.
            self.sync();
        }
        pending.clear();
        self.slots[id].pending = pending;
        self.slots[id].initialized = true;
        self.dirty.clear();
        self.note_frame();
        unsafe {
            xcb_flush(self.conn);
        }
        Ok(true)
    }

    pub(super) fn render_custom(&mut self, paint: &mut CustomPainter<'_>) -> Result<bool> {
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        if self.width > i16::MAX as u32 || self.height > i16::MAX as u32 {
            return Err("window too large for X11 PutImage coordinates".into());
        }
        let (width, height) = (self.width, self.height);
        let Some(id) = self.allocate_slot(width, height)? else {
            return Ok(false);
        };
        let bounds = self.bounds();
        let layout_invalid = self.dirty.layout_invalid();
        let mut pending = std::mem::replace(&mut self.slots[id].pending, Dirty::default());
        pending.clear();
        for &region in self.dirty.regions() {
            pending.content(region);
        }
        if pending.is_empty() {
            pending.content(bounds);
        }
        let background = self.background;
        let overlay = self.overlay_rect;
        let ghost = self.ghost_rect;
        let initialized = self.slots[id].initialized;
        let regions = std::mem::take(&mut self.paint_regions);
        let painted = {
            let data = self.slots[id].data_mut();
            let mut ok = true;
            if regions.is_empty() {
                if let Some(mut canvas) = Canvas::new(&mut *data, width, height) {
                    canvas.fill(bounds, background);
                    paint(&mut canvas, bounds, 1);
                } else {
                    ok = false;
                }
            } else {
                if layout_invalid || !initialized {
                    if let Some(mut canvas) = Canvas::new(&mut *data, width, height) {
                        canvas.fill(bounds, background);
                    } else {
                        ok = false;
                    }
                }
                if ok {
                    for &region in &regions {
                        let dirty = layout_invalid
                            || !initialized
                            || pending.regions().iter().any(|dirty| {
                                let intersection = dirty.intersect(region);
                                intersection.w > 0 && intersection.h > 0
                            });
                        if !dirty {
                            continue;
                        }
                        let Some(mut canvas) =
                            Canvas::new_subcanvas(&mut *data, width, height, region)
                        else {
                            ok = false;
                            break;
                        };
                        paint(&mut canvas, region, 1);
                    }
                }
            }
            if ok {
                if let Some(rect) = overlay {
                    if let Some(mut canvas) = Canvas::new_subcanvas(&mut *data, width, height, rect)
                    {
                        paint(&mut canvas, rect, 1);
                    } else {
                        ok = false;
                    }
                }
            }
            if ok {
                if let Some(rect) = ghost {
                    if let Some(mut canvas) = Canvas::new_subcanvas(&mut *data, width, height, rect)
                    {
                        paint(&mut canvas, rect, 1);
                    } else {
                        ok = false;
                    }
                }
            }
            ok
        };
        self.paint_regions = regions;
        if !painted {
            self.slots[id].pending = pending;
            return Err("invalid framebuffer canvas".into());
        }
        // Damage may have been accumulated before a shrink. Never submit
        // source coordinates outside the dimensions of this SHM segment.
        let damage: Vec<_> = pending
            .regions()
            .iter()
            .map(|region| region.intersect(bounds))
            .filter(|region| region.w > 0 && region.h > 0)
            .collect();
        if damage.is_empty() {
            self.slots[id].pending = pending;
            return Ok(false);
        }
        let shm_seg = match &self.slots[id].backing {
            Backing::Shm { seg, .. } => Some(*seg),
            Backing::Cpu(_) => None,
        };
        if let Some(seg) = shm_seg {
            self.send_shm_regions(width, height, seg, &damage);
            self.slots[id].busy = true;
        } else if let Backing::Cpu(ref data) = self.slots[id].backing {
            unsafe { self.send_cpu_regions(data.as_ptr(), width, &damage) };
            self.sync();
        }
        pending.clear();
        self.slots[id].pending = pending;
        self.slots[id].initialized = true;
        self.dirty.clear();
        self.note_frame();
        unsafe {
            xcb_flush(self.conn);
        }
        Ok(true)
    }

    pub fn benchmark_updates(
        &mut self,
        count: usize,
        update: impl FnMut(&mut Self, usize),
    ) -> Result<usize> {
        self.benchmark_updates_with_probe(count, update, |_| {})
    }

    pub fn benchmark_updates_with_probe(
        &mut self,
        count: usize,
        mut update: impl FnMut(&mut Self, usize),
        mut probe: impl FnMut(bool),
    ) -> Result<usize> {
        if self.close {
            return Err("window closed".into());
        }
        self.render()?;
        self.sync();
        self.pump_events()?;
        let mut commits = 0;
        for n in 0..count {
            self.pump_events()?;
            probe(true);
            update(self, n);
            let did_commit = self.render()?;
            probe(false);
            if did_commit {
                commits += 1;
            }
            self.sync();
            self.pump_events()?;
            if self.close {
                break;
            }
        }
        Ok(commits)
    }
}
