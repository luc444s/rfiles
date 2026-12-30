use super::*;
pub(crate) fn menu_entries_background(paste: bool) -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::NewFolder,
            label: "New Folder".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::NewWindow,
            label: "New Window".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::NewTab,
            label: "New Tab".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenViewMenu,
            label: "View".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenSortMenu,
            label: "Sort by".into(),
            enabled: true,
            submenu: true,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Paste,
            label: "Paste".into(),
            enabled: paste,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::SelectAll,
            label: "Select All".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
    ]
}
pub(crate) fn menu_entries_header() -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::OpenViewMenu,
            label: "View".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenSortMenu,
            label: "Sort by".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
    ]
}

pub(crate) fn menu_entries_columns(columns: ListColumns) -> Vec<MenuEntry> {
    let toggle = |id, visible: bool, name: &str| MenuEntry {
        id,
        label: name.into(),
        enabled: true,
        submenu: false,
        separator: false,
        checked: Some(visible),
    };
    vec![
        toggle(MenuItemId::ToggleColumnSize, columns.size, "Size"),
        toggle(MenuItemId::ToggleColumnType, columns.kind, "Type"),
        toggle(
            MenuItemId::ToggleColumnModified,
            columns.modified,
            "Modified",
        ),
    ]
}

pub(crate) fn menu_entries_sort(sort: SortKey) -> Vec<MenuEntry> {
    let item = |id, name: &str, key: SortKey| MenuEntry {
        id,
        label: name.into(),
        enabled: true,
        submenu: false,
        separator: false,
        checked: Some(sort == key),
    };
    vec![
        item(MenuItemId::SortByName, "Name", SortKey::Name),
        item(MenuItemId::SortBySize, "Size", SortKey::Size),
        item(MenuItemId::SortByType, "Type", SortKey::Type),
        item(MenuItemId::SortByModified, "Modified", SortKey::Modified),
    ]
}

pub(crate) fn menu_entries_place() -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::Open,
            label: "Open".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenNewTab,
            label: "Open in New Tab".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenNewWindow,
            label: "Open in New Window".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With".into(),
            enabled: true,
            submenu: true,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
    ]
}
pub(crate) fn menu_entries_files(in_trash: bool) -> Vec<MenuEntry> {
    let mut entries = vec![
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With".into(),
            enabled: true,
            submenu: true,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Cut,
            label: "Cut".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Copy,
            label: "Copy".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::MoveTo,
            label: "Move To...".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::CopyTo,
            label: "Copy To...".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Rename,
            label: "Rename".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Compress,
            label: "Compress...".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: if in_trash { MenuItemId::DeletePermanent } else { MenuItemId::Trash },
            label: if in_trash { "Delete Permanently" } else { "Move to Trash" }.into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
    ];
    if in_trash {
        entries.insert(
            1,
            MenuEntry {
                id: MenuItemId::Restore,
                label: "Restore".into(),
                enabled: true,
                submenu: false,
                separator: true,
                checked: None,
            },
        );
    }
    entries
}
