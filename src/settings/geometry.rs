use super::*;

pub(crate) fn modal_rect(layout: &Layout) -> Rect {
    let max_w = (layout.width - 24).max(1);
    let max_h = (layout.height - 24).max(1);
    let w = 760.min(max_w).max(1);
    let h = 720.min(max_h).max(1);
    Rect::new(
        (layout.width - w) / 2,
        (layout.height - h) / 2,
        w as u32,
        h as u32,
    )
}

fn nav_row_rect(modal: Rect, row: usize) -> Rect {
    Rect::new(
        modal.x + 12,
        modal.y + HEADER_H + 8 + row as i32 * 40,
        (NAV_W - 24).max(0) as u32,
        34,
    )
}

pub(crate) fn nav_item_rect(modal: Rect, index: usize) -> Rect {
    // Colors and Icons live as indented children of Themes.
    let row = if index == 0 { 0 } else { index + 2 };
    nav_row_rect(modal, row)
}

pub(crate) fn theme_subitem_rect(modal: Rect, tab: ThemeTab) -> Rect {
    let row = match tab {
        ThemeTab::Themes => return nav_item_rect(modal, 0),
        ThemeTab::Colors => 1,
        ThemeTab::Icons => 2,
    };
    Rect::new(
        modal.x + 12 + 18,
        modal.y + HEADER_H + 8 + row as i32 * 40,
        (NAV_W - 24 - 18).max(0) as u32,
        34,
    )
}

pub(crate) fn close_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + modal.w as i32 - 38, modal.y + 10, 28, 28)
}

pub(crate) fn content_clip_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + NAV_W,
        modal.y + HEADER_H,
        (modal.w as i32 - NAV_W).max(0) as u32,
        (modal.h as i32 - HEADER_H - FOOTER_H).max(0) as u32,
    )
}

pub(crate) fn content_x(modal: Rect) -> i32 {
    modal.x + NAV_W + 20
}

pub(crate) fn content_y(modal: Rect) -> i32 {
    modal.y + HEADER_H + 8
}

pub(crate) fn content_w(modal: Rect) -> i32 {
    (modal.w as i32 - NAV_W - 40).max(1)
}

pub(crate) fn section_height(modal: Rect, section: SettingsSection) -> i32 {
    match section {
        SettingsSection::Appearance => appearance::CONTENT_HEIGHT,
        SettingsSection::View => view::CONTENT_HEIGHT,
        SettingsSection::Thumbnails => thumbnails::CONTENT_HEIGHT,
        SettingsSection::Apps => apps::content_height(),
        SettingsSection::Window => window::content_height(modal),
        SettingsSection::Update => updates::CONTENT_HEIGHT,
    }
}

pub(crate) fn tab_content_height(tab: ThemeTab) -> i32 {
    match tab { ThemeTab::Themes => appearance::CONTENT_HEIGHT, ThemeTab::Colors => 683, ThemeTab::Icons => 690 }
}

pub(crate) fn tab_max_scroll(modal: Rect, tab: ThemeTab) -> i32 {
    (tab_content_height(tab) - content_clip_rect(modal).h as i32).max(0)
}

pub(crate) fn max_scroll(modal: Rect, section: SettingsSection) -> i32 {
    (section_height(modal, section) - content_clip_rect(modal).h as i32).max(0)
}

pub(crate) fn default_button_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 24, modal.y + modal.h as i32 - 46, 154, 30)
}

pub(crate) fn done_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + modal.w as i32 - 20 - 96,
        modal.y + modal.h as i32 - 46,
        96,
        30,
    )
}

pub(crate) fn icon_option_count(modal: &SettingsModal) -> usize {
    1 + modal.icon_packs.len()
}

pub(crate) fn icon_selected_index(modal: &SettingsModal) -> usize {
    let current = crate::external_icons::current();
    modal
        .icon_packs
        .iter()
        .position(|path| current.as_ref() == Some(&path.join("icons.rpack")))
        .map_or(0, |index| index + 1)
}

