pub mod clipboard;
mod regions;
mod resize;
mod scene;

pub use regions::valid_regions;
pub use resize::{ResizeController, ResizeMode};
pub use scene::Shape;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }
    pub fn intersect(self, rhs: Self) -> Self {
        let x = i64::from(self.x).max(i64::from(rhs.x));
        let y = i64::from(self.y).max(i64::from(rhs.y));
        let right =
            (i64::from(self.x) + i64::from(self.w)).min(i64::from(rhs.x) + i64::from(rhs.w));
        let bottom =
            (i64::from(self.y) + i64::from(self.h)).min(i64::from(rhs.y) + i64::from(rhs.h));
        if right <= x || bottom <= y {
            return Self::new(0, 0, 0, 0);
        }
        Self::new(x as i32, y as i32, (right - x) as u32, (bottom - y) as u32)
    }
    pub fn union(self, rhs: Self) -> Self {
        let x = self.x.min(rhs.x);
        let y = self.y.min(rhs.y);
        let r = (i64::from(self.x) + i64::from(self.w)).max(i64::from(rhs.x) + i64::from(rhs.w));
        let b = (i64::from(self.y) + i64::from(self.h)).max(i64::from(rhs.y) + i64::from(rhs.h));
        Self::new(
            x,
            y,
            (r - i64::from(x)).min(u32::MAX as i64) as u32,
            (b - i64::from(y)).min(u32::MAX as i64) as u32,
        )
    }
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < (i64::from(self.x) + i64::from(self.w)) as f64
            && y < (i64::from(self.y) + i64::from(self.h)) as f64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}
impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Default)]
pub struct Dirty {
    regions: Vec<Rect>,
    layout: bool,
}
impl Dirty {
    pub fn content(&mut self, rect: Rect) {
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        let mut rect = rect;
        let mut i = 0;
        while i < self.regions.len() {
            let old = self.regions[i];
            let touch = i64::from(rect.x) <= i64::from(old.x) + i64::from(old.w)
                && i64::from(old.x) <= i64::from(rect.x) + i64::from(rect.w)
                && i64::from(rect.y) <= i64::from(old.y) + i64::from(old.h)
                && i64::from(old.y) <= i64::from(rect.y) + i64::from(rect.h);
            if touch {
                rect = rect.union(self.regions.swap_remove(i));
                i = 0;
            } else {
                i += 1;
            }
        }
        self.regions.push(rect);
    }
    pub fn layout(&mut self, bounds: Rect) {
        self.layout = true;
        // A new layout supersedes all damage in the previous coordinate
        // space. In particular, a shrink must not carry an old, larger
        // rectangle into a newly allocated framebuffer.
        self.regions.clear();
        self.content(bounds);
    }
    pub fn layout_invalid(&self) -> bool {
        self.layout
    }
    pub fn take(&mut self) -> Vec<Rect> {
        self.layout = false;
        std::mem::take(&mut self.regions)
    }
    pub fn regions(&self) -> &[Rect] {
        &self.regions
    }
    pub fn clear(&mut self) {
        self.layout = false;
        self.regions.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dirty_merges() {
        let mut d = Dirty::default();
        d.content(Rect::new(0, 0, 10, 10));
        d.content(Rect::new(10, 0, 10, 10));
        assert_eq!(d.take(), vec![Rect::new(0, 0, 20, 10)]);
    }
    #[test]
    fn stale_buffer_collects_all_intervening_updates() {
        let mut stale = Dirty::default();
        stale.content(Rect::new(1, 1, 2, 2));
        stale.content(Rect::new(10, 10, 3, 3));
        let current = Rect::new(20, 20, 2, 2);
        stale.content(current);
        assert_eq!(stale.regions().len(), 3);
        stale.clear();
        assert!(stale.is_empty());
        stale.content(current);
        assert_eq!(stale.regions(), &[current]);
    }
    #[test]
    fn disjoint_intersection_is_empty() {
        assert_eq!(
            Rect::new(500, 4, 30, 30).intersect(Rect::new(0, 0, 100, 100)),
            Rect::new(0, 0, 0, 0)
        );
        assert_eq!(
            Rect::new(4, 500, 30, 30).intersect(Rect::new(0, 0, 100, 100)),
            Rect::new(0, 0, 0, 0)
        );
    }
    #[test]
    fn layout_replaces_damage_from_previous_size() {
        let mut dirty = Dirty::default();
        dirty.layout(Rect::new(0, 0, 800, 600));
        dirty.content(Rect::new(700, 500, 20, 20));
        dirty.layout(Rect::new(0, 0, 200, 100));
        assert_eq!(dirty.regions(), &[Rect::new(0, 0, 200, 100)]);
        assert!(dirty.layout_invalid());
    }
}
