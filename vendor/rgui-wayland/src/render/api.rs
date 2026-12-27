use crate::*;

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
        if self
                .hybrid
                .as_ref()
                .is_none_or(|h| h.text.is_some() || h.panels.iter().any(Option::is_some))
        {
            return false;
        }
        let bounds = self.bounds();
        if !rgui_core::valid_regions(regions, bounds, 24, true) {
            return false;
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
        if self.hybrid.is_none() {
            return false;
        }
        let bounds = self.bounds();
        if !rgui_core::valid_regions(regions, bounds, 12, false) {
            return false;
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
            let best_area = best.map(|(w, h)| u64::from(w) * u64::from(h)).unwrap_or(0);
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
    pub(crate) fn note_frame(&mut self) {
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
}
