use super::*;
    #[test]
    fn breadcrumbs_use_this_pc_disks_and_known_folder_shortcuts() {
        let places = vec![
            Place {
                label: "Home".into(),
                path: PathBuf::from("/root"),
                kind: crate::fs::PlaceKind::Home,
            },
            Place {
                label: "Desktop".into(),
                path: PathBuf::from("/root/Desktop"),
                kind: crate::fs::PlaceKind::Desktop,
            },
            Place {
                label: "sda35".into(),
                path: PathBuf::from("/"),
                kind: crate::fs::PlaceKind::Partition,
            },
            Place {
                label: "sda4".into(),
                path: PathBuf::from("/home"),
                kind: crate::fs::PlaceKind::Partition,
            },
        ];
        let labels = |path: &str| {
            breadcrumb_trail(std::path::Path::new(path), &places)
                .into_iter()
                .map(|(label, _)| label)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels("/"), ["sda35"]);
        assert_eq!(labels("/etc"), ["sda35", "etc"]);
        assert_eq!(labels("/root/Desktop"), ["Desktop"]);
        assert_eq!(labels("/root/Desktop/docs"), ["Desktop", "docs"]);
        assert_eq!(labels("/home/lucas"), ["sda4", "lucas"]);
    }

    #[test]
    fn list_columns_preferences_roundtrip() {
        let all = ListColumns::default();
        assert_eq!(ListColumns::parse(&all.encode()), all);
        assert_eq!(
            ListColumns::parse("name,size\n"),
            ListColumns {
                size: true,
                kind: false,
                modified: false
            }
        );
        let only_type = ListColumns {
            size: false,
            kind: true,
            modified: false,
        };
        assert_eq!(ListColumns::parse(&only_type.encode()), only_type);
    }

    #[test]
    fn list_columns_layout_and_header_hit_testing() {
        let mut layout = Layout::new(900, 600, 0);
        let right = layout.list.x + layout.list.w as i32;
        assert_eq!(layout.modified_x(), right - MOD_W);
        assert_eq!(layout.type_x(), layout.modified_x() - TYPE_W);
        assert_eq!(layout.size_x(), layout.type_x() - SIZE_W);
        assert!(layout.name_w() > 0);
        assert_eq!(
            layout.header_sort_key(layout.list.x as f64 + 4.0),
            Some(SortKey::Name)
        );
        assert_eq!(
            layout.header_sort_key(layout.size_x() as f64 + 4.0),
            Some(SortKey::Size)
        );
        assert_eq!(
            layout.header_sort_key(layout.type_x() as f64 + 4.0),
            Some(SortKey::Type)
        );
        assert_eq!(
            layout.header_sort_key(layout.modified_x() as f64 + 4.0),
            Some(SortKey::Modified)
        );
        let before = layout.name_w();
        layout.columns.size = false;
        layout.columns.kind = false;
        layout.columns.modified = false;
        assert_eq!(layout.name_w(), layout.list.w as i32 - 38 - 8);
        assert!(layout.name_w() > before);
        assert_eq!(layout.header_sort_key(layout.list.x as f64 + 4.0), Some(SortKey::Name));
        assert_eq!(layout.header_sort_key(layout.list.x as f64 + 1.0), Some(SortKey::Name));
    }

    #[test]
    fn narrow_list_hides_columns_instead_of_overlapping() {
        let narrow = Layout::new(512, 768, 0);
        assert_eq!(narrow.list.w, 300);
        let cols = narrow.visible_columns();
        assert!(!cols.kind);
        assert!(narrow.name_w() >= 120);
        assert!(narrow.columns_left_x() > narrow.name_x());
        assert_eq!(narrow.header_sort_key(narrow.name_x() as f64 + 4.0), Some(SortKey::Name));
        let wide = Layout::new(900, 600, 0);
        let all = wide.visible_columns();
        assert!(all.size && all.kind && all.modified);
    }

    #[test]
    fn header_menu_exposes_view_and_sort_submenus() {
        let header = menu_entries_header();
        let labels: Vec<&str> = header.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["View", "Sort by"]);
        assert!(header.iter().all(|entry| entry.submenu));

        let columns = menu_entries_columns(ListColumns {
            size: false,
            kind: true,
            modified: false,
        });
        let labels: Vec<&str> = columns.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["Size", "Type", "Modified"]);
        let checks: Vec<Option<bool>> = columns.iter().map(|entry| entry.checked).collect();
        assert_eq!(checks, [Some(false), Some(true), Some(false)]);

        let sort = menu_entries_sort(SortKey::Type);
        let labels: Vec<&str> = sort.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["Name", "Size", "Type", "Modified"]);
        let checks: Vec<Option<bool>> = sort.iter().map(|entry| entry.checked).collect();
        assert_eq!(checks, [Some(false), Some(false), Some(true), Some(false)]);
    }
