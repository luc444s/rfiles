use crate::*;

impl App {
    pub(crate) fn release_slot(&mut self, id: usize) {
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
        self.shapes.push(Shape::new(rect, color));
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
}
