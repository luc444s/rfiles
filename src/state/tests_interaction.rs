use super::*;
    #[test]
    fn context_menu_geometry_stays_inside_window_and_hit_tests() {
        let layout = Layout::new(760, 500, 0);
        let menu = Menu {
            x: 750,
            y: 490,
            target: MenuTarget::Entries,
            paths: Vec::new(),
            dir: PathBuf::from("/"),
            items: menu_entries_files(false),
            submenu: vec![
                MenuEntry {
                    id: MenuItemId::OpenDefault,
                    label: "Default Application".into(),
                    enabled: true,
                    submenu: false,
                    separator: false,
                    checked: None,
                },
                MenuEntry {
                    id: MenuItemId::RunProgram,
                    label: "Run as Program".into(),
                    enabled: false,
                    submenu: false,
                    separator: false,
                    checked: None,
                },
            ],
            submenu_open: true,
            hover: None,
            submenu_hover: None,
        };
        let (main, sub) = menu_rects(&menu, &layout);
        assert!(main.intersect(Rect::new(0, 0, 760, 500)) == main);
        let sub = sub.unwrap();
        assert!(sub.intersect(Rect::new(0, 0, 760, 500)) == sub);
        assert_eq!(main.x + main.w as i32, 760);
        assert!(menu_hit(
            &menu.items,
            main,
            main.x as f64 + 10.0,
            main.y as f64 + 10.0
        )
        .is_some());
        let entries = menu_entries_background(true);
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "New Folder",
                "New Window",
                "New Tab",
                "View",
                "Sort by",
                "Open With",
                "Paste",
                "Select All",
                "Properties"
            ]
        );
        let entries = menu_entries_place();
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Open",
                "Open in New Tab",
                "Open in New Window",
                "Open With",
                "Properties"
            ]
        );
        let files: Vec<_> = menu_entries_files(false).iter().map(|e| e.label.clone()).collect();
        assert!(files.iter().any(|label| label == "Move to Trash"));
        assert!(!files.iter().any(|label| label == "Delete Permanently"));
        let trash: Vec<_> = menu_entries_files(true).iter().map(|e| e.label.clone()).collect();
        assert!(trash.iter().any(|label| label == "Restore"));
        assert!(trash.iter().any(|label| label == "Delete Permanently"));
        assert!(!trash.iter().any(|label| label == "Move to Trash"));
    }
    #[test]
    fn settings_footer_and_places_do_not_overlap() {
        let layout = Layout::new(760, 500, 0);
        let settings = layout.settings_rect();
        assert!(layout.sidebar.intersect(settings) == settings);
        for index in 0..20 {
            let place = layout.side_item_rect(index);
            if layout.place_visible(index) {
                assert!(place.y >= layout.sidebar.y);
                assert!(place.y + place.h as i32 <= settings.y);
            }
        }
    }
    #[test]
    fn sidebar_scroll_reveals_every_place_without_touching_settings() {
        let mut layout = Layout::new(760, 500, 0);
        let settings = layout.settings_rect();
        let count = 20;
        let rows = layout.sidebar_visible_rows();
        assert!(rows > 0 && rows < count as i32);
        assert_eq!(layout.sidebar_max_scroll(count), (count as i32 - rows) * 32);
        layout.sidebar_scroll = layout.sidebar_max_scroll(count);
        assert!(!layout.place_visible(0));
        assert!(layout.place_visible(count - 1));
        let last = layout.side_item_rect(count - 1);
        assert!(last.y >= layout.sidebar.y);
        assert!(last.y + last.h as i32 <= settings.y);
        let first = layout.side_item_rect(0);
        let disclosure = layout.side_disclosure_rect(0);
        assert_eq!(disclosure.x, first.x);
        assert!(disclosure.w <= 24);
        assert_eq!(disclosure.h, first.h);
    }
    #[test]
        fn drop_targets_resolve_sidebar_folders_and_reject_files_and_background() {
        let layout = Layout::new(900, 600, 0);
        let places = vec![
            Place {
                label: "Home".into(),
                path: PathBuf::from("/home"),
                kind: crate::fs::PlaceKind::Home,
            },
            Place {
                label: "Documents".into(),
                path: PathBuf::from("/home/Documents"),
                kind: crate::fs::PlaceKind::Documents,
            },
        ];
        let entry = |name: &str, is_dir: bool, broken: bool| Entry {
            name: OsString::from(name),
            lossy_display: None,
            is_dir,
            is_symlink: broken,
            broken,
            executable: false,
            size: is_dir.then_some(None).flatten().or(Some(1)),
            modified: None,
            dev: 1,
            ino: 1,
            modified_nsec: 0,
        };
        let entries = vec![
            entry("Folder", true, false),
            entry("file.txt", false, false),
            entry("broken-link", true, true),
        ];
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, layout.side_item_rect(0).y as f64 + 8.0),
            Some(DropTarget::Place(0))
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, layout.side_item_rect(1).y as f64 + 8.0),
            Some(DropTarget::Place(1))
        );
        let row_y = layout.rows.y as f64 + ROW_H as f64 * 0.5;
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 300.0, row_y),
            Some(DropTarget::Row(0))
        );
        assert_eq!(
            drop_target_at(
                &layout,
                &places,
                &entries,
                0,
                300.0,
                row_y + ROW_H as f64
            ),
            None
        );
        assert_eq!(
            drop_target_at(
                &layout,
                &places,
                &entries,
                0,
                300.0,
                row_y + ROW_H as f64 * 2.0
            ),
            None
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 300.0, 300.0),
            None
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, 300.0),
            None
        );
    }
    #[test]
    fn ghost_rect_follows_cursor_and_clamps_inside_window() {
        let layout = Layout::new(760, 500, 0);
        let ghost = ghost_rect_at(&layout, 300.0, 200.0);
        assert_eq!(ghost, Rect::new(314, 210, GHOST_W, GHOST_H));
        let right = ghost_rect_at(&layout, 759.0, 499.0);
        assert_eq!(right.x + right.w as i32, 760);
        assert_eq!(right.y + right.h as i32, 500);
        let tiny = Layout::new(1, 1, 0);
        assert_eq!(ghost_rect_at(&tiny, 50.0, 50.0), Rect::new(0, 0, 1, 1));
    }
    #[test]
    fn search_field_is_responsive_and_leaves_room_for_path() {
        let mut layout = Layout::new(760, 500, 0);
        let closed = layout.search_field_rect().w;
        layout.set_search_open(true);
        let open = layout.search_field_rect().w;
        assert!(open > closed);
        assert!(layout.path_rect().x + layout.path_rect().w as i32 + 8 <= layout.search_area().x);
        assert!(layout.search_area().x + layout.search_area().w as i32 <= layout.width as i32 - 12);
        for width in [320, 520, 1200] {
            let mut layout = Layout::new(width, 500, 0);
            layout.set_search_open(true);
            let path = layout.path_rect();
            let search = layout.search_area();
            assert!(search.x >= path.x + path.w as i32 + 8);
            assert!(search.x + search.w as i32 <= layout.width as i32 - 12);
            assert!(search.w > 0);
        }
    }

    #[test]
        fn very_small_windows_never_produce_empty_regions() {
        for (w, h) in [(1, 1), (100, 20), (200, 60), (320, 120)] {
            let layout = Layout::new(w, h, 0);
            let regions = layout.regions();
            assert!(!regions.is_empty());
            assert!(regions.iter().all(|r| r.w > 0 && r.h > 0));
            assert!(regions
                .iter()
                .all(|r| r.intersect(Rect::new(0, 0, w, h)) == *r));
        }
    }

