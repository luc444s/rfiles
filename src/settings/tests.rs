use super::*;

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn controls_stay_inside_the_right_content_column() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let clip = content_clip_rect(modal);
        let list = view_button_rect(modal, 0);
        let grid = view_button_rect(modal, 1);
        let vim = view_button_rect(modal, 2);
        assert!(list.x + (list.w as i32) < grid.x);
        assert!(grid.x + (grid.w as i32) < vim.x);
        assert!(vim.x + vim.w as i32 <= clip.x + clip.w as i32);
        assert!(clip.x > modal.x && clip.y > modal.y);
    }

    #[test]
    fn sections_have_navigation_and_independent_scroll() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        for (index, section) in SettingsSection::ALL.into_iter().enumerate() {
            let nav = nav_item_rect(modal, index);
            assert!(nav.x >= modal.x);
            assert!(nav.y + nav.h as i32 <= modal.y + modal.h as i32);
            assert_eq!(SettingsSection::ALL[index], section);
        }
        assert_eq!(SettingsSection::default(), SettingsSection::Appearance);
    }

    #[test]
    fn update_section_controls_fit_inside_modal() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let status = updates::update_status_rect(modal);
        let button = updates::update_button_rect(modal);
        let clip = content_clip_rect(modal);
        assert!(status.x >= clip.x && status.x + status.w as i32 <= clip.x + clip.w as i32);
        assert!(status.y >= clip.y && status.y + status.h as i32 <= done_rect(modal).y);
        assert!(button.y > status.y + status.h as i32);
        assert!(button.y + button.h as i32 <= done_rect(modal).y);
    }

    #[test]
    fn icon_pack_dropdown_fits_inside_modal() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let control = icon_control_rect(modal);
        assert!(control.y + control.h as i32 <= modal.y + modal.h as i32);
        let popup = icon_popup_rect(&layout, modal, 0, 12);
        assert!(popup.y >= modal.y);
        assert!(popup.y + popup.h as i32 <= done_rect(modal).y);
    }

    #[test]
    fn themes_subitems_keep_separate_scroll_and_hit_targets() {
        let mut state = SettingsModal::default();
        state.section = SettingsSection::Appearance;
        let layout = Layout::new(760,720,0);
        let rect = modal_rect(&layout);
        for (index,tab) in ThemeTab::ALL.into_iter().enumerate() {
            state.theme_tab = tab;
            *state.scroll_mut() = index as i32 * 42;
            let hit = theme_subitem_rect(rect,tab);
            assert!(hit.x >= rect.x);
            assert!(hit.x + hit.w as i32 <= content_clip_rect(rect).x);
            assert!(hit.y >= content_clip_rect(rect).y);
        }
        let themes = theme_subitem_rect(rect, ThemeTab::Themes);
        let colors = theme_subitem_rect(rect, ThemeTab::Colors);
        let icons = theme_subitem_rect(rect, ThemeTab::Icons);
        assert!(themes.y < colors.y && colors.y < icons.y);
        assert!(colors.x > themes.x && icons.x > themes.x);
        assert!(icons.y + icons.h as i32 <= done_rect(rect).y);
        assert!(nav_item_rect(rect, 1).y > icons.y);
        assert_eq!(state.theme_tab_scroll,[0,42,84]);
        assert!(tab_max_scroll(rect,ThemeTab::Colors) > tab_max_scroll(rect,ThemeTab::Themes));
        assert!(tab_max_scroll(rect,ThemeTab::Icons) > tab_max_scroll(rect,ThemeTab::Themes));
        let popup = icon_popup_rect_tab(&layout,rect,0,12,ThemeTab::Icons);
        assert!(popup.y>=content_clip_rect(rect).y);
        assert!(popup.y+popup.h as i32 <= done_rect(rect).y);
        let theme_popup = theme_popup_rect(&layout,rect,0,8);
        assert!(theme_popup.y >= content_clip_rect(rect).y);
        assert!(theme_popup.y + theme_popup.h as i32 <= done_rect(rect).y);
        let theme_control = appearance::theme_control_rect(rect);
        assert!(theme_control.x >= content_x(rect));
        assert!(theme_control.x + theme_control.w as i32 <= content_x(rect) + content_w(rect));
        assert_eq!(theme_control.y - appearance::theme_label_y(rect), 10);
        assert_eq!(font_control_rect(rect).y - appearance::font_label_y(rect), 10);
        assert_eq!(icon_control_rect(rect).y - appearance::icon_label_y(rect), 10);
        assert_eq!(theme_control.h, font_control_rect(rect).h);
        assert_eq!(theme_control.h, icon_control_rect(rect).h);
        assert_eq!(font_control_rect(rect).y - theme_control.y, 64);
        assert_eq!(icon_control_rect(rect).y - font_control_rect(rect).y, 64);
        assert_eq!(appearance::font_label_y(rect) - appearance::theme_label_y(rect), 64);
        assert_eq!(appearance::icon_label_y(rect) - appearance::font_label_y(rect), 64);
    }
}
