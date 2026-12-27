use crate::*;

impl App {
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
}
