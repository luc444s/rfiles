use crate::*;

impl App {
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
        self.shapes.push(Shape::new(rect, color));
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
    pub(crate) fn demote_independent(&mut self, id: usize) {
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
            let affected = shape.set_clip(clip);
            self.dirty.content(affected.intersect(self.bounds()));
        }
    }
    pub fn set_color(&mut self, id: usize, color: Color) {
        if color.a != 255 {
            self.demote_independent(id);
        }
        if let Some(shape) = self.shapes.get_mut(id) {
            if let Some(affected) = shape.set_color(color) {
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
                self.dirty.content(affected.intersect(self.bounds()));
            }
        }
    }
}
