use crate::Rect;

/// Validate a fixed list of disjoint, nonempty regions without allocating.
/// Touching edges are allowed; intersections with positive area are not.
pub fn valid_regions(regions: &[Rect], bounds: Rect, max: usize, allow_empty: bool) -> bool {
    if regions.len() > max || (!allow_empty && regions.is_empty()) {
        return false;
    }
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
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_limits() {
        let bounds = Rect::new(0, 0, 100, 100);
        assert!(valid_regions(&[], bounds, 24, true));
        assert!(!valid_regions(&[], bounds, 12, false));
        let regions = vec![Rect::new(0, 0, 1, 1); 25];
        assert!(!valid_regions(&regions[..13], bounds, 12, false));
        assert!(!valid_regions(&regions, bounds, 24, true));
        let disjoint: Vec<_> = (0..24).map(|x| Rect::new(x, 0, 1, 1)).collect();
        assert!(valid_regions(&disjoint[..12], bounds, 12, false));
        assert!(valid_regions(&disjoint, bounds, 24, true));
    }

    #[test]
    fn geometry_and_overlap() {
        let bounds = Rect::new(-10, -10, 20, 20);
        let a = Rect::new(-10, -10, 10, 10);
        let touching = Rect::new(0, -10, 10, 10);
        assert!(valid_regions(&[a, touching], bounds, 12, false));
        assert!(!valid_regions(
            &[a, Rect::new(-1, -1, 2, 2)],
            bounds,
            12,
            false
        ));
        assert!(!valid_regions(
            &[Rect::new(-10, -10, 0, 2)],
            bounds,
            12,
            false
        ));
        assert!(!valid_regions(
            &[Rect::new(-11, -10, 2, 2)],
            bounds,
            12,
            false
        ));
        assert!(valid_regions(
            &[Rect::new(i32::MAX - 1, i32::MAX - 1, 1, 1)],
            Rect::new(i32::MAX - 2, i32::MAX - 2, 2, 2),
            12,
            false,
        ));
    }
}
