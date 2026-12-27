use crate::*;

impl App {
    pub(super) fn render_hybrid_layers(
        &mut self,
        custom: &mut Option<&mut CustomPainter<'_>>,
        parent_commit: &mut bool,
    ) -> Result<bool> {
        let q = self.queue.handle();
        let shm = self.state.globals.shm.as_ref().unwrap();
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
                    *parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().ghost.as_mut().unwrap();
                plane.surface.set_buffer_scale(scale as i32);
                if plane.bounds.x != ghost_rect.x || plane.bounds.y != ghost_rect.y {
                    plane.subsurface.set_position(ghost_rect.x, ghost_rect.y);
                    *parent_commit = true;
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
            if let (Some(overlay_rect), Some(paint)) = (self.overlay_rect, custom.as_deref_mut()) {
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
                    *parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().overlay.as_mut().unwrap();
                plane.surface.set_buffer_scale(scale as i32);
                if plane.bounds.x != overlay_rect.x || plane.bounds.y != overlay_rect.y {
                    plane
                        .subsurface
                        .set_position(overlay_rect.x, overlay_rect.y);
                    *parent_commit = true;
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
        Ok(true)
    }
}
