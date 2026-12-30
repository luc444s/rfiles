use super::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_modal_geometry_fits_inside_small_and_normal_windows() {
        for (w, h) in [(320, 200), (760, 500), (1600, 1000)] {
            let layout = Layout::new(w, h, 0);
            let modal = universal_rect(&layout);
            assert!(modal.x >= 0 && modal.y >= 0);
            assert!(modal.x + modal.w as i32 <= w as i32);
            assert!(modal.y + modal.h as i32 <= h as i32);
            let input = universal_input_rect(modal);
            let rows = universal_rows_rect(modal);
            assert!(input.x >= modal.x && input.x + input.w as i32 <= modal.x + modal.w as i32);
            assert!(rows.y > input.y + input.h as i32);
            assert!(rows.x >= modal.x && rows.x + rows.w as i32 <= modal.x + modal.w as i32);
            assert!(rows.y + rows.h as i32 <= modal.y + modal.h as i32);
        }
    }

    #[test]
    fn home_closeness_prioritizes_shallower_paths_under_home() {
        let home = Path::new("/home/lucas");
        let shallow = home_closeness(home, Path::new("/home/lucas/notes.txt"));
        let deep = home_closeness(home, Path::new("/home/lucas/Projects/app/src/main.rs"));
        let outside = home_closeness(home, Path::new("/etc/hosts"));
        assert_eq!(shallow, (0, 1));
        assert_eq!(deep, (0, 4));
        assert_eq!(outside.0, 1);
        assert!(shallow < deep);
        assert!(deep < outside);
    }
}