fn popup_y(modal: Rect, anchor: i32, height: i32) -> i32 {
    let min_y = modal.y + HEADER_H + 4;
    let max_y = (done_rect(modal).y - 12 - height).max(min_y);
    let below = anchor + 4;
    let above = anchor + 4 - height;
    if below <= max_y {
        below
    } else if above >= min_y {
        above
    } else {
        below.clamp(min_y, max_y)
    }
}

pub(crate) fn theme_popup_rect(
    _layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = appearance::theme_control_rect(modal);
    let rows = option_count.clamp(1, ICON_POPUP_ROWS);
    let height = 12 + rows as i32 * 28;
    let anchor = control.y - scroll + control.h as i32;
    let y = popup_y(modal, anchor, height);
    Rect::new(control.x, y, control.w, height as u32)
}

pub(crate) fn icon_popup_rect(
    _layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = appearance::icon_control_rect(modal);
    let rows = option_count.clamp(1, ICON_POPUP_ROWS);
    let height = 12 + rows as i32 * 28;
    let anchor = control.y - scroll + control.h as i32;
    let y = popup_y(modal, anchor, height);
    Rect::new(control.x, y, control.w, height as u32)
}

pub(crate) fn icon_popup_rect_tab(
    layout: &Layout, modal: Rect, scroll: i32, option_count: usize, tab: ThemeTab,
) -> Rect {
    if tab == ThemeTab::Themes {
        return icon_popup_rect(layout,modal,scroll,option_count);
    }
    let control = icons::pack(modal);
    let rows = option_count.clamp(1,ICON_POPUP_ROWS);
    let height = 12+rows as i32*28;
    let y = popup_y(modal,control.y-scroll+control.h as i32,height);
    Rect::new(control.x,y,control.w,height as u32)
}

pub(crate) fn icon_popup_option_rect(popup: Rect, row: usize) -> Rect {
    Rect::new(
        popup.x + 6,
        popup.y + 6 + row as i32 * 28,
        popup.w.saturating_sub(12),
        26,
    )
}

pub(crate) fn font_popup_rect(
    _layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = appearance::font_control_rect(modal);
    let list_h = option_count.max(1) as i32 * 28;
    let height = 6 + 28 + 4 + list_h + 6;
    let anchor = control.y - scroll + control.h as i32 + 4;
    let y = popup_y(modal, anchor, height);
    Rect::new(control.x, y, control.w, height as u32)
}

pub(crate) fn font_popup_search_rect(popup: Rect) -> Rect {
    Rect::new(popup.x + 6, popup.y + 6, popup.w.saturating_sub(12), 28)
}

pub(crate) fn font_popup_option_rect(popup: Rect, index: usize) -> Rect {
    Rect::new(
        popup.x + 6,
        popup.y + 6 + 28 + 4 + index as i32 * 28,
        popup.w.saturating_sub(12),
        26,
    )
}

pub(crate) fn overlay_rect(layout: &Layout, settings: Option<&SettingsModal>) -> Option<Rect> {
    let settings = settings?;
    let modal = modal_rect(layout);
    if settings.theme_dropdown_open {
        let popup = theme_popup_rect(
            layout,
            modal,
            settings.scroll(),
            crate::theme::Theme::count(),
        );
        Some(modal.union(popup))
    } else if settings.font_dropdown_open {
        let popup = font_popup_rect(
            layout,
            modal,
            settings.theme_tab_scroll[ThemeTab::Themes.index()],
            FontChoice::ALL.len(),
        );
        Some(modal.union(popup))
    } else if settings.icon_dropdown_open {
        let popup = icon_popup_rect_tab(
            layout,
            modal,
            settings.scroll(),
            icon_option_count(settings),
            settings.theme_tab,
        );
        Some(modal.union(popup))
    } else {
        Some(modal)
    }
}

pub(crate) fn filtered_fonts(search: &str) -> Vec<FontChoice> {
    let needle = search.trim().to_lowercase();
    FontChoice::ALL
        .into_iter()
        .filter(|choice| needle.is_empty() || choice.label().to_lowercase().contains(&needle))
        .collect()
}
