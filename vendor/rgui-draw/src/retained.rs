use crate::{font::Strike, Canvas};
use rgui_core::{Color, Rect};

/// Text state shared by the CPU renderers; backends still own invalidation.
pub struct RetainedText {
    pub x: i32,
    pub y: i32,
    pub value: String,
    pub color: Color,
    pub font: Option<Strike<'static>>,
}

impl RetainedText {
    pub fn bounds(&self, scale: u32) -> Rect {
        if let Some(font) = self.font {
            let s = i64::from(scale);
            if let Some((left, top, right, bottom)) = font.ink_bounds(&self.value) {
                let x0 = i64::from(self.x) + i64::from(left).div_euclid(s) - 1;
                let y0 = i64::from(self.y) + i64::from(top).div_euclid(s) - 1;
                let x1 = i64::from(self.x) + (i64::from(right) + s - 1).div_euclid(s) + 1;
                let y1 = i64::from(self.y) + (i64::from(bottom) + s - 1).div_euclid(s) + 1;
                let x0 = x0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let y0 = y0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let w = (x1 - i64::from(x0)).clamp(0, i64::from(u32::MAX)) as u32;
                let h = (y1 - i64::from(y0)).clamp(0, i64::from(u32::MAX)) as u32;
                return Rect::new(x0, y0, w, h);
            }
            let (w, h) = font.measure(&self.value);
            return Rect::new(
                self.x,
                self.y
                    .saturating_sub(i32::from(font.ascent()).div_euclid(scale as i32)),
                w.div_ceil(scale).max(1),
                h.div_ceil(scale).max(1),
            );
        }
        Rect::new(
            self.x,
            self.y,
            self.value
                .chars()
                .count()
                .saturating_mul(12)
                .min(i32::MAX as usize) as u32,
            14,
        )
    }
}

/// Rasterize the shared shape geometry; each backend owns its decoration state.
pub fn paint_decoration(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    radius: u32,
    color: Color,
    circle: bool,
    origin: Rect,
    scale: u32,
) {
    let x = rect.x.saturating_sub(origin.x).saturating_mul(scale as i32);
    let y = rect.y.saturating_sub(origin.y).saturating_mul(scale as i32);
    let width = rect.w.saturating_mul(scale);
    let height = rect.h.saturating_mul(scale);
    if circle {
        canvas.circle(x, y, width.min(height), color);
    } else {
        canvas.rounded_rect(
            Rect::new(x, y, width, height),
            radius.saturating_mul(scale),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_bounds_keep_unicode_character_count() {
        let text = RetainedText {
            x: -2,
            y: 3,
            value: "aá".to_owned(),
            color: Color::rgb(0, 0, 0),
            font: None,
        };
        assert_eq!(text.bounds(1), Rect::new(-2, 3, 24, 14));
        assert_eq!(text.bounds(2), text.bounds(1));
    }
}
