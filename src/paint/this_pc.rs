use super::*;
pub(crate) fn draw_home_folder_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32, kind: PlaceKind) {
    if crate::external_icons::draw_place(p, x, y, size, kind) {
        return;
    }
    if !crate::folder_icons::draw(p, x, y, size, kind) {
        draw_grid_icon(p, x + size / 2, y, size, "", true, false, false);
    }
}

pub(crate) fn draw_drive_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32) {
    if crate::external_icons::draw_place(p, x, y, size, PlaceKind::Partition) {
        return;
    }
    let px = |v: i32| x + (v * size + 24) / 48;
    let py = |v: i32| y + (v * size + 24) / 48;
    let sz = |v: i32| ((v * size + 24) / 48).max(1);
    p.rounded(px(2), py(8), sz(44), sz(30), 0, Color::rgb(112, 126, 145));
    p.rounded(px(3), py(6), sz(42), sz(27), 0, Color::rgb(166, 178, 193));
    p.rounded(px(6), py(8), sz(36), sz(11), 0, Color::rgb(220, 227, 235));
    p.rounded(px(3), py(23), sz(42), sz(12), 0, Color::rgb(145, 158, 174));
    p.fill(px(8), py(28), sz(20), sz(2), Color::rgb(90, 103, 120));
    p.circle(px(38), py(27), sz(4), Color::rgb(196, 206, 218));
    p.circle(px(39), py(27), sz(2), Color::rgb(67, 164, 125));
}

pub(crate) fn draw_this_pc(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    let viewport = l.list;
    if viewport.w == 0
        || viewport.h == 0
        || !p.intersects(viewport.x, viewport.y, viewport.w as i32, viewport.h as i32)
    {
        return;
    }
    let total = state.entries.len();
    let visible_folders = l.this_pc_folders.min(total);
    let total_folders = state.home_children.len();
    let total_drives = state.drives.len();
    let scale = view::this_pc_scale(state.grid_zoom);
    let cols = view::this_pc_columns(viewport, state.grid_zoom);
    let folder_height = view::this_pc_folder_height(state.grid_zoom);
    let folder_rows = if visible_folders == 0 {
        0
    } else {
        (visible_folders + cols - 1) / cols
    };
    let folders_title = viewport.y - state.scroll + 22;
    if folders_title >= viewport.y && folders_title < viewport.y + viewport.h as i32 + 20 {
        if total_folders > 0 {
            draw_svg_icon(
                p,
                if state.this_pc_folders_expanded {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_CHEVRON_RIGHT
                },
                viewport.x as f32 + 17.0,
                folders_title as f32 - 5.0,
                14.0,
                2.0,
                MUTED,
            );
        }
        let mut title = StackString::new();
        let _ = write!(&mut title, "Folders ({total_folders})");
        p.text(
            &fonts.body,
            viewport.x + 34,
            folders_title,
            title.as_str(),
            TEXT,
        );
    }
    let drives_header = viewport.y - state.scroll
        + view::THIS_PC_SECTION_H
        + folder_rows as i32 * folder_height
        + 22;
    if drives_header >= viewport.y && drives_header < viewport.y + viewport.h as i32 + 20 {
        if total_drives > 0 {
            draw_svg_icon(
                p,
                if state.this_pc_drives_expanded {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_CHEVRON_RIGHT
                },
                viewport.x as f32 + 17.0,
                drives_header as f32 - 5.0,
                14.0,
                2.0,
                MUTED,
            );
        }
        let mut title = StackString::new();
        let _ = write!(&mut title, "Devices and drives ({total_drives})");
        p.text(
            &fonts.body,
            viewport.x + 34,
            drives_header,
            title.as_str(),
            TEXT,
        );
    }
    for index in 0..total {
        let cell = view::item_rect(l, ViewMode::ThisPc, index, state.scroll, state.grid_zoom);
        if cell.y + cell.h as i32 <= viewport.y
            || cell.y >= viewport.y + viewport.h as i32
            || !p.intersects(cell.x, cell.y, cell.w as i32, cell.h as i32)
        {
            continue;
        }
        let selected = state.selected.contains(&index);
        let cursor = state.cursor == Some(index);
        if selected || cursor {
            p.rounded(
                cell.x + 4,
                cell.y + 4,
                (cell.w as i32 - 8).max(0),
                (cell.h as i32 - 8).max(0),
                0,
                if selected {
                    SELECT
                } else {
                    Color::rgb(244, 247, 252)
                },
            );
        }
        let margin = ((14.0 * scale).round() as i32).max(6);
        let Some(entry) = state.entries.get(index) else {
            continue;
        };
        if index < visible_folders {
            let Some(label) = state.view_display(index) else {
                continue;
            };
            let kind = state
                .home_children
                .iter()
                .find(|place| place.path.as_os_str() == entry.name.as_os_str())
                .map(|place| place.kind)
                .unwrap_or(PlaceKind::Home);
            let icon_size = ((view::THIS_PC_BASE_ICON as f32) * scale).round().max(20.0) as i32;
            let icon_x = cell.x + margin;
            let icon_y = cell.y + ((cell.h as i32 - icon_size) / 2).max(0);
            draw_home_folder_icon(p, icon_x, icon_y, icon_size, kind);
            let text_x = icon_x + icon_size + 10;
            let text_w = (cell.x + cell.w as i32 - margin - text_x).max(20);
            p.text_fit(
                &fonts.body,
                text_x,
                cell.y + cell.h as i32 / 2 + 5,
                label,
                text_w,
                TEXT,
            );
            continue;
        }
        let Some(drive) = state
            .drives
            .iter()
            .find(|drive| drive.path.as_os_str() == entry.name.as_os_str())
        else {
            continue;
        };
        let drive_icon = ((view::THIS_PC_BASE_DRIVE_ICON as f32) * scale)
            .round()
            .max(24.0) as i32;
        let icon_x = cell.x + margin;
        let icon_center_h = (44.0 * scale).round() as i32;
        let icon_y = cell.y + ((cell.h as i32 - icon_center_h) / 2).max(0);
        draw_drive_icon(p, icon_x, icon_y, drive_icon);
        let text_x = icon_x + drive_icon + 10;
        let text_w = (cell.x + cell.w as i32 - margin - text_x).max(20);
        let title_y = cell.y + (28.0 * scale).round() as i32;
        let bar_y = cell.y + (42.0 * scale).round() as i32;
        let bar_h = ((7.0 * scale).round() as i32).max(4);
        p.text_fit(&fonts.body, text_x, title_y, &drive.label, text_w, TEXT);
        let bar_w = text_w;
        p.rounded(text_x, bar_y, bar_w, bar_h, 0, p.palette.border);
        if drive.available && drive.total > 0 {
            let ratio = drive.used_fraction().clamp(0.0, 1.0);
            let fill_w = (bar_w as f32 * ratio).round() as i32;
            if fill_w > 0 {
                let fill = if ratio >= 0.9 {
                    p.palette.error
                } else {
                    p.palette.accent
                };
                p.rounded(text_x, bar_y, fill_w.max(bar_h).min(bar_w), bar_h, 0, fill);
            }
        }
        let mut detail = StackString::new();
        if drive.available {
            let _ = write!(
                &mut detail,
                "{} free of {}",
                format::size(drive.free).as_str(),
                format::size(drive.total).as_str()
            );
        } else {
            let _ = write!(&mut detail, "Space unavailable");
        }
        p.text_fit(
            &fonts.small,
            text_x,
            cell.y + (66.0 * scale).round() as i32,
            detail.as_str(),
            text_w,
            MUTED,
        );
    }
    crate::marquee::paint_marquee(state, p);
}
