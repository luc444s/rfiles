use super::*;
pub(crate) fn draw_settings_section_window(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::window::window_bar_label_y(r),
        "WINDOW BAR",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::window::window_bar_label_y(r),
        "Native titlebar or custom frameless bar",
        300,
        MUTED,
    );
    for (index, bar) in crate::window_bar::WindowBar::ALL.into_iter().enumerate() {
        let rect = settings::window_bar_button_rect(r, index);
        let selected = state.window_bar == bar;
        p.rounded(
            rect.x,
            rect.y,
            rect.w as i32,
            rect.h as i32,
            0,
            if selected { SELECT } else { FIELD },
        );
        if selected {
            p.rounded_border(
                rect.x,
                rect.y,
                rect.w as i32,
                rect.h as i32,
                0,
                1,
                ACCENT,
                SELECT,
            );
        }
        let label = bar.label();
        let width = p.text_width(&fonts.body, label);
        p.text(
            &fonts.body,
            rect.x + (rect.w as i32 - width) / 2,
            rect.y + 21,
            label,
            TEXT,
        );
    }
    p.fill(
        settings::content_x(r),
        settings::window::titlebar_label_y(r) - 18,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::window::titlebar_label_y(r),
        "CUSTOM TITLEBAR",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::window::titlebar_label_y(r),
        "Add, remove or reorder controls",
        300,
        MUTED,
    );
    for (index, action) in crate::titlebar::TitlebarAction::ALL.into_iter().enumerate() {
        let row = settings::titlebar_row_rect(r, index);
        p.rounded(row.x, row.y, row.w as i32, row.h as i32, 0, FIELD);
        p.text(&fonts.small, row.x + 12, row.y + 19, action.label(), TEXT);
        let toggle = settings::titlebar_toggle_rect(r, index);
        let enabled = state.titlebar.enabled(action);
        p.rounded(
            toggle.x,
            toggle.y,
            toggle.w as i32,
            toggle.h as i32,
            0,
            if enabled { SELECT } else { CLOSE_BG },
        );
        let toggle_label = if enabled { "Remove" } else { "Add" };
        let tw = p.text_width(&fonts.small, toggle_label);
        p.text(
            &fonts.small,
            toggle.x + (toggle.w as i32 - tw) / 2,
            toggle.y + 16,
            toggle_label,
            TEXT,
        );
        let left = settings::titlebar_left_rect(r, index);
        let right = settings::titlebar_right_rect(r, index);
        for (arrow, rect) in [("<", left), (">", right)] {
            p.rounded(
                rect.x,
                rect.y,
                rect.w as i32,
                rect.h as i32,
                0,
                if enabled { FIELD } else { CLOSE_BG },
            );
            let aw = p.text_width(&fonts.body, arrow);
            p.text(
                &fonts.body,
                rect.x + (rect.w as i32 - aw) / 2,
                rect.y + 17,
                arrow,
                if enabled { TEXT } else { FAINT },
            );
        }
    }
    #[cfg(not(windows))]
    crate::resize_mode::draw(p, r, fonts, state.resize_mode);
}

pub(crate) fn draw_settings_section_updates(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    let x = settings::content_x(r);
    let w = settings::content_w(r);
    p.text(
        &fonts.small,
        x,
        settings::updates::update_label_y(r),
        "SOFTWARE UPDATE",
        TEXT,
    );
    let status_rect = settings::updates::update_status_rect(r);
    p.rounded(
        status_rect.x,
        status_rect.y,
        status_rect.w as i32,
        status_rect.h as i32,
        0,
        FIELD,
    );
    let current = crate::update::short_commit(crate::update::build_commit());
    p.text(
        &fonts.small,
        status_rect.x + 14,
        status_rect.y + 22,
        &format!("Installed build: {current}"),
        MUTED,
    );
    let (headline, detail, color, button_label, enabled) = match &state.update_status {
        crate::update::UpdateStatus::Idle => (
            "Not checked yet".to_string(),
            "Compare the installed build with the latest main commit.".to_string(),
            TEXT,
            "Check for updates",
            true,
        ),
        crate::update::UpdateStatus::Checking => (
            "Checking for updates...".to_string(),
            "Comparing the installed build with the latest main commit.".to_string(),
            TEXT,
            "Working...",
            false,
        ),
        crate::update::UpdateStatus::UpToDate { current, latest } => (
            "Up to date".to_string(),
            format!(
                "Installed {} · latest {}",
                crate::update::short_commit(current),
                crate::update::short_commit(latest)
            ),
            TEXT,
            "Check again",
            true,
        ),
        crate::update::UpdateStatus::Available { current, latest } => (
            "Update available".to_string(),
            format!(
                "Installed {} · latest {} · confirm with Update now",
                crate::update::short_commit(current),
                crate::update::short_commit(latest)
            ),
            ACCENT,
            "Update now",
            true,
        ),
        crate::update::UpdateStatus::Updating { latest, message } => (
            "Updating...".to_string(),
            format!("Latest {} · {message}", crate::update::short_commit(latest)),
            ACCENT,
            "Working...",
            false,
        ),
        crate::update::UpdateStatus::Updated { latest } => (
            "Updated — restart rfiles".to_string(),
            format!(
                "Built {} from the latest source",
                crate::update::short_commit(latest)
            ),
            TEXT,
            "Check again",
            true,
        ),
        crate::update::UpdateStatus::CheckError(error) => (
            "Check failed".to_string(),
            error.clone(),
            Color::rgb(170, 52, 52),
            "Try again",
            true,
        ),
        crate::update::UpdateStatus::UpdateError(error) => (
            "Update failed".to_string(),
            error.clone(),
            Color::rgb(170, 52, 52),
            "Try again",
            true,
        ),
    };
    p.text_fit(
        &fonts.body,
        status_rect.x + 14,
        status_rect.y + 52,
        &headline,
        status_rect.w as i32 - 28,
        color,
    );
    p.text_fit(
        &fonts.small,
        status_rect.x + 14,
        status_rect.y + 80,
        &detail,
        status_rect.w as i32 - 28,
        if matches!(
            &state.update_status,
            crate::update::UpdateStatus::CheckError(_)
                | crate::update::UpdateStatus::UpdateError(_)
        ) {
            Color::rgb(170, 52, 52)
        } else {
            MUTED
        },
    );
    let button = settings::updates::update_button_rect(r);
    if enabled {
        p.rounded(
            button.x,
            button.y,
            button.w as i32,
            button.h as i32,
            0,
            ACCENT,
        );
        let label_w = p.text_width(&fonts.body, button_label);
        p.text_on_accent(
            &fonts.body,
            button.x + (button.w as i32 - label_w) / 2,
            button.y + 21,
            button_label,
        );
    } else {
        p.rounded(
            button.x,
            button.y,
            button.w as i32,
            button.h as i32,
            0,
            FIELD,
        );
        let label_w = p.text_width(&fonts.body, button_label);
        p.text(
            &fonts.body,
            button.x + (button.w as i32 - label_w) / 2,
            button.y + 21,
            button_label,
            MUTED,
        );
    }
    p.text_fit(
        &fonts.small,
        x,
        button.y + 54,
        "Checks the latest main commit and asks for confirmation before updating.",
        w,
        MUTED,
    );
}
