use super::*;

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
    /// Opt into one background pixel, one optional button pixel, and at
    /// most two localized SHM planes (title and aggregate content text).
    /// Call after declaring the initial shapes/texts, before `run`.
    /// Returns false without changing the app if protocols are missing.
    pub fn enable_hybrid(&mut self) -> bool {
        if self.hybrid.is_some() || !self.hybrid_eligible() {
            return false;
        }
        self.hybrid = Some(Hybrid {
            title: None,
            text: None,
            overlay: None,
            ghost: None,
            regions: Vec::new(),
            panels: Vec::new(),
            title_dirty: true,
            text_dirty: true,
            background: self.background,
        });
        true
    }
    /// Optional non-overlapping content regions for large dashboards. Each
    /// region gets at most one shared SHM plane; all labels and decorations in
    /// that region are repainted together. Set before the first render.
    pub fn set_hybrid_regions(&mut self, regions: &[Rect]) -> bool {
        if regions.len() > 24
            || self
                .hybrid
                .as_ref()
                .is_none_or(|h| h.text.is_some() || h.panels.iter().any(Option::is_some))
        {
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
        let hybrid = self.hybrid.as_mut().unwrap();
        hybrid.regions.clear();
        hybrid.regions.extend_from_slice(regions);
        hybrid.panels.clear();
        hybrid.panels.resize_with(regions.len(), || None);
        hybrid.text_dirty = true;
        true
    }
    /// Replace the fixed repaint regions used by a custom-painted app.
    /// Existing panels are destroyed and old releases drained before new
    /// buffers can be created, so resizing cannot confuse release IDs.
    pub fn set_paint_regions(&mut self, regions: &[Rect]) -> bool {
        if regions.is_empty() || regions.len() > 12 || self.hybrid.is_none() {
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
        let had_panels = self
            .hybrid
            .as_ref()
            .is_some_and(|h| h.panels.iter().any(Option::is_some));
        if had_panels {
            self.overlay_rect = None;
            self.overlay_dirty = false;
            self.ghost_rect = None;
            self.ghost_dirty = false;
            if let Some(hybrid) = self.hybrid.as_mut() {
                for plane in hybrid.panels.drain(..).flatten() {
                    plane.destroy();
                }
                if let Some(overlay) = hybrid.overlay.take() {
                    overlay.destroy();
                }
                if let Some(ghost) = hybrid.ghost.take() {
                    ghost.destroy();
                }
            }
            if self.queue.roundtrip(&mut self.state).is_err() {
                return false;
            }
        }
        let hybrid = self.hybrid.as_mut().unwrap();
        hybrid.regions.clear();
        hybrid.regions.extend_from_slice(regions);
        hybrid.panels.clear();
        hybrid.panels.resize_with(regions.len(), || None);
        hybrid.text_dirty = true;
        self.dirty.layout(bounds);
        true
    }
    /// Mark a logical content rectangle dirty; custom painting is confined
    /// to the matching fixed region. Does not allocate or touch buffers.
    pub fn request_repaint(&mut self, rect: Rect) {
        let rect = rect.intersect(self.bounds());
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        self.dirty.content(rect);
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
    }
    pub fn request_layout(&mut self) {
        self.dirty.layout(self.bounds());
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
    }
    /// Largest advertised integer output scale (1 when no output reports one).
    /// For windows spanning outputs, callers should select the desired scale.
    pub fn output_scale(&self) -> u32 {
        self.state
            .outputs
            .iter()
            .map(|info| info.scale.max(1) as u32)
            .max()
            .unwrap_or(1)
    }
    /// Largest advertised logical output size (current or preferred mode
    /// divided by output scale). Returns `None` when no mode was reported.
    pub fn output_logical_size(&self) -> Option<(u32, u32)> {
        let mut best: Option<(u32, u32)> = None;
        for info in &self.state.outputs {
            let Some((width, height)) = info.current_mode.or(info.preferred_mode) else {
                continue;
            };
            let scale = info.scale.max(1) as u32;
            let logical_w = (width.max(1) as u32).div_ceil(scale);
            let logical_h = (height.max(1) as u32).div_ceil(scale);
            let area = u64::from(logical_w) * u64::from(logical_h);
            let best_area = best
                .map(|(w, h)| u64::from(w) * u64::from(h))
                .unwrap_or(0);
            if area > best_area {
                best = Some((logical_w, logical_h));
            }
        }
        best
    }
    /// Change the logical window size before the first render/commit.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        let bounds = self.bounds();
        self.dirty.layout(bounds);
        if let Some(hybrid) = &mut self.hybrid {
            hybrid.title_dirty = true;
            hybrid.text_dirty = true;
        }
    }
    /// Render compiled labels at native physical resolution on the localized
    /// hybrid text plane. Call before `run`; fallback raster uses scale 1.
    pub fn set_compiled_text_scale(&mut self, scale: u32) -> bool {
        if !(1..=4).contains(&scale) || (scale > 1 && self.hybrid.is_none()) {
            return false;
        }
        if self.text_scale != scale {
            self.text_scale = scale;
            self.dirty.layout(self.bounds());
            if let Some(h) = &mut self.hybrid {
                h.text_dirty = true;
            }
            for card in &mut self.solid_cards {
                card.dirty = true;
            }
        }
        true
    }
    /// Top inset occupied by the toolkit's client-side titlebar when the
    /// compositor does not provide server-side decorations (0 otherwise).
    pub fn content_top(&self) -> i32 {
        if self.client_decorated() {
            Self::TITLE_HEIGHT as i32
        } else {
            0
        }
    }
    /// Set one temporary grouped overlay above all content planes, used by
    /// custom-painted menus and dialogs. `None` destroys and reclaims it.
    pub fn set_overlay(&mut self, rect: Option<Rect>) -> bool {
        if rect.is_some_and(|r| r.w == 0 || r.h == 0 || r.intersect(self.bounds()) != r) {
            return false;
        }
        if self.overlay_rect == rect {
            return true;
        }
        self.destroy_overlay();
        self.overlay_rect = rect;
        self.overlay_dirty = rect.is_some();
        true
    }
    pub(super) fn destroy_overlay(&mut self) {
        let had = self.hybrid.as_ref().is_some_and(|h| h.overlay.is_some());
        if let Some(h) = self.hybrid.as_mut() {
            if let Some(plane) = h.overlay.take() {
                plane.destroy();
            }
        }
        if had && self.queue.roundtrip(&mut self.state).is_err() {
            // The connection will report the real error on the next dispatch.
        }
    }
    /// Repaint only the grouped overlay, without touching content panels.
    pub fn request_overlay_repaint(&mut self) {
        if self.overlay_rect.is_some() {
            self.overlay_dirty = true;
        }
    }
    /// One temporary drag ghost above all content planes. Changing only the
    /// position (same size) moves the existing subsurface without destroying
    /// its SHM buffers; a new size recreates it. `None` destroys it.
    pub fn set_ghost(&mut self, rect: Option<Rect>) -> bool {
        if self.hybrid.is_none() {
            return rect.is_none();
        }
        if rect.is_some_and(|r| r.w == 0 || r.h == 0 || r.intersect(self.bounds()) != r) {
            return false;
        }
        if self.ghost_rect == rect {
            return true;
        }
        let size_changed = match (self.ghost_rect, rect) {
            (Some(old), Some(new)) => old.w != new.w || old.h != new.h,
            _ => true,
        };
        if size_changed {
            self.destroy_ghost();
        }
        self.ghost_rect = rect;
        self.ghost_dirty = rect.is_some();
        true
    }
    pub(super) fn destroy_ghost(&mut self) {
        let had = self.hybrid.as_ref().is_some_and(|h| h.ghost.is_some());
        if let Some(h) = self.hybrid.as_mut() {
            if let Some(plane) = h.ghost.take() {
                plane.destroy();
            }
        }
        if had && self.queue.roundtrip(&mut self.state).is_err() {
            // The connection will report the real error on the next dispatch.
        }
    }
    /// Repaint only the drag ghost plane without touching content panels.
    pub fn request_ghost_repaint(&mut self) {
        if self.ghost_rect.is_some() {
            self.ghost_dirty = true;
        }
    }
    /// Keep at most one SHM slot per plane. If the compositor still owns it,
    /// rendering is deferred until `wl_buffer.release`; this minimizes memory
    /// for event-driven applications at the cost of one frame of latency.
    pub fn set_single_buffer(&mut self, enabled: bool) {
        self.single_buffer = enabled;
    }
    /// Release SHM buffers after `delay` without a new frame. The one-shot
    /// deadline runs in `run_state` through the existing poll timeout, so an
    /// idle process performs no periodic wakeups. Buffers are only dropped
    /// after their `wl_buffer.release`; the next repaint allocates and paints
    /// a fresh buffer on demand. `None` disables the policy.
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
    /// Drop every released SHM slot and its memfd backing. Planes with a slot
    /// still owned by the compositor are left untouched, preserving release
    /// IDs; clearing a whole plane keeps slot IDs and accounting consistent.
    /// Returns the number of mapped SHM bytes released.
    pub fn release_idle_buffers(&mut self) -> usize {
        let mut freed = 0;
        fn clear_plane(plane: &mut Plane, freed: &mut usize) {
            if plane.slots.is_empty() || plane.slots.iter().any(|slot| slot.busy) {
                return;
            }
            for slot in plane.slots.drain(..) {
                *freed += slot.map.len();
                slot.buffer.destroy();
            }
        }
        if !self.slots.is_empty() && self.slots.iter().all(|slot| !slot.busy) {
            for slot in self.slots.drain(..) {
                freed += slot.map.len();
                slot.buffer.destroy();
            }
        }
        if let Some(hybrid) = &mut self.hybrid {
            if let Some(plane) = &mut hybrid.title {
                clear_plane(plane, &mut freed);
            }
            if let Some(plane) = &mut hybrid.text {
                clear_plane(plane, &mut freed);
            }
            if let Some(plane) = &mut hybrid.overlay {
                clear_plane(plane, &mut freed);
            }
            if let Some(plane) = &mut hybrid.ghost {
                clear_plane(plane, &mut freed);
            }
            for plane in hybrid.panels.iter_mut().flatten() {
                clear_plane(plane, &mut freed);
            }
        }
        for card in &mut self.solid_cards {
            for plane in card.corners.iter_mut().flatten() {
                clear_plane(plane, &mut freed);
            }
        }
        freed
    }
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
        let mut canvas = Canvas::new(&mut slot.map, bounds.w, bounds.h)
            .ok_or("invalid partial plane canvas")?;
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
    pub(super) fn render_hybrid(&mut self, mut custom: Option<&mut CustomPainter<'_>>) -> Result<bool> {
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
        let root = self.solid.is_none()
            || self.dirty.layout_invalid()
            || self.hybrid.as_ref().unwrap().background != self.background;
        let mut parent_commit = root;
        let shm = self.state.globals.shm.as_ref().unwrap();
        let text_bounds = self.text_bounds();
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
                    if self.single_buffer { 1 } else { 4 },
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
                if self.single_buffer { 1 } else { 4 },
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
                    parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().panels[index]
                    .as_mut()
                    .unwrap();
                plane.surface.set_buffer_scale(self.text_scale as i32);
                if plane.bounds.x != bounds.x || plane.bounds.y != bounds.y {
                    plane.subsurface.set_position(bounds.x, bounds.y);
                    parent_commit = true;
                }
                plane.bounds = bounds;
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    bounds.w.checked_mul(scale).ok_or("panel width overflow")?,
                    bounds.h.checked_mul(scale).ok_or("panel height overflow")?,
                );
                let max_slots = if self.single_buffer { 1 } else { 4 };
                if let Some(paint) = custom.as_deref_mut() {
                    // When possible repaint only the union of dirty rects
                    // clipped to this fixed panel instead of clearing and
                    // re-rasterizing the whole panel SHM buffer.
                    let partial = if self.dirty.layout_invalid()
                        || self.dirty.regions().len() > 8
                    {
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
                        (union.w != 0 && union != region).then(|| {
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
                        did_partial = Self::render_plane_partial(
                            plane,
                            physical,
                            damage,
                            |canvas| paint_ref(canvas, bounds, scale),
                        )?;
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
            self.hybrid.as_mut().unwrap().text_dirty = false;
        } else if text_bounds.w > 0 && text_bounds.h > 0 && self.hybrid.as_ref().unwrap().text_dirty
        {
            if self.hybrid.as_ref().unwrap().text.is_none() {
                let plane = self.make_plane(text_bounds, false);
                self.hybrid.as_mut().unwrap().text = Some(plane);
                parent_commit = true;
            }
            let plane = self.hybrid.as_mut().unwrap().text.as_mut().unwrap();
            plane.surface.set_buffer_scale(self.text_scale as i32);
            if plane.bounds.x != text_bounds.x || plane.bounds.y != text_bounds.y {
                plane.subsurface.set_position(text_bounds.x, text_bounds.y);
                parent_commit = true;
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
                if self.single_buffer { 1 } else { 4 },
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
        if self.ghost_dirty {
            let paint = custom.as_mut().map(|paint| &mut **paint);
            if let (Some(ghost_rect), Some(paint)) = (self.ghost_rect, paint) {
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    ghost_rect
                        .w
                        .checked_mul(scale)
                        .ok_or("ghost width overflow")?,
                    ghost_rect
                        .h
                        .checked_mul(scale)
                        .ok_or("ghost height overflow")?,
                );
                if self.hybrid.as_ref().unwrap().ghost.is_none() {
                    let plane = self.make_plane(ghost_rect, false);
                    self.hybrid.as_mut().unwrap().ghost = Some(plane);
                    parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().ghost.as_mut().unwrap();
                plane.surface.set_buffer_scale(scale as i32);
                if plane.bounds.x != ghost_rect.x || plane.bounds.y != ghost_rect.y {
                    plane
                        .subsurface
                        .set_position(ghost_rect.x, ghost_rect.y);
                    parent_commit = true;
                }
                plane.bounds = ghost_rect;
                if !Self::render_plane(
                    plane,
                    physical,
                    140,
                    shm,
                    &q,
                    if self.single_buffer { 1 } else { 4 },
                    |canvas| paint(canvas, ghost_rect, scale),
                )? {
                    return Ok(false);
                }
            }
            self.ghost_dirty = false;
        }
        if self.overlay_dirty {
            if let (Some(overlay_rect), Some(paint)) = (self.overlay_rect, custom) {
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    overlay_rect
                        .w
                        .checked_mul(scale)
                        .ok_or("overlay width overflow")?,
                    overlay_rect
                        .h
                        .checked_mul(scale)
                        .ok_or("overlay height overflow")?,
                );
                if self.hybrid.as_ref().unwrap().overlay.is_none() {
                    let plane = self.make_plane(overlay_rect, false);
                    self.hybrid.as_mut().unwrap().overlay = Some(plane);
                    parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().overlay.as_mut().unwrap();
                plane.surface.set_buffer_scale(scale as i32);
                if plane.bounds.x != overlay_rect.x || plane.bounds.y != overlay_rect.y {
                    plane
                        .subsurface
                        .set_position(overlay_rect.x, overlay_rect.y);
                    parent_commit = true;
                }
                plane.bounds = overlay_rect;
                if !Self::render_plane(
                    plane,
                    physical,
                    136,
                    shm,
                    &q,
                    if self.single_buffer { 1 } else { 4 },
                    |canvas| paint(canvas, overlay_rect, scale),
                )? {
                    return Ok(false);
                }
                self.overlay_dirty = false;
            }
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
        self.dirty.clear();
        Ok(true)
    }
    pub(super) fn release_slot(&mut self, id: usize) {
        let slot = match id {
            0..=15 => self.slots.get_mut(id),
            16..=19 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.title.as_mut())
                .and_then(|p| p.slots.get_mut(id - 16)),
            32..=35 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.text.as_mut())
                .and_then(|p| p.slots.get_mut(id - 32)),
            40..=135 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.panels.get_mut((id - 40) / 4))
                .and_then(Option::as_mut)
                .and_then(|p| p.slots.get_mut((id - 40) % 4)),
            136..=139 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.overlay.as_mut())
                .and_then(|p| p.slots.get_mut(id - 136)),
            140..=143 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.ghost.as_mut())
                .and_then(|p| p.slots.get_mut(id - 140)),
            160..=287 => self
                .solid_cards
                .get_mut((id - 160) / 16)
                .and_then(|card| card.corners[((id - 160) % 16) / 4].as_mut())
                .and_then(|p| p.slots.get_mut((id - 160) % 4)),
            _ => None,
        };
        if let Some(slot) = slot {
            slot.busy = false;
        }
    }
    pub fn set_background(&mut self, color: Color) {
        if self.background != color {
            for card in &mut self.solid_cards {
                if card.follows_root {
                    card.backdrop = color;
                    card.dirty = true;
                }
            }
            self.background = color;
            self.dirty.content(self.bounds());
        }
    }
    pub fn add_rect(&mut self, rect: Rect, color: Color) -> usize {
        self.shapes.push(Shape {
            rect,
            color,
            clip: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        self.shapes.len() - 1
    }
    /// Add a retained antialiased rounded rectangle to the shared content
    /// plane. Returns an ID for `set_decoration_color`.
    pub fn add_rounded_rect(&mut self, rect: Rect, radius: u32, color: Color) -> usize {
        let id = self.decorations.len();
        self.decorations.push(Decoration {
            rect,
            radius,
            color,
            circle: false,
            solid_card: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    /// An opaque rounded card over an opaque uniform backdrop. One single-pixel
    /// buffer stretches over its body; only four radius-sized corner squares
    /// use SHM. Can be recolored through `set_decoration_color`. Returns the
    /// decoration ID, or `None` when fallback raster is required.
    /// Call before the first render so content planes stack above it.
    pub fn add_solid_card(
        &mut self,
        rect: Rect,
        radius: u32,
        color: Color,
        backdrop: Color,
    ) -> Option<usize> {
        if self.solid_cards.len() >= 8
            || self.hybrid.is_none()
            || self.solid.is_some()
            || color.a != 255
            || backdrop.a != 255
            || radius == 0
            || radius > rect.w / 2
            || radius > rect.h / 2
            || rect.w == 0
            || rect.h == 0
            || rect.intersect(self.bounds()) != rect
            || self.state.globals.subcompositor.is_none()
            || !self.single_pixel_available()
        {
            return None;
        }
        let q = self.queue.handle();
        let compositor = self.state.globals.compositor.as_ref().unwrap();
        let surface = compositor.create_surface(&q, ());
        let region = compositor.create_region(&q, ());
        surface.set_input_region(Some(&region));
        region.destroy();
        let subsurface = self
            .state
            .globals
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&surface, &self.surface, &q, ());
        subsurface.set_position(rect.x, rect.y);
        subsurface.set_desync();
        let viewport = self
            .state
            .globals
            .viewporter
            .as_ref()
            .unwrap()
            .get_viewport(&surface, &q, ());
        viewport.set_destination(rect.w as i32, rect.h as i32);
        let buffer = self.pixel_buffer(color);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
        self.surface.commit();
        let card_index = self.solid_cards.len();
        let decoration = self.decorations.len();
        self.solid_cards.push(SolidCard {
            surface,
            subsurface,
            viewport,
            buffers: vec![(color, buffer)],
            attached_color: color,
            rect,
            radius,
            color,
            backdrop,
            follows_root: backdrop == self.background,
            corners: [None, None, None, None],
            dirty: true,
        });
        self.decorations.push(Decoration {
            rect,
            radius,
            color,
            circle: false,
            solid_card: Some(card_index),
        });
        self.dirty.content(rect);
        Some(decoration)
    }
    /// Add a circular decoration; `x, y` are its top-left, not its center.
    pub fn add_circle(&mut self, x: i32, y: i32, diameter: u32, color: Color) -> usize {
        let id = self.decorations.len();
        let rect = Rect::new(x, y, diameter, diameter);
        self.decorations.push(Decoration {
            rect,
            radius: diameter / 2,
            color,
            circle: true,
            solid_card: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    /// Recolor a decoration without touching the single-pixel background.
    pub fn set_decoration_color(&mut self, id: usize, color: Color) {
        if let Some(shape) = self.decorations.get_mut(id) {
            if shape.color != color {
                shape.color = color;
                if let Some(card_index) = shape.solid_card {
                    let card = &mut self.solid_cards[card_index];
                    card.color = color;
                    card.dirty = true;
                } else {
                    self.dirty.content(shape.rect.intersect(self.bounds()));
                    if let Some(h) = &mut self.hybrid {
                        h.text_dirty = true;
                    }
                }
            }
        }
    }
    /// Retained bitmap text; IDs are separate from rectangle IDs. ASCII
    /// letters/digits/basic punctuation; other characters become '?'.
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
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    /// Opt-in compiled text. `y` is the baseline; `font` must outlive the app.
    /// Select an exact physical-pixel strike using `Font::strike`.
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
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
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
            if let Some(h) = &mut self.hybrid {
                h.text_dirty = true;
            }
        }
    }
    pub fn set_text_color(&mut self, id: usize, color: Color) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.color != color {
                text.color = color;
                self.dirty
                    .content(text.bounds(self.text_scale).intersect(self.bounds()));
                if let Some(h) = &mut self.hybrid {
                    h.text_dirty = true;
                }
            }
        }
    }
    /// Switch an existing compiled label to another precompiled physical size.
    /// Clients should call this when the output scale changes.
    pub fn set_text_strike(&mut self, id: usize, font: Strike<'static>) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.font.is_none() {
                return;
            }
            let old = text.bounds(self.text_scale);
            text.font = Some(font);
            let changed = old.union(text.bounds(self.text_scale));
            self.dirty.content(changed.intersect(self.bounds()));
            if let Some(h) = &mut self.hybrid {
                h.text_dirty = true;
            }
        }
    }
    /// One opaque, independently updated rectangle above the raster parent.
    /// Falls back to the parent when a required global is absent. A single
    /// subsurface is intentionally supported: it is not a per-widget strategy.
    pub fn add_independent_rect(&mut self, rect: Rect, color: Color) -> usize {
        if self.independent.is_some()
            || color.a != 255
            || rect.w == 0
            || rect.h == 0
            || (self.client_decorated() && rect.y < Self::TITLE_HEIGHT as i32)
            || rect.w > i32::MAX as u32
            || rect.h > i32::MAX as u32
            || rect.intersect(self.bounds()) != rect
            || self.state.globals.subcompositor.is_none()
            || !self.single_pixel_available()
        {
            return self.add_rect(rect, color);
        }
        let q = self.queue.handle();
        let surface = self
            .state
            .globals
            .compositor
            .as_ref()
            .unwrap()
            .create_surface(&q, ());
        let subsurface = self
            .state
            .globals
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&surface, &self.surface, &q, ());
        subsurface.set_position(rect.x, rect.y);
        subsurface.set_desync();
        let viewport = self
            .state
            .globals
            .viewporter
            .as_ref()
            .unwrap()
            .get_viewport(&surface, &q, ());
        viewport.set_destination(rect.w as i32, rect.h as i32);
        let buffer = self.pixel_buffer(color);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
        let id = self.shapes.len();
        self.shapes.push(Shape {
            rect,
            color,
            clip: None,
        });
        self.state.independent_surface = Some((surface.clone(), rect));
        self.independent = Some(Independent {
            surface,
            subsurface,
            viewport,
            buffers: vec![(color, buffer)],
            id,
        });
        // Apply the initial synchronized child state; subsequent commits are
        // desynchronized and do not wake or redraw the parent.
        self.surface.commit();
        id
    }
    pub(super) fn demote_independent(&mut self, id: usize) {
        if self.independent.as_ref().is_none_or(|child| child.id != id) {
            return;
        }
        let child = self.independent.take().unwrap();
        self.state.independent_surface = None;
        for (_, buffer) in child.buffers {
            buffer.destroy();
        }
        child.viewport.destroy();
        child.subsurface.destroy();
        child.surface.destroy();
        self.dirty.content(self.shapes[id].rect);
    }
    pub fn set_clip(&mut self, id: usize, clip: Rect) {
        self.demote_independent(id);
        if let Some(shape) = self.shapes.get_mut(id) {
            let old = shape.rect;
            shape.clip = Some(clip);
            self.dirty.content(old.intersect(self.bounds()));
        }
    }
    pub fn set_color(&mut self, id: usize, color: Color) {
        if color.a != 255 {
            self.demote_independent(id);
        }
        if let Some(shape) = self.shapes.get_mut(id) {
            if shape.color != color {
                shape.color = color;
                if self
                    .independent
                    .as_ref()
                    .is_some_and(|child| child.id == id)
                {
                    if !self
                        .independent
                        .as_ref()
                        .unwrap()
                        .buffers
                        .iter()
                        .any(|(c, _)| *c == color)
                    {
                        let next = self.pixel_buffer(color);
                        let child = self.independent.as_mut().unwrap();
                        if child.buffers.len() >= 8 {
                            let (_, old) = child.buffers.remove(0);
                            old.destroy();
                        }
                        child.buffers.push((color, next));
                    }
                    let child = self.independent.as_ref().unwrap();
                    let buffer = &child.buffers.iter().find(|(c, _)| *c == color).unwrap().1;
                    child.surface.attach(Some(buffer), 0, 0);
                    child.surface.damage_buffer(0, 0, 1, 1);
                    child.surface.commit();
                    return;
                }
                self.dirty.content(shape.rect.intersect(self.bounds()));
            }
        }
    }
    /// On-demand diagnostics; never invoked from the normal render loop.
    /// `busy` means not yet processed as released by this client. A release
    /// already queued in State is reported separately, not as reusable.
    pub fn print_render_diagnostics(&self) {
        let h = self.hybrid.as_ref();
        let planes = h.map_or(0, |h| {
            usize::from(h.title.is_some())
                + usize::from(h.text.is_some())
                + h.panels.iter().filter(|p| p.is_some()).count()
        }) + self
            .solid_cards
            .iter()
            .flat_map(|c| c.corners.iter())
            .filter(|p| p.is_some())
            .count();
        let shm = self.slots.len()
            + h.map_or(0, |h| {
                h.title.as_ref().map_or(0, |p| p.slots.len())
                    + h.text.as_ref().map_or(0, |p| p.slots.len())
                    + h.panels
                        .iter()
                        .flatten()
                        .map(|p| p.slots.len())
                        .sum::<usize>()
            })
            + self
                .solid_cards
                .iter()
                .flat_map(|c| c.corners.iter())
                .flatten()
                .map(|p| p.slots.len())
                .sum::<usize>();
        let pixels = usize::from(self.solid.is_some())
            + self.independent.as_ref().map_or(0, |i| i.buffers.len())
            + self.solid_cards.len();
        eprintln!("rgui_diag surfaces={} subsurfaces={} buffers={} single_pixel_buffers={} shm_buffers={} root_single_pixel={} independent_single_pixel={} shm_pools_live=0",
            1 + planes + usize::from(self.independent.is_some()) + self.solid_cards.len(),
            planes + usize::from(self.independent.is_some()) + self.solid_cards.len(),
            shm + pixels, pixels, shm,
            self.solid.is_some(), self.independent.is_some());
        let mut total = 0usize;
        let mut reusable = 0usize;
        let mut submitted = 0usize;
        let mut report = |name: &str,
                          bounds: Rect,
                          slots: &[Slot],
                          base: usize,
                          commits: u64,
                          raster_pixels: u64| {
            let bytes: usize = slots.iter().map(|s| s.map.len()).sum();
            total += bytes;
            for (i, slot) in slots.iter().enumerate() {
                if slot.busy {
                    submitted += slot.map.len();
                } else {
                    reusable += slot.map.len();
                }
                eprintln!("rgui_diag buffer={name}/{i} dimensions={}x{} stride={} format=argb8888 mapped_bytes={} busy={} initialized={} owner=plane release_queued={}",
                    slot.width, slot.height, slot.width * 4, slot.map.len(), slot.busy, slot.initialized,
                    self.state.released.contains(&(base + i)));
            }
            eprintln!("rgui_diag plane={name} logical=({},{} {}x{}) commits={commits} raster_pixels={raster_pixels} shm_bytes={bytes}",
                bounds.x, bounds.y, bounds.w, bounds.h);
        };
        if !self.slots.is_empty() {
            report("fallback", self.bounds(), &self.slots, 0, 0, 0);
        }
        if let Some(h) = h {
            if let Some(p) = &h.title {
                report("title", p.bounds, &p.slots, 16, p.commits, p.raster_pixels);
            }
            if let Some(p) = &h.text {
                report(
                    "content",
                    p.bounds,
                    &p.slots,
                    32,
                    p.commits,
                    p.raster_pixels,
                );
            }
            for (i, p) in h.panels.iter().enumerate() {
                if let Some(p) = p {
                    report(
                        &format!("panel-{i}"),
                        p.bounds,
                        &p.slots,
                        40 + 4 * i,
                        p.commits,
                        p.raster_pixels,
                    );
                }
            }
        }
        for (i, card) in self.solid_cards.iter().enumerate() {
            eprintln!(
                "rgui_diag solid_card={i} logical=({},{} {}x{}) single_pixel_buffer=1",
                card.rect.x, card.rect.y, card.rect.w, card.rect.h
            );
            for (corner, plane) in card.corners.iter().enumerate() {
                if let Some(p) = plane {
                    report(
                        &format!("card-{i}-{}", if corner == 0 { "top" } else { "bottom" }),
                        p.bounds,
                        &p.slots,
                        160 + i * 16 + corner * 4,
                        p.commits,
                        p.raster_pixels,
                    );
                }
            }
        }
        eprintln!("rgui_diag shm_mapped_bytes={total} submitted_bytes={submitted} reusable_bytes={reusable} release_events_queued={}",
            self.state.released.len());
    }
    pub fn shape(&self, id: usize) -> Option<Shape> {
        self.shapes.get(id).copied()
    }
    pub fn single_pixel_available(&self) -> bool {
        self.state.globals.pixel.is_some()
            && self.viewport.is_some()
            && std::env::var_os("RGUI_DISABLE_SINGLE_PIXEL").is_none()
    }
    pub(super) fn render(&mut self) -> Result<bool> {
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
    /// Controlled updates for benchmarks. A roundtrip after each update
    /// ensures protocol processing, but also includes synchronization costs
    /// not incurred in the normal blocking event loop.
    pub fn benchmark_updates(
        &mut self,
        count: usize,
        update: impl FnMut(&mut Self, usize),
    ) -> Result<usize> {
        self.benchmark_updates_with_probe(count, update, |_| {})
    }
    /// The probe brackets the update and render/commit, excluding the
    /// synchronization roundtrip. Intended for allocation instrumentation.
    pub fn benchmark_updates_with_probe(
        &mut self,
        count: usize,
        mut update: impl FnMut(&mut Self, usize),
        mut probe: impl FnMut(bool),
    ) -> Result<usize> {
        if self.state.close {
            return Err("window closed".into());
        }
        self.render()?;
        self.queue.roundtrip(&mut self.state)?;
        let mut commits = 0;
        for n in 0..count {
            self.decoration_updated();
            let released = std::mem::take(&mut self.state.released);
            for &id in &released {
                self.release_slot(id);
            }
            self.state.released = released;
            self.state.released.clear();
            if let Some((w, h)) = self.state.size.take() {
                if (w, h) != (self.width, self.height) {
                    self.width = w;
                    self.height = h;
                    self.dirty.layout(self.bounds());
                    if let Some(hybrid) = &mut self.hybrid {
                        hybrid.title_dirty = true;
                        hybrid.text_dirty = true;
                    }
                }
            }
            probe(true);
            update(self, n);
            let did_commit = self.render()? || self.independent.is_some();
            probe(false);
            if did_commit {
                commits += 1;
            }
            self.queue.roundtrip(&mut self.state)?;
            if self.state.close {
                break;
            }
        }
        Ok(commits)
    }
    pub(super) fn render_custom(&mut self, paint: &mut CustomPainter<'_>) -> Result<bool> {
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
