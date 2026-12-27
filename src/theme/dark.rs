use super::{rgb, Palette};

// Neutral very dark gray palette (no blue-tinted surfaces or accents).
pub(super) const PALETTE: Palette = Palette {
    top: rgb(18, 18, 19),
    side: rgb(23, 23, 24),
    list: rgb(13, 13, 14),
    status: rgb(18, 18, 19),
    border: rgb(54, 54, 57),
    text: rgb(242, 242, 244),
    muted: rgb(170, 170, 174),
    faint: rgb(120, 120, 124),
    accent: rgb(74, 74, 78),
    select: rgb(40, 40, 43),
    field: rgb(33, 33, 35),
    folder: rgb(240, 198, 116),
    folder_tab: rgb(224, 164, 79),
    paper: rgb(220, 220, 222),
    paper_edge: rgb(150, 150, 154),
    close_bg: rgb(33, 33, 35),
    close_ink: rgb(222, 222, 226),
    surface: rgb(26, 26, 27),
    header: rgb(21, 21, 22),
    cursor: rgb(34, 34, 36),
    error: rgb(255, 122, 144),
    on_accent: rgb(245, 245, 247),
};
