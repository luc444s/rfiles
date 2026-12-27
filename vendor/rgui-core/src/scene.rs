use crate::{Color, Rect};

/// Retained rectangle. IDs remain indices in each backend's shape vector.
#[derive(Clone, Copy)]
pub struct Shape {
    pub rect: Rect,
    pub color: Color,
    pub clip: Option<Rect>,
}

impl Shape {
    pub const fn new(rect: Rect, color: Color) -> Self {
        Self {
            rect,
            color,
            clip: None,
        }
    }

    /// Returns the affected rectangle only if the color actually changed.
    pub fn set_color(&mut self, color: Color) -> Option<Rect> {
        if self.color == color {
            return None;
        }
        self.color = color;
        Some(self.rect)
    }

    /// Clipping invalidates the original rectangle even when unchanged.
    pub fn set_clip(&mut self, clip: Rect) -> Rect {
        self.clip = Some(clip);
        self.rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_updates_preserve_damage_contract() {
        let rect = Rect::new(1, 2, 3, 4);
        let color = Color::rgb(1, 2, 3);
        let mut shape = Shape::new(rect, color);
        assert_eq!(shape.clip, None);
        assert_eq!(shape.set_color(color), None);
        assert_eq!(shape.set_color(Color::rgb(4, 5, 6)), Some(rect));
        assert_eq!(shape.set_clip(Rect::new(2, 2, 1, 1)), rect);
        assert_eq!(shape.clip, Some(Rect::new(2, 2, 1, 1)));
    }
}
