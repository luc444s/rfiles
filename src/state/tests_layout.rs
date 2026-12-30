use super::*;
    #[test]
    fn touch_scroll_uses_initial_row_and_tracks_incremental_motion() {
        let rows = Rect::new(188, 74, 400, 400);
        let mut gesture = TouchGesture { start: (240.0, 150.0), last: (240.0, 150.0), serial: 1, started: Instant::now(), scrolling: false, activated: false, long_pressed: false };
        assert_eq!(gesture.advance(242.0, 154.0, rows), TouchMotion::Wait);
        assert_eq!(gesture.advance(243.0, 170.0, rows), TouchMotion::Scroll(-16));
        assert_eq!(gesture.advance(244.0, 180.0, rows), TouchMotion::Scroll(-10));
        assert!(gesture.scrolling);
        let mut drag = TouchGesture { start: (240.0, 150.0), last: (240.0, 150.0), serial: 1, started: Instant::now(), scrolling: false, activated: false, long_pressed: false };
        assert_eq!(drag.advance(254.0, 152.0, rows), TouchMotion::Move);
        assert!(!drag.scrolling);
    }
    #[test]
    fn long_press_requires_stationary_unhandled_contact() {
        let mut touch = TouchGesture {
            start: (1.0, 1.0),
            last: (1.0, 1.0),
            serial: 1,
            started: Instant::now() - std::time::Duration::from_millis(700),
            scrolling: false,
            activated: false,
            long_pressed: false,
        };
        assert!(touch.should_long_press());
        touch.scrolling = true;
        assert!(!touch.should_long_press());
        touch.scrolling = false;
        touch.activated = true;
        assert!(!touch.should_long_press());
        touch.activated = false;
        touch.long_pressed = true;
        assert!(!touch.should_long_press());
        touch.long_pressed = false;
        touch.started = Instant::now();
        assert!(!touch.should_long_press());
    }
    #[test]
    fn layout_regions_partition_the_window_without_overlap() {
        let l = Layout::new(900, 600, 0);
        let regions = l.regions();
        assert_eq!(regions.len(), 4);
        let total: u32 = regions.iter().map(|r| r.w * r.h).sum();
        assert_eq!(total, 900 * 600);
        for (i, a) in regions.iter().enumerate() {
            for b in &regions[..i] {
                let overlap = a.intersect(*b);
                assert_eq!(overlap.w * overlap.h, 0);
            }
        }
        assert_eq!(l.row_at(260.0, l.rows.y as f64 + 1.0, 0, 10), Some(0));
        assert_eq!(l.row_at(260.0, l.rows.y as f64 + 1.0, 28, 10), Some(1));
        assert_eq!(l.row_at(260.0, 10.0, 0, 10), None);
        // Whole row width and fractional scroll offset stay aligned.
        assert_eq!(
            l.row_at(l.list.x as f64 + 1.0, l.rows.y as f64 + 1.0, 0, 10),
            Some(0)
        );
        assert_eq!(
            l.row_at(
                l.list.x as f64 + l.list.w as f64 - 1.0,
                l.rows.y as f64 + ROW_H as f64 - 1.0,
                0,
                10
            ),
            Some(0)
        );
        assert_eq!(
            l.row_at(l.list.x as f64 + 20.0, l.rows.y as f64 + 1.0, 10, 10),
            Some(0)
        );
        assert_eq!(
            l.row_at(
                l.list.x as f64 + 20.0,
                l.rows.y as f64 + ROW_H as f64 - 9.0,
                10,
                10
            ),
            Some(1)
        );
    }
    #[test]
    fn tabs_fit_and_keep_active_visible_at_window_edges() {
        for width in [1, 64, 320, 760] {
            let layout = Layout::new(width, 500, 0);
            for active in 0..MAX_TABS {
                let rect = layout.tab_rect(active, active, MAX_TABS);
                assert!(rect.w > 0 || width < 53);
                assert!(rect.x + rect.w as i32 <= width as i32);
                let add = layout.tab_add_rect(active, MAX_TABS);
                assert!(add.x >= 0 && add.x < width as i32);
                assert!(add.y < layout.back_rect().y);
            }
        }
    }
    #[test]
    fn new_tab_has_independent_navigation_and_empty_listing() {
        let first = TabView::new(PathBuf::from("/a"));
        let mut second = TabView::new(PathBuf::from("/b"));
        second.back.push(PathBuf::from("/before"));
        assert_eq!(first.path, PathBuf::from("/a"));
        assert!(first.back.is_empty() && first.entries.is_empty());
        assert_eq!(second.back, [PathBuf::from("/before")]);
    }
