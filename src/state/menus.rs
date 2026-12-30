use super::*;
pub(crate) fn menu_height(items: &[MenuEntry]) -> i32 {
    items
        .iter()
        .map(|item| MENU_ITEM_H + if item.separator { MENU_SEP_H } else { 0 })
        .sum::<i32>()
        + 8
}
pub(crate) fn menu_rects(menu: &Menu, layout: &Layout) -> (Rect, Option<Rect>) {
    let h = menu_height(&menu.items);
    let x = menu.x.clamp(0, (layout.width - MENU_W).max(0));
    let y = menu.y.clamp(0, (layout.height - h).max(0));
    let main = Rect::new(x, y, MENU_W as u32, h as u32);
    let sub = if menu.submenu_open {
        let sh = menu_height(&menu.submenu);
        let sx = if x + MENU_W + SUBMENU_W <= layout.width {
            x + MENU_W
        } else {
            (x - SUBMENU_W).max(0)
        };
        let sy = y.clamp(0, (layout.height - sh).max(0));
        Some(Rect::new(sx, sy, SUBMENU_W as u32, sh as u32))
    } else {
        None
    };
    (main, sub)
}
pub(crate) fn menu_hit(items: &[MenuEntry], rect: Rect, x: f64, y: f64) -> Option<usize> {
    if !rect.contains(x, y) {
        return None;
    }
    let mut yy = rect.y + 4;
    for (index, item) in items.iter().enumerate() {
        if (yy..yy + MENU_ITEM_H).contains(&(y as i32)) {
            return Some(index);
        }
        yy += MENU_ITEM_H + if item.separator { MENU_SEP_H } else { 0 };
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItemId {
    NewFolder,
    NewWindow,
    NewTab,
    Open,
    OpenNewTab,
    OpenNewWindow,
    OpenDefault,
    OpenOther,
    RunProgram,
    Paste,
    Cut,
    Copy,
    MoveTo,
    CopyTo,
    Rename,
    Compress,
    Restore,
    Trash,
    DeletePermanent,
    OpenViewMenu,
    OpenSortMenu,
    ToggleColumnSize,
    ToggleColumnType,
    ToggleColumnModified,
    SortByName,
    SortBySize,
    SortByType,
    SortByModified,
    SelectAll,
    Properties,
}
#[derive(Clone)]
pub(crate) struct MenuEntry {
    pub(crate) id: MenuItemId,
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) submenu: bool,
    pub(crate) separator: bool,
    /// Menu item with a circular mark: `Some(true)` is filled, `Some(false)` empty.
    pub(crate) checked: Option<bool>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuTarget {
    Background,
    Entries,
    Place,
    ThisPc,
    Header,
}
pub(crate) struct Menu {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) target: MenuTarget,
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) dir: PathBuf,
    pub(crate) items: Vec<MenuEntry>,
    pub(crate) submenu: Vec<MenuEntry>,
    pub(crate) submenu_open: bool,
    pub(crate) hover: Option<usize>,
    pub(crate) submenu_hover: Option<usize>,
}
