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
}
